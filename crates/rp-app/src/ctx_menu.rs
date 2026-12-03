//! The app's own menus, drawn like rustyfiles' modern (Fluent) menu: the editor's right-click menu
//! (a row of icon buttons on top: cut, copy, paste, select all, delete, undo, redo), the menu
//! bar's File, Edit and View, and the status bar's lists. Rows of icon, label and shortcut, with cascading submenus; an item
//! that is on shows a tick in place of its icon; a level taller than the window scrolls.
//!
//! It is drawn inside the window: a layer the workspace paints over everything, with the panels
//! placed by `layout` (rustyfiles' in-window fallback does the same). rustyfiles puts each level in
//! a popup window of its own instead, which is what lets its menus have their own material; that
//! needs rustyfiles' patched GPUI (upstream GPUI has no native popups on Windows), so for now the
//! background is the material's solid colour (`theme::menu_bg`).
//!
//! The editor still handles the right click itself (it moves the cursor there unless the click is
//! inside the selection, and keeps the selection painted while the menu has the focus); its own
//! menu is replaced by an empty one, which it does not show, and `open_editor_menu` opens this one.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::document::Document;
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
        run: Run,
    },
    Sub {
        label: SharedString,
        icon: Option<L>,
        items: Vec<Item>,
    },
    Separator,
    /// A small heading over the rows that follow ("Tab size").
    Label(SharedString),
}

/// A menu that belongs to a button: it drops from under it (the menu bar) or rises above it (the
/// status bar), and a click on that button closes it.
pub struct Anchor {
    pub bounds: Bounds<Pixels>,
    pub above: bool,
    /// The menu bar's menu it is (Left/Right go to the next one).
    pub bar: Option<(WeakEntity<Workspace>, usize)>,
}

/// A button of the row on top: an icon, and a tooltip with its name and shortcut.
pub struct Quick {
    pub icon: L,
    pub tip: SharedString,
    pub action: Box<dyn Action>,
    pub enabled: bool,
    pub run: Run,
}

// rustyfiles' menu metrics (fluent_menu.rs and liquid.rs, the regular size)
const MENU_W: f32 = 300.;
const ROW_H: f32 = 32.;
const SEP_H: f32 = 9.;
const PAD: f32 = 4.;
const QUICK_H: f32 = 45.;
/// How close to the window's edge a menu may come.
const EDGE: f32 = 8.;
/// How long the pointer rests on another row before an open submenu gives way (rustyfiles').
const HOVER_DELAY: Duration = Duration::from_millis(220);

pub struct ContextMenu {
    quick: Vec<Quick>,
    items: Vec<Item>,
    /// Where the pointer was, in the window.
    pos: Point<Pixels>,
    anchor: Option<Anchor>,
    /// The scroll of each level (when it is taller than the window).
    scroll: [ScrollHandle; 2],
    /// The open submenu: the index of its row in the first level.
    open: Option<usize>,
    /// The highlighted row: (level, index).
    hl: Option<(usize, usize)>,
    /// Bumped on each pointer move to another row of the first level (see `hover`).
    hover_gen: u64,
    focus: FocusHandle,
    /// The focus before the menu opened, given back when it closes.
    restore: Option<FocusHandle>,
}

