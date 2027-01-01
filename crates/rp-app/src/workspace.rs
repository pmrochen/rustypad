//! A rustypad window: tabs in the title bar, Notepad's menu under them,
//! the editor (with minimap and preview beside it) and the status bar. Every command of the app
//! is handled here for the active tab.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName as L;
use gpui_kit::base::LogicalStyledExt as _;
use gpui_kit::component::notification::{Notification, NotificationType};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::{Icon, TitleBar, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rp_core::autosave::{self, Trigger};
use rp_core::cli::OpenRequest;
use rp_core::encoding::{Eol, TextEncoding};
use rp_core::latest::Turn;
use rp_core::session::{Backups, TabSession, WindowSession};
use rp_core::text_ops;

use crate::actions::*;
use crate::controls::{Act as _, Look as _, square};
use crate::document::{self, DocEvent, Document, Saving};
use crate::later::Later;
use crate::question::Answer;
use crate::t;
use crate::theme::{self, Palette};

/// What opens the window's own menu, which decides where it goes.
#[derive(Clone, Copy, PartialEq)]
enum WindowMenuBy {
    /// A press on the app's icon, or a screen reader's: under the icon.
    Icon,
    /// Alt+Space: under the icon's place, whatever is there.
    Keys,
    /// A right-click on the title bar, at this place in the window.
    Pointer(Point<Pixels>),
}

pub enum TabKind {
    Doc(Entity<Document>),
    /// A document of the last session that is not read yet.
    Later(Box<Later>),
    /// The Home page (`crate::home`), once in a window.
    Home,
    Settings,
}

pub struct Tab {
    pub kind: TabKind,
}

impl Tab {
    pub fn doc(&self) -> Option<&Entity<Document>> {
        match &self.kind {
            TabKind::Doc(d) => Some(d),
            TabKind::Later(_) | TabKind::Home | TabKind::Settings => None,
        }
    }

    pub fn later(&self) -> Option<&Later> {
        match &self.kind {
            TabKind::Later(later) => Some(later),
            _ => None,
        }
    }

    /// The document's id.
    fn id(&self, cx: &App) -> Option<u64> {
        self.doc().map(|d| d.read(cx).id).or_else(|| self.later().map(|later| later.entry.id))
    }

    /// The document's file.
    pub fn path(&self, cx: &App) -> Option<PathBuf> {
        self.doc().map_or_else(|| self.later().map(Later::path), |d| d.read(cx).path.clone())
    }
}

/// What a new window starts with.
pub enum WindowInit {
    Session(WindowSession),
    Files(Vec<OpenRequest>, Option<TextEncoding>),
    /// An empty untitled document (New window).
    Empty,
    /// The Home page: a start with nothing to open or bring back.
    Home,
    Settings,
}

/// A tab on its way to another place, as it is drawn beside the pointer.
#[derive(Clone)]
struct TabDrag {
    ix: usize,
    name: SharedString,
}

impl Render for TabDrag {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window, cx);
        div().framed(&p).bg(p.card_bg).py_1().px_3().text_color(p.text).text_sm().child(self.name.clone())
    }
}

/// What a tab shows of its document or page.
struct TabFace {
    name: SharedString,
    icon: L,
    unsaved: bool,
    path: Option<PathBuf>,
    /// Whether its preview is on, when it can have one.
    preview: Option<bool>,
}

impl Tab {
    fn face(&self, cx: &App) -> TabFace {
        let page = |name: &'static str, icon| TabFace { name: name.into(), icon, unsaved: false, path: None, preview: None };
        match &self.kind {
            TabKind::Home => page(t!("Home"), L::House),
            TabKind::Settings => page(t!("Settings"), L::Settings),
            TabKind::Later(later) => TabFace {
                name: later.title().into(),
                icon: doc_icon(&later.language()),
                unsaved: false,
                path: Some(later.path()),
                preview: None,
            },
            TabKind::Doc(doc) => {
                let doc = doc.read(cx);
                TabFace {
                    name: doc.title().into(),
                    icon: doc_icon(&doc.language),
                    unsaved: doc.dirty,
                    path: doc.path.clone(),
                    preview: doc.preview_kind().map(|_| doc.preview_on),
                }
            }
        }
    }
}

/// How the tabs of a window are shown, which depends on their number and its width.
struct TabsShown {
    /// What each is wide, or none when they are as wide as their names.
    width: Option<f32>,
    /// The close button is always there, not only under the pointer and on the active tab.
    always_close: bool,
    /// There is room for the Preview button.
    preview: bool,
    tips: bool,
}

/// The group of a tab's elements, which look different while the pointer is on the tab.
const TAB: &str = "tab";

/// A tab's close button. While there are unsaved changes a dot is in the place of its × (as in Notepad) until
/// the pointer comes to the tab.
fn close_button(
    ix: usize,
    active: bool,
    unsaved: bool,
    always: bool,
    p: &Palette,
    cx: &mut Context<Workspace>,
) -> impl IntoElement + use<> {
    let sign = |d: Div| d.absolute().inset_0().centred();
    let cross = Icon::new(L::X).size(px(12.));
    let signs = if unsaved {
        let dot = div().rounded_full().size(px(8.)).bg(p.text_secondary);
        vec![
            sign(div()).group_hover(TAB, |look| look.invisible()).child(dot),
            sign(div()).invisible().group_hover(TAB, |look| look.visible()).child(cross),
        ]
    } else {
        vec![sign(div()).child(cross)]
    };
    tab_button(("tab-close", ix), t!("Close tab"), p)
        .when_some(crate::ctx_menu::hint("CloseTab", cx).filter(|_| active), |d, keys| d.aria_keyshortcuts(keys))
        .when(!(always || active || unsaved), |d| d.absolute().right_1().invisible())
        .child(div().relative().size(px(12.)).children(signs))
        .on_press(cx, move |this, window, cx| {
            cx.stop_propagation();
            this.close_tab(ix, window, cx);
        })
}

/// One of the small buttons on a tab, which keeps its press from the tab. It is seen whenever the pointer is on the
/// tab.
fn tab_button(id: impl Into<ElementId>, name: &'static str, p: &Palette) -> Stateful<Div> {
    square(id, name, 22.)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .hover(|look| look.bg(p.pressed))
        .group_hover(TAB, |look| look.visible())
}

/// The narrowest tab: of equally wide ones, which still show the start of their names, and of one as wide as its
/// name.
const TAB_MIN_W: f32 = 100.;
const TAB_NAMED_MIN_W: f32 = 72.;
const TAB_MAX_W: f32 = 220.;
/// Icon, gaps, close button, paddings of a tab (for "tabs as wide as their names").
const TAB_CHROME_W: f32 = 12. + 14. + 8. + 8. + 22. + 4. + 2.;
/// The Preview button and its gap, on a tab whose document can have a preview.
const TAB_PREVIEW_W: f32 = 22. + 8.;
/// A tab this wide shows its close button all the time. On a narrower one the button has no room of its own until
/// it is seen: while the pointer is on the tab, on the active tab, and as the dot of unsaved changes.
const TAB_ROOMY_W: f32 = 130.;
/// A tab's height and the gap under it while the menu bar is there (see `tab_strip`); the app's icon
/// beside the tabs has the same, to be level with them.
const TAB_H: f32 = 28.;
const TAB_GAP: f32 = 2.;
/// The line gpui-component's title bar keeps under itself (transparent here; none without the menu bar).
const TITLEBAR_LINE: f32 = 1.;
/// The line between the document and the bar above it, drawn on the document's side.
const DIVIDER: f32 = 1.;
/// In the title bar's corner is the menu button (a square as tall as a tab), or the app's icon in the
/// same position while the menu bar is on, with `LEAD_GAP` free on each side: up to the window's edge
/// and up to the first tab. The tabs' own row starts `TABS_PAD` before its first tab, so the corner's
/// place is that much narrower.
const APP_ICON_SIZE: f32 = 18.;
const LEAD_GAP: f32 = 9.;
const TITLEBAR_LEAD: f32 = TAB_H + 2. * LEAD_GAP - TABS_PAD;
const TABS_PAD: f32 = 4.;
/// Between two tabs.
const TABS_SPACE: f32 = 4.;
/// How far right of its picture's middle the logo's sheet has to go to be in the middle itself: in
/// the 1024 px file it spans 72 to 864.
const APP_ICON_SHIFT: f32 = (512. - (72. + 864.) / 2.) / 1024.;
/// Elsewhere than on Windows the window's own menu opens this long after a press on the app's icon,
/// unless a second press makes it a double-click: most come sooner, and the wait is hardly seen.
const ICON_MENU_DELAY: Duration = Duration::from_millis(250);
/// Each of the window buttons (minimise, maximise, close) that gpui-component's title bar draws.
const WINDOW_BUTTON_W: f32 = 45.;
/// Room for the three on Windows, and beside them some of the bar to drag the window by when the
/// tabs fill the rest.
const CAPTION_BUTTONS_W: f32 = 3. * WINDOW_BUTTON_W + 48.;
/// The same on Linux. The desktop's button layout decides how many there are and on which side, so
/// the room for all three is kept.
const LINUX_CAPTION_BUTTONS_W: f32 = 3. * WINDOW_BUTTON_W + 8.;

/// The app icon's size in screen pixels: whole, and odd or even as a tab's height is, so that it
/// can be exactly in the middle of the tab's height.
fn app_icon_pixels(scale: f32) -> u32 {
    let (icon, tab) = ((APP_ICON_SIZE * scale).round() as u32, (TAB_H * scale).round() as u32);
    icon + (icon + tab) % 2
}

/// The title bar's height and the gap under its tabs. With the menu bar under them the tabs hang near
/// the bar's bottom, 10 px from the window's edge, or 3 px in the compact tab strip. Without it the editor
/// starts there, with the divider's 1 px on top, so the gap under the tabs is made 1 px less than the
/// one above them (with the divider they are even), and the tabs stay in place. In whole screen pixels,
/// so that this looks the same at any scale.
fn tab_strip(compact: bool, menu_bar: bool, scale: f32) -> (f32, f32) {
    let h = if compact { theme::TITLEBAR_H_COMPACT } else { theme::TITLEBAR_H };
    if menu_bar {
        return (h, TAB_GAP);
    }
    let whole = |v: f32| (v * scale).round() / scale;
    let above = h - TITLEBAR_LINE - TAB_GAP - TAB_H;
    let below = whole(above - DIVIDER);
    (whole(above) + TAB_H + below, below)
}

/// The window's width inside its frame, less the room its caption buttons need. On Linux the window
/// draws its own title bar (with its buttons) only when it decorates itself; under the window
/// manager's title bar there are none, and a self-decorated window's shadow takes part of the width.
fn title_strip_w(window: &Window) -> f32 {
    let width = f32::from(window.viewport_size().width);
    if cfg!(windows) {
        return width - CAPTION_BUTTONS_W;
    }
    match window.window_decorations() {
        gpui::Decorations::Server => width,
        gpui::Decorations::Client { .. } => {
            let pad = gpui_kit::component::window_paddings(window);
            width - f32::from(pad.left + pad.right) - LINUX_CAPTION_BUTTONS_W
        }
    }
}

pub struct Workspace {
    pub tabs: Vec<Tab>,
    pub active: usize,
    focus: FocusHandle,
    tab_scroll: ScrollHandle,
    tab_scrolled_to: Option<usize>,
    /// The tab that the pointer is on.
    tab_under_pointer: Option<usize>,
    /// The title bar's width for the icon and the tabs (see `title_strip_w`), from the last frame.
    pub title_w: f32,
    pub settings_scroll: ScrollHandle,
    pub home: crate::home::Home,
    /// Settings is open in its pop-up over the window (`settings_view::AS_POPUP`).
    settings_open: bool,
    /// The pop-up's focus, which keeps the keyboard out of the editor under it.
    settings_focus: FocusHandle,
    pub palette_view: Option<Entity<crate::palette::Palette>>,
    /// The print dialog, over the window while it is open.
    pub print_view: Option<Entity<crate::print_dialog::PrintDialog>>,
    /// Find and replace (one bar per window, it follows the active tab).
    pub find: Entity<crate::find_bar::FindBar>,
    /// The zoom slider of the status bar (it follows the zoom however it is changed).
    pub zoom_slider: Entity<SliderState>,
    /// The menu bar's open menu (File, Edit, View: 0, 1, 2); see `menus::set_menu`.
    pub menu_open: Option<usize>,
    /// Bumped by every `menus::set_menu`: a menu built for an older request is not shown.
    pub menu_gen: u64,
    /// Where the menu bar's buttons are (a menu drops from under its button).
    pub menu_anchors: std::rc::Rc<std::cell::Cell<[Bounds<Pixels>; crate::menus::APP_MENU + 1]>>,
    /// Where the title bar's corner is, with the app's icon or the menu button: the window's own menu
    /// drops from under it.
    corner: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    /// The window's own menu on its way, dropped when a double-click on the icon closes the window.
    window_menu: Option<Task<()>>,
    /// Where the status bar's lists are (indentation, language, line ending, encoding).
    pub status_anchors: std::rc::Rc<std::cell::Cell<[Bounds<Pixels>; 6]>>,
    /// The open menu (`ctx_menu`): the editor's right-click menu or one of the menu bar's.
    context_menu: Option<Entity<crate::ctx_menu::ContextMenu>>,
    context_menu_dismiss: Option<Subscription>,
    /// The last time each document was checked for outside changes.
    disk_prompt_open: bool,
    /// Files being read to open as tabs (`open_file`), with their tabs' ids. They are in the
    /// session meanwhile: a file opened just before the window closes (rustypad launched with it,
    /// then the window closed at once) comes back with the others instead of being dropped.
    opening: Vec<(u64, PathBuf)>,
    _subs: Vec<Subscription>,
}

