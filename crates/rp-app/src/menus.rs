//! Notepad's menu under the tabs (File, Edit, View, with Preview and the settings gear on the right), the
//! menu button in the title bar that stands in for it while the menu bar is off, and the
//! tab's right-click menu. Menu items carry their actions, so their shortcuts (the user's own,
//! from Settings > Actions) are shown beside them.

use gpui_kit::assets::IconName as L;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Selectable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rp_core::encoding::{self, Eol, TextEncoding};

use std::rc::Rc;

use crate::actions::*;
use crate::ctx_menu::{Anchor, ContextMenu, Fit, Item, Run};
use crate::menu_metrics::MenuMetrics;
use crate::t;
use crate::theme::Palette;
use crate::workspace::{OnPress as _, Workspace, a11y_listener};

fn a(action: impl Action) -> Box<dyn Action> {
    Box::new(action)
}

pub fn menu_bar(p: &Palette, ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let s = crate::settings::get(cx);
    let hidden = s.toolbar_hidden.clone();
    let preview_on = s.preview;
    // rustyfiles' command bar (44 high, 38 in the compact window), or the compact menus' (32)
    let m = MenuMetrics::get(cx);
    let bar_h = m.bar_h(s.compact_window);
    let editor = ws.active_doc().map(|d| d.read(cx).editor.clone());
    let has_selection = editor.as_ref().is_some_and(|e| !e.read(cx).selected_range().is_empty());
    let on_doc = editor.is_some();
    let previewable = ws.active_doc().is_some_and(|d| {
        let d = d.read(cx);
        rp_core::language::preview_kind(&d.language, d.path.as_ref().and_then(|p| p.file_name()).and_then(|n| n.to_str())).is_some()
    });
    let open = ws.menu_open;
    let anchors = ws.menu_anchors.clone();
    let menu = |ix: usize, id: &'static str, label: &'static str, cx: &mut Context<Workspace>| {
        let anchors = anchors.clone();
        let words = crate::i18n::t(label);
        let expand = a11y_listener(cx, move |this, window, cx| set_menu(this, Some(ix), window, cx));
        let click = a11y_listener(cx, move |this, window, cx| set_menu(this, Some(ix), window, cx));
        let collapse = a11y_listener(cx, |this, window, cx| set_menu(this, None, window, cx));
        div()
            .id(id)
            .relative()
            // what screen readers see: a menu of the bar that opens and closes (the button inside
            // is only drawn, so the menu is not there twice)
            .role(Role::MenuItem)
            .aria_label(words)
            .aria_expanded(open == Some(ix))
            .on_a11y_action(AccessibleAction::Expand, expand)
            .on_a11y_action(AccessibleAction::Click, click)
            .on_a11y_action(AccessibleAction::Collapse, collapse)
            // (where the button is: its menu drops from under it)
            .child(
                canvas(
                    move |bounds, _, _| {
                        let mut a = anchors.get();
                        a[ix] = bounds;
                        anchors.set(a);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                Button::new(id)
                    .role(None::<Role>)
                    .ghost()
                    .small()
                    .label(words)
                    .selected(open == Some(ix))
                    // (on mouse down, as menus do; it also keeps the window from being dragged)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            window.prevent_default();
                            cx.stop_propagation();
                            let next = if this.menu_open == Some(ix) { None } else { Some(ix) };
                            set_menu(this, next, window, cx);
                        }),
                    ),
            )
            // once a menu is open, pointing at another one opens it
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                if *hovered && this.menu_open.is_some_and(|o| o != ix) {
                    set_menu(this, Some(ix), window, cx);
                }
            }))
    };
    // (key, icon, words, action) of the buttons after the menus, as in rustyfiles' command bar
    use gpui_kit::component::input as ed;
    let buttons: [ToolButton; 5] = [
        ("cut", L::Scissors, "Cut", a(ed::Cut), has_selection),
        ("copy", L::Copy, "Copy", a(ed::Copy), has_selection),
        ("paste", L::ClipboardPaste, "Paste", a(ed::Paste), on_doc),
        ("undo", L::Undo2, "Undo", a(ed::Undo), on_doc),
        ("redo", L::Redo2, "Redo", a(ed::Redo), on_doc),
    ];
    let tools: Vec<AnyElement> = buttons
        .into_iter()
        .filter(|(key, ..)| !hidden.iter().any(|h| h == key))
        .map(|(key, icon, label, action, enabled)| tool_button(p, key, icon, crate::i18n::t(label), action, enabled, editor.clone(), cx))
        .collect();
    // (the menus as screen readers see them: a menu bar)
    let menus = crate::i18n::row()
        .id("menu-bar")
        .role(Role::MenuBar)
        .gap_0p5()
        .items_center()
        .child(menu(0, "menu-file", "File", cx))
        .child(menu(1, "menu-edit", "Edit", cx))
        .child(menu(2, "menu-view", "View", cx));
    crate::i18n::row()
        .h(px(bar_h))
        .px_1()
        .gap_0p5()
        .items_center()
        .text_sm()
        .child(menus)
        .when(!tools.is_empty(), |d| {
            d.child(div().w(px(1.)).h(px(m.tool_divider_h)).mx_1().bg(p.divider))
                .child(crate::i18n::row().id("toolbar").role(Role::Toolbar).gap_0p5().items_center().children(tools))
        })
        .child(div().flex_1())
        .when(!hidden.iter().any(|h| h == "preview"), |d| d.child(preview_button(p, previewable, preview_on, cx)))
        .child(
            // (as wide as the toolbar's buttons, so that it lines up with Preview beside it)
            bar_button(p, &m, "menu-settings", L::Settings, true)
                .aria_label(t!("Settings"))
                .when_some(crate::ctx_menu::hint("OpenSettings", cx), |d, keys| d.aria_keyshortcuts(keys))
                .tooltip(|window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(t!("Settings")).action(&OpenSettings, None).build(window, cx)
                })
                .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx))),
        )
        .into_any_element()
}

