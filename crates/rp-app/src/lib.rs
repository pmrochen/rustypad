//! rustypad: a fast Notepad replacement with syntax highlighting.
//!
//! Start-up order matters for speed and for the installer: Velopack's hooks first (they may exit),
//! then the elevated helper commands, then the single-instance check (a second launch hands its
//! files over and exits before any window code runs), and only then GPUI.

pub mod actions;
pub mod app;
pub mod assets;
pub mod background;
pub mod ctx_menu;
pub mod document;
pub mod editor_view;
pub mod find_bar;
pub mod i18n;
pub mod installer;
pub mod menu_metrics;
pub mod menus;
pub mod minimap;
pub mod palette;
pub mod preview;
pub mod print_dialog;
pub mod prompt;
pub mod settings;
pub mod settings_view;
pub mod single_instance;
pub mod spelling;
pub mod status_bar;
pub mod theme;
pub mod workspace;

use std::path::{Path, PathBuf};

use gpui_kit::component::TitleBar;
use gpui_kit::*;
use rp_core::cli::{self, Args};
use rp_core::session::Session;
use rp_core::settings::{OpenFilesIn, StartupPref};

use crate::workspace::{WindowInit, Workspace};

/// Opens a file in the window it is dispatched in (Settings > Edit settings file).
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = rustypad, no_json)]
pub struct OpenPath(pub String);

pub fn main() {
    init_logging();
    // before anything starts another process (Velopack's updater at start-up included)
    rp_win::desktop::release_appimage_mounts();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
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
    let loaded = rp_core::settings::Settings::load();
    // GPUI's default ends the app with its last window (except on macOS); rustypad decides itself
    // in `app::last_window_closed`, so "Keep running in the background" can keep the process
    gpui_kit::application().with_assets(assets::AppAssets).with_quit_mode(QuitMode::Explicit).run(move |cx| {
        gpui_kit::init(cx);
        settings::init(loaded, cx);
        i18n::activate(&settings::get(cx).language);
        apply_layout_direction(cx);
        actions::bind_keys(cx);
        prompt::bind_keys(cx);
        cx.on_action(|_: &actions::Quit, cx| quit_all(cx));
        cx.on_action(|_: &actions::NewWindow, cx| open_window(WindowInit::Empty, cx));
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
        installer::spawn_checks(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                app::last_window_closed(cx);
            }
        })
        .detach();
        start(parsed, cx);
    });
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

/// The first start's windows, then the front one brought forward with the launch's activation
/// token (Wayland). GPUI hands the token to its first window as soon as it is made, which GNOME
/// ignores for a window not shown yet; `activate_with_token` waits until it is.
fn start(mut args: Args, cx: &mut App) {
    let token = args.activation_token.take();
    open_start_windows(args, cx);
    if let Some(token) = token {
        activate_with_token(0, &token, cx);
    }
}

/// The last session (when "Continue where you left off"), with the files from the command line
/// added to it.
fn open_start_windows(args: Args, cx: &mut App) {
    let s = settings::get(cx).clone();
    let session = if s.startup == StartupPref::Continue { Session::load() } else { Session::default() };
    {
        let st = app::state(cx);
        st.next_id = session.next_id.max(session.max_id() + 1).max(1);
    }
    if args.background {
        // started at sign-in: wait in the notification area
        background::went_background(cx);
        return;
    }
    let enc = args.encoding.as_deref().and_then(rp_core::encoding::TextEncoding::from_label);
    let mut windows = session.windows.into_iter().filter(|w| !w.tabs.is_empty()).peekable();
    if windows.peek().is_none() {
        let init = if !args.files.is_empty() {
            WindowInit::Files(args.files, enc)
        } else if args.settings {
            WindowInit::Settings
        } else {
            WindowInit::Empty
        };
        open_window(init, cx);
        return;
    }
    for ws in windows {
        open_window(WindowInit::Session(ws), cx);
    }
    if !args.files.is_empty() || args.settings {
        handle_args(Args { new_window: false, ..args }, cx);
    }
}

/// A later launch's command line (or the tray's "Open"), then its window brought to the front with
/// the launch's activation token (Wayland).
fn handle_args(mut args: Args, cx: &mut App) {
    let token = args.activation_token.take();
    let before = app::state(cx).windows.len();
    open_args(args, cx);
    if let Some(token) = token {
        activate_with_token(before, &token, cx);
    }
}

