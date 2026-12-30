//! The app's own menus, drawn like rustyfiles' modern (Fluent) menu: the editor's right-click menu
//! (a row of small icon buttons on top: cut, copy, paste, select all, delete, undo, redo; or, with
//! Large icon buttons in the context menu, each with its name, and Undo and Redo side by side on a
//! row of their own: `QuickLook`), the menu
//! bar's File, Edit and View (or the menu button's short menu that holds them, when the menu bar is
//! off), and the status bar's lists. Rows of icon, label and shortcut, with cascading submenus; an item
//! that is on shows a tick in place of its icon; a level taller than the window scrolls. A menu has
//! up to three levels (`LEVELS`): the menu button's menu, File in it, and Recent in that.
//!
//! Two ways to show it. On Windows each level is a popup window of its own (`MenuLevel`, GPUI's
//! `WindowKind::PopUp`), as rustyfiles does it: the menu can reach past the window, and has its own
//! material (Mica, Mica Alt, Acrylic; `rp_win::popup` sets it, and keeps a click in the popup from
//! taking the focus). Elsewhere, or with `RUSTYPAD_POPUP_MENUS=0`, the levels are drawn inside the
//! window, over everything, in the material's solid colour (`theme::menu_bg`). Either way a layer
//! over the window the menu belongs to (`ContextMenu`'s own view) keeps the keyboard and closes
//! the menu on a click elsewhere, and `layout` places the levels.
//!
//! Screen readers see the menu through `a11y_tree`: invisible nodes in the main window, a menu
//! with its items (name, shortcut, tick, submenu, disabled) where the rows are drawn, made in
//! both ways of showing it. The main window, not a popup, because it holds the keyboard: only the
//! focused window's tree reports focus, and the highlighted row is reported as the focused item
//! (the menu holds the focus, the row is its active descendant), so Narrator and NVDA read the
//! rows as the arrows move. The rows drawn are not in the tree, so nothing is there twice.
//!
//! GPUI makes a popup window in a later task. A level being opened counts as present
//! (`Popups::opening`), so that the next draw does not ask for it again; when it arrives it is kept
//! only if the menu still wants exactly that level, otherwise its window is removed at once.
//!
//! The editor still handles the right click itself (it moves the cursor there unless the click is
//! inside the selection, and keeps the selection painted while the menu has the focus); its own
//! menu is replaced by an empty one, which it does not show, and `open_editor_menu` opens this one.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName as L;
use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::document::Document;
use crate::menu_metrics::{MenuMetrics, NAMED_BUTTONS};
use crate::spelling::{AddToDictionary, IgnoreWord, ReplaceMisspelling};
use crate::t;
use crate::theme::{self, Palette};
use crate::workspace::Workspace;

pub type Run = Rc<dyn Fn(&mut Window, &mut App)>;

pub enum Item {
    Action {
        label: SharedString,
        icon: Option<L>,
        checked: bool,
        enabled: bool,
        hint: Option<SharedString>,
        /// A word or two after the label, where shortcuts are shown ("Greek" beside "windows-1253").
        note: Option<SharedString>,
        run: Run,
    },
    Sub {
        label: SharedString,
        icon: Option<L>,
        /// Grayed out, and does not open, when nothing in it would do anything now.
        enabled: bool,
        items: Vec<Item>,
        fit: Fit,
    },
    /// Two actions side by side on one row (Undo and Redo), each half with its icon, name and
    /// shortcut. Up and Down reach the row, Left and Right move between its halves.
    Pair(Box<[Item; 2]>),
    Separator,
    /// A small heading over the rows that follow ("Tab size", the sections of Language and Encoding).
    Label(SharedString),
}

/// How wide a submenu is.
#[derive(Clone, Copy, PartialEq)]
pub enum Fit {
    /// The menus' width.
    Menu,
    /// As wide as its longest row's text (`fit_w`).
    Text,
    /// The same for rows that are files' paths (Recent), up to `PATHS_MAX_W`: a longer path is
    /// shortened in its middle, so that its file's name shows (`rp_core::paths::shorten_path`).
    Paths,
}

/// A menu that belongs to a button: it drops from under it (the menu bar) or rises above it (the
/// status bar), and a click on that button closes it.
pub struct Anchor {
    pub bounds: Bounds<Pixels>,
    pub above: bool,
    /// The menu bar's menu it is (Left/Right go to the next one).
    pub bar: Option<(WeakEntity<Workspace>, usize)>,
}

/// A button of the row on top: an icon with its name under it, and a tooltip with its shortcut.
pub struct Quick {
    pub icon: L,
    pub tip: SharedString,
    pub action: Box<dyn Action>,
    pub enabled: bool,
    pub run: Run,
}

// The sizes of the menus (rows, padding, separators, headings, the buttons on top) are in
// `menu_metrics`: rustyfiles' or compact ones, from the setting Compact menus, read when a menu opens.
/// How named buttons fit their names. `true` (December 2026): when a name would be cut short in the
/// UI's language, the editor's menu gets wider, every button as wide as the longest name needs (all
/// the same width still), up to `MENU_MAX_W`; the rows under them take the same width, which may
/// leave room for Undo and Redo side by side. `false`: the menu keeps its width and a long name ends
/// in "…" (the tooltip has it whole). The width is worked out when the menu opens (`first_level_w`).
const WIDEN_TO_FIT: bool = true;
/// The look of the menus' frame. `false` (the default since 24 December 2026, as up to PR 55): on
/// Windows the system's own frame, a darker see-through grey Windows draws along the popup's
/// rounded corners; the in-window menus' frame in `p.border`. `true` (PR 59): a lighter frame in the
/// dividers' colour (`theme::menu_frame` for the popups, `p.divider` in the window).
const DIVIDER_FRAME: bool = false;
/// The widest a first level gets with `WIDEN_TO_FIT`; names longer than that are cut short again.
const MENU_MAX_W: f32 = 600.;
/// The widest a list of paths gets (`Fit::Paths`): about 65 letters.
const PATHS_MAX_W: f32 = 500.;
/// The width of a level's scrollbar, along the panel's edge (gpui-base's: 4 + 8 + 4). Part of it is
/// in the panel's padding; `scrollbar_room` is what the rows leave free for the rest.
const SCROLLBAR_W: f32 = 16.;
/// The levels a menu may have: a submenu's row on the last one would not open.
const LEVELS: usize = 3;
/// How close to the window's edge a menu may come.
const EDGE: f32 = 8.;
/// How long the pointer rests on another row before an open submenu gives way (rustyfiles').
const HOVER_DELAY: Duration = Duration::from_millis(220);

/// The look of the row of buttons on top, from the setting Large icon buttons in the context menu.
/// Named (the setting on): each button shows its name under its icon, the buttons share the menu's
/// width, and Undo and Redo are a row of their own under them (side by side when both fit, see
/// `pair_fits`). Compact (off, the default): small icon-only buttons with Undo and Redo among them,
/// sized by the menus' metrics. Everything that differs between the two follows from `named`. With
/// Compact menus on, the large buttons are off whatever their setting says.
#[derive(Clone, Copy)]
struct QuickLook {
    named: bool,
    m: MenuMetrics,
}

impl QuickLook {
    fn from_settings(m: MenuMetrics, cx: &App) -> Self {
        let s = crate::settings::get(cx);
        Self { named: s.large_context_menu_buttons && !s.compact_menus, m }
    }

    /// From the panel's top edge to the buttons.
    fn top(self) -> f32 {
        if self.named { NAMED_BUTTONS.top } else { self.m.quick_top }
    }

    /// From the buttons to the line under them.
    fn bottom(self) -> f32 {
        if self.named { NAMED_BUTTONS.bottom } else { self.m.quick_bottom }
    }

    /// From the panel's top edge to the line under the buttons.
    fn row_h(self) -> f32 {
        self.top() + self.button_h() + self.bottom()
    }

    /// The buttons, their line and the room a separator leaves under its line, so the first row
    /// sits as after one (and is as far from the line as from the one under it), from the panel's
    /// top edge.
    fn h(self) -> f32 {
        self.row_h() + 1. + self.m.sep_space
    }

    fn button_h(self) -> f32 {
        if self.named { NAMED_BUTTONS.button_h } else { self.m.quick_button_h }
    }

    /// Between the buttons.
    fn gap(self) -> f32 {
        if self.named { NAMED_BUTTONS.gap } else { self.m.quick_gap }
    }

    /// From the panel's padding to the first button.
    fn inset(self) -> f32 {
        if self.named { 0. } else { self.m.quick_inset }
    }

    /// The width of each of `n` buttons: they share the width `menu_w` of the panel (named), or
    /// are small squares.
    fn button_w(self, n: usize, menu_w: f32) -> f32 {
        if !self.named {
            return self.m.quick_button_w;
        }
        let n = n.max(1) as f32;
        (menu_w - 2. * self.m.pad - (n - 1.) * self.gap()) / n
    }
}

pub struct ContextMenu {
    /// What screen readers call the menu ("File", "Encoding"); context menus have none.
    name: Option<SharedString>,
    quick: Vec<Quick>,
    /// The sizes of rows, padding and separators (Compact menus, when the menu opened).
    m: MenuMetrics,
    /// How the buttons on top look (the setting, when the menu opened).
    look: QuickLook,
    /// The first level's width (see `first_level_w`), or its text's with `fit_to_text`.
    width: f32,
    /// The widths of the submenus made with `fit`, as wide as their text (measured once, when the
    /// menu opens), by the rows that lead to them; the others are `m.menu_w` wide.
    sub_w: HashMap<Vec<usize>, f32>,
    /// The paths too long for their list (`Fit::Paths`), as they are drawn; screen readers get the
    /// whole path.
    short: HashMap<SharedString, SharedString>,
    items: Vec<Item>,
    /// Where the pointer was, in the window (or under the caret, from the keyboard).
    pos: Point<Pixels>,
    /// Opened from the keyboard: the height of the caret's line, which `pos` is under. A menu with
    /// no room below goes above that line rather than over it.
    caret_line: f32,
    anchor: Option<Anchor>,
    /// The scroll of each level (when it is taller than the window).
    scroll: [ScrollHandle; LEVELS],
    /// The open submenus: the index of the first one's row in the first level, then of the row in
    /// it whose submenu is open. Level `lv` is there while `open` has `lv` rows or more.
    open: Vec<usize>,
    /// The highlighted row: (level, index).
    hl: Option<(usize, usize)>,
    /// The highlighted half of a highlighted `Item::Pair` (0 or 1).
    half: usize,
    /// Bumped on each pointer move to another row, and when the keys open or close a submenu (see
    /// `point_level`).
    hover_gen: u64,
    focus: FocusHandle,
    /// The focus before the menu opened, given back when it closes.
    restore: Option<FocusHandle>,
    /// The window the menu belongs to (its keys, its actions), and where its client area is on the
    /// screen: the popups are placed from there.
    main: AnyWindowHandle,
    origin: Point<Pixels>,
    /// The room the levels may use, in the main window's coordinates: its own area, or with popups
    /// the whole display.
    area: Bounds<Pixels>,
    display: Option<DisplayId>,
    dark: bool,
    /// The frame's colour of the popup levels (`theme::menu_frame`), or none for Windows' own
    /// (`DIVIDER_FRAME`).
    frame: Option<Hsla>,
    /// The levels are popup windows (see the module's notes).
    popup: bool,
    popups: Popups<WindowHandle<MenuLevel>>,
    closed: bool,
    _activation: Subscription,
}