/// The menu button (three bars) in the title bar's corner, in the place of the app's icon while the
/// menu bar is off: a square of `size`, like the New tab button. It opens a short menu with File,
/// Edit, View and Settings, on mouse down as the menu bar's menus.
pub fn menu_button(p: &Palette, size: f32, ws: &Workspace, tooltip: bool, cx: &mut Context<Workspace>) -> AnyElement {
    let open = ws.menu_open == Some(APP_MENU);
    let anchors = ws.menu_anchors.clone();
    let expand = a11y_listener(cx, |this, window, cx| set_menu(this, Some(APP_MENU), window, cx));
    let click = a11y_listener(cx, |this, window, cx| set_menu(this, Some(APP_MENU), window, cx));
    let collapse = a11y_listener(cx, |this, window, cx| set_menu(this, None, window, cx));
    let (hover, pressed) = (p.hover, p.pressed);
    div()
        .id("menu-button")
        .relative()
        .role(Role::Button)
        .aria_label(t!("Menu"))
        .aria_expanded(open)
        .on_a11y_action(AccessibleAction::Expand, expand)
        .on_a11y_action(AccessibleAction::Click, click)
        .on_a11y_action(AccessibleAction::Collapse, collapse)
        .size(px(size))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::theme::RADIUS_SM)
        .text_color(p.text_secondary)
        .when(open, |d| d.bg(pressed))
        .when(!open, |d| d.hover(move |s| s.bg(hover)))
        // (not over its open menu, as the tabs')
        .when(tooltip, |d| d.tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(t!("Menu")).build(window, cx)))
        // (where the button is: its menu drops from under it)
        .child(
            canvas(
                move |bounds, _, _| {
                    let mut a = anchors.get();
                    a[APP_MENU] = bounds;
                    anchors.set(a);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
        .child(Icon::new(L::Menu).size(px(16.)))
        // (also keeps the window from being dragged or maximised by it)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                let next = if this.menu_open == Some(APP_MENU) { None } else { Some(APP_MENU) };
                set_menu(this, next, window, cx);
            }),
        )
        .into_any_element()
}

/// The Preview switch beside Settings: pressed while the preview is shown, usable only on a
/// document that has one (Markdown, CSV, TSV, JSON); the setting itself stays as it is on others.
fn preview_button(p: &Palette, previewable: bool, on: bool, cx: &mut Context<Workspace>) -> AnyElement {
    let shown = previewable && on;
    bar_button(p, &MenuMetrics::get(cx), "tool-preview", L::Eye, previewable)
        .aria_label(t!("Preview"))
        .aria_toggled(if shown { Toggled::True } else { Toggled::False })
        .when_some(crate::ctx_menu::hint("TogglePreview", cx), |d, keys| d.aria_keyshortcuts(keys))
        .when(shown, |d| d.bg(p.pressed))
        .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(t!("Preview")).action(&TogglePreview, None).build(window, cx))
        .when(previewable, |d| d.on_press(cx, |_, _, cx| crate::settings::update(cx, |s| s.preview = !s.preview)))
        .into_any_element()
}

/// A toolbar button: its settings key, icon, words, action, and whether it can be used now.
type ToolButton = (&'static str, L, &'static str, Box<dyn Action>, bool);

