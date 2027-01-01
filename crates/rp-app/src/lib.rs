//! rustypad: a fast Notepad replacement with syntax highlighting.
//!
//! Start-up order matters for speed and for the installer: first the way out of another app's package
//! (`other_packages`), then the elevated helper commands, the export from the command line (it writes its
//! files and exits) and the window shown while an update is applied, Velopack's hooks (they may exit), the
//! single-instance check (a second launch hands its files over and exits before any window code
//! runs), and only then GPUI.

pub mod actions;
pub mod app;
pub mod assets;
pub mod background;
pub mod calc;
pub mod cli_export;
pub mod control_signs;
pub mod controls;
pub mod ctx_menu;
pub mod document;
pub mod editor_view;
pub mod evaluator;
pub mod export;
pub mod find_bar;
pub mod formats;
pub mod home;
pub mod i18n;
pub mod installer;
pub mod later;
pub mod menu_metrics;
pub mod menus;
pub mod minimap;
pub mod other_packages;
pub mod palette;
pub mod preview;
pub mod print_dialog;
pub mod print_pages;
pub mod print_preview;
pub mod question;
pub mod scrollbar;
pub mod settings;
pub mod settings_view;
pub mod single_instance;
pub mod spelling;
pub mod status_bar;
pub mod tasks;
pub mod theme;
pub mod update_splash;
pub mod workspace;

use std::path::{Path, PathBuf};

use gpui_kit::component::TitleBar;
use gpui_kit::*;
use rp_core::cli::{self, Args};
use rp_core::session::Session;
use rp_core::settings::{OpenFilesIn, StartupPref};

use crate::workspace::{OpenFile, WindowInit, Workspace};

/// Opens a file in the window it is dispatched in (Settings > Edit settings file).
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = rustypad, no_json)]
pub struct OpenPath(pub String);

/// Shows Quick setup at the top of the Home page again (Settings › Help and tips).
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = rustypad, no_json)]
pub struct ShowQuickSetup;

