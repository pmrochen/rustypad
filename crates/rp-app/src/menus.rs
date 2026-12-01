//! Notepad's menu under the tabs (File, Edit, View, with the settings gear on the right) and the
//! tab's right-click menu. Menu items carry their actions, so their shortcuts (the user's own,
//! from Settings > Actions) are shown beside them.

use gpui_kit::assets::IconName as L;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Icon, Sizable as _};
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
    let me = cx.entity().downgrade();
    let focus = ws.active_doc().map(|d| d.read(cx).editor.read(cx).focus_handle(cx)).unwrap_or_else(|| ws.focus_handle(cx));
    let item = |id: &'static str, label: &'static str| Button::new(id).ghost().small().label(t_static(label));
    let (f1, f2, f3) = (focus.clone(), focus.clone(), focus.clone());
    let (w1, w2, w3) = (me.clone(), me.clone(), me.clone());
    crate::i18n::row()
        .h(px(32.))
        .px_1()
        .gap_0p5()
        .items_center()
        .text_sm()
        .child(item("menu-file", "File").dropdown_menu(move |menu, window, cx| file_menu(menu.action_context(f1.clone()), &w1, window, cx)))
        .child(item("menu-edit", "Edit").dropdown_menu(move |menu, window, cx| edit_menu(menu.action_context(f2.clone()), &w2, window, cx)))
        .child(item("menu-view", "View").dropdown_menu(move |menu, window, cx| view_menu(menu.action_context(f3.clone()), &w3, window, cx)))
        .child(div().flex_1())
        .child(
            Button::new("menu-settings")
                .ghost()
                .small()
                .icon(Icon::new(L::Settings).text_color(p.text_secondary))
                .tooltip(t!("Settings"))
                .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx))),
        )
        .into_any_element()
}

/// Labels must live as long as the app; `t!` already returns `&'static str`.
fn t_static(label: &'static str) -> &'static str {
    crate::i18n::t(label)
}

fn file_menu(menu: PopupMenu, ws: &WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
    let recent = crate::settings::get(cx).recent_files.clone();
    let ws_recent = ws.clone();
    let has_file = ws.upgrade().and_then(|w| w.read(cx).active_doc().map(|d| d.read(cx).path.is_some())).unwrap_or(false);
    let ws_enc = ws.clone();
    menu.menu(t!("New tab"), a(NewTab))
        .menu(t!("New window"), a(NewWindow))
        .menu(t!("Open…"), a(Open))
        .submenu(t!("Recent"), window, cx, move |mut sub, _, _| {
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
                    .on_click(|_, _, cx| crate::settings::update_quiet(cx, |s| s.recent_files.clear())),
            )
        })
        .separator()
        .menu(t!("Save"), a(Save))
        .menu(t!("Save as…"), a(SaveAs))
        .menu(t!("Save all"), a(SaveAll))
        .menu_with_disabled(t!("Revert to saved"), a(Revert), !has_file)
        .submenu(t!("Reopen with encoding"), window, cx, move |sub, _, _| encoding_items(sub, &ws_enc, true))
        .separator()
        .menu_with_disabled(t!("Open containing folder"), a(OpenContainingFolder), !has_file)
        .menu_with_disabled(t!("Copy file path"), a(CopyFilePath), !has_file)
        .separator()
        .menu(t!("Close tab"), a(CloseTab))
        .menu(t!("Close window"), a(CloseWindow))
        .menu(t!("Exit"), a(Quit))
}