/// One button of the bar: rustyfiles' command button (see `bar_button`). It runs
/// an editor action on the active document, as its menu item does.
#[allow(clippy::too_many_arguments)]
fn tool_button(
    p: &Palette,
    key: &str,
    icon: L,
    label: &'static str,
    action: Box<dyn Action>,
    enabled: bool,
    editor: Option<Entity<gpui_kit::component::input::EditorState>>,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let tip_action = action.boxed_clone();
    // ("input::Undo" is the command "Undo", as in the menus)
    let keys = crate::ctx_menu::hint(action.name().rsplit("::").next().unwrap_or_default(), cx);
    bar_button(p, &MenuMetrics::get(cx), SharedString::from(format!("tool-{key}")), icon, enabled)
        .aria_label(label)
        .when_some(keys, |d, keys| d.aria_keyshortcuts(keys))
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(label).action(tip_action.as_ref(), Some("Input")).build(window, cx)
        })
        .when(enabled, |d| {
            d.on_click(cx.listener(move |_, _, window, cx| {
                let Some(editor) = editor.as_ref() else { return };
                // the editor gets the focus back, then does what its menu item does
                let focus = editor.read(cx).focus_handle(cx);
                focus.focus(window, cx);
                focus.dispatch_action(action.as_ref(), window, cx);
            }))
        })
        .into_any_element()
}

/// rustyfiles' command button: 36 × 32 (30 × 26 with Compact menus, see `menu_metrics`), a 16 px
/// icon, rounded 6, a hover and a pressed shade. A button for screen readers too (the caller names
/// it); a disabled one says so.
fn bar_button(p: &Palette, m: &MenuMetrics, id: impl Into<ElementId>, icon: L, enabled: bool) -> Stateful<Div> {
    let (hover, pressed) = (p.hover, p.pressed);
    div()
        .id(id)
        .role(Role::Button)
        .when(!enabled, |d| d.a11y_synthetic_children(|b| b.parent_node().set_disabled()))
        .w(px(m.tool_w))
        .h(px(m.tool_h))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::theme::RADIUS_SM)
        .text_color(if enabled { p.text } else { p.text_tertiary })
        .when(enabled, |d| d.hover(move |s| s.bg(hover)).active(move |s| s.bg(pressed)))
        .child(Icon::new(icon).size(px(m.tool_icon)))
}

/// The menu button's menu, after the bar's File (0), Edit (1) and View (2), in `Workspace::menu_open`
/// and `menu_anchors`.
pub const APP_MENU: usize = 3;

/// Opens menu `ix` of the bar, or the menu button's (`APP_MENU`), replacing the menu that is open;
/// `None` closes the menus.
/// The menus are built when they open, so they show the current state (ticks, recent files), and
/// drawn by `ctx_menu` like the editor's right-click menu.
pub fn set_menu(this: &mut Workspace, ix: Option<usize>, window: &mut Window, cx: &mut Context<Workspace>) {
    this.menu_gen += 1;
    let generation = this.menu_gen;
    this.menu_open = ix;
    cx.notify();
    let Some(ix) = ix else {
        if let Some(menu) = this.open_menu().cloned() {
            menu.update(cx, |m, cx| m.close(window, cx));
        }
        return;
    };
    let ws = cx.entity().downgrade();
    let anchor = this.menu_anchors.get()[ix];
    // Built after this update: the menus read the workspace (ticks, the current file), which
    // cannot be read while it is being updated.
    window.defer(cx, move |window, cx| {
        let Some(entity) = ws.upgrade() else { return };
        let (restore, focus) = {
            let w = entity.read(cx);
            if w.menu_gen != generation {
                return;
            }
            // (a menu that replaces another gives the focus back to what had it before the first)
            let restore = w.open_menu().and_then(|m| m.read(cx).restore_focus()).or_else(|| window.focused(cx));
            let focus = w.active_doc().map(|d| d.read(cx).editor.read(cx).focus_handle(cx)).unwrap_or_else(|| w.focus_handle(cx));
            (restore, focus)
        };
        let items = {
            let st = DocState::read(entity.read(cx), cx);
            let b = Build { focus, cx };
            match ix {
                0 => file_items(&b, &ws, &st),
                1 => edit_items(&b, &st),
                2 => view_items(&b, &ws, &st),
                _ => vec![
                    sub(t!("File"), L::FileText, file_items(&b, &ws, &st)),
                    sub(t!("Edit"), L::SquarePen, edit_items(&b, &st)),
                    sub(t!("View"), L::Eye, view_items(&b, &ws, &st)),
                    Item::Separator,
                    b.cmd(t!("Settings"), L::Settings, a(OpenSettings)),
                ],
            }
        };
        // (Left and Right go round the bar's menus; the menu button's has none beside it)
        let bar = (ix != APP_MENU).then(|| (ws.clone(), ix));
        let anchor = Anchor { bounds: anchor, above: false, bar };
        let name = [t!("File"), t!("Edit"), t!("View"), t!("Menu")][ix.min(APP_MENU)];
        let menu = cx.new(|cx| {
            let menu = ContextMenu::new(Vec::new(), items, anchor.bounds.origin, Some(anchor), restore, window, cx).named(name);
            // (the menu button's few short rows: as wide as their text)
            if ix == APP_MENU { menu.fit_to_text(window) } else { menu }
        });
        entity.update(cx, |w, cx| w.show_context_menu(menu, Some(ix), window, cx));
    });
}

/// Building the bar's menus: a row does its action, sent to the editor (or the window when no
/// document is open) as from its keys, and shows the action's shortcut.
struct Build<'a> {
    focus: FocusHandle,
    cx: &'a App,
}