pub fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let helper = is_helper(&args);
    // (before the log file is opened: it would be in the package's storage)
    let left = if helper { Ok(false) } else { other_packages::leave(&args) };
    if matches!(left, Ok(true)) {
        return;
    }
    init_logging();
    if let Err(e) = left {
        log::error!("rustypad stays in another app's package, where unsaved text is not found at an ordinary start: {e}");
    }
    // before anything starts another process (Velopack's updater at start-up included)
    rp_win::desktop::release_appimage_mounts();
    // the elevated helper of "Replace Notepad": write the registry value and leave
    let set_prefix = format!("{}=", rp_win::notepad::SET_ARG);
    if let Some(v) = args.iter().find_map(|a| a.strip_prefix(&set_prefix)) {
        let on = v == "on";
        let code = match std::env::current_exe().map_err(anyhow::Error::from).and_then(|exe| rp_win::notepad::write(on, &exe)) {
            Ok(()) => 0,
            Err(e) => {
                log::error!("notepad redirect: {e}");
                1
            }
        };
        std::process::exit(code);
    }
    // an export for a script: no window, no update applied first, not handed to the running instance
    if let Some(asked) = cli::parse_export(&args) {
        std::process::exit(cli_export::run(asked));
    }
    // a copy of this exe showing the update window while the installed one is replaced
    if args.first().map(String::as_str) == Some(update_splash::ARG) {
        update_splash::run();
        return;
    }
    installer::startup();
    rp_win::notepad::strip_redirect_args(&mut args);
    let cwd = std::env::current_dir().ok();
    let mut parsed = cli::parse(&args, &|p| Path::new(p).is_file());
    for f in &mut parsed.files {
        let p = PathBuf::from(&f.path);
        if p.is_relative()
            && let Some(c) = &cwd
        {
            f.path = c.join(p).display().to_string();
        }
    }
    parsed.cwd = cwd.map(|c| c.display().to_string());
    parsed.activation_token = rp_win::activation::token_from_environment();
    let listener = match single_instance::claim(&parsed) {
        single_instance::Role::Forwarded => return,
        single_instance::Role::Primary(l) => l,
    };
    let loaded = settings::load();
    // GPUI's default ends the app with its last window (except on macOS); rustypad decides itself
    // in `app::last_window_closed`, so "Keep running in the background" can keep the process
    gpui_kit::application().with_assets(assets::AppAssets).with_quit_mode(QuitMode::Explicit).run(move |cx| {
        gpui_kit::init(cx);
        i18n::activate(&loaded.settings().language);
        settings::init(&loaded, cx);
        apply_layout_direction(cx);
        actions::bind_keys(cx);
        cx.on_action(|_: &actions::Quit, cx| quit_all(cx));
        cx.on_action(|_: &actions::NewWindow, cx| {
            open_window(WindowInit::Empty, cx);
        });
        let mut rx = single_instance::serve(listener);
        cx.spawn(async move |cx| {
            use futures::StreamExt as _;
            while let Some(launch) = rx.next().await {
                cx.update(|cx| {
                    // once quitting, a launch is dropped unhandled: it is answered `retry` and
                    // starts afresh when this process has ended
                    if single_instance::is_quitting() {
                        return;
                    }
                    let (args, done) = launch.into_parts();
                    handle_args(args, cx);
                    done.handled();
                });
            }
        })
        .detach();
        // the desktop's accent colour (Linux, from the settings portal): the windows follow it once
        // it is known and when it changes
        let (accent_tx, mut accent_rx) = futures::channel::mpsc::unbounded::<()>();
        rp_win::system::watch_desktop(move || {
            let _ = accent_tx.unbounded_send(());
        });
        cx.spawn(async move |cx| {
            use futures::StreamExt as _;
            while accent_rx.next().await.is_some() {
                cx.update(app::apply_theme_everywhere);
            }
        })
        .detach();
        // Linux: the applications menu entry, written by the app itself (no setup there)
        rp_win::desktop::init(desktop_info());
        background::init(cx);
        evaluator::init(cx);
        installer::spawn_checks(cx);
        cx.on_window_closed(|cx, id| {
            // (the expression evaluator comes and goes without a word to the session)
            if !evaluator::closed(id, cx) && app::no_windows(cx) {
                app::last_window_closed(cx);
            }
        })
        .detach();
        start(parsed, cx);
    });
}

/// A start that only does a small job and ends: no session, and somebody may wait for it (`main` does the jobs).
fn is_helper(args: &[String]) -> bool {
    args.iter().any(|a| a.starts_with(rp_win::notepad::SET_ARG))
        || args.first().map(String::as_str) == Some(update_splash::ARG)
        || cli::parse_export(args).is_some()
}

fn init_logging() {
    let mut b = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,rp_app=info,rp_core=info,rp_win=info"));
    // a release build has no console: log to %LOCALAPPDATA%\rustypad\rustypad.log
    if !cfg!(debug_assertions)
        && let Some(path) = rp_core::paths::log_file()
    {
        let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
        // start a new log when the old one grew large
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > 2 << 20) {
            let _ = std::fs::remove_file(&path);
        }
        if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            b.target(env_logger::Target::Pipe(Box::new(f)));
        }
    }
    let _ = b.try_init();
}

/// The UI mirrors for right-to-left languages (Arabic, Hebrew).
pub fn apply_layout_direction(cx: &mut App) {
    let code = i18n::resolve(&{
        let l = settings::get(cx).language.clone();
        if l == "system" { i18n::system_locale() } else { l }
    });
    let dir = if i18n::is_rtl(code) { gpui_kit::base::LayoutDirection::Rtl } else { gpui_kit::base::LayoutDirection::Ltr };
    dir.set_global(cx);
    cx.refresh_windows();
}

/// Where a launch's files, Settings request or activation went: an open window, or one on its way.
#[derive(Clone)]
pub enum Target {
    Window(WindowHandle<gpui_kit::base::Root>, Entity<Workspace>),
    Opening(u64),
}