impl EventEmitter<DismissEvent> for ContextMenu {}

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
        let scroll = [ScrollHandle::new(), ScrollHandle::new()];
        Self { quick, items, pos, anchor, scroll, open: None, hl: None, hover_gen: 0, focus, restore }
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

    /// Keeps the highlighted row in view (keyboard).
    fn reveal(&self) {
        if let Some((lv, ix)) = self.hl {
            self.scroll[lv.min(1)].scroll_to_item(ix);
        }
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn level(&self, lv: usize) -> &[Item] {
        match (lv, self.open.and_then(|i| self.items.get(i))) {
            (0, _) => &self.items,
            (_, Some(Item::Sub { items, .. })) => items,
            _ => &[],
        }
    }

    fn activate(&mut self, lv: usize, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        match self.level(lv).get(ix) {
            Some(Item::Action { enabled: true, run, .. }) => {
                let run = run.clone();
                self.run(run, window, cx);
            }
            Some(Item::Sub { items, .. }) if lv == 0 => {
                let first = first_enabled(items);
                self.open = Some(ix);
                self.hl = first.map(|i| (1, i));
                self.scroll[1] = ScrollHandle::new();
                cx.notify();
            }
            _ => {}
        }
    }

    fn hover(&mut self, lv: usize, ix: usize, cx: &mut Context<Self>) {
        if self.hl == Some((lv, ix)) {
            return;
        }
        self.hl = Some((lv, ix));
        if lv == 0 {
            // pointing at a submenu's row opens it; at another row of the first level closes it.
            // With a submenu open that waits a moment (rustyfiles' 220 ms), so that moving the
            // pointer across other rows on the way into the submenu does not close it.
            let open = matches!(self.items.get(ix), Some(Item::Sub { .. })).then_some(ix);
            self.hover_gen += 1;
            if self.open.is_none() {
                self.open = open;
                self.scroll[1] = ScrollHandle::new();
            } else if open != self.open {
                let generation = self.hover_gen;
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(HOVER_DELAY).await;
                    let _ = this.update(cx, |m, cx| {
                        if m.hover_gen == generation {
                            m.open = open;
                            m.scroll[1] = ScrollHandle::new();
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        } else {
            // (back in the submenu: a pending switch is off)
            self.hover_gen += 1;
        }
        cx.notify();
    }

    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let lv = self.hl.map_or(0, |(lv, _)| lv);
        let rtl = crate::i18n::rtl();
        let (into, out) = if rtl { ("left", "right") } else { ("right", "left") };
        match ev.keystroke.key.as_str() {
            "escape" if self.open.is_some() => {
                self.hl = self.open.map(|i| (0, i));
                self.open = None;
            }
            "escape" => return self.close(window, cx),
            "down" | "up" => {
                let items = self.level(lv);
                let from = self.hl.filter(|(l, _)| *l == lv).map(|(_, i)| i);
                self.hl = step(items, from, ev.keystroke.key == "down").map(|i| (lv, i));
                self.reveal();
            }
            k if k == into => {
                let on_sub = matches!(self.hl, Some((0, ix)) if matches!(self.items.get(ix), Some(Item::Sub { .. })));
                if on_sub {
                    if let Some((0, ix)) = self.hl {
                        self.activate(0, ix, window, cx);
                    }
                } else if lv == 0 && self.switch_bar(if rtl { -1 } else { 1 }, window, cx) {
                    return cx.stop_propagation();
                }
            }
            k if k == out && lv == 1 => {
                self.hl = self.open.map(|i| (0, i));
                self.open = None;
            }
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
    /// the pointer, or under its menu bar button, moved in to stay inside the window; its submenu
    /// beside its row. A level taller than the room it has is shown shorter and scrolls.
    fn layout(&self, viewport: Size<Pixels>) -> Vec<(f32, f32, f32, f32)> {
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        let rtl = crate::i18n::rtl();
        let full0 = level_h(&self.items, !self.quick.is_empty());
        let (x0, y0, h0) = match &self.anchor {
            Some(anchor) => {
                let a = anchor.bounds;
                let x = if rtl { f32::from(a.right()) - MENU_W } else { f32::from(a.left()) };
                let x = x.clamp(EDGE, (vw - EDGE - MENU_W).max(EDGE));
                if anchor.above {
                    let bottom = f32::from(a.top()) - 2.;
                    let h = full0.min(bottom - EDGE);
                    (x, bottom - h, h)
                } else {
                    let y = f32::from(a.bottom()) + 2.;
                    (x, y, full0.min(vh - EDGE - y))
                }
            }
            None => {
                let (px0, py0) = (f32::from(self.pos.x), f32::from(self.pos.y));
                // (right-to-left, the menu opens to the left of the pointer, as Windows does)
                let mut x = if rtl { px0 - MENU_W } else { px0 };
                if x + MENU_W > vw - EDGE {
                    x = px0 - MENU_W;
                }
                if x < EDGE {
                    x = if rtl { px0 } else { EDGE };
                }
                let h = full0.min(vh - 2. * EDGE);
                let mut y = py0;
                if y + h > vh - EDGE {
                    y = (py0 - h).max(EDGE);
                }
                (x, y, h)
            }
        };
        let mut out = vec![(x0, y0, h0, full0)];
        if let Some(ix) = self.open
            && let Some(Item::Sub { items, .. }) = self.items.get(ix)
        {
            let full1 = level_h(items, false);
            let h1 = full1.min(vh - 2. * EDGE);
            let (right, left) = (x0 + MENU_W - PAD, x0 - MENU_W + PAD);
            let mut x1 = if rtl { left } else { right };
            if x1 + MENU_W > vw - EDGE || x1 < EDGE {
                x1 = if rtl { right } else { left };
            }
            // (beside its row where the first level has scrolled to)
            let scrolled = f32::from(self.scroll[0].offset().y);
            let mut y1 = y0 + row_top(&self.items, ix, !self.quick.is_empty()) - PAD + scrolled;
            if y1 + h1 > vh - EDGE {
                y1 = (vh - EDGE - h1).max(EDGE);
            }
            out.push((x1, y1, h1, full1));
        }
        out
    }

    fn render_quick(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut row = crate::i18n::row().h(px(QUICK_H - 1.)).px_1().gap_1().items_center();
        for (i, q) in self.quick.iter().enumerate() {
            let tip = q.tip.clone();
            let action = q.action.boxed_clone();
            let run = q.run.clone();
            let (hover, pressed) = (p.hover, p.pressed);
            row = row.child(
                div()
                    .id(("cm-quick", i))
                    .w(px(36.))
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .text_color(if q.enabled { p.text } else { p.text_tertiary })
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tip.clone()).action(action.as_ref(), Some("Input")).build(window, cx)
                    })
                    .when(q.enabled, |d| {
                        d.hover(move |s| s.bg(hover))
                            .active(move |s| s.bg(pressed))
                            .on_click(cx.listener(move |m, _, window, cx| m.run(run.clone(), window, cx)))
                    })
                    .child(Icon::new(q.icon).size(px(16.))),
            );
        }
        // (the line under the buttons runs to the panel's edges)
        v_flex().child(row).child(div().h(px(1.)).mx(px(-PAD)).bg(p.divider)).into_any_element()
    }

    fn render_row(&self, lv: usize, ix: usize, item: &Item, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let (label, icon, checked, enabled, hint, sub) = match item {
            Item::Separator => {
                return div()
                    .h(px(SEP_H))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .child(div().h(px(1.)).flex_1().bg(p.divider))
                    .into_any_element();
            }
            Item::Label(text) => {
                // (in line with the rows' labels)
                return crate::i18n::row()
                    .h(px(ROW_H))
                    .flex_shrink_0()
                    .px_3()
                    .gap_3()
                    .items_center()
                    .text_xs()
                    .text_color(p.text_secondary)
                    .child(div().w(px(16.)).flex_shrink_0())
                    .child(text.clone())
                    .into_any_element();
            }
            Item::Action { label, icon, checked, enabled, hint, .. } => (label.clone(), *icon, *checked, *enabled, hint.clone(), false),
            Item::Sub { label, icon, .. } => (label.clone(), *icon, false, true, None, true),
        };
        let highlighted = self.hl == Some((lv, ix)) || (lv == 0 && self.open == Some(ix));
        let (hover, pressed) = (p.hover, p.pressed);
        let chevron = if crate::i18n::rtl() { L::ChevronLeft } else { L::ChevronRight };
        div()
            .id(("cm-row", lv * 1000 + ix))
            .h(px(ROW_H))
            .flex_shrink_0()
            .rounded(px(4.))
            .when(highlighted && enabled, |d| d.bg(hover))
            .when(enabled, |d| d.active(move |s| s.bg(pressed)))
            .on_hover(cx.listener(move |m, on: &bool, _, cx| {
                if *on {
                    m.hover(lv, ix, cx)
                }
            }))
            .when(enabled, |d| d.on_click(cx.listener(move |m, _, window, cx| m.activate(lv, ix, window, cx))))
            .child(
                crate::i18n::row()
                    .h_full()
                    .px_3()
                    .gap_3()
                    .text_sm()
                    .items_center()
                    .text_color(if enabled { p.text } else { p.text_tertiary })
                    // a tick in place of the icon of an item that is on; rows without an icon
                    // (spelling suggestions, lists) keep the column, so all labels line up
                    .child(
                        div()
                            .w(px(16.))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .children(if checked { Some(L::Check) } else { icon }.map(|i| Icon::new(i).size(px(16.)))),
                    )
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(label))
                    .children(hint.map(|h| div().flex_shrink_0().text_xs().text_color(p.text_secondary).child(h)))
                    .when(sub, |d| d.child(Icon::new(chevron).size(px(12.)).text_color(p.text_secondary))),
            )
            .into_any_element()
    }
}

impl Render for ContextMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window, cx);
        let bg = theme::menu_bg(&p, cx);
        let animate = theme::animate(cx);
        let rects = self.layout(window.viewport_size());
        let mut panels = Vec::new();
        for (lv, (x, y, h, full)) in rects.into_iter().enumerate() {
            let quick = lv == 0 && !self.quick.is_empty();
            let rows: Vec<AnyElement> = self.level(lv).iter().enumerate().map(|(ix, item)| self.render_row(lv, ix, item, &p, cx)).collect();
            // a level taller than its room scrolls (Language, Encoding), with a scrollbar
            let list: AnyElement = if full > h + 0.5 {
                let list_h = h - 2. * PAD - if quick { QUICK_H } else { 0. } - 2.;
                let handle = self.scroll[lv].clone();
                v_flex()
                    .id(("cm-list", lv))
                    .h(px(list_h))
                    .overflow_y_scroll()
                    .track_scroll(&handle)
                    .vertical_scrollbar(&handle)
                    .children(rows)
                    .into_any_element()
            } else {
                v_flex().children(rows).into_any_element()
            };
            let panel = div()
                .id(("cm-panel", lv))
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(MENU_W))
                .rounded(theme::RADIUS)
                .bg(bg)
                .border_1()
                .border_color(p.border)
                .shadow_lg()
                .text_color(p.text)
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                // (scrolling a menu does not close it, as scrolling elsewhere does)
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .child(v_flex().w_full().px(px(PAD)).py(px(PAD)).when(quick, |d| d.child(self.render_quick(&p, cx))).child(list));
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
        div()
            .id("cm-layer")
            .absolute()
            .inset_0()
            .track_focus(&self.focus)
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