impl Build<'_> {
    fn run(&self, action: Box<dyn Action>) -> Run {
        let focus = self.focus.clone();
        Rc::new(move |window, cx| {
            focus.focus(window, cx);
            focus.dispatch_action(action.as_ref(), window, cx);
        })
    }

    fn item(&self, label: &str, icon: L, action: Box<dyn Action>, enabled: bool, checked: bool) -> Item {
        // ("rustypad::Save" and "input::Undo" are the commands "Save" and "Undo")
        let command = action.name().rsplit("::").next().unwrap_or_default();
        Item::Action {
            label: label.to_string().into(),
            icon: Some(icon),
            checked,
            enabled,
            hint: crate::ctx_menu::hint(command, self.cx),
            note: None,
            run: self.run(action),
        }
    }

    fn cmd(&self, label: &str, icon: L, action: Box<dyn Action>) -> Item {
        self.item(label, icon, action, true, false)
    }

    /// An item that is grayed out unless `enabled` (when it would do nothing now).
    fn cmd_if(&self, label: &str, icon: L, action: Box<dyn Action>, enabled: bool) -> Item {
        self.item(label, icon, action, enabled, false)
    }

    /// An item that is on or off (a tick in place of its icon while on).
    fn toggle(&self, label: &str, icon: L, on: bool, action: Box<dyn Action>) -> Item {
        self.item(label, icon, action, true, on)
    }

    fn toggle_if(&self, label: &str, icon: L, on: bool, action: Box<dyn Action>, enabled: bool) -> Item {
        self.item(label, icon, action, enabled, on)
    }
}

fn sub(label: &str, icon: L, items: Vec<Item>) -> Item {
    sub_if(label, icon, items, true)
}

/// A submenu that is grayed out (and does not open) unless `enabled`.
fn sub_if(label: &str, icon: L, items: Vec<Item>, enabled: bool) -> Item {
    Item::Sub { label: label.to_string().into(), icon: Some(icon), enabled, items, fit: Fit::Menu }
}

/// A list's submenu (Language, Line ending): as `sub_if`, as wide as its longest row's text.
fn list_sub_if(label: &str, icon: L, items: Vec<Item>, enabled: bool) -> Item {
    Item::Sub { label: label.to_string().into(), icon: Some(icon), enabled, items, fit: Fit::Text }
}

/// A list's choices as rows: the words alone, the current one ticked, each section under its
/// heading (and a divider, unless the section is the first thing in the list).
pub fn choice_items(choices: Vec<Choice>) -> Vec<Item> {
    let mut items = Vec::with_capacity(choices.len());
    for c in choices {
        if let Some(heading) = c.heading {
            if !items.is_empty() {
                items.push(Item::Separator);
            }
            items.push(Item::Label(heading));
        }
        items.push(Item::Action { label: c.label, icon: None, checked: c.checked, enabled: true, hint: None, note: c.note, run: c.run });
    }
    items
}

/// What the active document allows now. An item that would do nothing is grayed out, as Notepad
/// does (Cut and Copy without a selection, Preview of a language that has none). Read when a menu
/// opens (the menus are built then), from the editor's text without copying it.
#[derive(Default)]
pub struct DocState {
    /// A document is shown (not Settings).
    pub doc: bool,
    pub file: bool,
    /// Save would write something: unsaved changes, no file yet, or a file changed on disk meanwhile.
    pub save: bool,
    /// Revert to saved would change something.
    pub revert: bool,
    /// A document of this window has unsaved changes (Save all).
    pub any_dirty: bool,
    pub text: bool,
    pub selection: bool,
    pub all_selected: bool,
    /// Something to act on: the selection, else the word at the cursor (Search with, Convert case).
    pub word: bool,
    pub move_up: bool,
    pub move_down: bool,
    pub join: bool,
    /// Two lines or more to sort, reverse or make unique (the selected ones, else the whole text).
    pub sort: bool,
    pub trim: bool,
    pub comment: bool,
    /// The text is JSON, or looks like it (Format and Minify JSON).
    pub json: bool,
    pub preview: bool,
    pub folds: bool,
    pub paste: bool,
    pub zoom: u16,
}

/// Larger texts are not searched for trailing whitespace when a menu opens (Trim stays available).
const TRIM_SCAN_MAX: usize = 16 * 1024 * 1024;