/// The first start's windows, then the front one brought forward with the launch's activation
/// token (Wayland). GPUI hands the token to its first window as soon as it is made, which GNOME
/// ignores for a window not shown yet; `activate` waits until it is.
fn start(mut args: Args, cx: &mut App) {
    let token = args.activation_token.take();
    let target = open_start_windows(args, cx);
    if let (Some(token), Some(target)) = (token, target) {
        activate(target, token, cx);
    }
}

/// The tabs to bring back: all of the last session's, or only those with unsaved text when rustypad
/// starts on the Home page (its windows closed without a question, as that text comes back).
fn saved_session(startup: StartupPref) -> Session {
    let session = Session::load();
    if startup == StartupPref::Continue { session } else { session.only_unsaved() }
}

/// The last session (when "Continue where you left off", else its unsaved text), with the files from the
/// command line added to it.
fn open_start_windows(args: Args, cx: &mut App) -> Option<Target> {
    let s = settings::get(cx).clone();
    let session = saved_session(s.startup);
    {
        let st = app::state(cx);
        st.next_id = session.next_id.max(session.max_id() + 1).max(1);
    }
    if args.background {
        // started at sign-in: wait in the notification area
        background::went_background(cx);
        return None;
    }
    let enc = args.encoding.as_deref().and_then(rp_core::encoding::TextEncoding::from_label);
    let mut windows = session.windows.into_iter().filter(|w| !w.tabs.is_empty()).peekable();
    if windows.peek().is_none() {
        let init = if !args.files.is_empty() {
            WindowInit::Files(args.files, enc)
        } else if args.settings {
            WindowInit::Settings
        } else {
            WindowInit::Home
        };
        return Some(Target::Opening(open_window(init, cx)));
    }
    let mut last = None;
    for ws in windows {
        last = Some(Target::Opening(open_window(WindowInit::Session(ws), cx)));
    }
    // (the restored windows are still on their way: the files wait in the last of them)
    if !args.files.is_empty() || args.settings {
        return open_args(Args { new_window: false, ..args }, cx);
    }
    last
}

/// A later launch's command line (or the tray's "Open"), then its window brought to the front with
/// the launch's activation token (Wayland).
fn handle_args(mut args: Args, cx: &mut App) {
    let token = args.activation_token.take();
    let target = open_args(args, cx);
    if let (Some(token), Some(target)) = (token, target) {
        activate(target, token, cx);
    }
}

/// Brings a window forward with an XDG activation token: on Wayland GPUI's `activate_window` alone
/// only asks for attention. A window on its way keeps the token until it is made (`window_ready`).
pub fn activate(target: Target, token: String, cx: &mut App) {
    match target {
        Target::Window(handle, _) => {
            let _ = handle.update(cx, move |_, window, _| rp_win::activation::activate(window, &token));
        }
        Target::Opening(id) => {
            if let Some(w) = app::state(cx).opening.get_mut(id) {
                w.token = Some(token);
            }
        }
    }
}

/// Gives the keyboard to a window asked for through the tray icon on Windows. A new window is shown above
/// the others there, but the keyboard stays with the taskbar, or after the icon's menu with the hidden window
/// the menu belongs to. (Elsewhere the panel's activation token does it: `activate`.)
pub fn take_keyboard(target: &Target, cx: &mut App) {
    // (an open window has been activated already)
    if cfg!(windows)
        && let Target::Opening(id) = target
        && let Some(w) = app::state(cx).opening.get_mut(*id)
    {
        w.activate = true;
    }
}

/// A new window is activated once it has drawn twice, so that it is on screen: GNOME ignores the
/// token for a window that is not shown yet ("not showing, not focusing after all").
fn activate_new(handle: WindowHandle<gpui_kit::base::Root>, token: String, cx: &mut App) {
    let _ = handle.update(cx, move |_, window, _| {
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |window, _| {
                rp_win::activation::activate(window, &token);
            })
        });
    });
}