impl EventEmitter<DismissEvent> for ContextMenu {}

/// A level's popup window, and what it was made for: the rows that lead to it (`open`, as
/// `ContextMenu::open`) and its place (a level that changes gets a new window).
struct Popup<H> {
    lv: usize,
    open: Vec<usize>,
    bounds: Bounds<Pixels>,
    handle: H,
}

/// A level's popup window asked for and not made yet. Dropping it (with its task) cancels it.
struct OpeningPopup {
    key: u64,
    lv: usize,
    open: Vec<usize>,
    bounds: Bounds<Pixels>,
    task: Option<Task<()>>,
}

/// A menu's popup windows, shown and on their way (`H`: the window's handle).
struct Popups<H> {
    shown: Vec<Popup<H>>,
    opening: Vec<OpeningPopup>,
    seq: u64,
}

impl<H> Default for Popups<H> {
    fn default() -> Self {
        Self { shown: Vec::new(), opening: Vec::new(), seq: 0 }
    }
}

impl<H> Popups<H> {
    /// Level `lv` is shown or on its way.
    fn has(&self, lv: usize) -> bool {
        self.shown.iter().any(|p| p.lv == lv) || self.opening.iter().any(|p| p.lv == lv)
    }

    /// Keeps the windows (shown or on their way) of the levels in `want` (level, the rows that lead
    /// to it, bounds); those on their way that are not wanted are cancelled, the shown ones returned to be
    /// removed.
    fn keep(&mut self, want: &[(usize, Vec<usize>, Bounds<Pixels>)]) -> Vec<H> {
        let wanted = |lv, open: &[usize], bounds| want.iter().any(|w| w.0 == lv && w.1 == *open && w.2 == bounds);
        self.opening.retain(|p| wanted(p.lv, &p.open, p.bounds));
        let (keep, gone) = std::mem::take(&mut self.shown).into_iter().partition(|p| wanted(p.lv, &p.open, p.bounds));
        self.shown = keep;
        gone.into_iter().map(|p| p.handle).collect()
    }

    /// Records a level's window about to be asked for; its task is given with `started`.
    fn begin(&mut self, lv: usize, open: Vec<usize>, bounds: Bounds<Pixels>) -> u64 {
        self.seq += 1;
        self.opening.push(OpeningPopup { key: self.seq, lv, open, bounds, task: None });
        self.seq
    }

    fn started(&mut self, key: u64, task: Task<()>) {
        match self.opening.iter_mut().find(|p| p.key == key) {
            Some(p) => p.task = Some(task),
            // (no longer wanted: cancelled)
            None => drop(task),
        }
    }

    /// A level's window is made. It is kept when it is still on the list (the menu is open and still
    /// wants that level, in that place); otherwise it is returned, to be removed.
    fn arrived(&mut self, key: u64, handle: H) -> Option<H> {
        let Some(ix) = self.opening.iter().position(|p| p.key == key) else { return Some(handle) };
        let p = self.opening.remove(ix);
        // (the window is made: its task has only its result left to hand over)
        if let Some(t) = p.task {
            t.detach();
        }
        self.shown.push(Popup { lv: p.lv, open: p.open, bounds: p.bounds, handle });
        None
    }

    /// Everything goes (the menu closes): the windows on their way are cancelled, the shown ones
    /// returned to be removed.
    fn clear(&mut self) -> Vec<H> {
        self.opening.clear();
        self.shown.drain(..).map(|p| p.handle).collect()
    }
}

/// Menus as popup windows: on Windows, unless `RUSTYPAD_POPUP_MENUS=0`; elsewhere only with
/// `RUSTYPAD_POPUP_MENUS=1` (to try them).
pub fn popup_menus() -> bool {
    match std::env::var("RUSTYPAD_POPUP_MENUS").as_deref() {
        Ok("1") => true,
        Ok("0") => false,
        _ => cfg!(windows),
    }
}

impl ContextMenu {
    /// `restore`: the focus to give back on closing (what had it before the first of the menus that
    /// replaced each other opened).
    pub fn new(
        quick: Vec<Quick>,
        items: Vec<Item>,
        pos: Point<Pixels>,
        anchor: Option<Anchor>,
        restore: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        // (taken at once: the editor sees it and keeps its selection painted while the menu is open)
        focus.focus(window, cx);
        let scroll = std::array::from_fn(|_| ScrollHandle::new());
        let popup = popup_menus();
        let origin = window.bounds().origin;
        let display = window.display(cx);
        // the window's own area, or with popups the display it is on (in the window's coordinates):
        // its work area, as Windows' own menus, so that no level goes under the taskbar
        let area = match display.as_ref().filter(|_| popup) {
            Some(d) => {
                let b = d.visible_bounds();
                Bounds::new(point(b.origin.x - origin.x, b.origin.y - origin.y), b.size)
            }
            None => Bounds::new(Point::default(), window.viewport_size()),
        };
        // another program taking the focus (a click outside the app, Alt+Tab) closes the menu
        let activation = cx.observe_window_activation(window, |m, window, cx| {
            if !window.is_window_active() {
                m.close(window, cx);
            }
        });
        let m = MenuMetrics::get(cx);
        let look = QuickLook::from_settings(m, cx);
        let (mut sub_w, mut short) = (HashMap::new(), HashMap::new());
        let room = size(f32::from(area.size.width) - 2. * EDGE, f32::from(area.size.height) - 2. * EDGE);
        fit_subs(&m, &items, room, &mut Vec::new(), &mut sub_w, &mut short, window);
        Self {
            name: None,
            m,
            look,
            width: first_level_w(&quick, &items, look, window),
            sub_w,
            short,
            quick,
            items,
            pos,
            caret_line: 0.,
            anchor,
            scroll,
            open: Vec::new(),
            hl: None,
            half: 0,
            hover_gen: 0,
            focus,
            restore,
            main: window.window_handle(),
            origin,
            area,
            display: display.map(|d| d.id()),
            dark: Palette::for_window(window, cx).dark,
            frame: DIVIDER_FRAME.then(|| theme::menu_frame(&Palette::for_window(window, cx), cx)),
            popup,
            popups: Popups::default(),
            closed: false,
            _activation: activation,
        }
    }

    /// A menu opened from the keyboard at the caret, under its line of height `line`: its first row
    /// is highlighted, as in Windows' own menus opened by keys, so that Enter picks it at once (a
    /// spelling suggestion, when there are any) and a screen reader hears where the keyboard is.
    pub fn at_caret(mut self, line: Pixels) -> Self {
        self.caret_line = f32::from(line);
        self.hl = first_enabled(&self.items).map(|i| (0, i));
        self.half = first_half(self.hl.and_then(|(_, i)| self.items.get(i)));
        self
    }

    /// Makes the first level as wide as its longest row's text needs (a list such as Line ending,
    /// whose few short rows would leave most of the menus' width empty).
    pub fn fit_to_text(mut self, window: &Window) -> Self {
        if self.quick.is_empty() {
            // (the room the level has: above or below its button, else the whole height)
            let (top, bottom) = (f32::from(self.area.top()) + EDGE, f32::from(self.area.bottom()) - EDGE);
            let room = match &self.anchor {
                Some(a) if a.above => f32::from(a.bounds.top()) - 2. - top,
                Some(a) => bottom - f32::from(a.bounds.bottom()) - 2.,
                None => bottom - top,
            };
            self.width = fit_w(&self.m, &self.items, room, window);
        }
        self
    }

