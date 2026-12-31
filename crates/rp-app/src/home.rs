//! The Home page, a tab of its own: what a start with nothing to open or bring back shows in place of an empty
//! document. From the top: Quick setup (a few settings with their switches, in rustyfiles' look, until it is
//! closed), Start (New file, Open file) and the recent files, with their sizes and when they were last opened.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rp_core::autosave::AutoSaveMode;
use rp_core::recent::{Created, FileInfo};
use rp_core::settings::{Settings, ThemePref};

use crate::actions::{NewTab, Open};
use crate::settings as cfg;
use crate::settings_view::{Frame, in_page, named, stop, sw, theme_field};
use crate::t;
use crate::theme::{self, Palette};
use crate::workspace::{OnPress as _, Workspace};

/// The page's widest content and the room beside it.
const MAX_W: f32 = 1100.;
const PAD: f32 = 24.;
/// From this width of the content on, Quick setup has two columns.
const TWO_COLUMNS_FROM: f32 = 740.;
/// Narrower than these, the recent files are without their folders, and without their sizes.
const PATHS_FROM: f32 = 640.;
const SIZES_FROM: f32 = 480.;
/// The recent files' columns: the tick boxes, the icons, the sizes and the dates.
const TICK_W: f32 = 36.;
const ICON_W: f32 = 28.;
const SIZE_W: f32 = 84.;
const OPENED_W: f32 = 136.;
const ROW_H: f32 = 32.;

/// The Home page's state in a window. It stays when its tab is closed and opened again.
#[derive(Default)]
pub struct Home {
    scroll: ScrollHandle,
    created: Created,
    /// The recent files ticked.
    ticked: HashSet<String>,
    /// What the disk says about the recent files (`None`: gone). Those not looked at yet are not in it.
    files: HashMap<String, Option<FileInfo>>,
    looking: bool,
    /// Draws the page again when a file's "5 min ago" is over, and when that is.
    clock: RefCell<Option<(i64, Task<()>)>>,
}

impl Home {
    pub fn to_top(&self) {
        self.scroll.set_offset(Point::default());
    }

    pub fn page_keys(&self) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
        crate::settings_view::page_keys(&self.scroll)
    }
}

impl Workspace {
    /// Reads the recent files' sizes and ages for the Home page, when it is shown. One after the other in the
    /// background, as one on a drive that is away can take long; each is shown as it comes.
    pub fn look_at_recent_files(&mut self, cx: &mut Context<Self>) {
        if !self.on_home() || self.home.looking {
            return;
        }
        self.home.looking = true;
        let paths = cfg::get(cx).recent_files.clone();
        let (found, files) = futures::channel::mpsc::unbounded();
        cx.background_spawn(async move {
            for path in paths {
                let info = FileInfo::read(path.as_ref());
                // (the window has closed)
                if found.unbounded_send((path, info)).is_err() {
                    return;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            let mut files = files.ready_chunks(100);
            while let Some(files) = files.next().await {
                let kept = this.update(cx, |this, cx| {
                    this.home.files.extend(files);
                    cx.notify();
                });
                if kept.is_err() {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.home.looking = false;
                // (a file opened meanwhile)
                if cfg::get(cx).recent_files.iter().any(|f| !this.home.files.contains_key(f)) {
                    this.look_at_recent_files(cx);
                }
            });
        })
        .detach();
    }

    /// Sets the clock for the next change of the times shown, if one of them changes by itself.
    fn wind_clock(&self, next: Option<i64>, now: i64, cx: &mut Context<Self>) {
        let mut clock = self.home.clock.borrow_mut();
        if clock.as_ref().map(|(at, _)| *at) == next {
            return;
        }
        *clock = next.map(|at| {
            let wait = Duration::from_millis((at - now).max(0) as u64);
            let task = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this, cx| {
                    // (this task: it ends here)
                    if let Some((_, task)) = this.home.clock.take() {
                        task.detach();
                    }
                    cx.notify();
                });
            });
            (at, task)
        });
    }

    /// Takes files off the list. The keyboard goes to the window, as the button pressed goes away.
    fn remove_recent_files(&mut self, remove: impl Fn(&str) -> bool, window: &mut Window, cx: &mut Context<Self>) {
        cfg::update_quiet(cx, |s| s.remove_recent(remove));
        self.untick(window, cx);
    }

    fn untick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.home.ticked.clear();
        self.focus_window(window, cx);
        cx.notify();
    }
}