/// A file to open as a tab: where to put the cursor (line, column) and the encoding, if asked for.
pub struct OpenFile {
    pub path: PathBuf,
    pub at: Option<(u32, u32)>,
    pub enc: Option<TextEncoding>,
}

impl OpenFile {
    pub fn new(path: PathBuf) -> Self {
        Self { path, at: None, enc: None }
    }

    /// A file named on the command line, or sent by another launch.
    pub fn asked(req: OpenRequest, enc: Option<TextEncoding>) -> Self {
        Self { path: PathBuf::from(&req.path), at: req.line.map(|l| (l, req.column.unwrap_or(1))), enc }
    }
}

/// Files opened together (one command line, drop or Open dialog). Each is read on its own, so a
/// slow one holds back no other, and they arrive in any order: this keeps the order asked for.
#[derive(Default)]
struct Batch {
    /// The files' tab ids, in the order asked for.
    ids: Vec<u64>,
    /// The file that took the place of an empty untitled tab.
    took_empty: Option<u64>,
    /// A file that was open already was gone to after this many of `ids`: the ones before it do
    /// not take the focus from it.
    went_to: usize,
}

impl Batch {
    fn order(&self, id: u64) -> usize {
        self.ids.iter().position(|i| *i == id).unwrap_or(self.ids.len())
    }

    /// Where the tab of `id` goes among `tabs` (their ids): after the nearest file before it, else
    /// before the nearest one after it. `None` when no other file of the batch has a tab yet.
    fn place(&self, id: u64, tabs: &[Option<u64>]) -> Option<usize> {
        let tab = |i: &u64| tabs.iter().position(|t| *t == Some(*i));
        let n = self.order(id);
        let before = self.ids[..n].iter().rev().find_map(tab).map(|ix| ix + 1);
        before.or_else(|| self.ids.iter().skip(n + 1).find_map(tab))
    }

    /// Whether the tab of `id` is shown when it arrives, with `active` the tab shown now. The last
    /// file asked for ends up in front; without `focus` (Settings: new tabs open behind), only the
    /// first one does, when it takes the place of an empty tab.
    fn shows(&self, id: u64, tabs: &[Option<u64>], active: Option<u64>, focus: bool) -> bool {
        let n = self.order(id);
        if focus {
            n >= self.went_to && !self.ids.iter().skip(n + 1).any(|i| tabs.contains(&Some(*i)))
        } else {
            self.took_empty.is_some_and(|first| active == Some(first) && n < self.order(first))
        }
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Workspace {
    pub fn new(init: WindowInit, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let zoom = crate::settings::get(cx).zoom;
        let zoom_slider = cx.new(|_| {
            SliderState::new()
                .min(rp_core::settings::ZOOM_MIN as f32)
                .max(rp_core::settings::ZOOM_MAX as f32)
                // Notepad's zoom steps
                .step(10.)
                .default_value(zoom as f32)
        });
        let subs = vec![
            cx.observe_window_activation(window, |this, window, cx| this.on_activation(window, cx)),
            cx.observe_window_appearance(window, |_, window, cx| crate::theme::apply(window, cx)),
            cx.subscribe_in(&zoom_slider, window, |this, _, ev: &SliderEvent, window, cx| {
                if let SliderEvent::Change(v) = ev {
                    this.set_zoom(v.start().round() as u16, window, cx);
                }
            }),
        ];
        let mut this = Self {
            tabs: Vec::new(),
            active: 0,
            focus: cx.focus_handle(),
            tab_scroll: ScrollHandle::new(),
            tab_scrolled_to: None,
            tab_under_pointer: None,
            title_w: 1000.,
            settings_scroll: ScrollHandle::new(),
            home: Default::default(),
            settings_open: false,
            settings_focus: cx.focus_handle(),
            palette_view: None,
            print_view: None,
            find: cx.new(|cx| crate::find_bar::FindBar::new(window, cx)),
            zoom_slider,
            menu_open: None,
            menu_gen: 0,
            menu_anchors: Default::default(),
            corner: Default::default(),
            window_menu: None,
            status_anchors: Default::default(),
            context_menu: None,
            context_menu_dismiss: None,
            disk_prompt_open: false,
            opening: Vec::new(),
            _subs: subs,
        };
        let document = matches!(init, WindowInit::Files(..) | WindowInit::Empty);
        match init {
            WindowInit::Session(ws) => this.restore(ws, window, cx),
            WindowInit::Files(files, enc) => {
                this.open_files(files.into_iter().map(|f| OpenFile::asked(f, enc)), window, cx);
            }
            WindowInit::Settings => this.open_settings(window, cx),
            WindowInit::Empty | WindowInit::Home => {}
        }
        if this.tabs.is_empty() {
            // (files still being read take the empty document's place)
            if document { this.new_tab(window, cx) } else { this.open_home(window, cx) }
        }
        this
    }

    // ------------------------------------------------------------ tabs

    pub fn active_doc(&self) -> Option<&Entity<Document>> {
        self.tabs.get(self.active).and_then(Tab::doc)
    }

    pub fn untitled_numbers(&self, cx: &App) -> Vec<u32> {
        self.tabs.iter().filter_map(Tab::doc).map(|d| d.read(cx)).filter(|d| d.is_untitled()).map(|d| d.untitled.max(1)).collect()
    }

    pub fn make_doc(&mut self, id: u64, untitled: u32, window: &mut Window, cx: &mut Context<Self>) -> Entity<Document> {
        let doc = cx.new(|cx| Document::new(id, untitled, window, cx));
        let sub = cx.subscribe_in(&doc, window, |this, doc, ev: &DocEvent, window, cx| this.on_doc_event(doc, ev, window, cx));
        self._subs.push(sub);
        doc
    }

    pub fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = crate::app::take_id(cx);
        let n = crate::app::next_untitled(cx.entity_id(), self.untitled_numbers(cx), cx);
        let doc = self.make_doc(id, n, window, cx);
        self.insert_tab(Tab { kind: TabKind::Doc(doc) }, true, window, cx);
    }

    fn insert_tab(&mut self, tab: Tab, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        let at = if self.tabs.is_empty() { 0 } else { self.active + 1 };
        self.insert_tab_at(at, tab, focus, window, cx);
    }

    pub fn insert_tab_at(&mut self, at: usize, tab: Tab, focus: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.insert(at.min(self.tabs.len()), tab);
        if focus || self.tabs.len() == 1 {
            self.activate(at.min(self.tabs.len() - 1), window, cx);
        } else if at <= self.active {
            self.active += 1;
        }
        crate::app::session_dirty(cx);
        cx.notify();
    }

    pub fn activate(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() {
            return;
        }
        self.leave_menu(cx);
        let changed = ix != self.active;
        // Auto Save "on focus change": switching tabs takes the focus from the editor
        if changed && let Some(d) = self.active_doc().cloned() {
            self.maybe_autosave(&d, Trigger::EditorBlurred, window, cx);
        }
        self.active = ix;
        self.read_later(ix, window, cx);
        self.focus_active(window, cx);
        let doc = self.active_doc().cloned();
        self.find.update(cx, |f, cx| f.retarget(doc.as_ref(), window, cx));
        if let Some(d) = self.active_doc().cloned() {
            self.check_disk(&d, window, cx);
        }
        self.look_at_recent_files(cx);
        self.update_title(window, cx);
        crate::app::session_dirty(cx);
        cx.notify();
    }

    /// Something is open over the window that has the keyboard, so the shortcuts of the commands do
    /// not work (`actions::bind_keys`). What the command palette or a menu runs is no shortcut and works.
    fn covered(&self) -> bool {
        self.settings_open || self.print_view.is_some() || self.palette_view.is_some() || self.context_menu.is_some()
    }

    pub fn focus_active(&self, window: &mut Window, cx: &mut App) {
        // (a file can be opened from outside while the print dialog or the command palette is open)
        let over = self.palette_view.as_ref().map(|v| v.focus_handle(cx)).or_else(|| self.print_view.as_ref().map(|v| v.focus_handle(cx)));
        if let Some(over) = over {
            window.focus(&over, cx);
            return;
        }
        // the keyboard stays in the Settings pop-up while it is open (tabs can change under it)
        if self.settings_open {
            window.focus(&self.settings_focus, cx);
            return;
        }
        match self.tabs.get(self.active).map(|t| &t.kind) {
            Some(TabKind::Doc(d)) => {
                let ed = d.read(cx).editor.clone();
                ed.update(cx, |e, cx| e.focus(window, cx));
            }
            _ => window.focus(&self.focus, cx),
        }
    }

    /// The Home page: its tab, or a new one.
    pub fn open_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.tabs.iter().position(|t| matches!(t.kind, TabKind::Home)) {
            Some(ix) => self.activate(ix, window, cx),
            None => self.insert_tab(Tab { kind: TabKind::Home }, true, window, cx),
        }
    }

    pub fn on_home(&self) -> bool {
        matches!(self.tabs.get(self.active).map(|t| &t.kind), Some(TabKind::Home))
    }

    /// The keyboard to the window itself, for a control on the Home page that goes away as it is pressed.
    pub fn focus_window(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_menu(cx);
        if crate::settings_view::AS_POPUP {
            self.settings_open = true;
            self.focus_active(window, cx);
            cx.notify();
            return;
        }
        if let Some(ix) = self.tabs.iter().position(|t| matches!(t.kind, TabKind::Settings)) {
            self.activate(ix, window, cx);
            return;
        }
        self.insert_tab(Tab { kind: TabKind::Settings }, true, window, cx);
    }