    /// The menu's name for screen readers.
    pub fn named(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Takes the menu's popup windows away (the menu is closing, or another replaces it).
    pub fn dispose(&mut self, cx: &mut Context<Self>) {
        self.closed = true;
        // (also cancels the levels still on their way)
        let handles = self.popups.clear();
        if !handles.is_empty() {
            // (not from inside this update: a window's removal may reach back here)
            cx.defer(move |cx| {
                for h in handles {
                    let _ = h.update(cx, |_, window, _| window.remove_window());
                }
            });
        }
    }

    pub fn restore_focus(&self) -> Option<FocusHandle> {
        self.restore.clone()
    }

    /// The menu bar's menu `delta` places away (Left/Right in a menu of the bar), round the bar.
    fn switch_bar(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((ws, ix)) = self.anchor.as_ref().and_then(|a| a.bar.clone()) else { return false };
        let next = (ix as isize + delta).rem_euclid(3) as usize;
        window.defer(cx, move |window, cx| {
            let _ = ws.update(cx, |ws, cx| crate::menus::set_menu(ws, Some(next), window, cx));
        });
        true
    }

    /// Keeps the highlighted row in view (keyboard), with the heading above it when the list scrolls
    /// up to it.
    fn reveal(&self) {
        let Some((lv, ix)) = self.hl else { return };
        let scroll = &self.scroll[lv.min(LEVELS - 1)];
        let heading = ix.checked_sub(1).filter(|&i| matches!(self.level(lv).get(i), Some(Item::Label(_))));
        // (an item's bounds are its place before scrolling)
        let above = |i: usize| scroll.bounds_for_item(i).is_some_and(|b| b.top() + scroll.offset().y < scroll.bounds().top());
        scroll.scroll_to_item(heading.filter(|&i| above(i)).unwrap_or(ix));
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.closed {
            return;
        }
        self.dispose(cx);
        if let Some(f) = self.restore.take() {
            f.focus(window, cx);
        }
        cx.emit(DismissEvent);
    }

    /// Closes the menu, then does what was chosen (outside this update: it may change the workspace).
    fn run(&mut self, run: Run, window: &mut Window, cx: &mut Context<Self>) {
        self.close(window, cx);
        window.defer(cx, move |window, cx| run(window, cx));
    }

    /// The width of level `lv`.
    fn w(&self, lv: usize) -> f32 {
        if lv == 0 { self.width } else { self.open.get(..lv).and_then(|path| self.sub_w.get(path).copied()).unwrap_or(self.m.menu_w) }
    }

    /// The height of the buttons on top of level `lv` (with their line), or 0 where there are none.
    fn quick_h(&self, lv: usize) -> f32 {
        if lv == 0 && !self.quick.is_empty() { self.look.h() } else { 0. }
    }

    /// The rows of level `lv` (none while it is not open).
    fn level(&self, lv: usize) -> &[Item] {
        let Some(path) = self.open.get(..lv) else { return &[] };
        let mut items = self.items.as_slice();
        for &ix in path {
            match items.get(ix) {
                Some(Item::Sub { items: sub, .. }) => items = sub,
                _ => return &[],
            }
        }
        items
    }

    /// Opens the submenus that `path` leads through, closing the others. A level that is new or
    /// another one starts at its top.
    fn set_open(&mut self, path: Vec<usize>) {
        for lv in 1..=path.len().min(LEVELS - 1) {
            if self.open.get(..lv) != Some(&path[..lv]) {
                self.scroll[lv] = ScrollHandle::new();
            }
        }
        self.open = path;
    }

    fn activate(&mut self, lv: usize, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.level(lv).get(ix) {
            Some(Item::Action { enabled: true, run, .. }) => {
                let run = run.clone();
                self.run(run, window, cx);
            }
            Some(Item::Pair(pair)) => {
                if let Item::Action { enabled: true, run, .. } = &pair[self.half.min(1)] {
                    let run = run.clone();
                    self.run(run, window, cx);
                }
            }
            Some(Item::Sub { items, enabled: true, .. }) if lv + 1 < LEVELS => {
                let first = first_enabled(items);
                // (a switch the pointer asked for is off)
                self.hover_gen += 1;
                self.open.truncate(lv);
                self.open.push(ix);
                self.hl = first.map(|i| (lv + 1, i));
                self.scroll[lv + 1] = ScrollHandle::new();
                cx.notify();
            }
            _ => {}
        }
    }

    /// Closes the submenu open from level `lv` (with those open from it) and goes back to its row
    /// (Escape, Left, a screen reader's Collapse).
    fn collapse(&mut self, lv: usize) {
        if let Some(&ix) = self.open.get(lv) {
            self.hover_gen += 1;
            self.open.truncate(lv);
            self.hl = Some((lv, ix));
        }
    }

    /// Moves to the next (or previous) half of the highlighted pair, if there is one to go to.
    fn pair_step(&mut self, next: bool) -> bool {
        let Some((lv, ix)) = self.hl else { return false };
        let Some(Item::Pair(pair)) = self.level(lv).get(ix) else { return false };
        let to = if next { 1 } else { 0 };
        if self.half == to || !selectable(&pair[to]) {
            return false;
        }
        self.half = to;
        true
    }

    /// The pointer on one half of a pair.
    fn hover_half(&mut self, lv: usize, ix: usize, half: usize, cx: &mut Context<Self>) {
        if self.half != half {
            self.half = half;
            cx.notify();
        }
        self.hover(lv, ix, cx);
    }

    fn hover(&mut self, lv: usize, ix: usize, cx: &mut Context<Self>) {
        if self.hl == Some((lv, ix)) {
            return;
        }
        self.hl = Some((lv, ix));
        // pointing at a submenu's row opens it; at another row of the level closes the one open from it
        let open = (lv + 1 < LEVELS && matches!(self.level(lv).get(ix), Some(Item::Sub { enabled: true, .. }))).then_some(ix);
        self.point_level(lv, open, cx);
        cx.notify();
    }

    /// The pointer on the buttons on top: no row stays highlighted (the button under the pointer
    /// shows its own hover), and an open submenu closes as when another row is pointed at.
    fn hover_quick(&mut self, cx: &mut Context<Self>) {
        if self.hl.is_none() && self.open.is_empty() {
            return;
        }
        self.hl = None;
        self.point_level(0, None, cx);
        cx.notify();
    }

    /// The pointer moved to another place on level `lv`, where submenu `open` belongs (none for a
    /// plain row or the buttons on top). With a submenu of the level open the switch waits a moment
    /// (rustyfiles' 220 ms), so that moving the pointer across other rows on the way into the
    /// submenu does not close it.
    fn point_level(&mut self, lv: usize, open: Option<usize>, cx: &mut Context<Self>) {
        // (whatever was waiting is off: the pointer is back in the submenu, or on another row)
        self.hover_gen += 1;
        let path: Vec<usize> = self.open.iter().take(lv).copied().chain(open).collect();
        if path == self.open {
            return;
        }
        if self.open.len() <= lv {
            self.set_open(path);
            return;
        }
        let generation = self.hover_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOVER_DELAY).await;
            let _ = this.update(cx, |m, cx| {
                if m.hover_gen == generation {
                    m.set_open(path);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // (no row highlighted: a submenu without a row to use, just opened)
        let lv = self.hl.map_or(self.open.len(), |(lv, _)| lv);
        let rtl = crate::i18n::rtl();
        let (into, out) = if rtl { ("left", "right") } else { ("right", "left") };
        match ev.keystroke.key.as_str() {
            "escape" if !self.open.is_empty() => self.collapse(self.open.len() - 1),
            "escape" => return self.close(window, cx),
            "down" | "up" => {
                let items = self.level(lv);
                let from = self.hl.filter(|(l, _)| *l == lv).map(|(_, i)| i);
                self.hl = step(items, from, ev.keystroke.key == "down").map(|i| (lv, i));
                // (on a pair: its first half that can be used)
                if let Some((_, ix)) = self.hl {
                    self.half = first_half(self.level(lv).get(ix));
                }
                self.reveal();
            }
            // between the halves of a pair (Undo and Redo)
            k if (k == into || k == out) && self.pair_step(k == into) => {}
            k if k == into => {
                let on_sub = self.hl.filter(|&(lv, ix)| matches!(self.level(lv).get(ix), Some(Item::Sub { enabled: true, .. })));
                if let Some((lv, ix)) = on_sub {
                    self.activate(lv, ix, window, cx);
                } else if lv == 0 && self.switch_bar(if rtl { -1 } else { 1 }, window, cx) {
                    return cx.stop_propagation();
                }
            }
            k if k == out && lv > 0 => self.collapse(lv - 1),
            k if k == out => {
                if self.switch_bar(if rtl { 1 } else { -1 }, window, cx) {
                    return cx.stop_propagation();
                }
            }
            "enter" | "space" => {
                if let Some((lv, ix)) = self.hl {
                    self.activate(lv, ix, window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Where each level stands, as (left, top, height shown, height of all its rows): the first at
    /// the pointer, or under its menu bar button, moved in to stay inside the window; each submenu
    /// beside its row. A level taller than the room it has is shown shorter and scrolls.
    fn layout(&self, area: Bounds<Pixels>) -> Vec<(f32, f32, f32, f32)> {
        // (the room's edges: 0 to vw / vh for the window, the display's for popups)
        let (ax, ay) = (f32::from(area.origin.x), f32::from(area.origin.y));
        let (vw, vh) = (ax + f32::from(area.size.width), ay + f32::from(area.size.height));
        let (edge_x, edge_y) = (ax + EDGE, ay + EDGE);
        let rtl = crate::i18n::rtl();
        let m = self.m;
        let full0 = level_h(&m, &self.items, self.quick_h(0));
        let w0 = self.width;
        let (x0, y0, h0) = match &self.anchor {
            Some(anchor) => {
                let a = anchor.bounds;
                let x = if rtl { f32::from(a.right()) - w0 } else { f32::from(a.left()) };
                let x = x.clamp(edge_x, (vw - EDGE - w0).max(edge_x));
                if anchor.above {
                    let bottom = f32::from(a.top()) - 2.;
                    let h = full0.min(bottom - edge_y);
                    (x, bottom - h, h)
                } else {
                    let y = f32::from(a.bottom()) + 2.;
                    (x, y, full0.min(vh - EDGE - y))
                }
            }
            None => {
                let (px0, py0) = (f32::from(self.pos.x), f32::from(self.pos.y));
                // (right-to-left, the menu opens to the left of the pointer, as Windows does)
                let mut x = if rtl { px0 - w0 } else { px0 };
                if x + w0 > vw - EDGE {
                    x = px0 - w0;
                }
                if x < edge_x {
                    x = if rtl { px0 } else { edge_x };
                }
                let h = full0.min(vh - edge_y - EDGE);
                let mut y = py0;
                if y + h > vh - EDGE {
                    y = (py0 - self.caret_line - h).max(edge_y);
                }
                (x, y, h)
            }
        };
        let mut out = vec![(x0, y0, h0, full0)];
        // (the side the submenus open to: the other one once a level had no room, so that the next
        // does not cover the first)
        let mut leftward = rtl;
        for (lv, &ix) in self.open.iter().enumerate() {
            let (parent, Some(Item::Sub { items, .. })) = (self.level(lv), self.level(lv).get(ix)) else { break };
            let (px0, py0, _, _) = out[lv];
            let full = level_h(&m, items, 0.);
            let h = full.min(vh - edge_y - EDGE);
            let w = self.w(lv + 1);
            let (right, left) = (px0 + self.w(lv) - m.pad, px0 - w + m.pad);
            let fits = |x: f32| x + w <= vw - EDGE && x >= edge_x;
            let (here, there) = if leftward { (left, right) } else { (right, left) };
            let x = if fits(here) {
                here
            } else {
                leftward = !leftward;
                there
            };
            // (no room on either side, in a narrow window: over its parent rather than cut off)
            let x = x.min(vw - EDGE - w).max(edge_x);
            // (beside its row where the parent level has scrolled to)
            let scrolled = f32::from(self.scroll[lv].offset().y);
            let mut y = py0 + row_top(&m, parent, ix, self.quick_h(lv)) - m.pad_top + scrolled;
            if y + h > vh - EDGE {
                y = (vh - EDGE - h).max(edge_y);
            }
            out.push((x, y, h, full));
        }
        out
    }

    fn render_quick(&self, me: &Entity<Self>, via: Option<AnyWindowHandle>, p: &Palette) -> AnyElement {
        let look = self.look;
        let w = look.button_w(self.quick.len(), self.width);
        // (the whole row, gaps included: the pointer on it takes the highlight off the rows)
        let mut row = crate::i18n::row()
            .id("cm-quick-row")
            .h(px(look.row_h()))
            .pt(px(look.top()))
            .px(px(look.inset()))
            .gap(px(look.gap()))
            .items_start()
            .on_hover({
                let me = me.clone();
                move |on: &bool, _, cx| {
                    if *on {
                        me.update(cx, |m, cx| m.hover_quick(cx));
                    }
                }
            });
        for (i, q) in self.quick.iter().enumerate() {
            let tip = q.tip.clone();
            let action = q.action.boxed_clone();
            let run = q.run.clone();
            let (hover, pressed) = (p.hover, p.pressed);
            row = row.child(
                div()
                    .id(("cm-quick", i))
                    .w(px(w))
                    .h(px(look.button_h()))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(6.))
                    .rounded(px(self.m.row_radius))
                    .text_color(if q.enabled { p.text } else { p.text_tertiary })
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tip.clone()).action(action.as_ref(), Some("Input")).build(window, cx)
                    })
                    .when(q.enabled, |d| {
                        d.hover(move |s| s.bg(hover)).active(move |s| s.bg(pressed)).on_click({
                            let act = on_menu(me, via, move |m, window, cx| m.run(run.clone(), window, cx));
                            move |_, window, cx| act(window, cx)
                        })
                    })
                    .child(Icon::new(q.icon).size(px(self.m.quick_icon)))
                    // (a long translation is cut short, as in Notepad; the tooltip has it whole)
                    .when(look.named, |d| {
                        d.child(div().max_w_full().px(px(2.)).text_xs().line_height(px(16.)).truncate().child(q.tip.clone()))
                    }),
            );
        }
        // (the line under the buttons runs to the panel's edges)
        v_flex().child(row).child(div().h(px(1.)).mx(px(-self.m.pad)).bg(p.divider)).child(div().h(px(self.m.sep_space))).into_any_element()
    }

    fn render_row(&self, me: &Entity<Self>, via: Option<AnyWindowHandle>, lv: usize, ix: usize, item: &Item, p: &Palette) -> AnyElement {
        let m = self.m;
        let (label, icon, checked, enabled, hint, note, sub) = match item {
            Item::Separator => {
                return div()
                    .h(px(m.sep_h()))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .child(div().h(px(1.)).flex_1().bg(p.divider))
                    .into_any_element();
            }
            Item::Label(text) => {
                // (in line with the rows' labels, on the rows under it)
                return crate::i18n::row()
                    .h(px(m.heading_h))
                    .flex_shrink_0()
                    .px(px(m.row_pad_x))
                    .pt(px(m.heading_pt))
                    .gap(px(m.row_gap))
                    .items_center()
                    .text_size(px(m.hint_text))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text_secondary)
                    .child(div().w(px(m.row_icon)).flex_shrink_0())
                    .child(text.clone())
                    .into_any_element();
            }
            Item::Pair(pair) => return self.render_pair(me, via, lv, ix, pair, p),
            Item::Action { label, icon, checked, enabled, hint, note, .. } => {
                (label.clone(), *icon, *checked, *enabled, hint.clone(), note.clone(), false)
            }
            Item::Sub { label, icon, enabled, .. } => (label.clone(), *icon, false, *enabled, None, None, true),
        };
        let label = self.short.get(&label).cloned().unwrap_or(label);
        let highlighted = self.hl == Some((lv, ix)) || self.open.get(lv) == Some(&ix);
        let (hover, pressed) = (p.hover, p.pressed);
        let chevron = if crate::i18n::rtl() { L::ChevronLeft } else { L::ChevronRight };
        div()
            .id(("cm-row", lv * 1000 + ix))
            .h(px(m.row_h))
            .flex_shrink_0()
            .rounded(px(m.row_radius))
            .when(highlighted && enabled, |d| d.bg(hover))
            .when(enabled, |d| d.active(move |s| s.bg(pressed)))
            .on_hover({
                let me = me.clone();
                move |on: &bool, _, cx| {
                    if *on {
                        me.update(cx, |m, cx| m.hover(lv, ix, cx));
                    }
                }
            })
            .when(enabled, |d| {
                let act = on_menu(me, via, move |m, window, cx| m.activate(lv, ix, window, cx));
                d.on_click(move |_, window, cx| act(window, cx))
            })
            .child(
                crate::i18n::row()
                    .h_full()
                    .px(px(m.row_pad_x))
                    .gap(px(m.row_gap))
                    .text_size(px(m.label_text))
                    .items_center()
                    .text_color(if enabled { p.text } else { p.text_tertiary })
                    // a tick in place of the icon of an item that is on; rows without an icon
                    // (spelling suggestions, lists) keep the column, so all labels line up
                    .child(
                        div()
                            .w(px(m.row_icon))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .children(if checked { Some(L::Check) } else { icon }.map(|i| Icon::new(i).size(px(m.row_icon)))),
                    )
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(label))
                    .children(hint.or(note).map(|h| div().flex_shrink_0().text_size(px(m.hint_text)).text_color(p.text_secondary).child(h)))
                    .when(sub, |d| d.child(Icon::new(chevron).size(px(m.chevron)).text_color(p.text_secondary))),
            )
            .into_any_element()
    }
}

impl ContextMenu {
    /// A row of two actions side by side (`Item::Pair`): each half is drawn as a row of its own,
    /// its icon, name and shortcut, and has its own hover and click.
    fn render_pair(
        &self,
        me: &Entity<Self>,
        via: Option<AnyWindowHandle>,
        lv: usize,
        ix: usize,
        pair: &[Item; 2],
        p: &Palette,
    ) -> AnyElement {
        let (hover, pressed, m) = (p.hover, p.pressed, self.m);
        let mut row = crate::i18n::row().h(px(m.row_h)).flex_shrink_0().gap(px(m.pair_gap));
        for (h, item) in pair.iter().enumerate() {
            let Item::Action { label, icon, enabled, hint, .. } = item else { continue };
            let enabled = *enabled;
            let highlighted = self.hl == Some((lv, ix)) && self.half == h;
            row = row.child(
                div()
                    .id(("cm-pair", lv * 1000 + ix * 2 + h))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .rounded(px(m.row_radius))
                    .when(highlighted && enabled, |d| d.bg(hover))
                    .when(enabled, |d| d.active(move |s| s.bg(pressed)))
                    .on_hover({
                        let me = me.clone();
                        move |on: &bool, _, cx| {
                            if *on {
                                me.update(cx, |m, cx| m.hover_half(lv, ix, h, cx));
                            }
                        }
                    })
                    .when(enabled, |d| {
                        let act = on_menu(me, via, move |m, window, cx| {
                            m.half = h;
                            m.activate(lv, ix, window, cx)
                        });
                        d.on_click(move |_, window, cx| act(window, cx))
                    })
                    .child(
                        crate::i18n::row()
                            .h_full()
                            .px(px(m.row_pad_x))
                            .gap(px(m.row_gap))
                            .text_size(px(m.label_text))
                            .items_center()
                            .text_color(if enabled { p.text } else { p.text_tertiary })
                            .child(
                                div()
                                    .w(px(m.row_icon))
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .children(icon.map(|i| Icon::new(i).size(px(m.row_icon)))),
                            )
                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(label.clone()))
                            .children(
                                hint.clone()
                                    .map(|k| div().flex_shrink_0().text_size(px(m.hint_text)).text_color(p.text_secondary).child(k)),
                            ),
                    ),
            );
        }
        row.into_any_element()
    }

    /// A level's contents: the row of buttons (first level), then the rows, scrolling when the
    /// level is taller than its room. `via`: the main window, when this is drawn in a popup.
    fn panel(&self, me: &Entity<Self>, via: Option<AnyWindowHandle>, lv: usize, h: f32, full: f32, p: &Palette) -> Div {
        let quick = lv == 0 && !self.quick.is_empty();
        let items = self.level(lv);
        let rows: Vec<AnyElement> = items
            .iter()
            .enumerate()
            .map(|(ix, item)| {
                let row = self.render_row(me, via, lv, ix, item, p);
                // (the gap above a row that follows another, `row_spacing`; one element per item
                // still, as the keyboard's scrolling counts them)
                match gap_before(&self.m, items, ix) {
                    0. => row,
                    gap => div().flex_shrink_0().pt(px(gap)).child(row).into_any_element(),
                }
            })
            .collect();
        // a level taller than its room scrolls (Language, Encoding), with a scrollbar
        let list: AnyElement = if scrolls(h, full) {
            let list_h = h - top_room(&self.m, self.quick_h(lv)) - self.m.pad - 2.;
            let handle = self.scroll[lv].clone();
            // (the scrollbar beside the scrolling list, not in it: there it moved with the rows, and
            // counted as one of the list's items, which `reveal` finds by their number)
            let list = v_flex()
                .id(("cm-list", lv))
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&handle)
                // (the rows end before the scrollbar, which would cover their shortcuts and notes; it is
                // on the right in right-to-left languages too)
                .pr(px(self.m.pad + scrollbar_room(&self.m)))
                .children(rows);
            div().relative().h(px(list_h)).mr(px(-self.m.pad)).child(list).vertical_scrollbar(&handle).into_any_element()
        } else {
            v_flex().children(rows).into_any_element()
        };
        // (the buttons on top have their own room above them)
        v_flex()
            .w_full()
            .px(px(self.m.pad))
            .pt(px(if quick { 0. } else { self.m.pad_top }))
            .pb(px(self.m.pad))
            .when(quick, |d| d.child(self.render_quick(me, via, p)))
            .child(list)
    }