fn open_args(args: Args, cx: &mut App) -> Option<Target> {
    let enc = args.encoding.as_deref().and_then(rp_core::encoding::TextEncoding::from_label);
    if args.files.is_empty() && !args.settings && front_target(cx).is_none() {
        return open_or_focus(cx);
    }
    // (no window: the process waited in the background. The saved session comes back with the files,
    // as at a start: the next save would otherwise replace it, and delete its unsaved text)
    let target = front_target(cx).or_else(|| restore_session(cx).map(Target::Opening));
    if args.files.is_empty() {
        if args.settings {
            return Some(match target {
                Some(Target::Window(handle, ws)) => {
                    let _ = handle.update(cx, |_, window, cx| {
                        window.activate_window();
                        ws.update(cx, |ws, cx| ws.open_settings(window, cx));
                    });
                    Target::Window(handle, ws)
                }
                Some(Target::Opening(id)) => {
                    if let Some(w) = app::state(cx).opening.get_mut(id) {
                        w.settings = true;
                    }
                    Target::Opening(id)
                }
                None => Target::Opening(open_window(WindowInit::Settings, cx)),
            });
        }
        // Notepad: starting it again opens another window. (With `--new-window`, as the desktop entry's New window,
        // it is that command.)
        let init = if args.new_window { WindowInit::Empty } else { WindowInit::Home };
        return Some(Target::Opening(open_window(init, cx)));
    }
    let new_window = args.new_window || settings::get(cx).open_files_in == OpenFilesIn::NewWindow;
    Some(match target.filter(|_| !new_window) {
        Some(Target::Window(handle, ws)) => {
            let _ = handle.update(cx, |_, window, cx| {
                window.activate_window();
                ws.update(cx, |ws, cx| {
                    ws.open_files(args.files.into_iter().map(|f| OpenFile::asked(f, enc)), window, cx);
                });
            });
            Target::Window(handle, ws)
        }
        Some(Target::Opening(id)) => {
            if let Some(w) = app::state(cx).opening.get_mut(id) {
                w.files.extend(args.files.into_iter().map(|f| (f, enc)));
            }
            Target::Opening(id)
        }
        None => Target::Opening(open_window(WindowInit::Files(args.files, enc), cx)),
    })
}

/// The window to send files to: the active one, else the last opened, else the last on its way.
fn front_target(cx: &mut App) -> Option<Target> {
    match front_workspace(cx) {
        Some((handle, ws)) => Some(Target::Window(handle, ws)),
        None => app::state(cx).opening.last().map(Target::Opening),
    }
}

/// The open window to send files to: the active one, else the last opened.
pub(crate) fn front_workspace(cx: &mut App) -> Option<(WindowHandle<gpui_kit::base::Root>, Entity<Workspace>)> {
    let windows = app::state(cx).windows.clone();
    let active = cx.active_window();
    let open = |w: &WindowHandle<gpui_kit::base::Root>, cx: &App| w.read(cx).is_ok();
    let pick = windows
        .iter()
        .copied()
        .find(|w| active.is_some_and(|a| a.window_id() == w.window_id()))
        .or_else(|| windows.iter().rev().copied().find(|w| open(w, cx)))?;
    let ws = pick.read(cx).ok()?.view().clone().downcast::<Workspace>().ok()?;
    Some((pick, ws))
}

/// The tray's "Open": the front window, else one on its way, else the restored session.
pub fn open_or_focus(cx: &mut App) -> Option<Target> {
    let front = front_workspace(cx);
    match open_or_focus_plan(front.is_some(), &app::state(cx).opening) {
        OpenOrFocus::Focus => {
            let (handle, ws) = front?;
            let _ = handle.update(cx, |_, window, _| window.activate_window());
            return Some(Target::Window(handle, ws));
        }
        OpenOrFocus::Wait(id) => return Some(Target::Opening(id)),
        OpenOrFocus::Restore => {}
    }
    let id = restore_session(cx).unwrap_or_else(|| open_window(WindowInit::Home, cx));
    Some(Target::Opening(id))
}