    /// Closes the Settings pop-up, the keyboard going back to the active tab.
    pub fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_open = false;
        self.focus_active(window, cx);
        cx.notify();
    }

    /// Closes a tab, asking about unsaved changes first.
    pub fn close_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let doc = self.tabs.get(ix).and_then(Tab::doc).cloned();
        if let Some(doc) = &doc
            && let Some(saving) = doc.read(cx).saving()
        {
            let doc = doc.clone();
            let closing = cx.spawn_in(window, async move |this, cx| {
                let _ = saving.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    if let Some(ix) = this.tabs.iter().position(|tab| tab.doc() == Some(&doc)) {
                        this.close_tab(ix, window, cx);
                    }
                });
            });
            return closing.detach();
        }
        if let Some(doc) = doc.filter(|doc| doc.read(cx).dirty) {
            // (one question at a time)
            if !crate::question::is_open(window, cx) {
                self.ask_then_close(doc, window, cx);
            }
            return;
        }
        self.remove_tab(ix, window, cx);
    }

    /// Asks about a document's unsaved changes, and closes its tab unless the answer is Cancel.
    fn ask_then_close(&mut self, doc: Entity<Document>, window: &mut Window, cx: &mut Context<Self>) {
        let question = crate::i18n::tf("Do you want to save changes to {name}?", &[("name", &doc.read(cx).title())]);
        let answer = ask_save(question, window, cx);
        let closing = cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await.unwrap_or(CANCEL);
            let _ = this.update_in(cx, |this, window, cx| {
                // (its tab may have another place by now)
                let ix = this.tabs.iter().position(|tab| tab.doc() == Some(&doc));
                match (answer, ix) {
                    (SAVE, Some(_)) => {
                        let saved = this.save_doc(&doc, false, window, cx);
                        cx.spawn_in(window, async move |this, cx| {
                            if saved.await != Saved::Done {
                                return;
                            }
                            let _ = this.update_in(cx, |this, window, cx| {
                                // (text typed while the system's Save as dialog was open is not in the file)
                                let ix = this.tabs.iter().position(|tab| tab.doc() == Some(&doc));
                                if let Some(ix) = ix.filter(|_| !doc.read(cx).dirty) {
                                    this.remove_tab(ix, window, cx);
                                }
                            });
                        })
                        .detach();
                    }
                    (DROP, Some(ix)) => this.remove_tab(ix, window, cx),
                    _ => {}
                }
            });
        });
        closing.detach();
    }

    /// Removes a tab without asking (its unsaved text is dropped).
    fn remove_tab(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if ix >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(ix);
        if let Some(doc) = tab.doc() {
            let d = doc.read(cx);
            let entry = d.session_entry(cx);
            if let Some(store) = Backups::default_store() {
                store.remove(d.id, Turn::next());
            }
            // only files can be reopened (the text of an untitled tab is gone)
            if entry.path.is_some() {
                crate::app::state(cx).note_closed(TabSession { dirty: false, ..entry });
            }
        }
        if let TabKind::Later(later) = tab.kind {
            crate::app::state(cx).note_closed(later.entry);
        }
        if self.tabs.is_empty() {
            // Notepad: closing the last tab closes the window
            crate::app::session_dirty(cx);
            self.close_window_now(window, cx);
            return;
        }
        if self.active >= self.tabs.len() || (ix < self.active) {
            self.active = self.active.saturating_sub(1).min(self.tabs.len() - 1);
        }
        self.activate(self.active, window, cx);
    }

    pub fn close_others(&mut self, keep: usize, window: &mut Window, cx: &mut Context<Self>) {
        for ix in (0..self.tabs.len()).rev() {
            if ix != keep && !self.tabs[ix].doc().is_some_and(|d| d.read(cx).dirty) {
                self.remove_tab(ix, window, cx);
            }
        }
    }

    pub fn close_to_right(&mut self, from: usize, window: &mut Window, cx: &mut Context<Self>) {
        for ix in (from + 1..self.tabs.len()).rev() {
            if !self.tabs[ix].doc().is_some_and(|d| d.read(cx).dirty) {
                self.remove_tab(ix, window, cx);
            }
        }
    }

    fn move_tab(&mut self, from: usize, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        // (its tab, or that place, may be gone since the drag began)
        if from == to || from.max(to) >= self.tabs.len() {
            return;
        }
        // those between the two places each go one place towards the one it came from
        if from < to {
            self.tabs[from..=to].rotate_left(1);
        } else {
            self.tabs[to..=from].rotate_right(1);
        }
        self.activate(to, window, cx);
    }

    pub fn reopen_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = crate::app::state(cx).closed.pop() else {
            return;
        };
        let Some(path) = entry.path.clone() else {
            return;
        };
        self.open_path(PathBuf::from(path), window, cx);
    }

    fn update_title(&self, window: &mut Window, cx: &App) {
        let title = match self.tabs.get(self.active).map(|t| &t.kind) {
            Some(TabKind::Doc(d)) => {
                let d = d.read(cx);
                format!("{}{} - rustypad", if d.dirty { "*" } else { "" }, d.title())
            }
            Some(TabKind::Later(later)) => format!("{} - rustypad", later.title()),
            Some(TabKind::Home) => format!("{} - rustypad", t!("Home")),
            Some(TabKind::Settings) => format!("{} - rustypad", t!("Settings")),
            None => "rustypad".into(),
        };
        window.set_window_title(&title);
    }

    // ------------------------------------------------------------ opening files

    pub fn open_path(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_files([OpenFile::new(path)], window, cx);
    }

    /// Opens files asked for together (the command line, rustyfiles, a drop, the Open dialog): their
    /// tabs are in the order given, whichever is read first.
    pub fn open_files(&mut self, files: impl IntoIterator<Item = OpenFile>, window: &mut Window, cx: &mut Context<Self>) {
        let batch = Rc::new(RefCell::new(Batch::default()));
        for f in files {
            self.open_file(f, &batch, window, cx);
        }
    }

    pub fn tab_of(&self, real_path: &std::path::Path, cx: &App) -> Option<usize> {
        self.tabs.iter().position(|t| t.doc().is_some_and(|d| d.read(cx).real_path.as_deref() == Some(real_path)))
    }

    fn go_to_open(&mut self, ix: usize, at: Option<(u32, u32)>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(at) = at {
            self.go_to_later(ix, at);
        }
        self.activate(ix, window, cx);
        if let (Some((l, c)), Some(d)) = (at, self.active_doc().cloned()) {
            d.update(cx, |d, cx| d.go_to(l, c, window, cx));
        }
    }

    fn open_file(&mut self, file: OpenFile, batch: &Rc<RefCell<Batch>>, window: &mut Window, cx: &mut Context<Self>) {
        let OpenFile { path, at, enc } = file;
        let path = std::path::absolute(&path).unwrap_or(path);
        // already open in this window: go there
        if let Some(ix) = self.tabs.iter().position(|t| t.path(cx).as_deref() == Some(path.as_path())) {
            self.go_to_open(ix, at, window, cx);
            let mut b = batch.borrow_mut();
            b.went_to = b.ids.len();
            return;
        }
        // a missing file opens as a new document that will be saved there (as Notepad offers)
        if !path.exists() {
            let id = crate::app::take_id(cx);
            batch.borrow_mut().ids.push(id);
            let doc = self.make_doc(id, 0, window, cx);
            doc.update(cx, |d, cx| {
                d.path = Some(path.clone());
                d.detect_language(cx);
            });
            self.replace_or_insert(doc, batch, window, cx);
            return;
        }
        // already being read (launched twice at once): one tab
        if self.opening.iter().any(|(_, p)| *p == path) {
            return;
        }
        let id = crate::app::take_id(cx);
        batch.borrow_mut().ids.push(id);
        self.opening.push((id, path.clone()));
        let read_path = path.clone();
        let batch = batch.clone();
        cx.spawn_in(window, async move |this, cx| {
            let loaded = cx.background_spawn(async move { document::read_file(&read_path, enc) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.opening.retain(|(i, _)| *i != id);
                this.opened(id, OpenFile { path, at, enc }, &batch, loaded, window, cx);
            });
        })
        .detach();
    }

    /// A file read by `open_file`: its tab, or why it could not be opened.
    fn opened(
        &mut self,
        id: u64,
        file: OpenFile,
        batch: &Rc<RefCell<Batch>>,
        loaded: Result<document::Loaded, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let OpenFile { path, at, .. } = file;
        match loaded {
            Ok(loaded) => {
                // the same file by another name: its tab
                if let Some(ix) = loaded.real_path.as_ref().and_then(|real| self.tab_of(real, cx)) {
                    let ids: Vec<Option<u64>> = self.tabs.iter().map(|t| t.id(cx)).collect();
                    let mut batch = batch.borrow_mut();
                    if batch.shows(id, &ids, None, true) {
                        batch.went_to = batch.order(id) + 1;
                        drop(batch);
                        self.go_to_open(ix, at, window, cx);
                    }
                    return;
                }
                let doc = self.make_doc(id, 0, window, cx);
                doc.update(cx, |d, cx| {
                    d.load(path.clone(), loaded, window, cx);
                    if let Some((l, c)) = at {
                        d.go_to(l, c, window, cx);
                    }
                });
                crate::settings::update_quiet(cx, |s| s.note_recent(&path.display().to_string(), rp_core::recent::now()));
                if let Some(line) = doc.read(cx).first_damaged_line() {
                    let (line, name) = (line.to_string(), doc.read(cx).title());
                    let words = crate::i18n::tf(
                        "Line {line} of {name} has bytes that are not text. They are shown as �.",
                        &[("line", &line), ("name", &name)],
                    );
                    notice(NotificationType::Warning, words, window, cx);
                }
                self.replace_or_insert(doc, batch, window, cx);
            }
            Err(e) => self.error(
                &crate::i18n::tf("Couldn't open {name}: {error}", &[("name", &path.display().to_string()), ("error", &e)]),
                window,
                cx,
            ),
        }
    }

    /// A file opened into a window whose only tab is an empty untitled one takes its place. Files
    /// opened together (`batch`) stand next to each other, in the order asked for.
    fn replace_or_insert(&mut self, doc: Entity<Document>, batch: &Rc<RefCell<Batch>>, window: &mut Window, cx: &mut Context<Self>) {
        let focus = crate::settings::get(cx).focus_new_tab;
        let id = doc.read(cx).id;
        let ids: Vec<Option<u64>> = self.tabs.iter().map(|t| t.id(cx)).collect();
        let mut batch = batch.borrow_mut();
        if let Some(at) = batch.place(id, &ids) {
            let show = batch.shows(id, &ids, ids.get(self.active).copied().flatten(), focus);
            if show && !focus {
                batch.took_empty = Some(id);
            }
            self.insert_tab_at(at, Tab { kind: TabKind::Doc(doc) }, show, window, cx);
            return;
        }
        if let Some(Tab { kind: TabKind::Doc(cur) }) = self.tabs.get(self.active)
            && cur.read(cx).is_pristine(cx)
        {
            batch.took_empty = Some(id);
            self.tabs[self.active] = Tab { kind: TabKind::Doc(doc) };
            self.activate(self.active, window, cx);
            return;
        }
        let show = focus && batch.shows(id, &ids, None, true);
        self.insert_tab(Tab { kind: TabKind::Doc(doc) }, show, window, cx);
    }

    fn open_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.open_files(paths.into_iter().map(OpenFile::new), window, cx);
            });
        })
        .detach();
    }

    fn restore(&mut self, ws: WindowSession, window: &mut Window, cx: &mut Context<Self>) {
        let store = Backups::default_store();
        let files = ws.tabs.iter().filter(|tab| !tab.dirty).filter_map(|tab| tab.path.as_ref()).map(PathBuf::from);
        let gone = rp_core::paths::gone(files.collect(), Duration::from_millis(50));
        for tab in &ws.tabs {
            if tab.home {
                self.tabs.push(Tab { kind: TabKind::Home });
                continue;
            }
            if let Some(path) = tab.path.as_ref().filter(|_| !tab.dirty) {
                if !gone.contains(std::path::Path::new(path)) {
                    self.tabs.push(Tab { kind: TabKind::Later(Box::new(Later::new(tab.clone()))) });
                }
                continue;
            }
            let file = tab.path.as_ref().and_then(|p| document::read_file(std::path::Path::new(p), Document::encoding_to_read(tab)).ok());
            let backup = if tab.dirty || tab.path.is_none() { store.as_ref().and_then(|s| s.read(tab.id)) } else { None };
            // (without its unsaved text, and its file gone or out of reach)
            if tab.path.is_some() && file.is_none() && backup.is_none() {
                self.tabs.push(Tab { kind: TabKind::Later(Box::new(Later::new(tab.clone()))) });
                continue;
            }
            if tab.path.is_none() && backup.as_deref().is_none_or(str::is_empty) {
                continue;
            }
            let doc = self.make_doc(tab.id, tab.untitled, window, cx);
            doc.update(cx, |d, cx| d.restore(tab, file, backup, window, cx));
            self.tabs.push(Tab { kind: TabKind::Doc(doc) });
        }
        if !self.tabs.is_empty() {
            let ix = ws.active.min(self.tabs.len() - 1);
            self.activate(ix, window, cx);
        }
    }

    pub fn session(&self, cx: &App) -> WindowSession {
        let mut active = 0;
        let mut tabs = Vec::new();
        for (i, t) in self.tabs.iter().enumerate() {
            if let Some(d) = t.doc() {
                let d = d.read(cx);
                // an empty untitled tab is not worth bringing back
                if d.path.is_none() && !d.dirty {
                    continue;
                }
                if i == self.active {
                    active = tabs.len();
                }
                tabs.push(d.session_entry(cx));
            } else if let Some(later) = t.later() {
                if i == self.active {
                    active = tabs.len();
                }
                tabs.push(later.entry.clone());
            } else if matches!(t.kind, TabKind::Home) {
                if i == self.active {
                    active = tabs.len();
                }
                tabs.push(TabSession::home());
            }
        }
        // files still being read open from their paths next time
        for (id, path) in &self.opening {
            tabs.push(TabSession { id: *id, path: Some(path.display().to_string()), ..TabSession::default() });
        }
        WindowSession { tabs, active }
    }

    pub fn flush_backups(&mut self, cx: &mut Context<Self>) {
        for t in &self.tabs {
            if let Some(d) = t.doc() {
                d.update(cx, |d, cx| d.flush_backup(cx));
            }
        }
    }

    // ------------------------------------------------------------ saving

    /// Saves a document (Save As when it has no file or `save_as`), asking what has to be asked. Whoever
    /// closes a tab or window afterwards must wait for the task, and may only do it after `Saved::Done`.
    #[must_use = "a save that is not waited for must be detached"]
    pub fn save_doc(&mut self, doc: &Entity<Document>, save_as: bool, window: &mut Window, cx: &mut Context<Self>) -> Task<Saved> {
        if let Some(saving) = doc.read(cx).saving() {
            let doc = doc.clone();
            return cx.spawn_in(window, async move |this, cx| {
                let _ = saving.await;
                match this.update_in(cx, |this, window, cx| this.save_doc(&doc, save_as, window, cx)) {
                    Ok(saved) => saved.await,
                    Err(_) => Saved::Cancelled,
                }
            });
        }
        if save_as || doc.read(cx).path.is_none() {
            return self.save_doc_as(doc, window, cx);
        }
        // (looked at right before writing: with the window in front all along, nobody has noticed yet)
        if doc.read(cx).changed_on_disk() {
            return self.ask_then_replace(doc, window, cx);
        }
        self.ask_then_write(doc, None, window, cx)
    }

    /// Writes a document as `write_doc`, but asks first when that would lose something nobody has edited:
    /// bytes of the file that are no text, or characters that the encoding does not have.
    fn ask_then_write(
        &mut self,
        doc: &Entity<Document>,
        path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Saved> {
        let d = doc.read(cx);
        let name = d.title();
        // (another file is a copy: the bytes stay in the document's own)
        let over_itself = path.is_none() || path == d.path;
        if over_itself && d.save_damages_file() {
            let answer = crate::question::ask(
                crate::i18n::tf("{name} has bytes that are not text.", &[("name", &name)]),
                Some(t!("Saving writes other characters in their place, which can damage the file.").to_string()),
                [Answer::main(t!("Save as…")), Answer::plain(t!("Save anyway")), Answer::plain(t!("Cancel"))],
                window,
                cx,
            );
            let doc = doc.clone();
            return self.after_answer(answer, window, cx, move |this, answer, window, cx| match answer {
                0 => this.save_doc_as(&doc, window, cx),
                1 => {
                    doc.update(cx, |d, _| d.accept_damage());
                    this.ask_then_write(&doc, path, window, cx)
                }
                _ => Task::ready(Saved::Cancelled),
            });
        }
        if let Some(c) = d.unmappable(cx) {
            let (encoding, code) = (d.encoding.display_name(), format!("&#{};", c as u32));
            let answer = crate::question::ask(
                crate::i18n::tf("{name} has characters that {encoding} doesn't have.", &[("name", &name), ("encoding", &encoding)]),
                Some(crate::i18n::tf("They would be saved as codes: {char} as {code}.", &[("char", &c.to_string()), ("code", &code)])),
                [Answer::main(t!("Save as UTF-8")), Answer::plain(t!("Save anyway")), Answer::plain(t!("Cancel"))],
                window,
                cx,
            );
            let doc = doc.clone();
            return self.after_answer(answer, window, cx, move |this, answer, window, cx| {
                match answer {
                    0 => doc.update(cx, |d, cx| d.set_encoding(TextEncoding::Utf8, cx)),
                    1 => {}
                    _ => return Task::ready(Saved::Cancelled),
                }
                this.write_doc(&doc, path, window, cx)
            });
        }
        self.write_doc(doc, path, window, cx)
    }

    /// Goes on with a save after a question, with the number of the answer (`CANCEL` when there is none).
    fn after_answer(
        &mut self,
        answer: futures::channel::oneshot::Receiver<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, usize, &mut Window, &mut Context<Self>) -> Task<Saved> + 'static,
    ) -> Task<Saved> {
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await.unwrap_or(CANCEL);
            match this.update_in(cx, |this, window, cx| then(this, answer, window, cx)) {
                Ok(saved) => saved.await,
                Err(_) => Saved::Cancelled,
            }
        })
    }

    /// Writes a document to `path` (its own file when `None`), and shows an error when that fails.
    fn write_doc(&mut self, doc: &Entity<Document>, path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Task<Saved> {
        // (an Auto Save that began while a question or the Save as dialog was open)
        if let Some(saving) = doc.read(cx).saving() {
            let doc = doc.clone();
            return cx.spawn_in(window, async move |this, cx| {
                let _ = saving.await;
                match this.update_in(cx, |this, window, cx| this.write_doc(&doc, path, window, cx)) {
                    Ok(saved) => saved.await,
                    Err(_) => Saved::Cancelled,
                }
            });
        }
        let result = doc.update(cx, |d, cx| d.save_to(path, false, window, cx));
        cx.spawn_in(window, async move |this, cx| {
            result.await.unwrap_or_else(|e| {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.error(&crate::i18n::tf("Couldn't save: {error}", &[("error", &e)]), window, cx);
                });
                Saved::Failed
            })
        })
    }

    /// The saves that are going on in this window: a document may be closed, or asked about, only when they have
    /// ended.
    pub fn saves(&self, cx: &App) -> Vec<Saving> {
        self.tabs.iter().filter_map(Tab::doc).filter_map(|d| d.read(cx).saving()).collect()
    }

    /// The file has another program's content by now: asks before that is lost.
    fn ask_then_replace(&mut self, doc: &Entity<Document>, window: &mut Window, cx: &mut Context<Self>) -> Task<Saved> {
        // (saving under another name is the main answer: Enter must never throw changes away)
        let answer = crate::question::ask(
            crate::i18n::tf("{name} was changed by another program.", &[("name", &doc.read(cx).title())]),
            Some(t!("Do you want to replace those changes with yours?").to_string()),
            [Answer::main(t!("Save as…")), Answer::plain(t!("Replace")), Answer::plain(t!("Cancel"))],
            window,
            cx,
        );
        let doc = doc.clone();
        self.after_answer(answer, window, cx, move |this, answer, window, cx| match answer {
            0 => this.save_doc_as(&doc, window, cx),
            1 => this.ask_then_write(&doc, None, window, cx),
            _ => Task::ready(Saved::Cancelled),
        })
    }

    /// Asks for a name and saves the document there.
    fn save_doc_as(&mut self, doc: &Entity<Document>, window: &mut Window, cx: &mut Context<Self>) -> Task<Saved> {
        let (dir, name) = {
            let d = doc.read(cx);
            match &d.path {
                Some(p) => (p.parent().map(PathBuf::from), p.file_name().map(|n| n.to_string_lossy().to_string())),
                None => (None, Some(format!("{}.txt", d.title()))),
            }
        };
        let dir = dir.or_else(documents_dir).unwrap_or_else(|| PathBuf::from("."));
        let rx = cx.prompt_for_new_path(&dir, name.as_deref());
        let doc = doc.clone();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else { return Saved::Cancelled };
            match this.update_in(cx, |this, window, cx| this.ask_then_write(&doc, Some(path), window, cx)) {
                Ok(saved) => saved.await,
                Err(_) => Saved::Cancelled,
            }
        })
    }

    /// Saves these documents one after the other, so that there is one question or Save as dialog at a time.
    /// Cancel stops it, a file that cannot be written does not; the task tells whether all are saved.
    fn save_docs(&mut self, docs: Vec<Entity<Document>>, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        cx.spawn_in(window, async move |this, cx| {
            let mut all = true;
            for doc in docs {
                let Ok(saved) = this.update_in(cx, |this, window, cx| {
                    // (saved or closed while another one was asked about)
                    let waits = doc.read(cx).dirty && this.tabs.iter().any(|tab| tab.doc() == Some(&doc));
                    if waits { this.save_doc(&doc, false, window, cx) } else { Task::ready(Saved::Done) }
                }) else {
                    return false;
                };
                match saved.await {
                    Saved::Done => {}
                    Saved::Failed => all = false,
                    Saved::Cancelled => return false,
                }
            }
            all
        })
    }

    fn unsaved_docs(&self, cx: &App) -> Vec<Entity<Document>> {
        self.tabs.iter().filter_map(Tab::doc).filter(|d| d.read(cx).dirty).cloned().collect()
    }

    fn save_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let docs = self.unsaved_docs(cx);
        self.save_docs(docs, window, cx).detach();
    }

    // ------------------------------------------------------------ Auto Save and outside changes

    fn on_doc_event(&mut self, doc: &Entity<Document>, ev: &DocEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            DocEvent::Changed => {
                if let Some(words) = doc.update(cx, |d, _| d.save_notice()) {
                    notice(NotificationType::Warning, words, window, cx);
                }
                // (the highlights of the find bar follow the text)
                if self.find.read(cx).open {
                    self.find.update(cx, |f, cx| f.refresh(false, window, cx));
                }
                if autosave::uses_timer(crate::settings::get(cx).autosave) {
                    let delay = crate::settings::get(cx).autosave_delay_ms as u64;
                    let edited = doc.downgrade();
                    let wait = cx.spawn_in(window, async move |this, cx| {
                        cx.background_executor().timer(Duration::from_millis(delay)).await;
                        let _ = this.update_in(cx, |this, window, cx| {
                            if let Some(doc) = edited.upgrade() {
                                this.maybe_autosave(&doc, Trigger::DelayElapsed, window, cx);
                            }
                        });
                    });
                    // (in place of the wait after the edit before, which ends with it)
                    doc.update(cx, |d, _| d.autosave_wait = Some(wait));
                }
                crate::app::session_dirty(cx);
            }
            DocEvent::Meta => crate::app::session_dirty(cx),
            // (only the status bar shows it)
            DocEvent::Words => {
                cx.notify();
                return;
            }
            DocEvent::Blurred => {
                // (a blur that moves the focus to another window is handled by the activation observer)
                if window.is_window_active() {
                    self.maybe_autosave(doc, Trigger::EditorBlurred, window, cx);
                }
            }
        }
        self.update_title(window, cx);
        cx.notify();
    }

    fn maybe_autosave(&mut self, doc: &Entity<Document>, trigger: Trigger, window: &mut Window, cx: &mut Context<Self>) {
        let mode = crate::settings::get(cx).autosave;
        if !autosave::should_save(mode, trigger, doc.read(cx).autosave_state()) {
            return;
        }
        if let Some(saving) = doc.read(cx).saving() {
            let doc = doc.clone();
            let next = cx.spawn_in(window, async move |this, cx| {
                let _ = saving.await;
                let _ = this.update_in(cx, |this, window, cx| this.maybe_autosave(&doc, trigger, window, cx));
            });
            return next.detach();
        }
        // another program's content is never replaced unasked: asked about now if the document is in front,
        // else when its tab or window comes back
        if doc.read(cx).changed_on_disk() {
            if window.is_window_active() && self.active_doc() == Some(doc) {
                self.check_disk(doc, window, cx);
            }
            return;
        }
        // (nobody is there to answer a question: the file is left alone)
        if doc.read(cx).save_damages_file() || doc.read(cx).unmappable(cx).is_some() {
            if !doc.update(cx, |d, _| std::mem::replace(&mut d.autosave_notice_given, true)) {
                let words = crate::i18n::tf(
                    "Auto Save left {name} alone, as some of its characters would be lost. Save it yourself to choose what happens.",
                    &[("name", &doc.read(cx).title())],
                );
                notice(NotificationType::Warning, words, window, cx);
            }
            return;
        }
        let typing = trigger == Trigger::DelayElapsed;
        let result = doc.update(cx, |d, cx| d.save_to(None, typing, window, cx));
        let doc = doc.clone();
        cx.spawn_in(window, async move |_, cx| {
            let Err(e) = result.await else { return };
            log::warn!("auto save: {e}");
            let _ = cx.update(|window, cx| {
                // (tried again after the next edit, but said once)
                if !doc.update(cx, |d, _| std::mem::replace(&mut d.autosave_notice_given, true)) {
                    let name = doc.read(cx).title();
                    let words = crate::i18n::tf("Auto Save couldn't save {name}: {error}", &[("name", &name), ("error", &e)]);
                    notice(NotificationType::Warning, words, window, cx);
                }
            });
        })
        .detach();
    }

    fn on_activation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.is_window_active() {
            crate::settings::look(cx);
            if let Some(d) = self.active_doc().cloned() {
                self.check_disk(&d, window, cx);
            }
            // (its drive may be back)
            if self.active_later().is_some() {
                self.activate(self.active, window, cx);
            }
            self.look_at_recent_files(cx);
        } else {
            let docs: Vec<_> = self.tabs.iter().filter_map(Tab::doc).cloned().collect();
            for d in docs {
                self.maybe_autosave(&d, Trigger::WindowDeactivated, window, cx);
            }
            crate::app::session_dirty(cx);
        }
    }

    /// The file changed on disk: reload it, or ask when there are unsaved changes here.
    fn check_disk(&mut self, doc: &Entity<Document>, window: &mut Window, cx: &mut Context<Self>) {
        // (asked again the next time the window or the tab comes back, once no other question is open)
        if self.disk_prompt_open || crate::question::is_open(window, cx) {
            return;
        }
        let ask = doc.update(cx, |d, cx| d.check_disk(window, cx));
        if !ask {
            return;
        }
        self.disk_prompt_open = true;
        let title = doc.read(cx).title();
        // keeping the text is the main answer: Enter must never throw changes away
        let answer = crate::question::ask(
            crate::i18n::tf("{name} was changed by another program.", &[("name", &title)]),
            Some(t!("Do you want to reload it and lose your changes here?").to_string()),
            [Answer::main(t!("Keep my changes")), Answer::plain(t!("Reload"))],
            window,
            cx,
        );
        let doc = doc.clone();
        cx.spawn_in(window, async move |this, cx| {
            let reload = answer.await == Ok(1);
            let _ = this.update_in(cx, |this, window, cx| {
                this.disk_prompt_open = false;
                if reload && let Err(e) = doc.update(cx, |d, cx| d.reload(None, window, cx)) {
                    this.error(&e, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ------------------------------------------------------------ closing the window

    /// The window's close button: with recovery on, the last window closes at once (everything
    /// comes back next time); otherwise unsaved documents are asked about first.
    ///
    /// It does not save the session itself: that updates every workspace, this one included,
    /// and GPUI panics when an entity is updated again from inside its own update. A caller that
    /// gets `true` saves it once this update has returned (`app::window_closing`).
    pub fn should_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let saves = self.saves(cx);
        if !saves.is_empty() {
            let closing = cx.spawn_in(window, async move |this, cx| {
                futures::future::join_all(saves).await;
                let _ = this.update_in(cx, |this, window, cx| this.close_window(window, cx));
            });
            closing.detach();
            return false;
        }
        let recover = crate::settings::get(cx).recover_unsaved;
        // (counted as `app::window_closing` counts, windows still on their way included: a window
        // that closes unasked must be the one whose tabs that saves as the session)
        let last = crate::app::window_count(cx) <= 1;
        let dirty = self.unsaved_docs(cx);
        if (recover && last) || dirty.is_empty() {
            return true;
        }
        // (the window's question is still open: the close button was pressed again)
        if crate::question::is_open(window, cx) {
            return false;
        }
        let msg = if dirty.len() == 1 {
            crate::i18n::tf("Do you want to save changes to {name}?", &[("name", &dirty[0].read(cx).title())])
        } else {
            crate::i18n::tf("Do you want to save changes to {count} documents?", &[("count", &dirty.len().to_string())])
        };
        let answer = ask_save(msg, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await.unwrap_or(CANCEL);
            let _ = this.update_in(cx, |this, window, cx| match answer {
                SAVE => {
                    let saved = this.save_docs(dirty, window, cx);
                    cx.spawn_in(window, async move |this, cx| {
                        // (one that is not saved keeps the window open, with its text)
                        if saved.await {
                            let _ = this.update_in(cx, |this, window, cx| this.close_window(window, cx));
                        }
                    })
                    .detach();
                }
                DROP => this.discard_and_close(window, cx),
                _ => {}
            });
        })
        .detach();
        false
    }

    fn discard_and_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(store) = Backups::default_store() {
            for t in &self.tabs {
                if let Some(d) = t.doc() {
                    store.remove(d.read(cx).id, Turn::next());
                }
            }
        }
        self.tabs.clear();
        crate::app::session_dirty(cx);
        self.close_window_now(window, cx);
    }

    /// Closes the window as its close button does: unsaved documents are asked about, or kept for the
    /// next start.
    fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.should_close(window, cx) {
            self.close_window_now(window, cx);
        }
    }

    /// Closes the window from inside this workspace's own update: the session save and the
    /// removal wait until the update has returned (see `should_close`).
    fn close_window_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = window.window_handle();
        cx.defer(move |cx| {
            crate::app::window_closing(handle.window_id(), cx);
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        });
    }

    // ------------------------------------------------------------ settings

    /// Every document of this window checks its spelling again (a word was added or ignored).
    pub fn recheck_spelling(&mut self, cx: &mut Context<Self>) {
        for t in &self.tabs {
            if let Some(d) = t.doc() {
                d.update(cx, |d, cx| d.recheck_spelling(cx));
            }
        }
    }

    pub fn settings_changed(&mut self, editor_changed: bool, cx: &mut Context<Self>) {
        for doc in self.tabs.iter().filter_map(Tab::doc) {
            doc.update(cx, crate::calc::look_again);
        }
        if editor_changed {
            let docs: Vec<_> = self.tabs.iter().filter_map(Tab::doc).cloned().collect();
            let handle = cx.entity().downgrade();
            cx.defer(move |cx| {
                let Some(ws) = handle.upgrade() else { return };
                let windows = crate::app::state(cx).windows.clone();
                let Some(win) = windows.into_iter().find(|w| w.read(cx).is_ok_and(|root| root.view().entity_id() == ws.entity_id())) else {
                    return;
                };
                let _ = win.update(cx, |_, window, cx| {
                    for d in docs {
                        d.update(cx, |d, cx| d.apply_settings(window, cx));
                    }
                });
            });
        }
        cx.notify();
    }

    pub fn error(&self, message: &str, window: &mut Window, cx: &mut App) {
        log::warn!("{message}");
        notice(NotificationType::Error, message.to_string(), window, cx);
    }

    // ------------------------------------------------------------ editing commands

    fn with_doc(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Document, &mut Window, &mut Context<Document>),
    ) {
        if let Some(d) = self.active_doc().cloned() {
            d.update(cx, |d, cx| f(d, window, cx));
            cx.notify();
        }
    }

    /// Runs a line operation on the active document.
    fn line_op(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        op: impl FnOnce(&str, std::ops::Range<usize>, &str) -> Option<text_ops::Edit>,
    ) {
        let Some(d) = self.active_doc().cloned() else {
            return;
        };
        let (text, sel, lang) = {
            let doc = d.read(cx);
            (doc.text(cx), doc.editor.read(cx).selected_range(), doc.language.clone())
        };
        if let Some(edit) = op(&text, sel, &lang) {
            d.update(cx, |d, cx| d.apply_edit(edit, window, cx));
        }
    }

    fn insert_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.with_doc(window, cx, |d, window, cx| d.editor.update(cx, |e, cx| e.replace(text, window, cx)));
    }

    pub fn set_zoom(&mut self, zoom: u16, _window: &mut Window, cx: &mut Context<Self>) {
        crate::settings::update_quiet(cx, |s| s.zoom = zoom.clamp(rp_core::settings::ZOOM_MIN, rp_core::settings::ZOOM_MAX));
        // every window shows the same zoom (it is the editor font size)
        crate::app::settings_changed(&crate::settings::get(cx).clone(), cx);
        cx.notify();
    }

    fn zoom_step(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        let z = crate::settings::get(cx).zoom as i32;
        // Notepad's steps: 10% at a time
        let next = if up { z + 10 } else { z - 10 };
        self.set_zoom(next.max(10) as u16, window, cx);
    }

    pub fn set_eol(&mut self, eol: Eol, window: &mut Window, cx: &mut Context<Self>) {
        self.with_doc(window, cx, |d, _, cx| d.set_eol(eol, cx));
    }

    pub fn set_encoding(&mut self, enc: TextEncoding, reopen: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.active_doc().cloned() else {
            return;
        };
        if reopen && d.read(cx).path.is_some() {
            if let Err(e) = d.update(cx, |d, cx| d.reload(Some(enc), window, cx)) {
                self.error(&e, window, cx);
            }
        } else {
            d.update(cx, |d, cx| d.set_encoding(enc, cx));
        }
        cx.notify();
    }

    pub fn set_language(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.with_doc(window, cx, |d, _, cx| d.set_language(id, true, cx));
    }

    fn format_json(&mut self, pretty: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.active_doc().cloned() else {
            return;
        };
        let text = d.read(cx).text(cx);
        let cursor = d.read(cx).editor.read(cx).cursor();
        match rp_core::json::format(&text, pretty, cursor) {
            Ok(edit) if edit.replacement == text => {}
            Ok(edit) => d.update(cx, |d, cx| {
                d.apply_edit(edit, window, cx);
                d.keep_cursor_in_view(window, cx);
            }),
            Err(e) => self.error(&crate::i18n::tf("Not valid JSON: {error}", &[("error", &e)]), window, cx),
        }
    }

    fn show_find(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.active_doc().cloned() else { return };
        self.find.update(cx, |f, cx| f.show(&doc, replace, window, cx));
        cx.notify();
    }

    /// F3 / Shift+F3: the next or previous match; with the bar closed it opens first.
    fn find_step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.active_doc().cloned() else { return };
        if !self.find.read(cx).open {
            self.find.update(cx, |f, cx| f.show(&doc, false, window, cx));
        }
        self.find.update(cx, |f, cx| f.step(forward, window, cx));
        cx.notify();
    }

    pub fn go_to_line_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::input::{Input, InputState};
        let Some(d) = self.active_doc().cloned() else {
            return;
        };
        let (line, lines) = {
            let doc = d.read(cx);
            let text = doc.text(cx);
            let cursor = doc.editor.read(cx).cursor();
            (text_ops::line_col(&text, cursor).0, text.matches('\n').count() + 1)
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(line.to_string()));
        input.update(cx, |i, cx| i.select_all(window, cx));
        let first = std::cell::Cell::new(true);
        let go = {
            let (input, d) = (input.clone(), d.clone());
            move |window: &mut Window, cx: &mut App| {
                let v = input.read(cx).value().to_string();
                let mut parts = v.split([':', ',']).map(|p| p.trim().parse::<u32>().ok());
                if let Some(Some(l)) = parts.next() {
                    let c = parts.next().flatten().unwrap_or(1);
                    d.update(cx, |d, cx| {
                        d.go_to(l.max(1), c.max(1), window, cx);
                        d.editor.update(cx, |e, cx| e.focus(window, cx));
                    });
                }
            }
        };
        let go_ok = go.clone();
        // (also the box's name for screen readers)
        let prompt: SharedString = crate::i18n::tf("Line number (1 – {count})", &[("count", &lines.to_string())]).into();
        window.open_dialog(cx, move |dialog, window, cx| {
            if first.replace(false) {
                input.read(cx).focus_handle(cx).focus(window, cx);
            }
            let go = go.clone();
            let go_ok = go_ok.clone();
            dialog
                .title(t!("Go to line"))
                // (opaque: the theme's background lets the window's material through)
                .bg(Palette::for_window(window, cx).card_bg)
                .text_start(cx)
                .w(px(360.))
                .child(
                    v_flex().gap_2().pb(DIALOG_RING_ROOM).child(div().text_sm().child(prompt.clone())).child(
                        div()
                            .on_action(move |_: &gpui_kit::component::input::Enter, window, cx| {
                                go(window, cx);
                                window.close_dialog(cx);
                            })
                            .child(Input::new(&input).aria_label(prompt.clone())),
                    ),
                )
                .on_ok(move |_, window, cx| {
                    go_ok(window, cx);
                    true
                })
                .footer(dialog_footer(t!("Go to")))
        });
    }

    /// The open menu, if any (its focus to give back is passed on to a menu that replaces it).
    pub fn open_menu(&self) -> Option<&Entity<crate::ctx_menu::ContextMenu>> {
        self.context_menu.as_ref()
    }

    /// Closes an open menu because the keyboard goes elsewhere: a file or Settings can be asked for from
    /// outside (another program, the tray). It must not give the focus back to where it was opened from.
    fn leave_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(menu) = self.context_menu.take() {
            menu.update(cx, |m, cx| m.dispose(cx));
            self.context_menu_dismiss = None;
            self.menu_open = None;
            cx.notify();
        }
    }

    /// Shows a menu (replacing one that is open) until it is dismissed. `bar`: the menu bar's menu
    /// it is, whose button stays pressed meanwhile.
    pub fn show_context_menu(
        &mut self,
        menu: Entity<crate::ctx_menu::ContextMenu>,
        bar: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let generation = self.menu_gen;
        if bar.is_none() {
            self.menu_open = None;
        }
        // (a menu that is replaced takes its popup windows with it)
        if let Some(old) = self.context_menu.take() {
            old.update(cx, |m, cx| m.dispose(cx));
        }
        self.context_menu_dismiss = Some(cx.subscribe_in(&menu, window, move |this, menu, _: &DismissEvent, _, cx| {
            if this.context_menu.as_ref() == Some(menu) {
                this.context_menu = None;
                this.context_menu_dismiss = None;
                // (unless another menu of the bar was asked for meanwhile)
                if this.menu_gen == generation {
                    this.menu_open = None;
                }
                cx.notify();
            }
        }));
        self.context_menu = Some(menu);
        cx.notify();
    }

    /// Opens the window's own menu (Restore, Move, Size…), the system's.
    fn show_window_menu(&mut self, by: WindowMenuBy, window: &mut Window, cx: &mut Context<Self>) {
        use rp_win::window_menu::{IconRect, OpenedBy};
        // (one menu at a time)
        crate::menus::set_menu(self, None, window, cx);
        let corner = self.corner.get();
        if !cfg!(windows) {
            // The window manager draws it, at the place asked for. Wayland counts that place from the
            // window without its shadow, X11 (as GPUI) with it.
            let mut at = match by {
                WindowMenuBy::Pointer(at) => at,
                WindowMenuBy::Icon | WindowMenuBy::Keys => corner.bottom_left(),
            };
            if rp_win::window_menu::is_wayland(window) {
                let shadow = gpui_kit::component::window_paddings(window);
                at -= point(shadow.left, shadow.top);
            }
            if by != WindowMenuBy::Icon {
                self.window_menu = None;
                window.show_window_menu(at);
                return;
            }
            // Once its menu is open the window manager takes every press, the second one of a
            // double-click too (which closes the window), so the menu waits a moment for that one.
            self.window_menu = Some(cx.spawn_in(window, async move |_, cx| {
                cx.background_executor().timer(ICON_MENU_DELAY).await;
                let _ = cx.update(|window, _| window.show_window_menu(at));
            }));
            return;
        }
        // (a full-screen window has none in Windows)
        let Some(hwnd) = crate::theme::native_hwnd(window).filter(|_| !window.is_fullscreen()) else { return };
        let scale = window.scale_factor();
        let screen = |v: Pixels| (f32::from(v) * scale).round() as i32;
        let icon = IconRect {
            left: screen(corner.left()),
            top: screen(corner.top()),
            right: screen(corner.right()),
            bottom: screen(corner.bottom()),
        };
        let by = match by {
            WindowMenuBy::Icon => OpenedBy::Icon,
            WindowMenuBy::Keys => OpenedBy::Keys,
            WindowMenuBy::Pointer(at) => OpenedBy::Pointer { x: screen(at.x), y: screen(at.y) },
        };
        // In a task: the app's messages run while the menu is open, so nothing may be borrowed then.
        self.window_menu = Some(cx.spawn(async move |this, cx| {
            rp_win::window_menu::show(hwnd, icon, by);
            let _ = this.update(cx, |this, _| this.window_menu = None);
        }));
    }

    /// A press on the app's icon: the window's own menu, and with the second press of a double-click
    /// the window closes, as with the icon of a title bar that Windows draws.
    fn press_app_icon(&mut self, clicks: usize, window: &mut Window, cx: &mut Context<Self>) {
        // (On Windows the open menu gets that second press, `rp_win::window_menu`: here it comes only
        // while the menu is still on its way. After the menu a press is a new one, however soon.)
        if clicks == 2 && (!cfg!(windows) || self.window_menu.is_some()) {
            self.window_menu = None;
            self.close_window(window, cx);
        } else {
            self.show_window_menu(WindowMenuBy::Icon, window, cx);
        }
    }

    /// Shift+F10 or the context-menu key: the editor's right-click menu, at the caret. Only while the
    /// editor has the keyboard (the command palette gives it back before it runs a command); in the
    /// find bar, Settings or a question the keys are left to what has the focus.
    fn editor_menu_from_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.active_doc().cloned().filter(|d| d.read(cx).editor.read(cx).focus_handle(cx).is_focused(window)) else {
            cx.propagate();
            return;
        };
        let (doc, ws) = (doc.downgrade(), cx.entity().downgrade());
        // (outside this update: the menu reads the workspace and shows itself in it)
        window.defer(cx, move |window, cx| crate::ctx_menu::open_editor_menu_at_caret(&doc, &ws, window, cx));
    }

    fn search_web(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.active_doc() else { return };
        let doc = d.read(cx);
        let mut q = doc.editor.read(cx).selected_text().to_string();
        if q.trim().is_empty() {
            let text = doc.text(cx);
            let w = text_ops::word_at(&text, doc.editor.read(cx).cursor());
            q = text[w].to_string();
        }
        if q.trim().is_empty() {
            return;
        }
        // with the engine chosen in Settings (Google by default)
        rp_win::system::open_url(&crate::settings::get(cx).web_search.url(&q));
    }

    // ------------------------------------------------------------ rendering

    /// The tabs side by side, scrolled so far that the active one is seen, `gap` under them.
    fn tabs(&mut self, p: &Palette, gap: f32, tips: bool, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        if self.tab_scrolled_to.replace(self.active) != Some(self.active) {
            self.tab_scroll.scroll_to_item(self.active);
        }
        let fit_names = crate::settings::get(cx).tabs_fit_names;
        // what every tab gets when all are equally wide, the strip less the room of the "+" button
        let strip = (self.title_w - TITLEBAR_LEAD - 40.).max(120.) - TABS_PAD;
        let each = (strip / self.tabs.len().max(1) as f32 - TABS_SPACE).clamp(TAB_MIN_W, TAB_MAX_W);
        let from = |needed: f32| fit_names || each >= needed;
        let shown = TabsShown {
            width: (!fit_names).then_some(each),
            always_close: from(TAB_ROOMY_W),
            // (a narrower tab keeps its name instead: View › Preview and the shortcut are still there)
            preview: from(TAB_ROOMY_W + TAB_PREVIEW_W),
            tips,
        };
        let tabs: Vec<_> = (0..self.tabs.len()).map(|ix| self.tab(ix, &shown, p, window, cx).mb(px(gap))).collect();
        h_flex()
            .id("tabs")
            .role(Role::TabList)
            .aria_label(t!("Tabs"))
            .track_scroll(&self.tab_scroll)
            .overflow_x_scroll()
            .min_w_0()
            .flex_shrink(1.)
            .h_full()
            .items_end()
            .gap(px(TABS_SPACE))
            .pl(px(TABS_PAD))
            .children(tabs)
    }

    /// One tab: its icon and name, the Preview button where there can be a preview, and the close button. A press
    /// shows it (at once, not at the release, so that it can be dragged from there), the middle button closes it.
    fn tab(&self, ix: usize, shown: &TabsShown, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let active = ix == self.active;
        let face = self.tabs[ix].face(cx);
        let preview = face.preview.filter(|_| shown.preview);
        let width = shown.width.unwrap_or_else(|| {
            let size = rems(0.875).to_pixels(window.rem_size());
            let run = window.text_style().to_run(face.name.len());
            let name = window.text_system().layout_line(&face.name, size, &[run], None).width;
            let buttons = if preview.is_some() { TAB_PREVIEW_W } else { 0. };
            (TAB_CHROME_W + buttons + f32::from(name)).clamp(TAB_NAMED_MIN_W, TAB_MAX_W)
        });
        let ink = if active { p.accent } else { p.text_secondary };
        // (the path's tooltip is on the icon and the name: on the whole tab it would hide the Preview button's)
        let path = face.path.filter(|_| shown.tips).map(|path| path.display().to_string());
        let name = h_flex()
            .id(("tab-name", ix))
            .items_center()
            .gap_2()
            .h_full()
            .min_w_0()
            .flex_1()
            .when_some(path, |d, path| d.tip(path))
            .child(Icon::new(face.icon).flex_shrink_0().text_color(ink).size(px(14.)))
            .child(div().flex_1().one_line().child(face.name.clone()));
        let (marker, dragged) = (p.accent, TabDrag { ix, name: face.name.clone() });
        let el = h_flex()
            .id(("tab", ix))
            .group(TAB)
            .role(Role::Tab)
            .aria_label(face.name)
            .aria_selected(active)
            .aria_position_in_set(ix + 1)
            .aria_size_of_set(self.tabs.len())
            .when(face.unsaved, |d| d.aria_description(t!("Unsaved changes")))
            .on_a11y_action(AccessibleAction::Click, a11y_listener(cx, move |this, window, cx| this.activate(ix, window, cx)))
            .items_center()
            .gap_2()
            .flex_shrink_0()
            .w(px(width))
            .h(px(TAB_H))
            .pl_3()
            .pr_1()
            .rounded(theme::RADIUS)
            .text_sm()
            .child(name)
            .children(preview.map(|on| self.preview_button(ix, on, active, shown.tips, p, cx)))
            .child(close_button(ix, active, face.unsaved, shown.always_close || self.tab_under_pointer == Some(ix), p, cx))
            .when(!shown.always_close, |d| {
                d.on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    if *over {
                        this.tab_under_pointer = Some(ix);
                    } else if this.tab_under_pointer == Some(ix) {
                        this.tab_under_pointer = None;
                    }
                    cx.notify();
                }))
            });
        let el = if active { el.bg(p.tab_active) } else { el.text_color(p.text_secondary).hover(|look| look.bg(p.hover)) };
        let el = el
            .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, window, cx| this.close_tab(ix, window, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.activate(ix, window, cx);
                    cx.stop_propagation();
                }),
            )
            // a line on the left of the tab whose place the dragged one would take
            .drag_over::<TabDrag>(move |look, _, _, _| look.border_color(marker).border_l_2())
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .on_drop(cx.listener(move |this, dragged: &TabDrag, window, cx| this.move_tab(dragged.ix, ix, window, cx)));
        crate::menus::tab_context_menu(el, ix, cx.entity().downgrade())
    }

    fn new_tab_button(&self, p: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let name = t!("New tab");
        square("new-tab", name, TAB_H)
            .when_some(crate::ctx_menu::hint("NewTab", cx), |d, keys| d.aria_keyshortcuts(keys))
            .tip(format!("{name}  (Ctrl+N)"))
            .ml_1()
            .text_color(p.text_secondary)
            .hover(|look| look.bg(p.hover))
            .child(Icon::new(L::Plus).size(px(14.)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_press(cx, |this, window, cx| this.new_tab(window, cx))
    }

    fn render_titlebar(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = crate::settings::get(cx).clone();
        let (h, tab_gap) = tab_strip(s.compact_window, s.menu_bar, window.scale_factor());
        // (no tab tooltips over an open menu or question)
        let menu_closed = self.context_menu.is_none() && !crate::question::is_open(window, cx);
        let tabs = self.tabs(p, tab_gap, menu_closed, window, cx);
        let new_tab = self.new_tab_button(p, cx).mb(px(tab_gap));
        let corner = self.corner.clone();
        // (no padding of the bar's own before the icon's place; macOS has its window buttons there)
        TitleBar::new()
            .when(!cfg!(target_os = "macos"), |b| b.pl_0())
            .h(px(h))
            .window_control_width(px(WINDOW_BUTTON_W))
            .bg(p.titlebar_bg)
            .border_color(gpui_kit::transparent_black())
            .when(!s.menu_bar, |b| b.border_b_0())
            // (used on Linux only: without it that button removes the window without a question)
            .on_close_window(cx.listener(|this, _, window, cx| this.close_window(window, cx)))
            .child(
                h_flex()
                    .id("title-strip")
                    // A right-click opens the window's own menu, at the release as Windows does. (On Linux
                    // the title bar asks the window manager for it; the tabs have a menu of their own.)
                    .when(cfg!(windows), |d| {
                        d.on_aux_click(cx.listener(|this, click: &ClickEvent, window, cx| {
                            if click.is_right_click() {
                                this.show_window_menu(WindowMenuBy::Pointer(click.position()), window, cx);
                            }
                        }))
                    })
                    .h_full()
                    .w(px(self.title_w.max(200.)))
                    .min_w_0()
                    .overflow_hidden()
                    .items_end()
                    .child(
                        // the app's own icon in the corner, as Notepad has, or the menu button while the
                        // menu bar is off; level with the tabs
                        h_flex().flex_shrink_0().w(px(TITLEBAR_LEAD)).h(px(TAB_H)).mb(px(tab_gap)).items_center().justify_center().child(
                            div()
                                .relative()
                                .flex_shrink_0()
                                .left(px(TABS_PAD / 2.))
                                .child(canvas(move |bounds, _, _| corner.set(bounds), |_, _, _, _| {}).absolute().size_full())
                                .child(if s.menu_bar {
                                    self.app_icon(window, cx).into_any_element()
                                } else {
                                    crate::menus::menu_button(p, TAB_H, self, menu_closed, cx)
                                }),
                        ),
                    )
                    .child(tabs)
                    .child(new_tab),
            )
    }

    /// The app's icon in the title bar's corner. A press on it opens the window's own menu and a
    /// double-click closes the window, as on the icon of a window whose title bar the system draws; its place is as big as the menu button.
    fn app_icon(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        let icon_px = app_icon_pixels(scale);
        let icon_w = icon_px as f32 / scale;
        let icon = img(crate::assets::app_icon_path(icon_px)).relative().left(px(icon_w * APP_ICON_SHIFT)).size(px(icon_w));
        let place = div().id("app-icon").centred().size(px(TAB_H)).child(icon);
        // (macOS windows have no such menu, and a Wayland compositor may offer none)
        if cfg!(target_os = "macos") || !window.window_controls().window_menu {
            return place;
        }
        place
            .role(Role::Button)
            .aria_label(t!("Show window menu"))
            .when_some(crate::ctx_menu::hint("ShowWindowMenu", cx), |d, keys| d.aria_keyshortcuts(keys))
            .on_a11y_action(
                AccessibleAction::Click,
                a11y_listener(cx, |this, window, cx| this.show_window_menu(WindowMenuBy::Icon, window, cx)),
            )
            // (on the press, as the system's; also keeps the icon from dragging or maximising the window)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, press: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.press_app_icon(press.click_count, window, cx);
                }),
            )
    }

    /// The eye on a tab whose document can have a preview: shows or hides it for that tab. Always
    /// seen on the active tab, on the others while the pointer is on them (their room for it is kept, so
    /// the name does not move). It shows the
    /// state: an open eye in the accent colour while the preview is on, a crossed-out one while it is off.
    /// Pressing it brings its tab to the front, where the preview is.
    fn preview_button(&self, ix: usize, on: bool, active: bool, tooltip: bool, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        // (the keys are for the tab shown)
        tab_button(("tab-preview", ix), t!("Preview"), p)
            .switched(on)
            .when_some(crate::ctx_menu::hint("TogglePreview", cx).filter(|_| active), |d, keys| d.aria_keyshortcuts(keys))
            .text_color(if on { p.accent } else { p.text_secondary })
            .when(!active, |d| d.invisible())
            .when(tooltip, |d| {
                d.tooltip(move |window, cx| {
                    let tip = gpui_kit::component::tooltip::Tooltip::new(t!("Preview"));
                    if active { tip.action(&TogglePreview, None) } else { tip }.build(window, cx)
                })
            })
            .child(Icon::new(if on { L::Eye } else { L::EyeOff }).size(px(14.)))
            .on_press(cx, move |this, window, cx| {
                cx.stop_propagation();
                this.activate(ix, window, cx);
                this.with_doc(window, cx, |d, _, cx| d.toggle_preview(cx));
            })
    }
}

