//! The editor area of a document tab: the editor, the minimap beside it and the live preview.

use gpui_kit::component::h_flex;
use gpui_kit::component::input::Editor;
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
    let preview = rp_core::language::preview_kind(&d.language, d.path.as_ref().and_then(|p| p.file_name()).and_then(|n| n.to_str()));
    let has_md_view = d.preview.is_some();
    let weak = doc.downgrade();
    let ws_preview = ws.clone();
    let width = f32::from(window.viewport_size().width);
    let show_preview = s.preview && preview.is_some();
    // (a hidden Markdown preview lets go of its parsed text)
    if has_md_view && !(show_preview && preview == Some(rp_core::language::PreviewKind::Markdown)) {
        doc.update(cx, |d, _| d.preview = None);
    }
    let text_w = if show_preview { width / 2. } else { width };
    let show_minimap = s.minimap && !large && text_w > crate::minimap::MIN_TEXT_W;
    let font_size = px(s.zoomed_font_size());
    h_flex()
        .size_full()
        .bg(p.content_bg)
        .child(
            div().flex_1().min_w_0().h_full().pl_1().child(
                Editor::new(&editor)
                    .aria_label(crate::t!("Editor"))
                    .appearance(false)
                    .bordered(false)
                    .h_full()
                    .font_family(SharedString::from(crate::theme::editor_font(window, &s.font_family)))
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
            ),
        )
        .when(show_minimap, |el| el.child(crate::minimap::Minimap::new(editor.clone(), *p, text_w)))
        .when_some(preview.filter(|_| show_preview), |el, kind| {
            el.child(div().w(px(1.)).h_full().bg(p.divider)).child(crate::preview::render(doc, kind, &ws_preview, p, cx))
        })
        .into_any_element()
}