    /// The menu for screen readers (see the module's notes), in the main window. Its root holds
    /// the menu's focus and is the menu's node: it has no size, so that a click never lands on it
    /// (a focusable element takes a click for itself and prevents the default, so the editor would
    /// not place its cursor, a button would not act); its node gets the first level's bounds. Each
    /// row is a node where the row is drawn, also when that is in a popup outside the window, and
    /// an open submenu is a menu inside its item. The nodes have no mouse listeners, so they
    /// catch no clicks: the drawn menu keeps the pointer.
    fn a11y_tree(&self, me: &Entity<Self>, scale: f32) -> AnyElement {
        let levels = self.layout(self.area);
        let root = div()
            .id("cm-a11y")
            .absolute()
            .left_0()
            .top_0()
            // (Tab stays in the menu, also in a list of the Print dialog: it went on to the editor under it)
            .focus_trap("cm-a11y", &self.focus)
            .role(Role::Menu)
            .when_some(self.name.clone(), |d, name| d.aria_label(name));
        let Some(&(x0, y0, h0, _)) = levels.first() else { return root.into_any_element() };
        let bounds = gpui_kit::accesskit::Rect {
            x0: f64::from(x0 * scale),
            y0: f64::from(y0 * scale),
            x1: f64::from((x0 + self.width) * scale),
            y1: f64::from((y0 + h0) * scale),
        };
        // the row of buttons on top (as `render_quick` places them: `QUICK_INSET` in, `QUICK_GAP` apart)
        let rtl = crate::i18n::rtl();
        let look = self.look;
        let w = look.button_w(self.quick.len(), self.width);
        let quick: Vec<AnyElement> = self
            .quick
            .iter()
            .enumerate()
            .map(|(i, q)| {
                let left = self.m.pad + look.inset() + i as f32 * (w + look.gap());
                let node = div()
                    .id(("cm-a11y-quick", i))
                    .absolute()
                    .left(px(x0 + if rtl { self.width - left - w } else { left }))
                    .top(px(y0 + look.top()))
                    .w(px(w))
                    .h(px(look.button_h()))
                    .role(Role::Button)
                    .aria_label(q.tip.clone());
                if q.enabled {
                    let run = q.run.clone();
                    let act = on_menu(me, None, move |m, window, cx| m.run(run.clone(), window, cx));
                    node.on_a11y_action(AccessibleAction::Click, move |_, window, cx| act(window, cx)).into_any_element()
                } else {
                    node.a11y_synthetic_children(|b| b.parent_node().set_disabled()).into_any_element()
                }
            })
            .collect();
        root.a11y_synthetic_children(move |b| b.parent_node().set_bounds(bounds))
            .children(quick)
            .children(self.a11y_rows(me, 0, point(x0, y0), &levels))
            .into_any_element()
    }