/// A screen reader's request (an accessibility action, such as Click) handled by a view (the
/// workspace, a dialog).
pub fn a11y_listener<T: 'static>(
    cx: &mut Context<T>,
    f: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> impl FnMut(Option<&gpui_kit::accesskit::ActionData>, &mut Window, &mut App) + 'static {
    let listener = cx.listener(move |this, _: &(), window, cx| f(this, window, cx));
    move |_, window, cx| listener(&(), window, cx)
}

/// The number a screen reader sets a spin button to (its SetValue action, from UIA's RangeValue or
/// Value pattern: "3", "120%"), rounded and kept in range.
pub fn a11y_number(data: Option<&gpui_kit::accesskit::ActionData>, min: f64, max: f64) -> Option<f64> {
    let v = match data? {
        gpui_kit::accesskit::ActionData::NumericValue(v) => *v,
        gpui_kit::accesskit::ActionData::Value(s) => s.trim().trim_end_matches('%').trim().parse().ok()?,
        _ => return None,
    };
    v.is_finite().then(|| v.round().clamp(min, max))
}

/// A control pressed with the mouse or by a screen reader (its Click action), both running `f`.
/// The screen reader's press is handled, not left to GPUI's stand-in click at the node's centre,
/// which misses a control scrolled out of sight.
pub trait OnPress: StatefulInteractiveElement {
    fn on_press<T: 'static>(self, cx: &mut Context<T>, f: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static) -> Self {
        let f = std::rc::Rc::new(f);
        let g = f.clone();
        self.on_click(cx.listener(move |this, _, window, cx| f(this, window, cx)))
            .on_a11y_action(AccessibleAction::Click, a11y_listener(cx, move |this, window, cx| g(this, window, cx)))
    }
}
impl<E: StatefulInteractiveElement> OnPress for E {}