/// Brings forward the window just opened (when there are more than `before`), else the front one,
/// with an XDG activation token: on Wayland GPUI's `activate_window` alone only asks for attention.
/// A new window is activated once it has drawn twice, so that it is on screen: GNOME ignores the
/// token for a window that is not shown yet ("not showing, not focusing after all").
pub fn activate_with_token(before: usize, token: &str, cx: &mut App) {
    let windows = app::state(cx).windows.clone();
    let new = windows.len() > before;
    let target = if new { windows.last().copied() } else { front_workspace(cx).map(|(h, _)| h) };
    let Some(handle) = target else { return };
    let token = token.to_string();
    let _ = handle.update(cx, move |_, window, _| {
        if new {
            window.on_next_frame(move |window, _| {
                window.on_next_frame(move |window, _| {
                    rp_win::activation::activate(window, &token);
                })
            });
        } else {
            rp_win::activation::activate(window, &token);
        }
    });
}

fn open_args(args: Args, cx: &mut App) {
    let enc = args.encoding.as_deref().and_then(rp_core::encoding::TextEncoding::from_label);
    let target = front_workspace(cx);
    if args.files.is_empty() {
        if args.settings {
            match target {
                Some((handle, ws)) => {
                    let _ = handle.update(cx, |_, window, cx| {
                        window.activate_window();
                        ws.update(cx, |ws, cx| ws.open_settings(window, cx));
                    });
                }
                None => open_window(WindowInit::Settings, cx),
            }
        } else if target.is_none() {
            open_or_focus(cx);
        } else {
            // Notepad: starting it again opens another window
            open_window(WindowInit::Empty, cx);
        }
        return;
    }
    let new_window = args.new_window || settings::get(cx).open_files_in == OpenFilesIn::NewWindow;
    match target.filter(|_| !new_window) {
        Some((handle, ws)) => {
            let _ = handle.update(cx, |_, window, cx| {
                window.activate_window();
                ws.update(cx, |ws, cx| {
                    for f in args.files {
                        ws.open_request(f, enc, window, cx);
                    }
                });
            });
        }
        None => open_window(WindowInit::Files(args.files, enc), cx),
    }
}

/// The window to send files to: the active one, else the last opened.
fn front_workspace(cx: &mut App) -> Option<(WindowHandle<gpui_kit::base::Root>, Entity<Workspace>)> {
    let windows = app::state(cx).windows.clone();
    let active = cx.active_window();
    let pick =
        windows.iter().copied().find(|w| active.is_some_and(|a| a.window_id() == w.window_id())).or_else(|| windows.last().copied())?;
    let ws = pick.read(cx).ok()?.view().clone().downcast::<Workspace>().ok()?;
    Some((pick, ws))
}

/// The tray's "Open": the front window, or the restored session when there is none.
pub fn open_or_focus(cx: &mut App) {
    if let Some((handle, _)) = front_workspace(cx) {
        let _ = handle.update(cx, |_, window, _| window.activate_window());
        return;
    }
    let s = settings::get(cx).clone();
    let session = if s.startup == StartupPref::Continue { Session::load() } else { Session::default() };
    let mut any = false;
    for ws in session.windows.into_iter().filter(|w| !w.tabs.is_empty()) {
        open_window(WindowInit::Session(ws), cx);
        any = true;
    }
    if !any {
        open_window(WindowInit::Empty, cx);
    }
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

pub fn open_window(init: WindowInit, cx: &mut App) {
    let s = settings::get(cx).clone();
    let others = app::state(cx).windows.len();
    let default = Bounds::centered(None, size(px(1100.), px(720.)), cx);
    let bounds = match s.window {
        Some(g) => {
            // a further window steps down and right from the remembered place
            let step = px(30. * others as f32);
            let b = Bounds::new(point(px(g.x) + step, px(g.y) + step), size(px(g.w.max(480.)), px(g.h.max(320.))));
            if g.maximized && others == 0 { WindowBounds::Maximized(b) } else { WindowBounds::Windowed(b) }
        }
        None => WindowBounds::Windowed(default),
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
    let result = gpui_kit::open_window(options, cx, move |window, cx| {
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
        app::state(cx).workspaces.push(ws.downgrade());
        ws
    });
    match result {
        Ok((handle, _)) => {
            if let Some(h) = handle.downcast::<gpui_kit::base::Root>() {
                app::state(cx).windows.push(h);
            }
            rp_win::tray::hide();
            if settings::get(cx).run_in_background {
                background::sync(cx);
            }
        }
        Err(e) => log::error!("opening a window: {e}"),
    }
}

/// Exit from the menu or the tray: the session is saved (with unsaved text when recovery is on),
/// otherwise each window asks about its unsaved documents.
pub fn quit_all(cx: &mut App) {
    if settings::get(cx).recover_unsaved {
        app::save_session_now(cx);
        app::quit(cx);
        return;
    }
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
    if cx.windows().is_empty() {
        app::quit(cx);
    }
}