pub fn render(p: &Palette, ws: &Workspace, window: &mut Window, cx: &mut Context<Workspace>) -> AnyElement {
    crate::settings_view::forget_revealed(window, cx);
    let s = cfg::get(cx).clone();
    let scroll = ws.home.scroll.clone();
    let w = (f32::from(window.viewport_size().width) - 2. * PAD).min(MAX_W);
    let content = in_page(&scroll, || {
        v_flex()
            .w_full()
            .max_w(px(MAX_W + 2. * PAD))
            .mx_auto()
            .px(px(PAD))
            .pt(px(PAD))
            .pb_8()
            .gap(px(40.))
            .when(s.quick_setup, |d| d.child(quick_setup(p, &s, w, cx)))
            .child(start(p, cx))
            .child(recent(p, &s, ws, w, cx))
    });
    div()
        .id("home")
        .role(Role::Main)
        .aria_label(t!("Home page"))
        .relative()
        .size_full()
        .bg(p.content_bg)
        .child(div().id("home-page").size_full().overflow_y_scroll().track_scroll(&scroll).child(content))
        .child(Scrollbar::vertical(&scroll))
        .into_any_element()
}

fn heading(id: &'static str, title: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(title)
        .flex_shrink_0()
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
}

/// A small button without a frame, of text in the secondary colour.
fn plain_button(id: impl Into<ElementId>, p: &Palette, label: &'static str) -> Stateful<Div> {
    button(id, label).text_color(p.text_secondary).hover(|s| s.bg(p.hover)).active(|s| s.bg(p.pressed))
}

/// What the buttons of the list share. (An element takes a look for the pointer only once, so each kind sets its own.)
fn button(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .h(px(24.))
        .px_2()
        .flex()
        .flex_shrink_0()
        .items_center()
        .rounded(theme::RADIUS_SM)
        .text_xs()
        .cursor_pointer()
        .child(label)
}

// ---------------------------------------------------------------- Quick setup

/// One setting of Quick setup. `on`: its icon is in the accent colour, and it counts as set up.
struct Setup {
    icon: L,
    title: &'static str,
    desc: SharedString,
    on: bool,
    control: AnyElement,
}

/// A setting with a switch.
fn switched(
    p: &Palette,
    id: &'static str,
    icon: L,
    title: &'static str,
    desc: impl Into<SharedString>,
    on: bool,
    set: fn(&mut Settings, bool),
) -> Setup {
    let desc = desc.into();
    let control = named(title, Some(&desc), || sw(id, p, on, set));
    Setup { icon, title, desc, on, control }
}