/// The words of each window's newest notice, for its live region (`notice_region`), and a number that
/// tells it from the ones before.
#[derive(Default)]
struct Notices {
    said: std::collections::HashMap<WindowId, (usize, SharedString)>,
    count: usize,
}
impl Global for Notices {}

/// How long a notice's words stay in the live region, about as long as the notice is on show.
const NOTICE_SAID: Duration = Duration::from_secs(5);

/// A short message in the window's corner that goes by itself (an error, a finished export). Its text
/// is in the accessibility tree (gpui-component's own is not), and a screen reader says it from the
/// window's live region: the notice itself is another element once it starts to go (its animation's
/// id is part of its own), so as a live region it would be said again then.
pub fn notice(kind: NotificationType, words: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    let words: SharedString = words.into();
    let id = window.window_handle().window_id();
    let notices = cx.default_global::<Notices>();
    notices.count += 1;
    let number = notices.count;
    notices.said.insert(id, (number, words.clone()));
    window.refresh();
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(NOTICE_SAID).await;
        cx.update(|cx| {
            let said = &mut cx.default_global::<Notices>().said;
            // (not a newer notice's words; and the same words can be said again later)
            if said.get(&id).is_some_and(|(n, _)| *n == number) {
                said.remove(&id);
                let _ = handle.update(cx, |_, window, _| window.refresh());
            }
        });
    })
    .detach();
    let notice = Notification::new().with_type(kind).content(move |_, _, cx| {
        div()
            // (one id for each notice: several can be on show)
            .id(("notice", cx.entity_id().as_u64()))
            .role(Role::Label)
            .aria_value(words.clone())
            // (as gpui-component draws a message)
            .text_sm()
            .line_height(rems(1.25))
            .child(words.clone())
            .into_any_element()
    });
    window.push_notification(notice, cx);
}

