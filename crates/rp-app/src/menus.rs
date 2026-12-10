//! Notepad's menu under the tabs (File, Edit, View, with Preview and the settings gear on the right) and the
//! tab's right-click menu. Menu items carry their actions, so their shortcuts (the user's own,
//! from Settings > Actions) are shown beside them.

use gpui_kit::assets::IconName as L;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Icon, Selectable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rp_core::encoding::{Eol, TextEncoding};

use std::rc::Rc;

use crate::actions::*;
use crate::ctx_menu::{Anchor, ContextMenu, Item, Run};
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
    // rustyfiles' command bar: 44 high, 38 in the compact window
    let bar_h = if s.compact_window { 38. } else { 44. };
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
            d.child(div().w(px(1.)).h(px(20.)).mx_1().bg(p.divider))
                .child(crate::i18n::row().id("toolbar").role(Role::Toolbar).gap_0p5().items_center().children(tools))
        })
        .child(div().flex_1())
        .when(!hidden.iter().any(|h| h == "preview"), |d| d.child(preview_button(p, previewable, preview_on, cx)))
        .child(
            // (rustyfiles' Settings button: 32 × 32, as its command buttons are high)
            bar_button(p, "menu-settings", L::Settings, true)
                .aria_label(t!("Settings"))
                .when_some(crate::ctx_menu::hint("OpenSettings", cx), |d, keys| d.aria_keyshortcuts(keys))
                .w(px(32.))
                .tooltip(|window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(t!("Settings")).action(&OpenSettings, None).build(window, cx)
                })
                .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx))),
        )
        .into_any_element()
}

/// The Preview switch beside Settings: pressed while the preview is shown, usable only on a
/// document that has one (Markdown, CSV, TSV, JSON); the setting itself stays as it is on others.
fn preview_button(p: &Palette, previewable: bool, on: bool, cx: &mut Context<Workspace>) -> AnyElement {
    let shown = previewable && on;
    bar_button(p, "tool-preview", L::Eye, previewable)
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

/// One button of the bar: rustyfiles' command button (36 × 32, a 16 px icon, rounded 6). It runs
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
    bar_button(p, SharedString::from(format!("tool-{key}")), icon, enabled)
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

/// rustyfiles' command button: 36 × 32, a 16 px icon, rounded 6, a hover and a pressed shade.
/// A button for screen readers too (the caller names it); a disabled one says so.
fn bar_button(p: &Palette, id: impl Into<ElementId>, icon: L, enabled: bool) -> Stateful<Div> {
    let (hover, pressed) = (p.hover, p.pressed);
    div()
        .id(id)
        .role(Role::Button)
        .when(!enabled, |d| d.a11y_synthetic_children(|b| b.parent_node().set_disabled()))
        .w(px(36.))
        .h(px(32.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(crate::theme::RADIUS_SM)
        .text_color(if enabled { p.text } else { p.text_tertiary })
        .when(enabled, |d| d.hover(move |s| s.bg(hover)).active(move |s| s.bg(pressed)))
        .child(Icon::new(icon).size(px(16.)))
}

/// Opens menu `ix` of the bar (replacing the menu that is open), or closes the menus (`None`).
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
            let b = Build { focus, cx };
            match ix {
                0 => file_items(&b, &ws),
                1 => edit_items(&b),
                _ => view_items(&b, &ws),
            }
        };
        let anchor = Anchor { bounds: anchor, above: false, bar: Some((ws.clone(), ix)) };
        let name = [t!("File"), t!("Edit"), t!("View")][ix.min(2)];
        let menu = cx.new(|cx| ContextMenu::new(Vec::new(), items, anchor.bounds.origin, Some(anchor), restore, window, cx).named(name));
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
            run: self.run(action),
        }
    }

    fn cmd(&self, label: &str, icon: L, action: Box<dyn Action>) -> Item {
        self.item(label, icon, action, true, false)
    }

    fn cmd_if(&self, label: &str, icon: L, action: Box<dyn Action>, enabled: bool) -> Item {
        self.item(label, icon, action, enabled, false)
    }

    /// An item that is on or off (a tick in place of its icon while on).
    fn toggle(&self, label: &str, icon: L, on: bool, action: Box<dyn Action>) -> Item {
        self.item(label, icon, action, true, on)
    }
}

fn sub(label: &str, icon: L, items: Vec<Item>) -> Item {
    Item::Sub { label: label.to_string().into(), icon: Some(icon), items }
}

/// A list's choices as rows: the words alone, the current one ticked.
pub fn choice_items(choices: Vec<Choice>) -> Vec<Item> {
    choices
        .into_iter()
        .map(|c| Item::Action { label: c.label, icon: None, checked: c.checked, enabled: true, hint: None, run: c.run })
        .collect()
}