    /// The nodes of a level's rows, placed from the level's top-left corner (in its parent's
    /// coordinates). `levels`: where each open level is in the window (`layout`).
    fn a11y_rows(&self, me: &Entity<Self>, lv: usize, at: Point<f32>, levels: &[(f32, f32, f32, f32)]) -> Vec<AnyElement> {
        // (from the level's coordinates to the window's)
        let (dx, dy) = levels.get(lv).map_or((0., 0.), |l| (l.0 - at.x, l.1 - at.y));
        let items = self.level(lv);
        // (a level that scrolls: the rows move with it)
        let scrolled = f32::from(self.scroll[lv].offset().y);
        let scrollbar = if levels.get(lv).is_some_and(|l| scrolls(l.2, l.3)) { scrollbar_room(&self.m) } else { 0. };
        // "3 of 12": the items, without separators and headings
        let count = items
            .iter()
            .map(|i| match i {
                Item::Action { .. } | Item::Sub { .. } => 1,
                Item::Pair(_) => 2,
                _ => 0,
            })
            .sum::<usize>();
        let mut pos = 0;
        // (a heading is not reached with the arrows: the first item under it says it)
        let mut heading: Option<SharedString> = None;
        let mut out = Vec::new();
        let m = self.m;
        for (ix, item) in items.iter().enumerate() {
            let (left, top) = (at.x + m.pad, at.y + row_top(&m, items, ix, self.quick_h(lv)) + scrolled);
            let row = div()
                .id(("cm-a11y-row", ix))
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(self.w(lv) - 2. * m.pad - scrollbar))
                .h(px(item_h(&m, item)))
                .when(self.hl == Some((lv, ix)), |d| d.aria_active_descendant());
            let row = match item {
                Item::Separator => continue,
                Item::Pair(pair) => {
                    // two items, each where its half is drawn
                    let rtl = crate::i18n::rtl();
                    let w = (self.w(lv) - 2. * m.pad - scrollbar - m.pair_gap) / 2.;
                    for (h, half) in pair.iter().enumerate() {
                        let Item::Action { label, enabled, hint, .. } = half else { continue };
                        pos += 1;
                        let x = if (h == 1) != rtl { left + w + m.pair_gap } else { left };
                        let node = div()
                            .id(("cm-a11y-pair", ix * 2 + h))
                            .absolute()
                            .left(px(x))
                            .top(px(top))
                            .w(px(w))
                            .h(px(m.row_h))
                            .when(self.hl == Some((lv, ix)) && self.half == h, |d| d.aria_active_descendant())
                            .role(Role::MenuItem)
                            .aria_label(label.clone())
                            .aria_position_in_set(pos)
                            .aria_size_of_set(count)
                            .when_some(hint.clone(), |d, k| d.aria_keyshortcuts(k));
                        let node = if *enabled {
                            let act = on_menu(me, None, move |m, window, cx| {
                                m.half = h;
                                m.activate(lv, ix, window, cx)
                            });
                            node.on_a11y_action(AccessibleAction::Click, move |_, window, cx| act(window, cx)).into_any_element()
                        } else {
                            node.a11y_synthetic_children(|b| b.parent_node().set_disabled()).into_any_element()
                        };
                        out.push(node);
                    }
                    continue;
                }
                Item::Label(text) => {
                    heading = Some(text.clone());
                    row.role(Role::Label).aria_label(text.clone())
                }
                Item::Action { label, checked, enabled, hint, note, .. } => {
                    pos += 1;
                    let mut row = row.role(Role::MenuItem).aria_label(label.clone()).aria_position_in_set(pos).aria_size_of_set(count);
                    let description = match (heading.take(), note) {
                        (Some(h), Some(n)) => Some(SharedString::from(format!("{n}, {h}"))),
                        (h, n) => h.or(n.clone()),
                    };
                    if let Some(d) = description {
                        row = row.aria_description(d);
                    }
                    // (a ticked item can be toggled; the others are invoked)
                    if *checked {
                        row = row.aria_toggled(Toggled::True);
                    }
                    // (UIA's AcceleratorKey on Windows: vendor/accesskit_windows passes it on)
                    if let Some(hint) = hint {
                        row = row.aria_keyshortcuts(hint.clone());
                    }
                    if *enabled {
                        let act = on_menu(me, None, move |m, window, cx| m.activate(lv, ix, window, cx));
                        row.on_a11y_action(AccessibleAction::Click, move |_, window, cx| act(window, cx))
                    } else {
                        row.a11y_synthetic_children(|b| b.parent_node().set_disabled())
                    }
                }
                Item::Sub { label, enabled: false, .. } => {
                    pos += 1;
                    row.role(Role::MenuItem)
                        .aria_label(label.clone())
                        .aria_position_in_set(pos)
                        .aria_size_of_set(count)
                        .aria_expanded(false)
                        .a11y_synthetic_children(|b| b.parent_node().set_disabled())
                }
                Item::Sub { label, .. } => {
                    pos += 1;
                    let open = self.open.get(lv) == Some(&ix);
                    let expand = on_menu(me, None, move |m, window, cx| m.activate(lv, ix, window, cx));
                    let click = on_menu(me, None, move |m, window, cx| m.activate(lv, ix, window, cx));
                    let collapse = on_menu(me, None, move |m, _, cx| {
                        if m.open.get(lv) == Some(&ix) {
                            m.collapse(lv);
                            cx.notify();
                        }
                    });
                    row.role(Role::MenuItem)
                        .aria_label(label.clone())
                        .aria_position_in_set(pos)
                        .aria_size_of_set(count)
                        .aria_expanded(open)
                        .on_a11y_action(AccessibleAction::Expand, move |_, window, cx| expand(window, cx))
                        .on_a11y_action(AccessibleAction::Collapse, move |_, window, cx| collapse(window, cx))
                        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| click(window, cx))
                        .when_some(levels.get(lv + 1).filter(|_| open), |d, &(x1, y1, h1, _)| {
                            d.child(
                                div()
                                    .id("cm-a11y-sub")
                                    .absolute()
                                    .left(px(x1 - dx - left))
                                    .top(px(y1 - dy - top))
                                    .w(px(self.w(lv + 1)))
                                    .h(px(h1))
                                    .role(Role::Menu)
                                    .aria_label(label.clone())
                                    .children(self.a11y_rows(me, lv + 1, point(0., 0.), levels)),
                            )
                        })
                }
            };
            out.push(row.into_any_element());
        }
        out
    }
}