fn edit_menu(menu: PopupMenu, _ws: &WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
    use gpui_kit::component::input as ed;
    menu.menu(t!("Undo"), a(ed::Undo))
        .menu(t!("Redo"), a(ed::Redo))
        .separator()
        .menu(t!("Cut"), a(ed::Cut))
        .menu(t!("Copy"), a(ed::Copy))
        .menu(t!("Paste"), a(ed::Paste))
        .separator()
        .menu(t!("Find"), a(Find))
        .menu(t!("Find next"), a(FindNext))
        .menu(t!("Find previous"), a(FindPrevious))
        .menu(t!("Replace"), a(Replace))
        .menu(t!("Go to line…"), a(GoToLine))
        .menu(t!("Search with Bing"), a(SearchWeb))
        .separator()
        .menu(t!("Select all"), a(ed::SelectAll))
        .menu(t!("Select line"), a(SelectLine))
        .menu(t!("Time/Date"), a(InsertTimeDate))
        .separator()
        .submenu(t!("Line operations"), window, cx, |sub, _, _| {
            sub.menu(t!("Duplicate line"), a(DuplicateLine))
                .menu(t!("Delete line"), a(DeleteLine))
                .menu(t!("Move line up"), a(MoveLineUp))
                .menu(t!("Move line down"), a(MoveLineDown))
                .menu(t!("Join lines"), a(JoinLines))
                .separator()
                .menu(t!("Sort lines ascending"), a(SortLinesAscending))
                .menu(t!("Sort lines descending"), a(SortLinesDescending))
                .menu(t!("Remove duplicate lines"), a(RemoveDuplicateLines))
                .menu(t!("Reverse lines"), a(ReverseLines))
                .separator()
                .menu(t!("Trim trailing whitespace"), a(TrimTrailingWhitespace))
        })
        .submenu(t!("Convert case"), window, cx, |sub, _, _| {
            sub.menu(t!("UPPERCASE"), a(UpperCase)).menu(t!("lowercase"), a(LowerCase)).menu(t!("Title Case"), a(TitleCase))
        })
        .menu(t!("Toggle comment"), a(ToggleComment))
        .submenu(t!("JSON"), window, cx, |sub, _, _| sub.menu(t!("Format JSON"), a(FormatJson)).menu(t!("Minify JSON"), a(MinifyJson)))
}

fn view_menu(menu: PopupMenu, ws: &WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
    let s = crate::settings::get(cx).clone();
    let wrap = ws.upgrade().and_then(|w| w.read(cx).active_doc().map(|d| d.read(cx).word_wrap_on(cx))).unwrap_or(s.word_wrap);
    let (ws_lang, ws_eol, ws_enc) = (ws.clone(), ws.clone(), ws.clone());
    menu.submenu(t!("Zoom"), window, cx, |sub, _, _| {
        sub.menu(t!("Zoom in"), a(ZoomIn)).menu(t!("Zoom out"), a(ZoomOut)).menu(t!("Restore default zoom"), a(ZoomReset))
    })
    .separator()
    .menu_with_check(t!("Status bar"), s.status_bar, a(ToggleStatusBar))
    .menu_with_check(t!("Word wrap"), wrap, a(ToggleWordWrap))
    .menu_with_check(t!("Line numbers"), s.line_numbers, a(ToggleLineNumbers))
    .menu_with_check(t!("Minimap"), s.minimap, a(ToggleMinimap))
    .menu_with_check(t!("Preview"), s.preview, a(TogglePreview))
    .menu_with_check(t!("Show whitespace"), s.show_whitespace, a(ToggleWhitespace))
    .separator()
    .menu(t!("Fold all"), a(FoldAll))
    .menu(t!("Unfold all"), a(UnfoldAll))
    .separator()
    .submenu(t!("Language"), window, cx, move |sub, _, cx| language_items(sub, &ws_lang, cx))
    .submenu(t!("Encoding"), window, cx, move |sub, _, _| encoding_items(sub, &ws_enc, false))
    .submenu(t!("Line ending"), window, cx, move |sub, _, _| eol_items(sub, &ws_eol))
    .separator()
    .menu(t!("Command palette"), a(CommandPalette))
    .menu(t!("Full screen"), a(ToggleFullScreen))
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

pub fn encoding_items(mut sub: PopupMenu, ws: &WeakEntity<Workspace>, reopen: bool) -> PopupMenu {
    sub = sub.scrollable(true).max_h(px(480.));
    for enc in TextEncoding::choices() {
        let ws = ws.clone();
        sub = sub.item(PopupMenuItem::new(encoding_label(enc)).on_click(move |_, window, cx| {
            if let Some(ws) = ws.upgrade() {
                ws.update(cx, |ws, cx| ws.set_encoding(enc, reopen, window, cx));
            }
        }));
    }
    sub
}

pub fn eol_items(mut sub: PopupMenu, ws: &WeakEntity<Workspace>) -> PopupMenu {
    for eol in Eol::ALL {
        let ws = ws.clone();
        sub = sub.item(PopupMenuItem::new(eol.display_name()).on_click(move |_, window, cx| {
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