impl DocState {
    pub fn read(ws: &Workspace, cx: &App) -> Self {
        use ropey::LineType::LF;
        let s = crate::settings::get(cx);
        let mut st = DocState {
            any_dirty: ws.tabs.iter().filter_map(|t| t.doc()).any(|d| d.read(cx).dirty),
            paste: cx.read_from_clipboard().and_then(|c| c.text()).is_some_and(|t| !t.is_empty()),
            zoom: s.zoom,
            ..Default::default()
        };
        let Some(d) = ws.active_doc() else { return st };
        let d = d.read(cx);
        let e = d.editor.read(cx);
        let rope = e.text();
        let len = rope.len();
        let sel = e.selected_range();
        st.doc = true;
        st.file = d.path.is_some();
        st.save = !st.file || d.dirty || d.conflict;
        // (a file that changed on disk is reloaded by itself unless that is switched off)
        st.revert = st.file && (d.dirty || d.conflict || !s.reload_changed_files);
        st.text = len > 0;
        st.selection = !sel.is_empty();
        st.all_selected = sel.start == 0 && sel.end >= len;
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let cursor = e.cursor().min(len);
        st.word = if st.selection {
            e.selected_text().chars().any(|c| !c.is_whitespace())
        } else {
            rope.chars_at(cursor).next().is_some_and(is_word) || rope.chars_at(cursor).prev().is_some_and(is_word)
        };
        // the lines the selection touches, as the line operations take them (`text_ops::line_span`)
        let lines = rope.len_lines(LF);
        let mut end = sel.end.min(len);
        if end > sel.start && rope.byte(end - 1) == b'\n' {
            end -= 1;
        }
        let (first, last) = (rope.byte_to_line_idx(sel.start.min(len), LF), rope.byte_to_line_idx(end, LF));
        st.move_up = first > 0;
        st.move_down = last + 1 < lines;
        st.join = last > first || last + 1 < lines;
        // (a last line break does not make another line to sort)
        let whole = if len > 0 && rope.byte(len - 1) == b'\n' { lines - 1 } else { lines };
        st.sort = last > first || whole > 1;
        st.trim = len > TRIM_SCAN_MAX || rp_core::text_ops::has_trailing_whitespace(rope.chunks());
        let lang = rp_core::language::by_id(&d.language).filter(|_| !d.language.is_empty());
        st.comment = lang.is_some_and(|l| !l.line_comment.is_empty() || !l.block_comment.0.is_empty());
        st.json = d.language == "json" || rope.chars().find(|c| !c.is_whitespace()).is_some_and(|c| c == '{' || c == '[');
        let name = d.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string());
        st.preview = rp_core::language::preview_kind(&d.language, name.as_deref()).is_some();
        st.folds = s.folding && !e.fold_candidates().is_empty();
        st
    }
}

fn file_items(b: &Build, ws: &WeakEntity<Workspace>, st: &DocState) -> Vec<Item> {
    let cx = b.cx;
    let mut recent: Vec<Item> = crate::settings::get(cx)
        .recent_files
        .iter()
        .take(20)
        .map(|path| {
            let (ws, p) = (ws.clone(), path.clone());
            Item::Action {
                label: path.clone().into(),
                icon: None,
                checked: false,
                enabled: true,
                hint: None,
                note: None,
                run: Rc::new(move |window, cx| {
                    if let Some(ws) = ws.upgrade() {
                        ws.update(cx, |ws, cx| ws.open_path(p.clone().into(), window, cx));
                    }
                }),
            }
        })
        .collect();
    if recent.is_empty() {
        recent.push(Item::Action {
            label: t!("No recent files").into(),
            icon: None,
            checked: false,
            enabled: false,
            hint: None,
            note: None,
            run: Rc::new(|_, _| {}),
        });
    } else {
        recent.push(Item::Separator);
        recent.push(Item::Action {
            label: t!("Clear recent files").into(),
            icon: Some(L::Eraser),
            checked: false,
            enabled: true,
            hint: None,
            note: None,
            run: Rc::new(|_, cx| crate::settings::update_quiet(cx, |s| s.recent_files.clear())),
        });
    }
    let mut items = vec![
        b.cmd(t!("New tab"), L::SquarePlus, a(NewTab)),
        b.cmd(t!("New window"), L::AppWindow, a(NewWindow)),
        b.cmd(t!("Open…"), L::FolderOpen, a(Open)),
        // (as wide as the longest path, or shortened in their middle: the menu does both)
        Item::Sub { label: t!("Recent").into(), icon: Some(L::Clock), enabled: true, items: recent, fit: Fit::Paths },
        Item::Separator,
        b.cmd_if(t!("Save"), L::Save, a(Save), st.save),
        b.cmd_if(t!("Save as…"), L::FilePen, a(SaveAs), st.doc),
        b.cmd_if(t!("Save all"), L::SaveAll, a(SaveAll), st.any_dirty),
        Item::Separator,
    ];
    // printing is not ported to macOS yet (rp_win::print has stubs there)
    if rp_win::print::AVAILABLE {
        items.push(b.cmd_if(t!("Print…"), L::Printer, a(Print), st.doc));
    }
    items.extend([
        b.cmd_if(t!("Revert to saved"), L::RotateCcw, a(Revert), st.revert),
        sub_if(t!("Reopen with encoding"), L::Binary, choice_items(encoding_choices(ws, true, cx)), st.file),
        Item::Separator,
        b.cmd_if(t!("Open containing folder"), L::FolderSearch, a(OpenContainingFolder), st.file),
        b.cmd_if(t!("Copy file path"), L::Link, a(CopyFilePath), st.file),
        Item::Separator,
        b.cmd(t!("Close tab"), L::X, a(CloseTab)),
        b.cmd(t!("Close window"), L::SquareX, a(CloseWindow)),
        b.cmd(t!("Exit"), L::LogOut, a(Quit)),
    ]);
    items
}