impl Render for ContextMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window, cx);
        let me = cx.entity();
        let mut panels = Vec::new();
        if self.popup {
            // the levels are windows of their own: made, moved and closed to match, after this
            let me = me.clone();
            cx.defer(move |cx| sync_popups(&me, cx));
        } else {
            let bg = theme::menu_bg(&p, cx);
            let animate = theme::animate(cx);
            for (lv, (x, y, h, full)) in self.layout(self.area).into_iter().enumerate() {
                let panel = div()
                    .id(("cm-panel", lv))
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(self.w(lv)))
                    .rounded(px(self.m.panel_radius))
                    .bg(bg)
                    .border_1()
                    // (the frame's look as the popup levels', see `DIVIDER_FRAME`)
                    .border_color(if DIVIDER_FRAME { p.divider } else { p.border })
                    .shadow_lg()
                    .text_color(p.text)
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    // (scrolling a menu does not close it, as scrolling elsewhere does)
                    .on_scroll(|_, _, cx| cx.stop_propagation())
                    .child(self.panel(&me, None, lv, h, full, &p));
                // Fluent's flyout entrance: a short fade with a few pixels of drop (none with animations off)
                panels.push(if animate {
                    panel
                        .with_animation(
                            ("cm-in", lv),
                            Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint()),
                            move |el, t| el.opacity(t).top(px(y - 6. * (1. - t))),
                        )
                        .into_any_element()
                } else {
                    panel.into_any_element()
                });
            }
        }
        div()
            .id("cm-layer")
            .absolute()
            .inset_0()
            // The focus is held by the menu's node for screen readers, which has no size, not by
            // the layer (see `a11y_tree`). The keys still come here, the layer being on the focus
            // path.
            .child(self.a11y_tree(&me, window.scale_factor()))
            .key_context("ContextMenu")
            .on_key_down(cx.listener(Self::on_key))
            // a click elsewhere closes the menu, and still does what it does there; a click on the
            // menu bar button of this menu only closes it
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|m, ev: &MouseDownEvent, window, cx| {
                    if m.anchor.as_ref().is_some_and(|a| a.bounds.contains(&ev.position)) {
                        cx.stop_propagation();
                    }
                    m.close(window, cx)
                }),
            )
            .on_mouse_down(MouseButton::Right, cx.listener(|m, _, window, cx| m.close(window, cx)))
            .on_scroll(cx.listener(|m, _, window, cx| m.close(window, cx)))
            .children(panels)
    }
}

/// What a row or a button does, run on the menu with the main window: a popup's own events come
/// with the popup's window, but the menu's focus and its actions belong to the main one.
fn on_menu(
    me: &Entity<ContextMenu>,
    via: Option<AnyWindowHandle>,
    f: impl Fn(&mut ContextMenu, &mut Window, &mut Context<ContextMenu>) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let me = me.clone();
    let f = Rc::new(f);
    move |window, cx| match via {
        Some(main) => {
            let (me, f) = (me.clone(), f.clone());
            let _ = main.update(cx, move |_, window, cx| me.update(cx, |m, cx| f(m, window, cx)));
        }
        None => me.update(cx, |m, cx| f(m, window, cx)),
    }
}

/// One level of a menu in a popup window of its own.
pub struct MenuLevel {
    menu: WeakEntity<ContextMenu>,
    lv: usize,
    /// The background shows the window's material (else the menu's solid colour).
    material: bool,
    _observe: Option<Subscription>,
}

impl Render for MenuLevel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(me) = self.menu.upgrade() else { return div() };
        let p = Palette::for_window(window, cx);
        let bg = if self.material { gpui_kit::transparent_black() } else { theme::menu_bg(&p, cx) };
        let m = me.read(cx);
        let Some(&(_, _, h, full)) = m.layout(m.area).get(self.lv) else { return div() };
        // (the window is the panel: Windows draws its rounded corners, border and shadow)
        div().size_full().bg(bg).text_color(p.text).font_family(crate::workspace::ui_font()).child(m.panel(
            &me,
            Some(m.main),
            self.lv,
            h,
            full,
            &p,
        ))
    }
}

/// The look of the menus' popup windows: GPUI's background, the material, and whether the
/// background is the material (else the solid colour, where Windows has no materials).
fn popup_look(cx: &App) -> (WindowBackgroundAppearance, rp_win::popup::Backdrop, bool) {
    use rp_core::settings::{MenuMaterial, ThemePref};
    use rp_win::popup::Backdrop;
    let s = crate::settings::get(cx);
    if !cfg!(windows) || !theme::materials_available() || s.theme == ThemePref::Black {
        return (WindowBackgroundAppearance::Opaque, Backdrop::Keep, false);
    }
    // (GPUI is asked for Mica, which makes it draw a transparent background; `rp_win::popup` then
    // sets the backdrop asked for)
    match s.menu_material {
        MenuMaterial::Solid => (WindowBackgroundAppearance::Opaque, Backdrop::Keep, false),
        MenuMaterial::Mica => (WindowBackgroundAppearance::MicaBackdrop, Backdrop::Mica, true),
        MenuMaterial::MicaAlt => (WindowBackgroundAppearance::MicaBackdrop, Backdrop::MicaAlt, true),
        MenuMaterial::Automatic | MenuMaterial::Acrylic => (WindowBackgroundAppearance::MicaBackdrop, Backdrop::Acrylic, true),
    }
}

/// Makes, keeps or closes the popup windows of a menu's levels to match its layout (the submenus
/// open now, the levels' places). Run outside the menu's updates: a new window draws at once and
/// reads the menu.
fn sync_popups(me: &Entity<ContextMenu>, cx: &mut App) {
    let (want, display, dark, frame, corners) = {
        let m = me.read(cx);
        if m.closed || !m.popup {
            return;
        }
        let want: Vec<(usize, Vec<usize>, Bounds<Pixels>)> = m
            .layout(m.area)
            .into_iter()
            .enumerate()
            .map(|(lv, (x, y, h, _))| {
                let origin = point(m.origin.x + px(x), m.origin.y + px(y));
                (lv, m.open[..lv].to_vec(), Bounds::new(origin, size(px(m.w(lv)), px(h))))
            })
            .collect();
        (want, m.display, m.dark, m.frame, rp_win::popup::Corners::for_radius(m.m.panel_radius))
    };
    let gone = me.update(cx, |m, _| m.popups.keep(&want));
    for h in gone {
        let _ = h.update(cx, |_, window, _| window.remove_window());
    }
    let (background, backdrop, material) = popup_look(cx);
    for (lv, open, bounds) in want {
        if me.read(cx).popups.has(lv) {
            continue;
        }
        let key = me.update(cx, |m, _| m.popups.begin(lv, open, bounds));
        let menu = me.downgrade();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            // (shown without taking the focus: the main window keeps the keyboard)
            focus: false,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            display_id: display,
            window_background: background,
            ..Default::default()
        };
        let made = cx.open_window(options, move |window, cx| {
            native_popup(window, backdrop, dark, frame, corners);
            let view = cx.new(|cx| {
                let observe = menu.upgrade().map(|m| cx.observe(&m, |_, _, cx| cx.notify()));
                MenuLevel { menu: menu.clone(), lv, material, _observe: observe }
            });
            // kept only if the menu still wants it (it may have closed, or moved on to another
            // submenu, meanwhile); else removed once it is in place
            if let Some(handle) = window.window_handle().downcast::<MenuLevel>() {
                let unwanted = match menu.upgrade() {
                    Some(m) => m.update(cx, |m, _| m.popups.arrived(key, handle)),
                    None => Some(handle),
                };
                if let Some(h) = unwanted {
                    cx.defer(move |cx| {
                        let _ = h.update(cx, |_, window, _| window.remove_window());
                    });
                }
            }
            view
        });
        let task = cx.spawn(async move |_| {
            if let Err(e) = made.await {
                log::warn!("menu popup window: {e:#}");
            }
        });
        me.update(cx, |m, _| m.popups.started(key, task));
    }
}

/// The popup's native window: no activation on click, the corners nearest to the menus' radius,
/// the frame in `frame`'s colour or else the system's, the material (Windows).
fn native_popup(window: &Window, backdrop: rp_win::popup::Backdrop, dark: bool, frame: Option<Hsla>, corners: rp_win::popup::Corners) {
    if let Some(hwnd) = crate::theme::native_hwnd(window) {
        let byte = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
        let frame = frame.map(|f| f.to_rgb()).map(|c| [byte(c.r), byte(c.g), byte(c.b)]);
        rp_win::popup::prepare(hwnd, backdrop, dark, frame, corners);
    }
}

/// The width of a menu's first level with these buttons on top. Without buttons: the menus' width.
/// Small icon-only buttons: the buttons' width, wider only when a row's text needs it (in the UI's
/// language), up to the menus' width. Named buttons: the menus' width, unless `WIDEN_TO_FIT` and a
/// name would be cut short; then each button gets the width the longest name needs, and the panel
/// the width of the buttons (at most `MENU_MAX_W`).
fn first_level_w(quick: &[Quick], items: &[Item], look: QuickLook, window: &Window) -> f32 {
    let m = look.m;
    if quick.is_empty() {
        return m.menu_w;
    }
    let n = quick.len() as f32;
    if !look.named {
        let buttons = 2. * (m.pad + look.inset()) + n * m.quick_button_w + (n - 1.) * look.gap();
        let rows = items.iter().map(|i| row_w(&m, i, window)).fold(0., f32::max);
        return buttons.max(rows.min(m.menu_w)).ceil();
    }
    if !WIDEN_TO_FIT {
        return m.menu_w;
    }
    // (as `render_quick` draws a name: `text_xs`, 2 px in from each side; a pixel against rounding)
    let need = quick.iter().map(|q| text_w(&q.tip, rems(0.75).to_pixels(window.rem_size()), window) + 2. * 2. + 1.).fold(0., f32::max);
    if need <= look.button_w(quick.len(), m.menu_w) {
        return m.menu_w;
    }
    (2. * m.pad + n * need + (n - 1.) * look.gap()).ceil().min(MENU_MAX_W)
}

/// The width of a level as wide as its longest row's text needs (`row_w`), and the scrollbar's
/// when it is taller than `room` and scrolls (Language), at most `MENU_MAX_W`; the menus' width
/// for a level without text.
fn fit_w(m: &MenuMetrics, items: &[Item], room: f32, window: &Window) -> f32 {
    let w = items.iter().map(|i| row_w(m, i, window)).fold(0., f32::max);
    if w <= 0. {
        return m.menu_w;
    }
    let scrollbar = if level_h(m, items, 0.) > room { scrollbar_room(m) } else { 0. };
    (w + scrollbar).ceil().min(MENU_MAX_W)
}

/// Measures the submenus made with `fit` (`fit_w`), at any depth: their widths by the rows that lead
/// to them (`path` leads to `items`), and the paths to shorten (`Fit::Paths`). `room`: the most a
/// level can have.
fn fit_subs(
    m: &MenuMetrics,
    items: &[Item],
    room: Size<f32>,
    path: &mut Vec<usize>,
    out: &mut HashMap<Vec<usize>, f32>,
    short: &mut HashMap<SharedString, SharedString>,
    window: &Window,
) {
    for (ix, item) in items.iter().enumerate() {
        let Item::Sub { items, fit, .. } = item else { continue };
        path.push(ix);
        match fit {
            Fit::Menu => {}
            Fit::Text => {
                out.insert(path.clone(), fit_w(m, items, room.height, window));
            }
            Fit::Paths => {
                let w = fit_w(m, items, room.height, window).min(PATHS_MAX_W).min(room.width);
                shorten_paths(m, items, w, room.height, short, window);
                out.insert(path.clone(), w);
            }
        }
        fit_subs(m, items, room, path, out, short, window);
        path.pop();
    }
}