/// The second click of a double-click on the tray icon: the window the first one opened or raised goes to the
/// front again. It never opens one.
pub fn raise_front(cx: &mut App) -> Option<Target> {
    let target = front_target(cx)?;
    if let Target::Window(handle, _) = &target {
        let _ = handle.update(cx, |_, window, _| window.activate_window());
    }
    Some(target)
}

/// Asks for the windows of the saved session, when none is open (the process stayed without one):
/// the last of them.
fn restore_session(cx: &mut App) -> Option<u64> {
    let session = saved_session(settings::get(cx).startup);
    // windows that failed to open are in the saved session: they are tried again now, not kept twice
    app::state(cx).opening.failed.clear();
    let mut last = None;
    for ws in session.windows.into_iter().filter(|w| !w.tabs.is_empty()) {
        last = Some(open_window(WindowInit::Session(ws), cx));
    }
    last
}

/// The tray's "New window" and "Settings": a window of their own, and the saved session's when none
/// is open.
pub fn open_from_tray(init: WindowInit, cx: &mut App) -> Target {
    if front_target(cx).is_none() {
        restore_session(cx);
    }
    Target::Opening(open_window(init, cx))
}

/// What the tray's "Open" (or a plain launch with no window) does.
#[derive(Debug, PartialEq)]
enum OpenOrFocus {
    /// A window is open: bring it forward.
    Focus,
    /// Windows are on their way (a second launch right after the first): the session is being
    /// restored already, so it is not restored again.
    Wait(u64),
    Restore,
}

fn open_or_focus_plan(window_open: bool, opening: &app::Opening) -> OpenOrFocus {
    if window_open {
        OpenOrFocus::Focus
    } else if let Some(id) = opening.last() {
        OpenOrFocus::Wait(id)
    } else {
        OpenOrFocus::Restore
    }
}

/// The applications menu entry of the Linux packages (.deb, .rpm), in every UI language, for the
/// program at `exec`: `examples/desktop_entry.rs` prints it for the release workflow.
#[doc(hidden)]
pub fn package_menu_entry(exec: &str) -> String {
    rp_win::desktop::package_menu_entry(&desktop_info(), exec)
}

/// What the Linux applications menu entry says, in every UI language, and its icons.
fn desktop_info() -> rp_win::desktop::Info {
    // desktop entries name a language alone unless its countries differ (pt_BR, zh_CN, zh_TW)
    let locale = |code: &str| match code {
        "pt-BR" | "zh-CN" | "zh-TW" => code.replace('-', "_"),
        _ => code.split('-').next().unwrap_or(code).to_string(),
    };
    const COMMENT: &str = "A fast text editor with syntax highlighting";
    const NEW_WINDOW: &str = "New window";
    let new_windows = i18n::all_translations(NEW_WINDOW);
    let translations = i18n::all_translations(COMMENT)
        .into_iter()
        .zip(new_windows)
        .filter(|((code, _), _)| *code != "en")
        .map(|((code, comment), (_, new_window))| (locale(code), comment.to_string(), new_window.to_string()))
        .collect();
    rp_win::desktop::Info {
        comment: COMMENT.into(),
        new_window: NEW_WINDOW.into(),
        translations,
        icon_png: include_bytes!("../assets/rustypad.png"),
        icon_svg: include_bytes!("../assets/rustypad.svg"),
    }
}

/// The window's icon for X11's taskbars and window switchers (`_NET_WM_ICON`). Wayland desktops
/// take it from the .desktop file named by the app id instead.
#[cfg(all(unix, not(target_os = "macos")))]
fn window_icon() -> Option<std::sync::Arc<image::RgbaImage>> {
    static ICON: std::sync::OnceLock<Option<std::sync::Arc<image::RgbaImage>>> = std::sync::OnceLock::new();
    ICON.get_or_init(|| {
        let png = include_bytes!("../assets/rustypad.png");
        image::load_from_memory_with_format(png, image::ImageFormat::Png).ok().map(|i| std::sync::Arc::new(i.into_rgba8()))
    })
    .clone()
}