fn level_h(items: &[Item], quick: bool) -> f32 {
    2. * PAD + if quick { QUICK_H } else { 0. } + items.iter().map(item_h).sum::<f32>()
}

fn item_h(item: &Item) -> f32 {
    if matches!(item, Item::Separator) { SEP_H } else { ROW_H }
}

/// The top of row `ix` from the panel's top.
fn row_top(items: &[Item], ix: usize, quick: bool) -> f32 {
    PAD + if quick { QUICK_H } else { 0. } + items.iter().take(ix).map(item_h).sum::<f32>()
}

fn selectable(item: &Item) -> bool {
    matches!(item, Item::Action { enabled: true, .. } | Item::Sub { .. })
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
    use gpui_kit::component::input as ed;
    let (Some(doc), Some(ws)) = (doc.upgrade(), ws.upgrade()) else { return };
    let pos = window.mouse_position();
    let s = crate::settings::get(cx).clone();
    let d = doc.read(cx);
    let editor = d.editor.read(cx);
    let focus = editor.focus_handle(cx);
    let has_selection = !editor.selected_range().is_empty();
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
    let quick = vec![
        quick_button(L::Scissors, t!("Cut"), Box::new(ed::Cut), has_selection),
        quick_button(L::Copy, t!("Copy"), Box::new(ed::Copy), has_selection),
        quick_button(L::ClipboardPaste, t!("Paste"), Box::new(ed::Paste), true),
        quick_button(L::SquareDashedMousePointer, t!("Select all"), Box::new(ed::SelectAll), true),
        quick_button(L::Trash, t!("Delete"), Box::new(ed::Delete), has_selection),
        quick_button(L::Undo2, t!("Undo"), Box::new(ed::Undo), true),
        quick_button(L::Redo2, t!("Redo"), Box::new(ed::Redo), true),
    ];
    let action = |label: &str, icon: Option<L>, command: &str, a: Box<dyn Action>, enabled: bool| Item::Action {
        label: label.to_string().into(),
        icon,
        checked: false,
        enabled,
        hint: hint(command, cx),
        run: dispatch(a),
    };
    let mut items = Vec::new();
    // the spelling suggestions for the misspelled word under the cursor, first
    if s.spell_check
        && let Some((range, suggestions)) = d.misspelling_at(editor.cursor())
    {
        let word = editor.text().slice(range).to_string();
        if suggestions.is_empty() {
            items.push(Item::Action {
                label: t!("No suggestions").into(),
                icon: None,
                checked: false,
                enabled: false,
                hint: None,
                run: Rc::new(|_, _| {}),
            });
        }
        for sug in suggestions.iter().take(6) {
            // (the words alone, as Windows lists them)
            items.push(action(sug, None, "", Box::new(ReplaceMisspelling(sug.clone())), true));
        }
        items.push(Item::Separator);
        items.push(action(t!("Add to dictionary"), Some(L::BookPlus), "", Box::new(AddToDictionary(word.clone())), true));
        items.push(action(t!("Ignore"), Some(L::EyeOff), "", Box::new(IgnoreWord(word)), true));
        items.push(Item::Separator);
    }
    // the selection on the web, with the engine chosen in Settings
    let search = crate::i18n::tf("Search with {engine}", &[("engine", s.web_search.name())]);
    items.push(action(&search, Some(L::Globe), "SearchWeb", Box::new(crate::actions::SearchWeb), has_selection));
    // spelling switched on and off without going to Settings
    items.push(Item::Separator);
    let toggle = |label: &str, icon: L, on: bool, set: fn(&mut rp_core::settings::Settings, bool)| Item::Action {
        label: label.to_string().into(),
        icon: Some(icon),
        checked: on,
        enabled: true,
        hint: None,
        run: Rc::new(move |_, cx| crate::settings::update(cx, |s| set(s, !on))),
    };
    items.push(Item::Sub {
        label: t!("Spelling").into(),
        icon: Some(L::SpellCheck),
        items: vec![
            toggle(t!("Spell checking"), L::SpellCheck, s.spell_check, |s, v| s.spell_check = v),
            toggle(t!("Autocorrect"), L::WandSparkles, s.auto_correct, |s, v| s.auto_correct = v),
        ],
    });
    let restore = window.focused(cx);
    ws.update(cx, |ws, cx| {
        let menu = cx.new(|cx| ContextMenu::new(quick, items, pos, None, restore, window, cx));
        ws.show_context_menu(menu, None, window, cx);
    });
}