fn edit_items(b: &Build, st: &DocState) -> Vec<Item> {
    use gpui_kit::component::input as ed;
    let search = crate::i18n::tf("Search with {engine}", &[("engine", crate::settings::get(b.cx).web_search.name())]);
    let doc = st.doc;
    vec![
        // (gpui-component does not tell whether there is something to undo or redo)
        b.cmd_if(t!("Undo"), L::Undo2, a(ed::Undo), doc),
        b.cmd_if(t!("Redo"), L::Redo2, a(ed::Redo), doc),
        Item::Separator,
        b.cmd_if(t!("Cut"), L::Scissors, a(ed::Cut), st.selection),
        b.cmd_if(t!("Copy"), L::Copy, a(ed::Copy), st.selection),
        b.cmd_if(t!("Paste"), L::ClipboardPaste, a(ed::Paste), doc && st.paste),
        // (Notepad's Delete item needs a selection, although the Del key also removes the next character)
        b.cmd_if(t!("Delete"), L::Trash, a(ed::Delete), st.selection),
        Item::Separator,
        b.cmd_if(t!("Find"), L::Search, a(Find), doc),
        b.cmd_if(t!("Find next"), L::ArrowDown, a(FindNext), doc),
        b.cmd_if(t!("Find previous"), L::ArrowUp, a(FindPrevious), doc),
        b.cmd_if(t!("Replace"), L::Replace, a(Replace), doc),
        b.cmd_if(t!("Go to line…"), L::ArrowRightToLine, a(GoToLine), doc),
        b.cmd_if(&search, L::Globe, a(SearchWeb), st.word),
        Item::Separator,
        b.cmd_if(t!("Select all"), L::SquareDashedMousePointer, a(ed::SelectAll), st.text && !st.all_selected),
        b.cmd_if(t!("Select line"), L::TextCursorInput, a(SelectLine), st.text),
        b.cmd_if(t!("Time/Date"), L::CalendarClock, a(InsertTimeDate), doc),
        Item::Separator,
        sub_if(
            t!("Line operations"),
            L::Rows3,
            vec![
                b.cmd_if(t!("Duplicate line"), L::CopyPlus, a(DuplicateLine), doc),
                b.cmd_if(t!("Delete line"), L::Trash, a(DeleteLine), st.text),
                b.cmd_if(t!("Move line up"), L::ArrowUp, a(MoveLineUp), st.move_up),
                b.cmd_if(t!("Move line down"), L::ArrowDown, a(MoveLineDown), st.move_down),
                b.cmd_if(t!("Join lines"), L::Merge, a(JoinLines), st.join),
                Item::Separator,
                b.cmd_if(t!("Sort lines ascending"), L::ArrowDownAZ, a(SortLinesAscending), st.sort),
                b.cmd_if(t!("Sort lines descending"), L::ArrowDownZA, a(SortLinesDescending), st.sort),
                b.cmd_if(t!("Remove duplicate lines"), L::ListX, a(RemoveDuplicateLines), st.sort),
                b.cmd_if(t!("Reverse lines"), L::ArrowDownUp, a(ReverseLines), st.sort),
                Item::Separator,
                b.cmd_if(t!("Trim trailing whitespace"), L::Eraser, a(TrimTrailingWhitespace), st.trim),
            ],
            doc,
        ),
        sub_if(
            t!("Convert case"),
            L::CaseSensitive,
            vec![
                b.cmd(t!("UPPERCASE"), L::CaseUpper, a(UpperCase)),
                b.cmd(t!("lowercase"), L::CaseLower, a(LowerCase)),
                b.cmd(t!("Title Case"), L::Type, a(TitleCase)),
            ],
            st.word,
        ),
        b.cmd_if(t!("Toggle comment"), L::MessageSquareCode, a(ToggleComment), st.comment),
        sub_if(
            t!("JSON"),
            L::Braces,
            vec![
                b.cmd(t!("Format JSON"), L::ListIndentIncrease, a(FormatJson)),
                b.cmd(t!("Minify JSON"), L::FoldHorizontal, a(MinifyJson)),
            ],
            st.json,
        ),
    ]
}