fn setups(p: &Palette, s: &Settings) -> Vec<Setup> {
    let (title, desc) = (t!("Theme"), t!("Light, dark, or the same as the system"));
    let mut v = vec![
        Setup {
            icon: L::SunMoon,
            title,
            desc: desc.into(),
            on: s.theme != ThemePref::System,
            control: named(title, Some(desc), || theme_field("setup-theme", 96., p, s)),
        },
        switched(
            p,
            "setup-menu-bar",
            L::Menu,
            t!("Menu bar"),
            t!("File, Edit and View under the tabs, as in Notepad"),
            s.menu_bar,
            |s, v| s.menu_bar = v,
        ),
        switched(
            p,
            "setup-compact-menus",
            L::Rows3,
            t!("Compact menus"),
            t!("Smaller menus with less space around their items"),
            s.compact_menus,
            crate::settings_view::set_compact_menus,
        ),
        switched(
            p,
            "setup-syntax",
            L::Highlighter,
            t!("Syntax highlighting"),
            t!("Colors for code in over 150 languages"),
            s.syntax_highlighting,
            |s, v| s.syntax_highlighting = v,
        ),
    ];
    if rp_win::spell::PORTED {
        v.push(switched(
            p,
            "setup-spelling",
            L::SpellCheck,
            t!("Spell checking"),
            t!("Underlines misspelled words with the system's dictionaries"),
            s.spell_check,
            |s, v| s.spell_check = v,
        ));
    }
    v.push(switched(
        p,
        "setup-autosave",
        L::Save,
        t!("Auto Save"),
        t!("Files are saved by themselves a moment after a change"),
        s.autosave != AutoSaveMode::Off,
        |s, v| s.autosave = if v { AutoSaveMode::AfterDelay } else { AutoSaveMode::Off },
    ));
    if rp_win::hotkey::available() {
        // (the mark keeps a sign at the end of the keys, as in Ctrl+Alt+=, at their end among Arabic or Hebrew words)
        let mark = if crate::i18n::rtl() { "\u{200e}" } else { "" };
        let keys = format!("{}{mark}", rp_core::keymap::pretty(&s.evaluator_shortcut));
        v.push(switched(
            p,
            "setup-evaluator",
            L::Calculator,
            t!("Expression evaluator"),
            crate::i18n::tf("Calculate over any app with {keys}", &[("keys", &keys)]),
            s.evaluator,
            |s, v| s.evaluator = v,
        ));
    }
    if !cfg!(target_os = "macos") {
        v.push(switched(
            p,
            "setup-startup",
            L::Power,
            if cfg!(windows) { t!("Start with Windows") } else { t!("Start when you sign in") },
            t!("Starts in the background when you sign in, and stays there when the window is closed"),
            s.always_running(),
            Settings::set_always_running,
        ));
    }
    v
}

fn quick_setup(p: &Palette, s: &Settings, w: f32, cx: &mut Context<Workspace>) -> AnyElement {
    let setups = setups(p, s);
    let count = format!("{} / {}", setups.iter().filter(|s| s.on).count(), setups.len());
    let close = div()
        .id("setup-close")
        .role(Role::Button)
        .aria_label(t!("Close"))
        .size(px(28.))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(theme::RADIUS_SM)
        .text_color(p.text_secondary)
        .cursor_pointer()
        .hover(|s| s.bg(p.hover).text_color(p.text))
        .active(|s| s.bg(p.pressed))
        .tooltip(|w, cx| gpui_kit::component::tooltip::Tooltip::new(t!("Close")).build(w, cx))
        .child(Icon::new(L::X).size(px(14.)))
        .on_press(cx, |ws, window, cx| {
            cfg::update(cx, |s| s.quick_setup = false);
            ws.focus_window(window, cx);
        });
    let header = crate::i18n::row()
        .gap_2()
        .items_center()
        .child(Icon::new(L::WandSparkles).size(px(16.)).flex_shrink_0().text_color(p.accent))
        .child(heading("setup-title", t!("Quick setup")))
        .child(div().text_xs().text_color(p.text_tertiary).child(count))
        .child(div().flex_1())
        .child(stop("setup-close", p, Frame::Inside(theme::RADIUS_SM), close));
    let columns = if w >= TWO_COLUMNS_FROM { 2 } else { 1 };
    let mut rows = Vec::new();
    let mut setups = setups.into_iter().map(|s| setup_row(p, s)).peekable();
    while setups.peek().is_some() {
        let cells: Vec<Div> = (0..columns).map(|_| setups.next().unwrap_or_else(|| div().flex_1().min_w_0())).collect();
        rows.push(crate::i18n::row().w_full().gap_4().items_center().children(cells));
    }
    v_flex()
        .id("quick-setup")
        .role(Role::Group)
        .aria_label(t!("Quick setup"))
        .w_full()
        .px_4()
        .pt_3()
        .pb_2()
        .rounded(theme::RADIUS)
        .bg(p.tile_bg)
        .border_1()
        .border_color(p.border)
        .child(header)
        .child(
            div()
                .pb_2()
                .text_xs()
                .text_color(p.text_secondary)
                .when(crate::i18n::rtl(), |d| d.text_right())
                .child(t!("A few settings to start with. Everything can be changed later in Settings.")),
        )
        .children(rows)
        .into_any_element()
}