/// The labels of `items` that are too long for a level `w` wide, shortened as paths into `short`.
fn shorten_paths(m: &MenuMetrics, items: &[Item], w: f32, room: f32, short: &mut HashMap<SharedString, SharedString>, window: &Window) {
    let scrollbar = if level_h(m, items, 0.) > room { scrollbar_room(m) } else { 0. };
    for item in items {
        let Item::Action { label, .. } = item else { continue };
        // (what the row needs beside its label)
        let label_w = text_w(label, px(m.label_text), window);
        let label_room = w - scrollbar - (row_w(m, item, window) - label_w);
        if label_w > label_room {
            let fits = |s: &str| text_w(s, px(m.label_text), window) <= label_room;
            short.insert(label.clone(), rp_core::paths::shorten_path(label, fits).into());
        }
    }
}

/// The width a level needs for this row's text not to be cut short, as `render_row` lays it out:
/// the panel's padding, the row's padding, the icon's column, the label, the shortcut or note, the
/// submenu's arrow, with the gaps between them (a pixel to spare against rounding).
fn row_w(m: &MenuMetrics, item: &Item, window: &Window) -> f32 {
    let measure = |text: &str, size: f32| text_w(text, px(size), window);
    let parts = match item {
        Item::Action { label, hint, note, .. } => {
            measure(label, m.label_text) + hint.as_ref().or(note.as_ref()).map_or(0., |h| m.row_gap + measure(h, m.hint_text))
        }
        Item::Sub { label, .. } => measure(label, m.label_text) + m.row_gap + m.chevron,
        // (a heading's text is semibold: a little wider than measured)
        Item::Label(text) => measure(text, m.hint_text) * 1.05,
        Item::Separator | Item::Pair(_) => return 0.,
    };
    // (a level drawn in the window has its frame inside its width; a popup's is Windows')
    let frame = if popup_menus() { 0. } else { 2. };
    2. * (m.pad + m.row_pad_x) + m.row_icon + m.row_gap + parts + 1. + frame
}

/// How wide `text` is in the menu's font at `px_size`.
fn text_w(text: &str, px_size: Pixels, window: &Window) -> f32 {
    if text.is_empty() {
        return 0.;
    }
    let style = TextStyle { font_family: crate::workspace::ui_font().into(), ..window.text_style() };
    f32::from(window.text_system().layout_line(text, px_size, &[style.to_run(text.len())], None).width)
}

/// The room above a level's first row: the buttons on top (`quick_h`, from the panel's edge;
/// 0 without them), else the panel's top padding.
fn top_room(m: &MenuMetrics, quick_h: f32) -> f32 {
    if quick_h > 0. { quick_h } else { m.pad_top }
}

/// Whether a level shown `h` high scrolls, its rows being `full` high.
fn scrolls(h: f32, full: f32) -> bool {
    full > h + 0.5
}

/// What a scrollbar takes from the width of a level's rows, beside the panel's padding.
fn scrollbar_room(m: &MenuMetrics) -> f32 {
    (SCROLLBAR_W - m.pad).max(0.)
}

/// A level's height: the room above its rows (`top_room`), its rows with the gaps between them
/// and the padding under them.
fn level_h(m: &MenuMetrics, items: &[Item], quick_h: f32) -> f32 {
    top_room(m, quick_h) + (0..items.len()).map(|ix| gap_before(m, items, ix) + item_h(m, &items[ix])).sum::<f32>() + m.pad
}

/// The gap above item `ix`: `row_spacing` between two rows, none next to a separator or a heading
/// (they have room of their own) or above the first.
fn gap_before(m: &MenuMetrics, items: &[Item], ix: usize) -> f32 {
    let row = |i: &Item| matches!(i, Item::Action { .. } | Item::Sub { .. } | Item::Pair(_));
    match ix.checked_sub(1).map(|prev| (&items[prev], &items[ix])) {
        Some((a, b)) if row(a) && row(b) => m.row_spacing,
        _ => 0.,
    }
}

fn item_h(m: &MenuMetrics, item: &Item) -> f32 {
    match item {
        Item::Separator => m.sep_h(),
        Item::Label(_) => m.heading_h,
        _ => m.row_h,
    }
}

/// The top of row `ix` from the panel's top (below the gap above it).
fn row_top(m: &MenuMetrics, items: &[Item], ix: usize, quick_h: f32) -> f32 {
    top_room(m, quick_h) + (0..=ix).map(|i| gap_before(m, items, i)).sum::<f32>() + items.iter().take(ix).map(|i| item_h(m, i)).sum::<f32>()
}

fn selectable(item: &Item) -> bool {
    match item {
        Item::Pair(pair) => pair.iter().any(selectable),
        _ => matches!(item, Item::Action { enabled: true, .. } | Item::Sub { enabled: true, .. }),
    }
}

/// Whether an action's name and shortcut fit in half a row (`render_pair`'s layout) of a level
/// `menu_w` wide without being cut short, measured in the menu's font, in the language the UI is in.
fn pair_fits(item: &Item, m: &MenuMetrics, menu_w: f32, window: &Window) -> bool {
    let Item::Action { label, hint, .. } = item else { return false };
    let measure = |text: &str, size: f32| text_w(text, px(size), window);
    // (as `render_pair` draws a half: the padding each side, the icon, the gaps between the parts)
    let half = (menu_w - 2. * m.pad - m.pair_gap) / 2.;
    let hint_w = hint.as_ref().map_or(0., |h| m.row_gap + measure(h, m.hint_text));
    let room = half - 2. * m.row_pad_x - m.row_icon - m.row_gap - hint_w;
    // (a pixel to spare against rounding)
    measure(label, m.label_text) <= room - 1.
}

/// The half of a pair that the arrows land on: its first that can be used.
fn first_half(item: Option<&Item>) -> usize {
    match item {
        Some(Item::Pair(pair)) if !selectable(&pair[0]) => 1,
        _ => 0,
    }
}

fn first_enabled(items: &[Item]) -> Option<usize> {
    items.iter().position(selectable)
}

/// The next selectable row after (or before) `from`, wrapping around.
fn step(items: &[Item], from: Option<usize>, down: bool) -> Option<usize> {
    let n = items.len();
    if n == 0 {
        return None;
    }
    let start = from.unwrap_or(if down { n - 1 } else { 0 });
    (1..=n).map(|k| if down { (start + k) % n } else { (start + n * 2 - k) % n }).find(|&i| selectable(&items[i]))
}

/// The shortcut of a command, as the menus show it ("Ctrl+X"), from the user's own keys.
pub fn hint(command: &str, cx: &App) -> Option<SharedString> {
    let user = &crate::settings::get(cx).keybindings;
    rp_core::keymap::effective(user)
        .into_iter()
        .find(|(c, _)| c.action == command)
        .and_then(|(_, keys)| keys.first().map(|k| rp_core::keymap::pretty(k).into()))
}

/// Opens the editor's menu at the pointer (from the editor's right click, with the editor released).
pub fn open_editor_menu(doc: &WeakEntity<Document>, ws: &WeakEntity<Workspace>, window: &mut Window, cx: &mut App) {
    open_editor_menu_from(doc, ws, window.mouse_position(), None, window, cx);
}

/// Opens the editor's menu from the keyboard (Shift+F10, the context-menu key): under the caret's
/// line, at its x, as Notepad does, wherever the pointer is.
///
/// The caret's place comes from gpui-base's `range_to_bounds` for an empty range at the cursor: the
/// place the editor laid that line out at in its last paint, in the window's coordinates (scroll,
/// line numbers and wrapping included). A caret scrolled out of sight has no place there; the menu
/// then opens at the top left of the editor's visible area, as there is no line to stand under.
pub fn open_editor_menu_at_caret(doc: &WeakEntity<Document>, ws: &WeakEntity<Workspace>, window: &mut Window, cx: &mut App) {
    let Some(d) = doc.upgrade() else { return };
    let editor = d.read(cx).editor.read(cx);
    let cursor = editor.cursor();
    let seen = editor.input_bounds();
    let (pos, line) = match editor.range_to_bounds(&(cursor..cursor)) {
        // (a caret on a line cut by the editor's top or bottom edge counts as out of sight)
        Some(b) if b.top() >= seen.top() && b.bottom() <= seen.bottom() => (point(b.left(), b.bottom()), b.size.height),
        _ => (seen.origin, px(0.)),
    };
    open_editor_menu_from(doc, ws, pos, Some(line), window, cx);
}

/// Opens the editor's menu at `pos`, from the keyboard when `caret_line` is given (the height of the
/// caret's line, which `pos` is under).
///
/// On a misspelled word, its suggestions are asked for first, off the UI thread, and the menu opens
/// when they come (about 10 ms on Windows, up to 200 ms with Hunspell; at once for a word asked
/// before): the spelling check gives none, so that a pause in typing does not cost seconds.
fn open_editor_menu_from(
    doc: &WeakEntity<Document>,
    ws: &WeakEntity<Workspace>,
    pos: Point<Pixels>,
    caret_line: Option<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let wanted = doc.upgrade().filter(|_| crate::settings::get(cx).spell_check).and_then(|d| {
        let d = d.read(cx);
        d.suggestions_wanted(d.editor.read(cx).cursor(), cx)
    });
    let Some((lang, word)) = wanted else {
        open_editor_menu_at(doc, ws, pos, caret_line, None, window, cx);
        return;
    };
    let (doc, ws) = (doc.clone(), ws.clone());
    window
        .spawn(cx, async move |cx| {
            let w = word.clone();
            let suggestions = cx.background_spawn(async move { rp_win::spell::suggest(&lang, &w) }).await;
            let _ = cx.update(|window, cx| open_editor_menu_at(&doc, &ws, pos, caret_line, Some((word, suggestions)), window, cx));
        })
        .detach();
}

