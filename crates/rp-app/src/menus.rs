//! Notepad's menu under the tabs (File, Edit, View, with the settings gear on the right) and the
//! tab's right-click menu. Menu items carry their actions, so their shortcuts (the user's own,
//! from Settings > Actions) are shown beside them.

use gpui_kit::assets::IconName as L;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Icon, Selectable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rp_core::encoding::{Eol, TextEncoding};

use crate::actions::*;
use crate::t;
use crate::theme::Palette;
use crate::workspace::Workspace;

fn a(action: impl Action) -> Box<dyn Action> {
    Box::new(action)
}

pub fn menu_bar(p: &Palette, ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let s = crate::settings::get(cx);
    let hidden = s.toolbar_hidden.clone();
    // rustyfiles' command bar: 44 high, 38 in the compact window
    let bar_h = if s.compact_window { 38. } else { 44. };
    let editor = ws.active_doc().map(|d| d.read(cx).editor.clone());
    let has_selection = editor.as_ref().is_some_and(|e| !e.read(cx).selected_range().is_empty());
    let on_doc = editor.is_some();
    let open = ws.menu_open;
    let menu = |ix: usize, id: &'static str, label: &'static str, cx: &mut Context<Workspace>| {
        div()
            .id(id)
            .relative()
            .child(
                Button::new(id)
                    .ghost()
                    .small()
                    .label(crate::i18n::t(label))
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
            .when_some(ws.menu_popup.clone().filter(|_| open == Some(ix)), |d, popup| {
                d.child(deferred(
                    anchored().anchor(Anchor::TopLeft).snap_to_window_with_margin(px(8.)).child(div().occlude().top_1().child(popup)),
                ))
            })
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
    crate::i18n::row()
        .h(px(bar_h))
        .px_1()
        .gap_0p5()
        .items_center()
        .text_sm()
        .child(menu(0, "menu-file", "File", cx))
        .child(menu(1, "menu-edit", "Edit", cx))
        .child(menu(2, "menu-view", "View", cx))
        .when(!tools.is_empty(), |d| d.child(div().w(px(1.)).h(px(20.)).mx_1().bg(p.divider)).children(tools))
        .child(div().flex_1())
        .child(
            // (rustyfiles' Settings button: 32 × 32, as its command buttons are high)
            bar_button(p, "menu-settings", L::Settings, true)
                .w(px(32.))
                .tooltip(|window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(t!("Settings")).action(&OpenSettings, None).build(window, cx)
                })
                .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx))),
        )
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
    bar_button(p, SharedString::from(format!("tool-{key}")), icon, enabled)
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
fn bar_button(p: &Palette, id: impl Into<ElementId>, icon: L, enabled: bool) -> Stateful<Div> {
    let (hover, pressed) = (p.hover, p.pressed);
    div()
        .id(id)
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

/// Opens menu `ix` of the bar (closing the one that was open), or closes the menus (`None`).
/// The menus are built when they open, so they show the current state (checks, recent files).
pub fn set_menu(this: &mut Workspace, ix: Option<usize>, window: &mut Window, cx: &mut Context<Workspace>) {
    if ix == this.menu_open {
        return;
    }
    this.menu_dismiss = None;
    this.menu_popup = None;
    match ix {
        Some(ix) => {
            if this.menu_open.is_none() {
                this.menu_return_focus = window.focused(cx);
            }
            let focus = this.active_doc().map(|d| d.read(cx).editor.read(cx).focus_handle(cx)).unwrap_or_else(|| this.focus_handle(cx));
            let ws = cx.entity().downgrade();
            // Built after this update: the menus read the workspace (checks, the current file),
            // which cannot be read while it is being updated.
            window.defer(cx, move |window, cx| {
                let Some(entity) = ws.upgrade() else { return };
                if entity.read(cx).menu_open != Some(ix) {
                    return;
                }
                let popup = PopupMenu::build(window, cx, move |menu, window, cx| {
                    let menu = menu.action_context(focus.clone());
                    match ix {
                        0 => file_menu(menu, &ws, window, cx),
                        1 => edit_menu(menu, &ws, window, cx),
                        _ => view_menu(menu, &ws, window, cx),
                    }
                });
                popup.read(cx).focus_handle(cx).focus(window, cx);
                entity.update(cx, |this, cx| {
                    // an item chosen, Escape, or a click elsewhere: the menus close
                    this.menu_dismiss = Some(cx.subscribe_in(&popup, window, |this, popup, _: &DismissEvent, window, cx| {
                        if this.menu_popup.as_ref() == Some(popup) {
                            set_menu(this, None, window, cx);
                        }
                    }));
                    this.menu_popup = Some(popup);
                    cx.notify();
                });
            });
        }
        None => {
            if let Some(f) = this.menu_return_focus.take() {
                f.focus(window, cx);
            }
        }
    }
    this.menu_open = ix;
    cx.notify();
}

/// Menu items with their icon (a checked item shows a tick in its place).
trait MenuExt: Sized {
    fn cmd(self, label: &str, icon: L, action: Box<dyn Action>) -> Self;
    fn cmd_if(self, label: &str, icon: L, action: Box<dyn Action>, enabled: bool) -> Self;
    fn toggle(self, label: &str, icon: L, checked: bool, action: Box<dyn Action>) -> Self;
    fn sub(
        self,
        label: &str,
        icon: L,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
        f: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> Self;
}

impl MenuExt for PopupMenu {
    fn cmd(self, label: &str, icon: L, action: Box<dyn Action>) -> Self {
        self.menu_with_icon(label.to_string(), Icon::new(icon), action)
    }

    fn cmd_if(self, label: &str, icon: L, action: Box<dyn Action>, enabled: bool) -> Self {
        self.menu_with_icon_and_disabled(label.to_string(), Icon::new(icon), action, !enabled)
    }

    fn toggle(self, label: &str, icon: L, checked: bool, action: Box<dyn Action>) -> Self {
        // (the menu draws an item's own icon over its tick, so a checked item gets the tick as its icon)
        let icon = if checked { L::Check } else { icon };
        self.item(PopupMenuItem::new(label.to_string()).icon(Icon::new(icon)).checked(checked).action(action))
    }

    fn sub(
        self,
        label: &str,
        icon: L,
        window: &mut Window,
        cx: &mut Context<PopupMenu>,
        f: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> Self {
        self.submenu_with_icon(Some(Icon::new(icon)), label.to_string(), window, cx, f)
    }
}

fn file_menu(menu: PopupMenu, ws: &WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
    let recent = crate::settings::get(cx).recent_files.clone();
    let ws_recent = ws.clone();
    let has_file = ws.upgrade().and_then(|w| w.read(cx).active_doc().map(|d| d.read(cx).path.is_some())).unwrap_or(false);
    let ws_enc = ws.clone();
    menu.cmd(t!("New tab"), L::SquarePlus, a(NewTab))
        .cmd(t!("New window"), L::AppWindow, a(NewWindow))
        .cmd(t!("Open…"), L::FolderOpen, a(Open))
        .sub(t!("Recent"), L::Clock, window, cx, move |mut sub, _, _| {
            if recent.is_empty() {
                return sub.item(PopupMenuItem::new(t!("No recent files")).disabled(true));
            }
            for path in recent.iter().take(20) {
                let ws = ws_recent.clone();
                let p = path.clone();
                sub = sub.item(PopupMenuItem::new(path.clone()).on_click(move |_, window, cx| {
                    if let Some(ws) = ws.upgrade() {
                        ws.update(cx, |ws, cx| ws.open_path(p.clone().into(), None, None, window, cx));
                    }
                }));
            }
            sub.separator().item(
                PopupMenuItem::new(t!("Clear recent files"))
                    .icon(Icon::new(L::Eraser))
                    .on_click(|_, _, cx| crate::settings::update_quiet(cx, |s| s.recent_files.clear())),
            )
        })
        .separator()
        .cmd(t!("Save"), L::Save, a(Save))
        .cmd(t!("Save as…"), L::FilePen, a(SaveAs))
        .cmd(t!("Save all"), L::SaveAll, a(SaveAll))
        .cmd_if(t!("Revert to saved"), L::RotateCcw, a(Revert), has_file)
        .sub(t!("Reopen with encoding"), L::Binary, window, cx, move |sub, _, cx| encoding_items(sub, &ws_enc, true, cx))
        .separator()
        .cmd_if(t!("Open containing folder"), L::FolderSearch, a(OpenContainingFolder), has_file)
        .cmd_if(t!("Copy file path"), L::Link, a(CopyFilePath), has_file)
        .separator()
        .cmd(t!("Close tab"), L::X, a(CloseTab))
        .cmd(t!("Close window"), L::SquareX, a(CloseWindow))
        .cmd(t!("Exit"), L::LogOut, a(Quit))
}

fn edit_menu(menu: PopupMenu, _ws: &WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
    use gpui_kit::component::input as ed;
    let search_label = crate::i18n::tf("Search with {engine}", &[("engine", crate::settings::get(cx).web_search.name())]);
    menu.cmd(t!("Undo"), L::Undo2, a(ed::Undo))
        .cmd(t!("Redo"), L::Redo2, a(ed::Redo))
        .separator()
        .cmd(t!("Cut"), L::Scissors, a(ed::Cut))
        .cmd(t!("Copy"), L::Copy, a(ed::Copy))
        .cmd(t!("Paste"), L::ClipboardPaste, a(ed::Paste))
        .cmd(t!("Delete"), L::Trash, a(ed::Delete))
        .separator()
        .cmd(t!("Find"), L::Search, a(Find))
        .cmd(t!("Find next"), L::ArrowDown, a(FindNext))
        .cmd(t!("Find previous"), L::ArrowUp, a(FindPrevious))
        .cmd(t!("Replace"), L::Replace, a(Replace))
        .cmd(t!("Go to line…"), L::ArrowRightToLine, a(GoToLine))
        .cmd(&search_label, L::Globe, a(SearchWeb))
        .separator()
        .cmd(t!("Select all"), L::SquareDashedMousePointer, a(ed::SelectAll))
        .cmd(t!("Select line"), L::TextCursorInput, a(SelectLine))
        .cmd(t!("Time/Date"), L::CalendarClock, a(InsertTimeDate))
        .separator()
        .sub(t!("Line operations"), L::Rows3, window, cx, |sub, _, _| {
            sub.cmd(t!("Duplicate line"), L::CopyPlus, a(DuplicateLine))
                .cmd(t!("Delete line"), L::Trash, a(DeleteLine))
                .cmd(t!("Move line up"), L::ArrowUp, a(MoveLineUp))
                .cmd(t!("Move line down"), L::ArrowDown, a(MoveLineDown))
                .cmd(t!("Join lines"), L::Merge, a(JoinLines))
                .separator()
                .cmd(t!("Sort lines ascending"), L::ArrowDownAZ, a(SortLinesAscending))
                .cmd(t!("Sort lines descending"), L::ArrowDownZA, a(SortLinesDescending))
                .cmd(t!("Remove duplicate lines"), L::ListX, a(RemoveDuplicateLines))
                .cmd(t!("Reverse lines"), L::ArrowDownUp, a(ReverseLines))
                .separator()
                .cmd(t!("Trim trailing whitespace"), L::Eraser, a(TrimTrailingWhitespace))
        })
        .sub(t!("Convert case"), L::CaseSensitive, window, cx, |sub, _, _| {
            sub.cmd(t!("UPPERCASE"), L::CaseUpper, a(UpperCase)).cmd(t!("lowercase"), L::CaseLower, a(LowerCase)).cmd(
                t!("Title Case"),
                L::Type,
                a(TitleCase),
            )
        })
        .cmd(t!("Toggle comment"), L::MessageSquareCode, a(ToggleComment))
        .sub(t!("JSON"), L::Braces, window, cx, |sub, _, _| {
            sub.cmd(t!("Format JSON"), L::ListIndentIncrease, a(FormatJson)).cmd(t!("Minify JSON"), L::FoldHorizontal, a(MinifyJson))
        })
}

fn view_menu(menu: PopupMenu, ws: &WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
    let s = crate::settings::get(cx).clone();
    let wrap = ws.upgrade().and_then(|w| w.read(cx).active_doc().map(|d| d.read(cx).word_wrap_on(cx))).unwrap_or(s.word_wrap);
    let (ws_lang, ws_eol, ws_enc) = (ws.clone(), ws.clone(), ws.clone());
    menu.sub(t!("Zoom"), L::ZoomIn, window, cx, |sub, _, _| {
        sub.cmd(t!("Zoom in"), L::ZoomIn, a(ZoomIn)).cmd(t!("Zoom out"), L::ZoomOut, a(ZoomOut)).cmd(
            t!("Restore default zoom"),
            L::Scan,
            a(ZoomReset),
        )
    })
    .separator()
    .toggle(t!("Status bar"), L::PanelBottom, s.status_bar, a(ToggleStatusBar))
    .toggle(t!("Word wrap"), L::TextWrap, wrap, a(ToggleWordWrap))
    .toggle(t!("Line numbers"), L::ListOrdered, s.line_numbers, a(ToggleLineNumbers))
    .toggle(t!("Minimap"), L::Map, s.minimap, a(ToggleMinimap))
    .toggle(t!("Preview"), L::Eye, s.preview, a(TogglePreview))
    .toggle(t!("Show whitespace"), L::Pilcrow, s.show_whitespace, a(ToggleWhitespace))
    .separator()
    .cmd(t!("Fold all"), L::FoldVertical, a(FoldAll))
    .cmd(t!("Unfold all"), L::UnfoldVertical, a(UnfoldAll))
    .separator()
    .sub(t!("Language"), L::FileCode, window, cx, move |sub, _, cx| language_items(sub, &ws_lang, cx))
    .sub(t!("Encoding"), L::Binary, window, cx, move |sub, _, cx| encoding_items(sub, &ws_enc, false, cx))
    .sub(t!("Line ending"), L::CornerDownLeft, window, cx, move |sub, _, cx| eol_items(sub, &ws_eol, cx))
    .separator()
    .cmd(t!("Command palette"), L::Command, a(CommandPalette))
    .cmd(t!("Full screen"), L::Maximize, a(ToggleFullScreen))
}

pub fn language_items(mut sub: PopupMenu, ws: &WeakEntity<Workspace>, cx: &App) -> PopupMenu {
    sub = sub.scrollable(true).max_h(px(480.));
    let current = ws.upgrade().and_then(|w| w.read(cx).active_doc().map(|d| d.read(cx).language.clone()));
    for l in rp_core::language::LANGUAGES {
        let ws = ws.clone();
        let id = l.id.to_string();
        let checked = current.as_deref() == Some(l.id);
        sub = sub.item(PopupMenuItem::new(crate::i18n::t(l.name)).checked(checked).on_click(move |_, window, cx| {
            if let Some(ws) = ws.upgrade() {
                ws.update(cx, |ws, cx| ws.set_language(id.clone(), window, cx));
            }
        }));
    }
    sub
}

/// The active document's encoding and line ending (the lists tick them).
fn current_format(ws: &WeakEntity<Workspace>, cx: &App) -> Option<(TextEncoding, Eol)> {
    ws.upgrade().and_then(|w| w.read(cx).active_doc().map(|d| (d.read(cx).encoding, d.read(cx).eol)))
}

pub fn encoding_items(mut sub: PopupMenu, ws: &WeakEntity<Workspace>, reopen: bool, cx: &App) -> PopupMenu {
    sub = sub.scrollable(true).max_h(px(480.));
    let current = current_format(ws, cx).map(|(e, _)| e);
    for enc in TextEncoding::choices() {
        let ws = ws.clone();
        sub = sub.item(PopupMenuItem::new(encoding_label(enc)).checked(current == Some(enc)).on_click(move |_, window, cx| {
            if let Some(ws) = ws.upgrade() {
                ws.update(cx, |ws, cx| ws.set_encoding(enc, reopen, window, cx));
            }
        }));
    }
    sub
}

pub fn eol_items(mut sub: PopupMenu, ws: &WeakEntity<Workspace>, cx: &App) -> PopupMenu {
    let current = current_format(ws, cx).map(|(_, e)| e);
    for eol in Eol::ALL {
        let ws = ws.clone();
        sub = sub.item(PopupMenuItem::new(eol.display_name()).checked(current == Some(eol)).on_click(move |_, window, cx| {
            if let Some(ws) = ws.upgrade() {
                ws.update(cx, |ws, cx| ws.set_eol(eol, window, cx));
            }
        }));
    }
    sub
}

/// The status bar's indentation menu: spaces or tabs, the width, or back to detecting it.
pub fn indent_items(mut sub: PopupMenu, ws: &WeakEntity<Workspace>, cx: &App) -> PopupMenu {
    let Some(doc) = ws.upgrade().and_then(|w| w.read(cx).active_doc().cloned()) else { return sub };
    let (tabs, width) = {
        let d = doc.read(cx);
        (d.indent_tabs, d.indent_width)
    };
    let set = |tabs: bool, width: u8| {
        let doc = doc.downgrade();
        move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
            if let Some(doc) = doc.upgrade() {
                doc.update(cx, |d, cx| d.set_indentation(tabs, width, cx));
            }
        }
    };
    sub = sub
        .item(PopupMenuItem::new(t!("Indent using spaces")).checked(!tabs).on_click(set(false, width)))
        .item(PopupMenuItem::new(t!("Indent using tabs")).checked(tabs).on_click(set(true, width)))
        .separator()
        .label(t!("Tab size"));
    for w in [1u8, 2, 3, 4, 6, 8] {
        sub = sub.item(PopupMenuItem::new(w.to_string()).checked(w == width).on_click(set(tabs, w)));
    }
    let redetect = doc.downgrade();
    sub.separator().item(PopupMenuItem::new(t!("Detect indentation from content")).on_click(move |_, window, cx| {
        if let Some(doc) = redetect.upgrade() {
            doc.update(cx, |d, cx| d.redetect_indentation(window, cx));
        }
    }))
}

pub fn encoding_label(enc: TextEncoding) -> String {
    match enc {
        TextEncoding::Utf8Bom => t!("UTF-8 with BOM").to_string(),
        other => other.display_name(),
    }
}

/// The right-click menu of tab `ix`.
pub fn tab_context_menu<E: InteractiveElement + ParentElement + Styled + IntoElement + 'static>(
    el: E,
    ix: usize,
    ws: WeakEntity<Workspace>,
) -> AnyElement {
    el.context_menu(move |menu, _, cx| {
        let path = ws.upgrade().and_then(|w| w.read(cx).tabs.get(ix).and_then(|t| t.doc()).and_then(|d| d.read(cx).path.clone()));
        let on = |f: fn(&mut Workspace, usize, &mut Window, &mut Context<Workspace>)| {
            let ws = ws.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                if let Some(ws) = ws.upgrade() {
                    ws.update(cx, |ws, cx| f(ws, ix, window, cx));
                }
            }
        };
        let mut m = menu
            .item(PopupMenuItem::new(t!("Close tab")).on_click(on(|ws, ix, w, cx| ws.close_tab(ix, w, cx))))
            .item(PopupMenuItem::new(t!("Close other tabs")).on_click(on(|ws, ix, w, cx| ws.close_others(ix, w, cx))))
            .item(PopupMenuItem::new(t!("Close tabs to the right")).on_click(on(|ws, ix, w, cx| ws.close_to_right(ix, w, cx))))
            .separator()
            .item(PopupMenuItem::new(t!("Reopen closed tab")).on_click(on(|ws, _, w, cx| ws.reopen_closed(w, cx))));
        if let Some(path) = path {
            let (p1, p2) = (path.clone(), path);
            m = m
                .separator()
                .item(
                    PopupMenuItem::new(t!("Copy file path"))
                        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(p1.display().to_string()))),
                )
                .item(PopupMenuItem::new(t!("Open containing folder")).on_click(move |_, _, _| rp_win::system::reveal(&p2)));
        }
        m
    })
    .into_any_element()
}
