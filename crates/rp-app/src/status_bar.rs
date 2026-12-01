//! Notepad's status bar: position, characters, zoom, line ending, encoding, plus the language.
//! Each part is a button: position opens Go to line, zoom shows a slider, the others open their menus.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::slider::Slider;
use gpui_kit::*;

use crate::t;
use crate::theme::Palette;
use crate::workspace::Workspace;

pub fn render(p: &Palette, ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let Some(doc) = ws.active_doc().cloned() else {
        return div().into_any_element();
    };
    let me = cx.entity().downgrade();
    let d = doc.read(cx);
    let e = d.editor.read(cx);
    let text = e.text();
    let cursor = e.cursor();
    let sel = e.selected_range();
    // line and column from the rope (no copy of the text)
    let line = text.byte_to_line_idx(cursor.min(text.len()), ropey::LineType::LF);
    let line_start = text.line_to_byte_idx(line, ropey::LineType::LF);
    let col = text.slice(line_start..cursor.min(text.len())).chars().count() + 1;
    let chars = text.len_chars();
    let selected = if sel.is_empty() { 0 } else { text.slice(sel.start.min(text.len())..sel.end.min(text.len())).chars().count() };
    let zoom = crate::settings::get(cx).zoom;
    let (eol, enc, lang, lossy, conflict) = (d.eol, d.encoding, d.language.clone(), d.lossy, d.conflict);
    let indent = if d.indent_tabs {
        crate::i18n::tf("Tab size: {size}", &[("size", &d.indent_width.to_string())])
    } else {
        crate::i18n::tf("Spaces: {size}", &[("size", &d.indent_width.to_string())])
    };
    let sep = || div().w(px(1.)).h(px(14.)).bg(p.divider);
    let part = |id: &'static str, label: String| Button::new(id).ghost().xsmall().label(label);
    let pos = if selected > 0 {
        crate::i18n::tf(
            "Ln {line}, Col {col} ({count} selected)",
            &[("line", &(line + 1).to_string()), ("col", &col.to_string()), ("count", &selected.to_string())],
        )
    } else {
        crate::i18n::tf("Ln {line}, Col {col}", &[("line", &(line + 1).to_string()), ("col", &col.to_string())])
    };
    let count =
        if chars == 1 { t!("1 character").to_string() } else { crate::i18n::tf("{count} characters", &[("count", &chars.to_string())]) };
    let (w1, w2, w3, w4) = (me.clone(), me.clone(), me.clone(), me.clone());
    crate::i18n::row()
        .h(px(28.))
        .px_2()
        .gap_1()
        .items_center()
        .text_xs()
        .text_color(p.text_secondary)
        .border_t_1()
        .border_color(p.divider)
        .when(conflict, |el| el.child(div().px_2().text_color(p.danger).child(t!("Changed on disk"))))
        .when(lossy, |el| el.child(div().px_2().text_color(p.modified).child(t!("Some characters could not be read"))))
        .child(part("st-pos", pos).on_click(cx.listener(|this, _, window, cx| this.go_to_line_dialog(window, cx))))
        .child(sep())
        .child(div().px_2().child(count))
        .child(div().flex_1())
        .child(part("st-indent", indent).dropdown_menu(move |m, _, cx| crate::menus::indent_items(m, &w4, cx)))
        .child(sep())
        .child(part("st-lang", language_label(&lang)).dropdown_menu(move |m, _, cx| crate::menus::language_items(m, &w1, cx)))
        .child(sep())
        .child(zoom_popover(p, ws, part("st-zoom", format!("{zoom}%")), cx))
        .child(sep())
        .child(part("st-eol", eol.display_name().to_string()).dropdown_menu(move |m, _, _| crate::menus::eol_items(m, &w2)))
        .child(sep())
        .child(part("st-enc", crate::menus::encoding_label(enc)).dropdown_menu(move |m, _, _| crate::menus::encoding_items(m, &w3, false)))
        .into_any_element()
}

/// The language's name in the UI language ("Plain text" is translated, product names stay).
fn language_label(id: &str) -> String {
    match rp_core::language::by_id(id) {
        Some(l) => crate::i18n::t(l.name).to_string(),
        None => rp_core::language::display_name(id),
    }
}

/// The zoom part opens a slider (10–500 %, Notepad's 10 % steps) with a button back to 100 %.
fn zoom_popover(p: &Palette, ws: &Workspace, trigger: Button, cx: &mut Context<Workspace>) -> Popover {
    let slider = ws.zoom_slider.clone();
    let me = cx.entity().downgrade();
    let text = p.text_secondary;
    Popover::new("st-zoom-popover").anchor(Anchor::BottomRight).trigger(trigger).content(move |_, _, cx| {
        let zoom = crate::settings::get(cx).zoom;
        let me = me.clone();
        v_flex()
            .min_w(px(240.))
            .gap_2()
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(Slider::new(&slider).w(px(180.)).accessibility_label(t!("Zoom")))
                    .child(div().w(px(40.)).text_xs().text_color(text).text_right().child(format!("{zoom}%"))),
            )
            .child(Button::new("st-zoom-reset").small().outline().label(t!("Restore default zoom")).disabled(zoom == 100).on_click(
                move |_, window, cx| {
                    if let Some(ws) = me.upgrade() {
                        ws.update(cx, |ws, cx| ws.set_zoom(100, window, cx));
                    }
                },
            ))
    })
}

use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