/// Asks for a window; GPUI makes it in a later task. Returns its id in `app::state(cx).opening`,
/// where it stays until it is made: its restored tabs count in the session, and files sent to it
/// meanwhile wait there (`window_ready`).
pub fn open_window(init: WindowInit, cx: &mut App) -> u64 {
    let s = settings::get(cx).clone();
    // (windows on their way count, or several opened at once would land on each other)
    let others = app::window_count(cx);
    let default = Bounds::centered(None, size(px(1100.), px(720.)), cx);
    // a further window steps down and right from the remembered place, or from the middle before there is one
    let step = px(30. * others as f32);
    let bounds = match s.window {
        Some(g) => {
            let b = Bounds::new(point(px(g.x) + step, px(g.y) + step), size(px(g.w.max(480.)), px(g.h.max(320.))));
            if g.maximized && others == 0 { WindowBounds::Maximized(b) } else { WindowBounds::Windowed(b) }
        }
        None => WindowBounds::Windowed(default + point(step, step)),
    };
    #[allow(unused_mut)]
    let mut options = WindowOptions {
        window_bounds: Some(bounds),
        titlebar: Some(TitleBar::title_bar_options()),
        window_background: theme::background_appearance(cx),
        window_min_size: Some(size(px(480.), px(320.))),
        app_id: Some("rustypad".into()),
        // On Linux the window draws its own title bar, as on Windows: the tabs, the menu bar and
        // gpui-component's buttons in the desktop's layout, with its own resize edges and shadow.
        // Under the window manager's title bar there would be two. GPUI falls back to the window
        // manager's on X11 without a compositor, and a Wayland compositor may insist on its own.
        window_decorations: cfg!(all(unix, not(target_os = "macos"))).then_some(WindowDecorations::Client),
        ..Default::default()
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        options.icon = window_icon();
    }
    let session = match &init {
        WindowInit::Session(ws) => Some(ws.clone()),
        _ => None,
    };
    let id = app::state(cx).opening.begin(session);
    let task = gpui_kit::open_window(options, cx, move |window, cx| {
        theme::apply(window, cx);
        let ws = cx.new(|cx| Workspace::new(init, window, cx));
        let weak = ws.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let geom = window.window_bounds();
            let (b, maximized) = match geom {
                WindowBounds::Windowed(b) => (b, false),
                WindowBounds::Maximized(b) | WindowBounds::Fullscreen(b) => (b, true),
            };
            settings::update_quiet(cx, |s| {
                s.window = Some(rp_core::settings::WindowGeom {
                    x: f32::from(b.origin.x),
                    y: f32::from(b.origin.y),
                    w: f32::from(b.size.width),
                    h: f32::from(b.size.height),
                    maximized,
                })
            });
            let Some(ws) = weak.upgrade() else { return true };
            let close = ws.update(cx, |ws, cx| ws.should_close(window, cx));
            if close {
                // outside the workspace's update: saving the session updates every workspace
                app::window_closing(window.window_handle().window_id(), cx);
            }
            close
        });
        // registered in the same update as it leaves `opening`: a session saved at any moment
        // has its tabs once, never twice and never none
        let handle = window.window_handle().downcast::<gpui_kit::base::Root>();
        let st = app::state(cx);
        st.workspaces.push(ws.downgrade());
        if let Some(h) = handle {
            st.windows.push(h);
        }
        let waiting = st.opening.arrived(id);
        if let Some(h) = handle {
            let ws = ws.clone();
            // (after this update: the window is not in the app's list of windows yet)
            cx.defer(move |cx| window_ready(h, ws, waiting, cx));
        }
        ws
    });
    cx.spawn(async move |cx| {
        if let Err(e) = task.await {
            log::error!("opening a window: {e:#}");
            cx.update(|cx| window_failed(id, cx));
        }
    })
    .detach();
    id
}