fn setup_row(p: &Palette, s: Setup) -> Div {
    crate::i18n::row()
        .flex_1()
        .min_w_0()
        .py_2()
        .gap_3()
        .items_center()
        .child(Icon::new(s.icon).size(px(16.)).flex_shrink_0().text_color(if s.on { p.accent } else { p.text_secondary }))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .when(crate::i18n::rtl(), |d| d.items_end().text_right())
                .child(div().text_sm().child(s.title))
                .child(div().text_xs().text_color(p.text_tertiary).child(s.desc)),
        )
        .child(div().flex_shrink_0().child(s.control))
}

// ---------------------------------------------------------------- Start

fn start(p: &Palette, cx: &mut Context<Workspace>) -> impl IntoElement {
    let mut link = |id: &'static str, icon: L, label: &'static str, command: &str, action: Rc<dyn Action>| {
        let el = crate::i18n::row()
            .id(id)
            .role(Role::Link)
            .aria_label(label)
            .when_some(crate::ctx_menu::hint(command, cx), |d, keys| d.aria_keyshortcuts(keys))
            .h(px(32.))
            .px_1()
            .gap_3()
            .items_center()
            .rounded(theme::RADIUS_SM)
            .text_sm()
            .text_color(p.accent)
            .cursor_pointer()
            .hover(|s| s.underline())
            .child(Icon::new(icon).size(px(18.)).flex_shrink_0())
            .child(label)
            .on_press(cx, move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx));
        // (as wide as its text)
        crate::i18n::row().child(stop(id, p, Frame::Inside(theme::RADIUS_SM), el))
    };
    v_flex()
        .w_full()
        .gap_0p5()
        .child(crate::i18n::row().pb_1().child(heading("home-start", t!("Start"))))
        .child(link("home-new", L::FilePlus, t!("New file"), "NewTab", Rc::new(NewTab)))
        .child(link("home-open", L::FolderOpen, t!("Open file…"), "Open", Rc::new(Open)))
}

// ---------------------------------------------------------------- recent files