/// Opens the editor's menu at `pos` (under the caret's line when `caret_line` is given), with the
/// suggestions `fetched` for a word.
fn open_editor_menu_at(
    doc: &WeakEntity<Document>,
    ws: &WeakEntity<Workspace>,
    pos: Point<Pixels>,
    caret_line: Option<Pixels>,
    fetched: Option<(String, Vec<String>)>,
    window: &mut Window,
    cx: &mut App,
) {
    use gpui_kit::component::input as ed;
    let (Some(doc), Some(ws)) = (doc.upgrade(), ws.upgrade()) else { return };
    let s = crate::settings::get(cx).clone();
    // (what would do nothing is grayed out, as in the menu bar's menus)
    let st = crate::menus::DocState::read(ws.read(cx), cx);
    let d = doc.read(cx);
    let editor = d.editor.read(cx);
    let focus = editor.focus_handle(cx);
    let has_selection = st.selection;
    // what a row or button does: the editor gets the focus back, then the action as from its keys
    let dispatch = |action: Box<dyn Action>| -> Run {
        let focus = focus.clone();
        Rc::new(move |window, cx| {
            focus.focus(window, cx);
            focus.dispatch_action(action.as_ref(), window, cx);
        })
    };
    let quick_button = |icon: L, label: &str, action: Box<dyn Action>, enabled: bool| Quick {
        icon,
        tip: label.to_string().into(),
        action: action.boxed_clone(),
        enabled,
        run: dispatch(action),
    };
    let mut quick = vec![
        quick_button(L::Scissors, t!("Cut"), Box::new(ed::Cut), has_selection),
        quick_button(L::Copy, t!("Copy"), Box::new(ed::Copy), has_selection),
        quick_button(L::ClipboardPaste, t!("Paste"), Box::new(ed::Paste), st.paste),
        quick_button(L::SquareDashedMousePointer, t!("Select all"), Box::new(ed::SelectAll), st.text && !st.all_selected),
        quick_button(L::Trash, t!("Delete"), Box::new(ed::Delete), has_selection),
    ];
    let look = QuickLook::from_settings(MenuMetrics::get(cx), cx);
    if !look.named {
        quick.push(quick_button(L::Undo2, t!("Undo"), Box::new(ed::Undo), true));
        quick.push(quick_button(L::Redo2, t!("Redo"), Box::new(ed::Redo), true));
    }
    let action = |label: &str, icon: Option<L>, command: &str, a: Box<dyn Action>, enabled: bool| Item::Action {
        label: label.to_string().into(),
        icon,
        checked: false,
        enabled,
        hint: hint(command, cx),
        note: None,
        run: dispatch(a),
    };
    let mut items = Vec::new();
    // the spelling suggestions for the misspelled word under the cursor, first
    if s.spell_check
        && let Some((range, suggestions)) = d.misspelling_at(editor.cursor())
    {
        let word = editor.text().slice(range).to_string();
        // (the ones asked for as the menu opened, if the word is still the one they were asked for)
        let suggestions = suggestions.or_else(|| fetched.as_ref().filter(|(w, _)| *w == word).map(|(_, s)| s.as_slice()));
        // (`None`: not asked for, so nothing rather than "No suggestions")
        if suggestions.is_some_and(<[String]>::is_empty) {
            items.push(Item::Action {
                label: t!("No suggestions").into(),
                icon: None,
                checked: false,
                enabled: false,
                hint: None,
                note: None,
                run: Rc::new(|_, _| {}),
            });
        }
        for sug in suggestions.unwrap_or_default().iter().take(6) {
            // (the words alone, as Windows lists them)
            items.push(action(sug, None, "", Box::new(ReplaceMisspelling(sug.clone())), true));
        }
        items.push(Item::Separator);
        items.push(action(t!("Add to dictionary"), Some(L::BookPlus), "", Box::new(AddToDictionary(word.clone())), true));
        items.push(action(t!("Ignore"), Some(L::EyeOff), "", Box::new(IgnoreWord(word)), true));
        items.push(Item::Separator);
    }
    // (never grayed out: gpui-base keeps its undo history private)
    // side by side on one row, or one above the other when either name would be cut short
    // (with icon-only buttons they are among the buttons)
    if look.named {
        let (undo, redo) = (
            action(t!("Undo"), Some(L::Undo2), "Undo", Box::new(ed::Undo), true),
            action(t!("Redo"), Some(L::Redo2), "Redo", Box::new(ed::Redo), true),
        );
        // (in the width the menu will have: wider buttons on top leave more room for the pair)
        let menu_w = first_level_w(&quick, &[], look, window);
        if pair_fits(&undo, &look.m, menu_w, window) && pair_fits(&redo, &look.m, menu_w, window) {
            items.push(Item::Pair(Box::new([undo, redo])));
        } else {
            items.push(undo);
            items.push(redo);
        }
        items.push(Item::Separator);
    }
    // the selection on the web, with the engine chosen in Settings
    let search = crate::i18n::tf("Search with {engine}", &[("engine", s.web_search.name())]);
    items.push(action(&search, Some(L::Globe), "SearchWeb", Box::new(crate::actions::SearchWeb), st.word));
    // syntax highlighting and spelling switched on and off without going to Settings
    items.push(Item::Separator);
    let toggle = |label: &str, icon: L, on: bool, set: fn(&mut rp_core::settings::Settings, bool)| Item::Action {
        label: label.to_string().into(),
        icon: Some(icon),
        checked: on,
        enabled: true,
        hint: None,
        note: None,
        run: Rc::new(move |_, cx| crate::settings::update(cx, |s| set(s, !on))),
    };
    items.push(toggle(t!("Syntax highlighting"), L::Highlighter, s.syntax_highlighting, |s, v| s.syntax_highlighting = v));
    // spelling: Windows' dictionaries, with its corrections; on Linux the Hunspell dictionaries, when
    // one is installed (Settings says why there is none), without Autocorrect; not on macOS yet. The
    // same items open from the status bar's spelling part
    if crate::spelling::offered(cx) {
        let sub = crate::spelling::menu_items(&s, cx);
        items.push(Item::Sub { label: t!("Spelling").into(), icon: Some(L::SpellCheck), enabled: true, items: sub, fit: Fit::Text });
    }
    let restore = window.focused(cx);
    ws.update(cx, |ws, cx| {
        let menu = cx.new(|cx| {
            let menu = ContextMenu::new(quick, items, pos, None, restore, window, cx);
            match caret_line {
                Some(line) => menu.at_caret(line),
                None => menu,
            }
        });
        ws.show_context_menu(menu, None, window, cx);
    });
}

#[cfg(test)]
mod popup_tests {
    use gpui_kit::{Bounds, Task, point, px, size};

    use super::Popups;

    fn at(x: f32) -> Bounds<gpui_kit::Pixels> {
        Bounds::new(point(px(x), px(0.)), size(px(200.), px(300.)))
    }

    #[test]
    fn a_popup_that_arrives_after_its_menu_closed_is_removed() {
        let mut p = Popups::<u32>::default();
        let key = p.begin(0, vec![], at(0.));
        p.started(key, Task::ready(()));
        assert!(p.has(0), "on its way counts as present: the next draw does not ask again");
        assert!(p.clear().is_empty());
        assert_eq!(p.arrived(key, 7), Some(7));
        assert!(!p.has(0));
    }

    #[test]
    fn a_popup_no_longer_wanted_when_it_arrives_is_removed() {
        let mut p = Popups::<u32>::default();
        // the submenu of row 2 opens, then the pointer moves on to row 5
        let old = p.begin(1, vec![2], at(200.));
        p.started(old, Task::ready(()));
        assert!(p.keep(&[(0, vec![], at(0.)), (1, vec![5], at(200.))]).is_empty());
        assert!(!p.has(1));
        let new = p.begin(1, vec![5], at(200.));
        assert_eq!(p.arrived(old, 1), Some(1));
        assert_eq!(p.arrived(new, 2), None);
        assert!(p.has(1));
        // closing removes what is shown
        assert_eq!(p.keep(&[]), [2]);
    }
    #[test]
    fn a_third_level_goes_when_its_parent_changes() {
        let mut p = Popups::<u32>::default();
        // the menu button's menu, File in it (row 0), Recent in that (row 3)
        for (lv, open, handle) in [(0, vec![], 1), (1, vec![0], 2), (2, vec![0, 3], 3)] {
            let key = p.begin(lv, open, at(100. * lv as f32));
            assert_eq!(p.arrived(key, handle), None);
        }
        // on to Edit: both go, although the third would stand in the same place
        assert_eq!(p.keep(&[(0, vec![], at(0.)), (1, vec![1], at(100.)), (2, vec![1, 3], at(200.))]), [2, 3]);
        assert!(p.has(0) && !p.has(1) && !p.has(2));
    }
}

#[cfg(test)]
mod spacing_tests {
    use super::{Fit, Item, gap_before, level_h, row_top};
    use crate::menu_metrics::MenuMetrics;

    // (the rows touching, whatever the sizes' own gap is)
    const LARGE: MenuMetrics = MenuMetrics { row_spacing: 0., ..MenuMetrics::LARGE };

    fn row() -> Item {
        Item::Sub { label: "a".into(), icon: None, enabled: true, items: Vec::new(), fit: Fit::Text }
    }

    #[test]
    fn row_spacing_is_only_between_two_rows() {
        let items = [row(), row(), Item::Separator, row(), Item::Label("h".into()), row(), row()];
        let m = MenuMetrics { row_spacing: 5., ..LARGE };
        let gaps: Vec<f32> = (0..items.len()).map(|ix| gap_before(&m, &items, ix)).collect();
        assert_eq!(gaps, [0., 5., 0., 0., 0., 0., 5.]);
        assert_eq!(level_h(&m, &items, 0.), level_h(&LARGE, &items, 0.) + 10.);
        assert_eq!(row_top(&m, &items, 1, 0.), m.pad_top + m.row_h + 5.);
        assert_eq!(row_top(&m, &items, 6, 0.), row_top(&LARGE, &items, 6, 0.) + 10.);
        // none: the rows touch
        assert!((0..items.len()).all(|ix| gap_before(&LARGE, &items, ix) == 0.));
    }
}