/// The live region the window's notices are said from: always there, empty between them, so that each
/// is one change of its words.
fn notice_region(window: &Window, cx: &App) -> impl IntoElement {
    let words = cx.try_global::<Notices>().and_then(|n| n.said.get(&window.window_handle().window_id())).map(|(_, words)| words.clone());
    div()
        .id("notice-said")
        .role(Role::Label)
        .when_some(words, |d, words| d.aria_value(words))
        .a11y_synthetic_children(|b| b.parent_node().set_live(gpui_kit::accesskit::Live::Polite))
        .absolute()
        .size_0()
}

/// The user's Documents folder (where Save As and printing to a file start).
pub fn documents_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(|h| PathBuf::from(h).join("Documents")).filter(|p| p.is_dir())
}

/// A tab's icon for its language.
pub fn doc_icon(language: &str) -> L {
    match language {
        "" => L::FileText,
        "md" => L::BookOpen,
        "json" | "toml" | "yaml" | "ini" | "xml" => L::FileCog,
        "csv" => L::Sheet,
        _ => L::FileCode,
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window, cx);
        crate::app::state(cx).palette = Some(p);
        self.title_w = title_strip_w(window);
        let s = crate::settings::get(cx).clone();
        // the zoom also changes from the keyboard, the mouse wheel and other windows
        if self.zoom_slider.read(cx).value().start().round() as u16 != s.zoom {
            self.zoom_slider.update(cx, |z, cx| z.set_value(s.zoom as f32, window, cx));
        }
        let body: AnyElement = match self.tabs.get(self.active).map(|t| &t.kind) {
            Some(TabKind::Doc(d)) => div()
                .relative()
                .size_full()
                .child(crate::editor_view::render(d, &p, cx.entity().downgrade(), window, cx))
                // the find bar floats over the top of the editor, at the far end, as in Notepad
                .when(self.find.read(cx).open, |el| {
                    let bar = div().absolute().top_2().child(self.find.clone());
                    el.child(if crate::i18n::rtl() { bar.left_4() } else { bar.right(px(24.)) })
                })
                .into_any_element(),
            Some(TabKind::Later(later)) => crate::later::render(later, &p, cx),
            Some(TabKind::Home) => crate::home::render(&p, self, window, cx),
            Some(TabKind::Settings) => crate::settings_view::render(&p, &self.settings_scroll, window, cx),
            None => div().into_any_element(),
        };
        let on_doc = self.active_doc().is_some() || self.active_later().is_some();
        // (where the shortcuts work: `actions::bind_keys`)
        let keys_in = if self.covered() { format!("Workspace {}", crate::actions::COVERED_CONTEXT) } else { "Workspace".into() };
        let content = v_flex()
            .id("workspace")
            .relative()
            .key_context(keys_in.as_str())
            .track_focus(&self.focus)
            // (the Home page has the keyboard itself only once Tab went to it)
            .when(self.on_home() && !self.covered(), |d| d.on_key_down(self.home.page_keys()))
            .size_full()
            .bg(p.window_bg)
            .text_color(p.text)
            .font_family(ui_font())
            .on_action(cx.listener(|this, _: &NewTab, window, cx| this.new_tab(window, cx)))
            .on_action(cx.listener(|this, a: &crate::OpenPath, window, cx| this.open_path(PathBuf::from(&a.0), window, cx)))
            // deferred: the new window's first tab reads every workspace, this one included
            .on_action(cx.listener(|_, _: &NewWindow, _, cx| {
                cx.defer(|cx| {
                    crate::open_window(WindowInit::Empty, cx);
                })
            }))
            .on_action(cx.listener(|this, _: &Open, window, cx| this.open_dialog(window, cx)))
            .on_action(cx.listener(|this, _: &Save, window, cx| {
                if let Some(d) = this.active_doc().cloned() {
                    this.save_doc(&d, false, window, cx).detach();
                }
            }))
            .on_action(cx.listener(|this, _: &SaveAs, window, cx| {
                if let Some(d) = this.active_doc().cloned() {
                    this.save_doc(&d, true, window, cx).detach();
                }
            }))
            .on_action(cx.listener(|this, _: &SaveAll, window, cx| this.save_all(window, cx)))
            .on_action(cx.listener(|this, _: &ExportHtml, window, cx| crate::export::export_html(this, window, cx)))
            .on_action(cx.listener(|_, _: &CancelTasks, _, cx| crate::tasks::cancel_all(cx)))
            .on_action(cx.listener(|this, _: &ExportPdf, window, cx| crate::print_dialog::export_pdf(this, window, cx)))
            .on_action(cx.listener(|this, _: &Print, window, cx| crate::print_dialog::open(this, window, cx)))
            .on_action(cx.listener(|this, _: &Revert, window, cx| {
                if let Some(d) = this.active_doc().cloned()
                    && let Err(e) = d.update(cx, |d, cx| d.reload(None, window, cx))
                {
                    this.error(&e, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| this.close_tab(this.active, window, cx)))
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| this.close_window(window, cx)))
            .on_action(cx.listener(|this, _: &OpenContainingFolder, _, cx| {
                if let Some(p) = this.active_doc().and_then(|d| d.read(cx).path.clone()) {
                    rp_win::system::reveal(&p);
                }
            }))
            .on_action(cx.listener(|this, _: &CopyFilePath, _, cx| {
                if let Some(p) = this.active_doc().and_then(|d| d.read(cx).path.clone()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(p.display().to_string()));
                }
            }))
            // deferred: quitting saves the session, which updates this workspace too
            .on_action(cx.listener(|_, _: &Quit, _, cx| cx.defer(crate::quit_all)))
            .on_action(cx.listener(|this, _: &InsertTimeDate, window, cx| {
                // Notepad's F5: short time, then short date, in the user's format
                let now = chrono::Local::now();
                this.insert_text(now.format("%H:%M %x").to_string(), window, cx);
            }))
            .on_action(cx.listener(|this, _: &EvaluateExpression, window, cx| {
                if let Some(d) = this.active_doc().cloned() {
                    crate::calc::evaluate(&d, window, cx);
                }
            }))
            .on_action(
                cx.listener(|this, _: &DuplicateLine, window, cx| {
                    this.line_op(window, cx, |t, s, _| Some(text_ops::duplicate_lines(t, s)))
                }),
            )
            .on_action(
                cx.listener(|this, _: &DeleteLine, window, cx| this.line_op(window, cx, |t, s, _| Some(text_ops::delete_lines(t, s)))),
            )
            .on_action(cx.listener(|this, _: &MoveLineUp, window, cx| this.line_op(window, cx, |t, s, _| text_ops::move_lines(t, s, true))))
            .on_action(
                cx.listener(|this, _: &MoveLineDown, window, cx| this.line_op(window, cx, |t, s, _| text_ops::move_lines(t, s, false))),
            )
            .on_action(cx.listener(|this, _: &JoinLines, window, cx| this.line_op(window, cx, |t, s, _| text_ops::join_lines(t, s))))
            .on_action(cx.listener(|this, _: &ToggleComment, window, cx| {
                this.line_op(window, cx, |t, s, lang| {
                    let l = rp_core::language::by_id(lang)?;
                    text_ops::toggle_comment(t, s, l.line_comment, l.block_comment)
                })
            }))
            .on_action(cx.listener(|this, _: &UpperCase, window, cx| {
                this.line_op(window, cx, |t, s, _| Some(text_ops::change_case(t, s, text_ops::Case::Upper)))
            }))
            .on_action(cx.listener(|this, _: &LowerCase, window, cx| {
                this.line_op(window, cx, |t, s, _| Some(text_ops::change_case(t, s, text_ops::Case::Lower)))
            }))
            .on_action(cx.listener(|this, _: &TitleCase, window, cx| {
                this.line_op(window, cx, |t, s, _| Some(text_ops::change_case(t, s, text_ops::Case::Title)))
            }))
            .on_action(cx.listener(|this, _: &SortLinesAscending, window, cx| {
                this.line_op(window, cx, |t, s, _| Some(text_ops::sort_lines(t, s, text_ops::Sort::Ascending)))
            }))
            .on_action(cx.listener(|this, _: &SortLinesDescending, window, cx| {
                this.line_op(window, cx, |t, s, _| Some(text_ops::sort_lines(t, s, text_ops::Sort::Descending)))
            }))
            .on_action(cx.listener(|this, _: &RemoveDuplicateLines, window, cx| {
                this.line_op(window, cx, |t, s, _| Some(text_ops::sort_lines(t, s, text_ops::Sort::Unique)))
            }))
            .on_action(cx.listener(|this, _: &ReverseLines, window, cx| {
                this.line_op(window, cx, |t, s, _| Some(text_ops::sort_lines(t, s, text_ops::Sort::Reverse)))
            }))
            .on_action(cx.listener(|this, _: &TrimTrailingWhitespace, window, cx| {
                this.line_op(window, cx, |t, s, _| {
                    let out = text_ops::trim_trailing_whitespace(t)?;
                    let caret = s.start.min(out.len());
                    Some(text_ops::Edit { range: 0..t.len(), replacement: out, selection: caret..caret })
                })
            }))
            .on_action(cx.listener(|this, _: &SelectLine, window, cx| {
                this.with_doc(window, cx, |d, _, cx| {
                    let text = d.text(cx);
                    d.editor.update(cx, |e, cx| {
                        let sel = e.selected_range();
                        let span = text_ops::line_span(&text, &sel);
                        let end = (span.end + 1).min(text.len());
                        e.set_selected_range(span.start..end, cx);
                    });
                })
            }))
            .on_action(cx.listener(|this, _: &ShowContextMenu, window, cx| this.editor_menu_from_keys(window, cx)))
            .on_action(cx.listener(|this, a: &crate::spelling::ReplaceMisspelling, window, cx| {
                this.with_doc(window, cx, |d, window, cx| d.replace_misspelling(&a.0, window, cx))
            }))
            .on_action(cx.listener(|_, a: &crate::spelling::AddToDictionary, _, cx| crate::app::spelling_word(a.0.clone(), true, cx)))
            .on_action(cx.listener(|_, a: &crate::spelling::IgnoreWord, _, cx| crate::app::spelling_word(a.0.clone(), false, cx)))
            .on_action(cx.listener(|this, _: &Find, window, cx| this.show_find(false, window, cx)))
            .on_action(cx.listener(|this, _: &Replace, window, cx| this.show_find(true, window, cx)))
            .on_action(cx.listener(|this, _: &FindNext, window, cx| this.find_step(true, window, cx)))
            .on_action(cx.listener(|this, _: &FindPrevious, window, cx| this.find_step(false, window, cx)))
            .on_action(cx.listener(|this, _: &GoToLine, window, cx| this.go_to_line_dialog(window, cx)))
            .on_action(cx.listener(|this, _: &SearchWeb, _, cx| this.search_web(cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| this.zoom_step(true, window, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| this.zoom_step(false, window, cx)))
            .on_action(cx.listener(|this, _: &ZoomReset, window, cx| this.set_zoom(100, window, cx)))
            .on_action(cx.listener(|this, _: &ToggleWordWrap, window, cx| {
                this.with_doc(window, cx, |d, window, cx| {
                    let on = d.word_wrap_on(cx);
                    d.set_word_wrap(!on, window, cx);
                })
            }))
            .on_action(cx.listener(|_, _: &ToggleStatusBar, _, cx| crate::settings::update(cx, |s| s.status_bar = !s.status_bar)))
            .on_action(cx.listener(|_, _: &ToggleLineNumbers, _, cx| crate::settings::update(cx, |s| s.line_numbers = !s.line_numbers)))
            .on_action(cx.listener(|_, _: &ToggleMinimap, _, cx| crate::settings::update(cx, |s| s.minimap = !s.minimap)))
            .on_action(cx.listener(|this, _: &TogglePreview, window, cx| this.with_doc(window, cx, |d, _, cx| d.toggle_preview(cx))))
            .on_action(
                cx.listener(|_, _: &ToggleWhitespace, _, cx| crate::settings::update(cx, |s| s.show_whitespace = !s.show_whitespace)),
            )
            .on_action(cx.listener(|_, _: &ToggleFullScreen, window, _| window.toggle_fullscreen()))
            .on_action(cx.listener(|this, _: &ShowWindowMenu, window, cx| this.show_window_menu(WindowMenuBy::Keys, window, cx)))
            .on_action(cx.listener(|this, _: &FoldAll, window, cx| {
                this.with_doc(window, cx, |d, _, cx| d.editor.update(cx, |e, cx| e.fold_all(cx)))
            }))
            .on_action(cx.listener(|this, _: &UnfoldAll, window, cx| {
                this.with_doc(window, cx, |d, _, cx| d.editor.update(cx, |e, cx| e.unfold_all(cx)))
            }))
            .on_action(cx.listener(|this, _: &OpenHome, window, cx| this.open_home(window, cx)))
            .on_action(cx.listener(|this, _: &crate::ShowQuickSetup, window, cx| {
                crate::settings::update(cx, |s| s.quick_setup = true);
                this.settings_open = false;
                this.home.to_top();
                this.open_home(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| this.open_settings(window, cx)))
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                let n = this.tabs.len();
                if n > 1 {
                    this.activate((this.active + 1) % n, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &PrevTab, window, cx| {
                let n = this.tabs.len();
                if n > 1 {
                    this.activate((this.active + n - 1) % n, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ReopenClosedTab, window, cx| this.reopen_closed(window, cx)))
            .on_action(
                cx.listener(|this, _: &CommandPalette, window, cx| crate::palette::open(this, crate::palette::Mode::Commands, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ChangeLanguage, window, cx| crate::palette::open(this, crate::palette::Mode::Languages, window, cx)),
            )
            .on_action(cx.listener(|this, _: &ToggleEol, window, cx| {
                if let Some(d) = this.active_doc() {
                    let cur = d.read(cx).eol;
                    let next = Eol::ALL[(Eol::ALL.iter().position(|e| *e == cur).unwrap_or(0) + 1) % 3];
                    this.set_eol(next, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FormatJson, window, cx| this.format_json(true, window, cx)))
            .on_action(cx.listener(|this, _: &MinifyJson, window, cx| this.format_json(false, window, cx)))
            // files dropped on the window open in tabs
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.open_files(paths.paths().iter().filter(|p| p.is_file()).cloned().map(OpenFile::new), window, cx);
            }))
            // (a press on the title bar leaves the keyboard where it is: else the window takes it from the
            // editor, and what is typed next goes nowhere. Outside the bar, which looks at the same flag
            // before it lets a press drag the window.)
            .child(
                div()
                    .flex_shrink_0()
                    .on_any_mouse_down(|_, window, _| window.prevent_default())
                    .child(self.render_titlebar(&p, window, cx)),
            )
            .when(s.menu_bar, |d| d.child(crate::menus::menu_bar(&p, self, cx)))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    // the status bar's line, between the document and the bar above it (the menu bar, or
                    // the tabs while that is off); it takes its pixel from the document, not from the bars
                    .when(on_doc || self.on_home(), |d| d.border_t(px(DIVIDER)).border_color(p.divider))
                    .child(body),
            )
            .when(s.status_bar && on_doc, |d| d.child(crate::status_bar::render(&p, self, cx)))
            // the Settings pop-up dims the window under it, as the print dialog does
            .when(self.settings_open, |d| d.child(crate::settings_view::popup(&p, &self.settings_scroll, &self.settings_focus, window, cx)))
            .children(self.palette_view.clone())
            // the print dialog dims the window under it
            .children(self.print_view.clone())
            // over everything: the editor's right-click menu (and the print dialog's lists)
            .children(self.context_menu.clone());
        div().relative().size_full().child(content).child(notice_region(window, cx))
    }
}

/// What became of a document that was to be saved.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Saved {
    Done,
    /// The file could not be written, which has been shown.
    Failed,
    /// The answer to a question, or to the Save as dialog, was Cancel.
    Cancelled,
}

/// The answers to the question about unsaved changes. Escape is `CANCEL` too.
const SAVE: usize = 0;
const DROP: usize = 1;
const CANCEL: usize = 2;

/// The question about unsaved changes, with its answers in this order.
fn ask_save(question: String, window: &mut Window, cx: &mut App) -> futures::channel::oneshot::Receiver<usize> {
    crate::question::ask(
        question,
        Some(t!("Your changes will be lost if you don't save them.").to_string()),
        [Answer::main(t!("Save")), Answer::plain(t!("Don't save")), Answer::plain(t!("Cancel"))],
        window,
        cx,
    )
}

/// Room under a dialog's last input for its focus ring: the dialog body clips what sticks out.
pub const DIALOG_RING_ROOM: Pixels = px(4.);

/// OK and Cancel buttons for a dialog, the main one first as in Windows 11's dialogs. A plain
/// gpui-component dialog draws no buttons of its own (its `button_props` only set up the
/// actions), so every dialog with buttons takes this footer; OK runs the dialog's `on_ok`.
pub fn dialog_footer(ok: &str) -> impl IntoElement {
    use gpui_kit::component::button::{Button, ButtonVariants as _};
    use gpui_kit::component::dialog::{DialogAction, DialogClose, DialogFooter};
    DialogFooter::new()
        // (the click is the action's around it; the button's own, which does nothing, makes the
        // button one that screen readers can press: GPUI then clicks it where it is drawn)
        .child(DialogAction::new().child(Button::new("dialog-ok").primary().label(ok.to_string()).on_click(|_, _, _| {})))
        .child(DialogClose::new().trigger(|b| b.label(t!("Cancel"))))
}

/// The interface font: Windows 11's Segoe UI Variable where it exists.
pub fn ui_font() -> &'static str {
    if cfg!(windows) {
        if rp_win::system::windows_build() >= 22000 { "Segoe UI Variable Text" } else { "Segoe UI" }
    } else {
        ".SystemUIFont"
    }
}

#[cfg(test)]
mod tests {
    use super::{Batch, TAB_H, tab_strip};

    #[test]
    fn without_the_menu_bar_the_gap_under_the_tabs_leaves_room_for_the_divider() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            for (compact, gap) in [(false, 10.), (true, 3.)] {
                let (h, below) = tab_strip(compact, false, scale);
                let above = h - TAB_H - below;
                assert!((above - gap).abs() <= 0.5 / scale + 0.01, "{scale}");
                assert!((below - (gap - 1.)).abs() <= 0.5 / scale + 0.01, "{scale}");
                // (whole screen pixels)
                for v in [above, below] {
                    assert!((v * scale - (v * scale).round()).abs() < 0.01, "{scale}");
                }
            }
        }
        assert_eq!(tab_strip(false, false, 1.), (47., 9.));
        assert_eq!(tab_strip(true, false, 1.), (33., 2.));
        assert_eq!(tab_strip(false, true, 1.5), (41., 2.));
        assert_eq!(tab_strip(true, true, 1.), (34., 2.));
    }

    /// Opens files 1, 2, 3… asked for in that order into `tabs` (0: an empty untitled tab), arriving
    /// as `arrive` says, the way `replace_or_insert` does. Gives the tabs and the one shown.
    fn open(tabs: &[u64], active: usize, arrive: &[u64], focus: bool) -> (Vec<u64>, u64) {
        let mut tabs = tabs.to_vec();
        let mut active = active;
        let mut b = Batch { ids: (1..=arrive.len() as u64).collect(), ..Default::default() };
        for &id in arrive {
            let ids: Vec<Option<u64>> = tabs.iter().map(|t| Some(*t)).collect();
            let (at, show) = match b.place(id, &ids) {
                Some(at) => {
                    let show = b.shows(id, &ids, ids[active], focus);
                    if show && !focus {
                        b.took_empty = Some(id);
                    }
                    (at, show)
                }
                None if tabs[active] == 0 => {
                    b.took_empty = Some(id);
                    tabs[active] = id;
                    continue;
                }
                None => (active + 1, focus && b.shows(id, &ids, None, true)),
            };
            tabs.insert(at, id);
            if show {
                active = at;
            } else if at <= active {
                active += 1;
            }
        }
        (tabs.clone(), tabs[active])
    }

    const ORDERS: [[u64; 3]; 6] = [[1, 2, 3], [1, 3, 2], [2, 1, 3], [2, 3, 1], [3, 1, 2], [3, 2, 1]];

    #[test]
    fn files_opened_together_keep_their_order() {
        for arrive in ORDERS {
            // a new window's empty tab is replaced; the last file ends up in front
            assert_eq!(open(&[0], 0, &arrive, true), (vec![1, 2, 3], 3), "{arrive:?}");
            // among other tabs they come after the one shown
            assert_eq!(open(&[8, 9], 0, &arrive, true), (vec![8, 1, 2, 3, 9], 3), "{arrive:?}");
        }
    }

    #[test]
    fn files_opened_behind_keep_their_order() {
        for arrive in ORDERS {
            assert_eq!(open(&[0], 0, &arrive, false), (vec![1, 2, 3], 1), "{arrive:?}");
            assert_eq!(open(&[8, 9], 0, &arrive, false), (vec![8, 1, 2, 3, 9], 8), "{arrive:?}");
        }
    }

    #[test]
    fn a_file_already_open_keeps_the_focus_from_those_before_it() {
        // asked for: 1, one already open (9), 2
        let b = Batch { ids: vec![1, 2], went_to: 1, ..Default::default() };
        assert!(!b.shows(1, &[Some(9)], None, true));
        assert!(b.shows(2, &[Some(9)], None, true));
    }
}