fn recent(p: &Palette, s: &Settings, ws: &Workspace, w: f32, cx: &mut Context<Workspace>) -> AnyElement {
    let home = &ws.home;
    let rtl = crate::i18n::rtl();
    let list = v_flex().w_full();
    let nothing = |words: &'static str| {
        div()
            .id("home-nothing")
            .role(Role::Label)
            .aria_value(words)
            .py_2()
            .text_sm()
            .text_color(p.text_secondary)
            .when(rtl, |d| d.text_right())
            .child(words)
    };
    if s.recent_files.is_empty() {
        let title = crate::i18n::row().pb_1().child(heading("home-recent", t!("Recent files")));
        return list.child(title).child(nothing(t!("No recent files"))).into_any_element();
    }
    let now = rp_core::recent::now();
    let info = |path: &str| home.files.get(path).copied().flatten();
    let shown: Vec<&String> = s.recent_files.iter().filter(|f| home.created.shows(info(f), now)).collect();

    let filters = Created::ALL.into_iter().enumerate().map(|(i, by)| {
        let label = match by {
            Created::Any => t!("All"),
            Created::LastDay => t!("Last 24 hours"),
            Created::LastWeek => t!("Last 7 days"),
            Created::LastMonth => t!("Last 30 days"),
        };
        let on = home.created == by;
        let chip = plain_button(("home-created", i), p, label)
            .role(Role::RadioButton)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .rounded_full()
            .when(on, |d| d.bg(p.pressed).text_color(p.text))
            .on_press(cx, move |ws, _, cx| {
                ws.home.created = by;
                // (nothing ticked is out of sight)
                ws.home.ticked.clear();
                cx.notify();
            });
        stop(("home-created", i), p, Frame::Inside(px(12.)), chip)
    });
    let filters = crate::i18n::row()
        .id("home-filter")
        .role(Role::RadioGroup)
        .aria_label(t!("Created:"))
        .flex_wrap()
        .gap_1()
        .items_center()
        .child(div().px_1().text_xs().text_color(p.text_secondary).child(t!("Created:")))
        .children(filters.collect::<Vec<_>>());
    let clear = plain_button("home-clear", p, t!("Clear"))
        .aria_description(t!("Clear recent files"))
        .on_press(cx, |ws, window, cx| ws.remove_recent_files(|_| true, window, cx));
    let header = crate::i18n::row().w_full().gap_2().items_center().child(heading("home-recent", t!("Recent files")));
    let clear = stop("home-clear", p, Frame::Inside(theme::RADIUS_SM), clear);
    // In a narrow window the filters have a line of their own.
    let header = if w >= PATHS_FROM {
        header.child(div().flex_1().min_w_0().child(filters)).child(clear)
    } else {
        v_flex().w_full().gap_2().child(header.child(div().flex_1()).child(clear)).child(filters)
    };

    let ticked = shown.iter().any(|f| home.ticked.contains(*f)).then(|| {
        let remove = button("home-remove", t!("Remove from list"))
            .bg(p.accent)
            .text_color(p.accent_text)
            .hover(|s| s.bg(p.accent.opacity(0.9)))
            .active(|s| s.bg(p.accent.opacity(0.8)))
            .on_press(cx, |ws, window, cx| {
                let ticked = std::mem::take(&mut ws.home.ticked);
                ws.remove_recent_files(|f| ticked.contains(f), window, cx);
            });
        let untick = plain_button("home-untick", p, t!("Clear selection")).on_press(cx, |ws, window, cx| ws.untick(window, cx));
        crate::i18n::row().pt_3().gap_3().items_center().child(stop("home-remove", p, Frame::Around(theme::RADIUS), remove)).child(stop(
            "home-untick",
            p,
            Frame::Inside(theme::RADIUS_SM),
            untick,
        ))
    });

    let columns = Columns { folder: w >= PATHS_FROM, size: w >= SIZES_FROM, rtl };
    let head = columns.lay_out(
        div().w(px(TICK_W + ICON_W)).flex_shrink_0(),
        div().child(t!("Name")),
        div().child(t!("Path")),
        div().child(t!("Size")),
        div().child(t!("Opened")),
    );
    let list = list.child(header).children(ticked);
    if shown.is_empty() {
        return list.child(nothing(t!("No recent file was created in this time")).pt_3()).into_any_element();
    }
    let count = shown.len();
    let opened = |path: &String| s.recent_opened.get(path).copied();
    ws.wind_clock(shown.iter().filter_map(|f| crate::formats::changes(opened(f)?, now, s)).min(), now, cx);
    let rows = shown.into_iter().enumerate().map(|(i, path)| {
        let gone = home.files.get(path).is_some_and(Option::is_none);
        let size = info(path).map(|f| crate::formats::size(f.size, s));
        let opened = opened(path).and_then(|at| crate::formats::time(at, now, s));
        let file = RecentFile { path, gone, size: size.unwrap_or("—".into()), opened: opened.unwrap_or("—".into()) };
        recent_row(p, file, home.ticked.contains(path), i, &columns, cx)
    });
    list.child(head.pt_3().pb_1().text_xs().text_color(p.text_secondary))
        .child(
            // (AccessKit takes the count from the list, and counts the rows' places from 0)
            v_flex()
                .id("home-files")
                .role(Role::List)
                .aria_label(t!("Recent files"))
                .aria_size_of_set(count)
                .w_full()
                .text_sm()
                .children(rows.collect::<Vec<_>>()),
        )
        .into_any_element()
}

/// Which columns the list has room for.
struct Columns {
    folder: bool,
    size: bool,
    rtl: bool,
}