fn file_items(b: &Build, ws: &WeakEntity<Workspace>) -> Vec<Item> {
    let cx = b.cx;
    let has_file = ws.upgrade().and_then(|w| w.read(cx).active_doc().map(|d| d.read(cx).path.is_some())).unwrap_or(false);
    let has_doc = ws.upgrade().is_some_and(|w| w.read(cx).active_doc().is_some());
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
                run: Rc::new(move |window, cx| {
                    if let Some(ws) = ws.upgrade() {
                        ws.update(cx, |ws, cx| ws.open_path(p.clone().into(), None, None, window, cx));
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
            run: Rc::new(|_, cx| crate::settings::update_quiet(cx, |s| s.recent_files.clear())),
        });
    }
    vec![
        b.cmd(t!("New tab"), L::SquarePlus, a(NewTab)),
        b.cmd(t!("New window"), L::AppWindow, a(NewWindow)),
        b.cmd(t!("Open…"), L::FolderOpen, a(Open)),
        sub(t!("Recent"), L::Clock, recent),
        Item::Separator,
        b.cmd(t!("Save"), L::Save, a(Save)),
        b.cmd(t!("Save as…"), L::FilePen, a(SaveAs)),
        b.cmd(t!("Save all"), L::SaveAll, a(SaveAll)),
        Item::Separator,
        b.cmd_if(t!("Print…"), L::Printer, a(Print), has_doc),
        b.cmd_if(t!("Revert to saved"), L::RotateCcw, a(Revert), has_file),
        sub(t!("Reopen with encoding"), L::Binary, choice_items(encoding_choices(ws, true, cx))),
        Item::Separator,
        b.cmd_if(t!("Open containing folder"), L::FolderSearch, a(OpenContainingFolder), has_file),
        b.cmd_if(t!("Copy file path"), L::Link, a(CopyFilePath), has_file),
        Item::Separator,
        b.cmd(t!("Close tab"), L::X, a(CloseTab)),
        b.cmd(t!("Close window"), L::SquareX, a(CloseWindow)),
        b.cmd(t!("Exit"), L::LogOut, a(Quit)),
    ]
}

fn edit_items(b: &Build) -> Vec<Item> {
    use gpui_kit::component::input as ed;
    let search = crate::i18n::tf("Search with {engine}", &[("engine", crate::settings::get(b.cx).web_search.name())]);
    vec![
        b.cmd(t!("Undo"), L::Undo2, a(ed::Undo)),
        b.cmd(t!("Redo"), L::Redo2, a(ed::Redo)),
        Item::Separator,
        b.cmd(t!("Cut"), L::Scissors, a(ed::Cut)),
        b.cmd(t!("Copy"), L::Copy, a(ed::Copy)),
        b.cmd(t!("Paste"), L::ClipboardPaste, a(ed::Paste)),
        b.cmd(t!("Delete"), L::Trash, a(ed::Delete)),
        Item::Separator,
        b.cmd(t!("Find"), L::Search, a(Find)),
        b.cmd(t!("Find next"), L::ArrowDown, a(FindNext)),
        b.cmd(t!("Find previous"), L::ArrowUp, a(FindPrevious)),
        b.cmd(t!("Replace"), L::Replace, a(Replace)),
        b.cmd(t!("Go to line…"), L::ArrowRightToLine, a(GoToLine)),
        b.cmd(&search, L::Globe, a(SearchWeb)),
        Item::Separator,
        b.cmd(t!("Select all"), L::SquareDashedMousePointer, a(ed::SelectAll)),
        b.cmd(t!("Select line"), L::TextCursorInput, a(SelectLine)),
        b.cmd(t!("Time/Date"), L::CalendarClock, a(InsertTimeDate)),
        Item::Separator,
        sub(
            t!("Line operations"),
            L::Rows3,
            vec![
                b.cmd(t!("Duplicate line"), L::CopyPlus, a(DuplicateLine)),
                b.cmd(t!("Delete line"), L::Trash, a(DeleteLine)),
                b.cmd(t!("Move line up"), L::ArrowUp, a(MoveLineUp)),
                b.cmd(t!("Move line down"), L::ArrowDown, a(MoveLineDown)),
                b.cmd(t!("Join lines"), L::Merge, a(JoinLines)),
                Item::Separator,
                b.cmd(t!("Sort lines ascending"), L::ArrowDownAZ, a(SortLinesAscending)),
                b.cmd(t!("Sort lines descending"), L::ArrowDownZA, a(SortLinesDescending)),
                b.cmd(t!("Remove duplicate lines"), L::ListX, a(RemoveDuplicateLines)),
                b.cmd(t!("Reverse lines"), L::ArrowDownUp, a(ReverseLines)),
                Item::Separator,
                b.cmd(t!("Trim trailing whitespace"), L::Eraser, a(TrimTrailingWhitespace)),
            ],
        ),
        sub(
            t!("Convert case"),
            L::CaseSensitive,
            vec![
                b.cmd(t!("UPPERCASE"), L::CaseUpper, a(UpperCase)),
                b.cmd(t!("lowercase"), L::CaseLower, a(LowerCase)),
                b.cmd(t!("Title Case"), L::Type, a(TitleCase)),
            ],
        ),
        b.cmd(t!("Toggle comment"), L::MessageSquareCode, a(ToggleComment)),
        sub(
            t!("JSON"),
            L::Braces,
            vec![
                b.cmd(t!("Format JSON"), L::ListIndentIncrease, a(FormatJson)),
                b.cmd(t!("Minify JSON"), L::FoldHorizontal, a(MinifyJson)),
            ],
        ),
    ]
}