/// A window is made: the tray icon goes unless the setting keeps it, and what was sent to the window
/// meanwhile is delivered.
fn window_ready(handle: WindowHandle<gpui_kit::base::Root>, ws: Entity<Workspace>, waiting: Option<app::OpeningWindow>, cx: &mut App) {
    // (an icon that stays is not taken away in between: the second half of a double-click may be on its way)
    background::sync(cx);
    // (it was only finishing its work, and is in use again)
    app::state(cx).leaving = false;
    let _ = handle.update(cx, |_, window, cx| settings::tell_mistakes(window, cx));
    // (with every window of the session there, as a text may belong to a file open in one of them)
    if app::state(cx).opening.is_empty() {
        cx.defer(other_packages::bring_back);
    }
    let Some(w) = waiting else { return };
    if w.activate {
        let _ = handle.update(cx, |_, window, _| window.activate_window());
    }
    if !w.files.is_empty() || w.settings {
        let _ = handle.update(cx, |_, window, cx| {
            window.activate_window();
            ws.update(cx, |ws, cx| {
                ws.open_files(w.files.into_iter().map(|(f, enc)| OpenFile::asked(f, enc)), window, cx);
                if w.settings {
                    ws.open_settings(window, cx);
                }
            });
        });
    }
    if let Some(token) = w.token {
        activate_new(handle, token, cx);
    }
}

/// A window could not be made: its restored tabs stay in the saved session (with their recovery
/// copies), and with no other window the app does what it does after its last window closed.
fn window_failed(id: u64, cx: &mut App) {
    let Some(w) = app::state(cx).opening.failed(id) else { return };
    if !w.files.is_empty() {
        log::warn!("{} file(s) sent to a window that could not open were not opened", w.files.len());
    }
    app::session_dirty(cx);
    if app::window_count(cx) == 0 {
        app::last_window_closed(cx);
    }
}

/// Exit from the menu or the tray: the session is saved (with unsaved text when recovery is on),
/// otherwise each window asks about its unsaved documents.
pub fn quit_all(cx: &mut App) {
    let saves: Vec<_> = app::workspaces(cx).iter().flat_map(|w| w.read(cx).saves(cx)).collect();
    if !saves.is_empty() {
        // (a file on its way to the disk: its document counts as unsaved until then)
        cx.spawn(async move |cx| {
            futures::future::join_all(saves).await;
            cx.update(quit_all);
        })
        .detach();
        return;
    }
    if settings::get(cx).recover_unsaved {
        app::save_session_now(cx);
        app::quit_when_done(cx);
        return;
    }
    // (windows still on their way have no unsaved text to ask about: the session keeps their tabs)
    let opening = !app::state(cx).opening.is_empty();
    let windows = app::state(cx).windows.clone();
    app::state(cx).quitting = false;
    for w in windows {
        let _ = w.update(cx, |root, window, cx| {
            if let Ok(ws) = root.view().clone().downcast::<Workspace>()
                && ws.update(cx, |ws, cx| ws.should_close(window, cx))
            {
                app::window_closing(window.window_handle().window_id(), cx);
                window.remove_window();
            }
        });
    }
    if app::no_windows(cx) {
        if opening {
            app::save_session_now(cx);
        }
        app::quit_when_done(cx);
    }
}

#[cfg(test)]
mod tests {
    use rp_core::session::{TabSession, WindowSession};

    use super::{OpenOrFocus, open_or_focus_plan};
    use crate::app::Opening;

    #[test]
    fn two_quick_launches_restore_the_session_once() {
        let mut opening = Opening::default();
        // the first launch finds no window: the session is restored
        assert_eq!(open_or_focus_plan(false, &opening), OpenOrFocus::Restore);
        let tab = TabSession { id: 1, dirty: true, ..Default::default() };
        let id = opening.begin(Some(WindowSession { tabs: vec![tab], active: 0 }));
        // the second comes before the restored window is made: it waits for that window
        assert_eq!(open_or_focus_plan(false, &opening), OpenOrFocus::Wait(id));
        opening.arrived(id);
        assert_eq!(open_or_focus_plan(true, &opening), OpenOrFocus::Focus);
    }
}