impl Columns {
    /// A row of the list, or the names over its columns. `lead`: what is before the name.
    fn lay_out(&self, lead: impl IntoElement, name: Div, folder: Div, size: Div, opened: Div) -> Div {
        // (Arabic and Hebrew start at the right, names and folders in other letters too)
        let text = |d: Div| d.min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().when(self.rtl, |d| d.text_right());
        crate::i18n::row()
            .w_full()
            .items_center()
            .child(lead)
            .child(text(name).flex_basis(relative(0.)).flex_grow(3.))
            .when(self.folder, |d| d.child(text(folder).flex_basis(relative(0.)).flex_grow(4.).mx_3()))
            .when(self.size, |d| d.child(text(size).w(px(SIZE_W)).flex_shrink_0().text_right()))
            .child(text(opened).w(px(OPENED_W)).flex_shrink_0().mx_3())
    }
}

struct RecentFile<'a> {
    path: &'a String,
    gone: bool,
    size: String,
    opened: String,
}

fn recent_row(p: &Palette, file: RecentFile, ticked: bool, i: usize, columns: &Columns, cx: &mut Context<Workspace>) -> AnyElement {
    let path = PathBuf::from(file.path);
    let name = path.file_name().map_or_else(|| file.path.clone(), |n| n.to_string_lossy().to_string());
    let folder = path.parent().map(|d| d.display().to_string()).unwrap_or_default();
    let RecentFile { size, opened, .. } = file;
    let icon = crate::workspace::doc_icon(&rp_core::language::detect(Some(&name), ""));
    let muted = if file.gone { p.text_tertiary } else { p.text_secondary };

    let tick = {
        let path = file.path.clone();
        let el = div()
            .id(("home-tick", i))
            .role(Role::CheckBox)
            .aria_label(name.clone())
            .aria_toggled(if ticked { Toggled::True } else { Toggled::False })
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(
                div()
                    .size(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .map(|d| if ticked { d.bg(p.accent).border_color(p.accent) } else { d.border_color(p.text_tertiary) })
                    .when(ticked, |d| d.child(Icon::new(L::Check).size(px(12.)).text_color(p.accent_text))),
            )
            .on_press(cx, move |ws, _, cx| {
                if !ws.home.ticked.remove(&path) {
                    ws.home.ticked.insert(path.clone());
                }
                cx.notify();
            });
        div().w(px(TICK_W)).flex_shrink_0().px_0p5().child(stop(("home-tick", i), p, Frame::Inside(theme::RADIUS_SM), el))
    };

    let lead = h_flex().w(px(ICON_W)).flex_shrink_0().justify_center().child(Icon::new(icon).size(px(16.)).text_color(muted));
    let cells = columns.lay_out(
        lead,
        div().when(file.gone, |d| d.text_color(p.text_tertiary)).child(name.clone()),
        div().text_color(p.text_tertiary).child(folder.clone()),
        div().text_color(muted).child(size.clone()),
        div().text_color(muted).child(opened.clone()),
    );
    let full = SharedString::from(file.path.clone());
    let heard = format!("{folder}, {}: {size}, {}: {opened}", t!("Size"), t!("Opened"));
    let el = cells
        .id(("home-file", i))
        .role(Role::Link)
        .aria_label(name.clone())
        .aria_description(heard)
        .h_full()
        .cursor_pointer()
        .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(full.clone()).build(w, cx))
        .on_press(cx, move |ws, window, cx| ws.open_path(path.clone(), window, cx));
    crate::i18n::row()
        .id(("home-row", i))
        .role(Role::ListItem)
        .aria_label(name.clone())
        .aria_position_in_set(i)
        .w_full()
        .h(px(ROW_H))
        .items_center()
        .rounded(theme::RADIUS_SM)
        .when(ticked, |d| d.bg(p.pressed))
        .when(!ticked, |d| d.hover(|s| s.bg(p.hover)))
        .child(tick)
        .child(div().flex_1().min_w_0().h_full().child(stop(("home-file", i), p, Frame::Inside(theme::RADIUS_SM), el)))
        .into_any_element()
}
