//! The editor area of a document tab: the editor, the minimap beside it and the live preview.

use gpui_kit::component::h_flex;
use gpui_kit::component::input::{self as ed, Editor};
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::document::Document;
use crate::theme::Palette;

pub fn render(
    doc: &Entity<Document>,
    p: &Palette,
    ws: WeakEntity<crate::workspace::Workspace>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let s = crate::settings::get(cx).clone();
    let d = doc.read(cx);
    let editor = d.editor.clone();
    let large = d.large;
    let preview = d.shown_preview();
    let weak = doc.downgrade();
    let ws_preview = ws.clone();
    let (copied, cut) = (weak.clone(), weak.clone());
    let (enter, tab, escape) = (weak.clone(), weak.clone(), weak.clone());
    let width = f32::from(window.viewport_size().width);
    // (a hidden preview lets go of what it kept)
    crate::preview::release(doc, preview, cx);
    let text_w = if preview.is_some() { width / 2. } else { width };
    let show_minimap = s.minimap && !large && text_w > crate::minimap::MIN_TEXT_W;
    let font_size = px(s.zoomed_font_size());
    h_flex()
        .size_full()
        .bg(p.content_bg)
        .child(
            // (before the editor's own Copy and Cut, which put only text on the clipboard)
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .pl_1()
                .capture_action(move |_: &ed::Copy, window, cx| crate::export::copy(&copied, false, window, cx))
                .capture_action(move |_: &ed::Cut, window, cx| crate::export::copy(&cut, true, window, cx))
                // (and before its own Enter, Tab and Escape, while there is something to calculate)
                .capture_action(move |a: &ed::Enter, window, cx| crate::calc::on_enter(&enter, a, window, cx))
                .capture_action(move |_: &ed::IndentInline, window, cx| crate::calc::on_tab(&tab, window, cx))
                .capture_action(move |_: &ed::Escape, _, cx| crate::calc::on_escape(&escape, cx))
                .child(
                    Editor::new(&editor)
                        .aria_label(crate::t!("Editor"))
                        .appearance(false)
                        .bordered(false)
                        .h_full()
                        .font_family(SharedString::from(crate::theme::editor_font(window.text_system(), &s.font_family)))
                        .text_size(font_size)
                        // Line spacing (Settings › Editor): refines over gpui-component's fixed 1.5 rows,
                        // and the gutter, the caret and scrolling follow the row height it lays out with
                        .line_height(relative(s.line_spacing))
                        // rustypad's own right-click menu (`ctx_menu`): the editor shows no menu of its
                        // own when it gets an empty one
                        .context_menu(move |_, window, cx| {
                            crate::ctx_menu::open_editor_menu(&weak, &ws, window, cx);
                            NativeMenu::new()
                        }),
                )
                .child(crate::calc::render(doc, p, window, cx)),
        )
        .when(show_minimap, |el| el.child(crate::minimap::Minimap::new(doc.clone(), *p, text_w)))
        .when_some(preview, |el, kind| {
            el.child(div().w(px(1.)).h_full().bg(p.divider)).child(crate::preview::render(doc, kind, &ws_preview, p, cx))
        })
        .into_any_element()
}