fn view_items(b: &Build, ws: &WeakEntity<Workspace>, st: &DocState) -> Vec<Item> {
    let cx = b.cx;
    let s = crate::settings::get(cx);
    let wrap = ws.upgrade().and_then(|w| w.read(cx).active_doc().map(|d| d.read(cx).word_wrap_on(cx))).unwrap_or(s.word_wrap);
    vec![
        sub(
            t!("Zoom"),
            L::ZoomIn,
            vec![
                b.cmd_if(t!("Zoom in"), L::ZoomIn, a(ZoomIn), st.zoom < rp_core::settings::ZOOM_MAX),
                b.cmd_if(t!("Zoom out"), L::ZoomOut, a(ZoomOut), st.zoom > rp_core::settings::ZOOM_MIN),
                b.cmd_if(t!("Restore default zoom"), L::Scan, a(ZoomReset), st.zoom != 100),
            ],
        ),
        Item::Separator,
        b.toggle(t!("Status bar"), L::PanelBottom, s.status_bar, a(ToggleStatusBar)),
        b.toggle_if(t!("Word wrap"), L::TextWrap, wrap, a(ToggleWordWrap), st.doc),
        b.toggle(t!("Line numbers"), L::ListOrdered, s.line_numbers, a(ToggleLineNumbers)),
        b.toggle(t!("Minimap"), L::Map, s.minimap, a(ToggleMinimap)),
        b.toggle_if(t!("Preview"), L::Eye, s.preview, a(TogglePreview), st.preview),
        b.toggle(t!("Show whitespace"), L::Pilcrow, s.show_whitespace, a(ToggleWhitespace)),
        Item::Separator,
        // (gpui-component does not tell what is folded, only what can be)
        b.cmd_if(t!("Fold all"), L::FoldVertical, a(FoldAll), st.folds),
        b.cmd_if(t!("Unfold all"), L::UnfoldVertical, a(UnfoldAll), st.folds),
        Item::Separator,
        list_sub_if(t!("Language"), L::FileCode, choice_items(language_choices(ws, cx)), st.doc),
        sub_if(t!("Encoding"), L::Binary, choice_items(encoding_choices(ws, false, cx)), st.doc),
        list_sub_if(t!("Line ending"), L::CornerDownLeft, choice_items(eol_choices(ws, cx)), st.doc),
        Item::Separator,
        b.cmd(t!("Command palette"), L::Command, a(CommandPalette)),
        b.cmd(t!("Full screen"), L::Maximize, a(ToggleFullScreen)),
    ]
}

/// One choice of a list (language, encoding, line ending), for the menu bar's menus and the
/// status bar's lists alike.
pub struct Choice {
    pub label: SharedString,
    pub checked: bool,
    /// The heading of the section this choice starts.
    pub heading: Option<SharedString>,
    /// A word or two beside the label ("Greek").
    pub note: Option<SharedString>,
    pub run: Run,
}

fn on_workspace(ws: &WeakEntity<Workspace>, f: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static) -> Run {
    let ws = ws.clone();
    Rc::new(move |window, cx| {
        if let Some(ws) = ws.upgrade() {
            ws.update(cx, |ws, cx| f(ws, window, cx));
        }
    })
}

/// The Language list: plain text, then the languages in sections (`rp_core::language::Category`).
pub fn language_choices(ws: &WeakEntity<Workspace>, cx: &App) -> Vec<Choice> {
    use rp_core::language::{self, Category};
    let current = ws.upgrade().and_then(|w| w.read(cx).active_doc().map(|d| d.read(cx).language.clone()));
    let choice = |l: &language::Language, heading: Option<&str>| {
        let id = l.id.to_string();
        Choice {
            label: crate::i18n::t(l.name).into(),
            checked: current.as_deref() == Some(l.id),
            heading: heading.map(SharedString::from),
            note: None,
            run: on_workspace(ws, move |ws, window, cx| ws.set_language(id.clone(), window, cx)),
        }
    };
    let mut out = vec![choice(&language::PLAIN, None)];
    for cat in Category::ALL {
        let heading = match cat {
            Category::Data => t!("Markup and data"),
            Category::Web => t!("Web"),
            Category::Scripting => t!("Scripting"),
            Category::Systems => t!("Systems"),
            Category::Applications => t!("Applications"),
            Category::Functional => t!("Functional"),
            Category::Tools => t!("Shell and build"),
        };
        let langs = language::LANGUAGES.iter().filter(|l| language::category(l.id) == Some(cat));
        for (i, l) in langs.enumerate() {
            out.push(choice(l, (i == 0).then_some(heading)));
        }
    }
    out
}