fn view_items(b: &Build, ws: &WeakEntity<Workspace>) -> Vec<Item> {
    let cx = b.cx;
    let s = crate::settings::get(cx);
    let wrap = ws.upgrade().and_then(|w| w.read(cx).active_doc().map(|d| d.read(cx).word_wrap_on(cx))).unwrap_or(s.word_wrap);
    vec![
        sub(
            t!("Zoom"),
            L::ZoomIn,
            vec![
                b.cmd(t!("Zoom in"), L::ZoomIn, a(ZoomIn)),
                b.cmd(t!("Zoom out"), L::ZoomOut, a(ZoomOut)),
                b.cmd(t!("Restore default zoom"), L::Scan, a(ZoomReset)),
            ],
        ),
        Item::Separator,
        b.toggle(t!("Status bar"), L::PanelBottom, s.status_bar, a(ToggleStatusBar)),
        b.toggle(t!("Word wrap"), L::TextWrap, wrap, a(ToggleWordWrap)),
        b.toggle(t!("Line numbers"), L::ListOrdered, s.line_numbers, a(ToggleLineNumbers)),
        b.toggle(t!("Minimap"), L::Map, s.minimap, a(ToggleMinimap)),
        b.toggle(t!("Preview"), L::Eye, s.preview, a(TogglePreview)),
        b.toggle(t!("Show whitespace"), L::Pilcrow, s.show_whitespace, a(ToggleWhitespace)),
        Item::Separator,
        b.cmd(t!("Fold all"), L::FoldVertical, a(FoldAll)),
        b.cmd(t!("Unfold all"), L::UnfoldVertical, a(UnfoldAll)),
        Item::Separator,
        sub(t!("Language"), L::FileCode, choice_items(language_choices(ws, cx))),
        sub(t!("Encoding"), L::Binary, choice_items(encoding_choices(ws, false, cx))),
        sub(t!("Line ending"), L::CornerDownLeft, choice_items(eol_choices(ws, cx))),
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

pub fn language_choices(ws: &WeakEntity<Workspace>, cx: &App) -> Vec<Choice> {
    let current = ws.upgrade().and_then(|w| w.read(cx).active_doc().map(|d| d.read(cx).language.clone()));
    rp_core::language::LANGUAGES
        .iter()
        .map(|l| {
            let id = l.id.to_string();
            Choice {
                label: crate::i18n::t(l.name).into(),
                checked: current.as_deref() == Some(l.id),
                run: on_workspace(ws, move |ws, window, cx| ws.set_language(id.clone(), window, cx)),
            }
        })
        .collect()
}

pub fn encoding_choices(ws: &WeakEntity<Workspace>, reopen: bool, cx: &App) -> Vec<Choice> {
    let current = current_format(ws, cx).map(|(e, _)| e);
    TextEncoding::choices()
        .into_iter()
        .map(|enc| Choice {
            label: encoding_label(enc).into(),
            checked: current == Some(enc),
            run: on_workspace(ws, move |ws, window, cx| ws.set_encoding(enc, reopen, window, cx)),
        })
        .collect()
}

pub fn eol_choices(ws: &WeakEntity<Workspace>, cx: &App) -> Vec<Choice> {
    let current = current_format(ws, cx).map(|(_, e)| e);
    Eol::ALL
        .into_iter()
        .map(|eol| Choice {
            label: eol.display_name().into(),
            checked: current == Some(eol),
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
        let menu = cx.new(|cx| ContextMenu::new(Vec::new(), items, pos, None, restore, window, cx));
        entity.update(cx, |w, cx| w.show_context_menu(menu, None, window, cx));
    })
    .into_any_element()
}