/// An encoding list (Encoding, Reopen with encoding), in sections (`rp_core::encoding::Region`).
pub fn encoding_choices(ws: &WeakEntity<Workspace>, reopen: bool, cx: &App) -> Vec<Choice> {
    use encoding::{Region, Script};
    let current = current_format(ws, cx).map(|(e, _)| e);
    let mut out = Vec::new();
    for (region, list) in encoding::sections() {
        let heading = match region {
            Region::Unicode => t!("Unicode"),
            Region::European => t!("European"),
            Region::Cyrillic => t!("Cyrillic"),
            Region::MiddleEastern => t!("Middle Eastern"),
            Region::EastAsian => t!("East Asian"),
            Region::SoutheastAsian => t!("Southeast Asian"),
        };
        for (i, (enc, script)) in list.into_iter().enumerate() {
            let note = script.map(|s| match s {
                Script::WesternEuropean => t!("Western European"),
                Script::CentralEuropean => t!("Central European"),
                Script::Baltic => t!("Baltic"),
                Script::Greek => t!("Greek"),
                Script::Turkish => t!("Turkish"),
                Script::Russian => t!("Russian"),
                Script::Ukrainian => t!("Ukrainian"),
                Script::Dos => "DOS",
                Script::Hebrew => t!("Hebrew"),
                Script::Arabic => t!("Arabic"),
                Script::Japanese => t!("Japanese"),
                Script::SimplifiedChinese => t!("Simplified Chinese"),
                Script::TraditionalChinese => t!("Traditional Chinese"),
                Script::Korean => t!("Korean"),
                Script::Thai => t!("Thai"),
                Script::Vietnamese => t!("Vietnamese"),
            });
            out.push(Choice {
                label: encoding_label(enc).into(),
                checked: current == Some(enc),
                heading: (i == 0).then(|| heading.into()),
                note: note.map(SharedString::from),
                run: on_workspace(ws, move |ws, window, cx| ws.set_encoding(enc, reopen, window, cx)),
            });
        }
    }
    out
}

pub fn eol_choices(ws: &WeakEntity<Workspace>, cx: &App) -> Vec<Choice> {
    let current = current_format(ws, cx).map(|(_, e)| e);
    Eol::ALL
        .into_iter()
        .map(|eol| Choice {
            label: eol.display_name().into(),
            checked: current == Some(eol),
            heading: None,
            note: None,
            run: on_workspace(ws, move |ws, window, cx| ws.set_eol(eol, window, cx)),
        })
        .collect()
}

/// The active document's encoding and line ending (the lists tick them).
fn current_format(ws: &WeakEntity<Workspace>, cx: &App) -> Option<(TextEncoding, Eol)> {
    ws.upgrade().and_then(|w| w.read(cx).active_doc().map(|d| (d.read(cx).encoding, d.read(cx).eol)))
}

pub fn encoding_label(enc: TextEncoding) -> String {
    match enc {
        TextEncoding::Utf8Bom => t!("UTF-8 with BOM").to_string(),
        other => other.display_name(),
    }
}

/// The right-click menu of tab `ix`, drawn like the app's other menus (`ctx_menu`).
pub fn tab_context_menu<E: InteractiveElement + IntoElement + 'static>(el: E, ix: usize, ws: WeakEntity<Workspace>) -> AnyElement {
    el.on_mouse_down(MouseButton::Right, move |_, window, cx| {
        let Some(entity) = ws.upgrade() else { return };
        let path = entity.read(cx).tabs.get(ix).and_then(|t| t.doc()).and_then(|d| d.read(cx).path.clone());
        let on = |f: fn(&mut Workspace, usize, &mut Window, &mut Context<Workspace>)| -> Run {
            let ws = ws.clone();
            Rc::new(move |window, cx| {
                if let Some(ws) = ws.upgrade() {
                    ws.update(cx, |ws, cx| f(ws, ix, window, cx));
                }
            })
        };
        let row = |label: &str, icon: L, run: Run| Item::Action {
            label: label.to_string().into(),
            icon: Some(icon),
            checked: false,
            enabled: true,
            hint: None,
            note: None,
            run,
        };
        let mut items = vec![
            row(t!("Close tab"), L::X, on(|ws, ix, w, cx| ws.close_tab(ix, w, cx))),
            row(t!("Close other tabs"), L::CopyX, on(|ws, ix, w, cx| ws.close_others(ix, w, cx))),
            row(t!("Close tabs to the right"), L::PanelRightClose, on(|ws, ix, w, cx| ws.close_to_right(ix, w, cx))),
            Item::Separator,
            row(t!("Reopen closed tab"), L::ArchiveRestore, on(|ws, _, w, cx| ws.reopen_closed(w, cx))),
        ];
        if let Some(path) = path {
            let (p1, p2) = (path.clone(), path);
            items.push(Item::Separator);
            items.push(row(
                t!("Copy file path"),
                L::Link,
                Rc::new(move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(p1.display().to_string()))),
            ));
            items.push(row(t!("Open containing folder"), L::FolderSearch, Rc::new(move |_, _| rp_win::system::reveal(&p2))));
        }
        let pos = window.mouse_position();
        let restore = entity.read(cx).open_menu().and_then(|m| m.read(cx).restore_focus()).or_else(|| window.focused(cx));
        // (as wide as its longest row's text, as the status bar's short lists)
        let menu = cx.new(|cx| ContextMenu::new(Vec::new(), items, pos, None, restore, window, cx).fit_to_text(window));
        entity.update(cx, |w, cx| w.show_context_menu(menu, None, window, cx));
    })
    .into_any_element()
}
