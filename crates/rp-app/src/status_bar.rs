//! Notepad's status bar: position, words (plain text and Markdown), characters, zoom, line ending,
//! encoding, plus the language and, at the far right, the spelling dictionary's tag ("en-US", with a red
//! wavy underline while spell checking is on). Each part is a button: position opens Go to line, zoom
//! shows a slider, the others open their lists, drawn like the app's other menus (`ctx_menu`) and
//! rising from the part; the spelling part opens the right-click menu's Spelling submenu. While work
//! goes on in the background, its progress ring is before the indentation (`tasks`), which opens the
//! menu to cancel it.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::slider::Slider;
use gpui_kit::*;

use std::rc::Rc;

use crate::ctx_menu::{self, ContextMenu, Item, Run};
use crate::t;
use crate::theme::Palette;
use crate::workspace::{OnPress as _, Workspace};

pub fn render(p: &Palette, ws: &Workspace, cx: &mut Context<Workspace>) -> AnyElement {
    let Some(doc) = ws.active_doc().cloned() else {
        // (a file being read: the bar keeps its place)
        return div().h(px(28.)).border_t_1().border_color(p.divider).into_any_element();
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
    // (the rope knows its counts: a selection of 100 MB is not gone through on every frame)
    let count = |range: std::ops::Range<usize>| {
        let (start, end) = (range.start.min(text.len()), range.end.min(text.len()));
        text.byte_to_char_idx(end) - text.byte_to_char_idx(start)
    };
    let col = count(line_start..cursor) + 1;
    let chars = text.len_chars();
    let selected = count(sel);
    let zoom = crate::settings::get(cx).zoom;
    let (eol, enc, lang, lossy, conflict) = (d.eol, d.encoding, d.language.clone(), d.lossy, d.conflict);
    // (counted by the document when the text changes, not here on every frame)
    let words = d.word_count.map(|n| {
        let words = if n == 1 { t!("1 word").to_string() } else { crate::i18n::tf("{count} words", &[("count", &n.to_string())]) };
        match d.selection_words {
            Some(selected) => crate::i18n::tf("{words} ({count} selected)", &[("words", &words), ("count", &selected.to_string())]),
            None => words,
        }
    });
    let indent = if d.indent_tabs {
        crate::i18n::tf("Tab size: {size}", &[("size", &d.indent_width.to_string())])
    } else {
        crate::i18n::tf("Spaces: {size}", &[("size", &d.indent_width.to_string())])
    };
    let sep = || div().w(px(1.)).h(px(14.)).bg(p.divider);
    let part = |id: &'static str, label: String| Button::new(id).ghost().xsmall().label(label);
    let pos = crate::i18n::tf("Ln {line}, Col {col}", &[("line", &(line + 1).to_string()), ("col", &col.to_string())]);
    let mut count =
        if chars == 1 { t!("1 character").to_string() } else { crate::i18n::tf("{count} characters", &[("count", &chars.to_string())]) };
    if selected > 0 {
        count = crate::i18n::tf("{characters} ({count} selected)", &[("characters", &count), ("count", &selected.to_string())]);
    }
    let _ = me;
    // (the dictionary in use; nothing where spelling is not offered, or while the list is read)
    let spelling = if crate::spelling::offered(cx) {
        let s = crate::settings::get(cx);
        let (setting, on) = (s.spell_language.clone(), s.spell_check);
        crate::spelling::current_tag(&setting, cx).map(|code| (code, on))
    } else {
        None
    };
    // a list's field: it remembers where it is (its list rises from it) and opens the list
    let list = |which: usize, id: &'static str, label: String, cx: &mut Context<Workspace>| {
        anchored(ws, which).child(part(id, label).on_click(cx.listener(move |this, _, window, cx| open_list(this, which, window, cx))))
    };
    // (for screen readers: a status bar; the warnings are said when they appear)
    let warning = |id: &'static str, text: &'static str| {
        div()
            .id(id)
            .role(Role::Label)
            .aria_value(text)
            .a11y_synthetic_children(|b| b.parent_node().set_live(gpui_kit::accesskit::Live::Polite))
            .px_2()
            .child(text)
    };
    crate::i18n::row()
        .id("status-bar")
        .role(Role::Status)
        .h(px(28.))
        .px_2()
        .gap_1()
        .items_center()
        .text_xs()
        .text_color(p.text_secondary)
        .border_t_1()
        .border_color(p.divider)
        .when(conflict, |el| el.child(warning("st-conflict", t!("Changed on disk")).text_color(p.danger)))
        .when(lossy, |el| el.child(warning("st-lossy", t!("Some characters could not be read")).text_color(p.modified)))
        .child(part("st-pos", pos).on_click(cx.listener(|this, _, window, cx| this.go_to_line_dialog(window, cx))))
        .child(sep())
        .when_some(words, |el, words| {
            el.child(div().id("st-words").role(Role::Label).aria_value(words.clone()).px_2().child(words)).child(sep())
        })
        .child(div().id("st-count").role(Role::Label).aria_value(count.clone()).px_2().child(count))
        .child(div().flex_1())
        // (beside the free space, so that nothing moves when it comes and goes)
        .children(crate::tasks::ring(p, ws.open_menu().is_none(), cx).map(|ring| {
            anchored(ws, TASKS).child(ring.on_press(cx, |this: &mut Workspace, window, cx| open_list(this, TASKS, window, cx)))
        }))
        .child(list(0, "st-indent", indent, cx))
        .child(sep())
        .child(list(1, "st-lang", language_label(&lang), cx))
        .child(sep())
        .child(zoom_popover(
            p,
            ws,
            // (the popover opens on the click around the button; the button's own, which does
            // nothing, makes it one that screen readers can press)
            part("st-zoom", format!("{zoom}%")).accessibility_label(format!("{}: {zoom}%", t!("Zoom"))).on_click(|_, _, _| {}),
            cx,
        ))
        .child(sep())
        .child(list(2, "st-eol", eol.display_name().to_string(), cx))
        .child(sep())
        .child(list(3, "st-enc", crate::menus::encoding_label(enc), cx))
        .when_some(spelling, |el, (code, on)| el.child(sep()).child(spelling_part(p, ws, code, on, cx)))
        .into_any_element()
}

/// The spelling part: the dictionary's tag as the Spelling submenu shows it ("en-US"), with the
/// misspelled words' red wavy underline while spell checking is on, opening the Spelling submenu's
/// items. Screen readers hear "Spelling: en-US" and whether spell checking is on.
fn spelling_part(p: &Palette, ws: &Workspace, code: String, on: bool, cx: &mut Context<Workspace>) -> impl IntoElement {
    let red = crate::spelling::underline_color(p.dark);
    let state = if on { t!("On") } else { t!("Off") };
    let name = format!("{}: {code}, {} {}", t!("Spelling"), t!("Spell checking"), state.to_lowercase());
    anchored(ws, SPELLING).child(
        Button::new("st-spelling")
            .ghost()
            .xsmall()
            .accessibility_label(name)
            .child(div().when(on, |d| d.text_decoration_1().text_decoration_wavy().text_decoration_color(red)).child(code))
            .on_click(cx.listener(|this, _, window, cx| open_list(this, SPELLING, window, cx))),
    )
}

/// The box around the part of list `which`: it remembers where it is, as its list rises from it.
fn anchored(ws: &Workspace, which: usize) -> Div {
    let anchors = ws.status_anchors.clone();
    let remember = move |bounds, _: &mut Window, _: &mut App| {
        let mut a = anchors.get();
        a[which] = bounds;
        anchors.set(a);
    };
    div().relative().child(canvas(remember, |_, _, _, _| {}).absolute().size_full())
}

/// The status bar part whose list is the Spelling submenu.
const SPELLING: usize = 4;
/// The progress ring, whose list cancels what is running.
const TASKS: usize = 5;

/// Opens list `which` (0 indentation, 1 language, 2 line ending, 3 encoding, 4 spelling,
/// 5 the running tasks) above its part,
/// replacing a menu that is open. Built after this update: the lists read the workspace.
fn open_list(this: &mut Workspace, which: usize, window: &mut Window, cx: &mut Context<Workspace>) {
    let ws = cx.entity().downgrade();
    let bounds = this.status_anchors.get()[which];
    window.defer(cx, move |window, cx| {
        let Some(entity) = ws.upgrade() else { return };
        let restore = entity.read(cx).open_menu().and_then(|m| m.read(cx).restore_focus()).or_else(|| window.focused(cx));
        let items = match which {
            0 => indent_items(&ws, cx),
            1 => crate::menus::choice_items(crate::menus::language_choices(&ws, cx)),
            2 => crate::menus::choice_items(crate::menus::eol_choices(&ws, cx)),
            SPELLING => {
                let s = crate::settings::get(cx).clone();
                crate::spelling::menu_items(&s, cx)
            }
            TASKS => crate::tasks::menu_items(cx),
            _ => crate::menus::choice_items(crate::menus::encoding_choices(&ws, false, cx)),
        };
        if items.is_empty() {
            return;
        }
        let anchor = ctx_menu::Anchor { bounds, above: true, bar: None };
        // (what screen readers call the list; the indentation's and the tasks' have no word of their own,
        // their headings say it)
        let name = match which {
            1 => Some(t!("Language")),
            2 => Some(t!("Line ending")),
            3 => Some(t!("Encoding")),
            SPELLING => Some(t!("Spelling")),
            _ => None,
        };
        let menu = cx.new(|cx| {
            let menu = ContextMenu::new(Vec::new(), items, bounds.origin, Some(anchor), restore, window, cx);
            // (the lists of a few short rows are as wide as their text; Encoding keeps the menus'
            // width, its names and notes are long)
            let menu = if which == 3 { menu } else { menu.fit_to_text(window) };
            match name {
                Some(name) => menu.named(name),
                None => menu,
            }
        });
        entity.update(cx, |w, cx| w.show_context_menu(menu, None, window, cx));
    });
}

/// The indentation list: spaces or tabs, the width, or back to detecting it (for this tab).
fn indent_items(ws: &WeakEntity<Workspace>, cx: &App) -> Vec<Item> {
    let Some(doc) = ws.upgrade().and_then(|w| w.read(cx).active_doc().cloned()) else { return Vec::new() };
    let (tabs, width) = {
        let d = doc.read(cx);
        (d.indent_tabs, d.indent_width)
    };
    let row = |label: String, checked: bool, run: Run| Item::Action {
        label: label.into(),
        icon: None,
        checked,
        enabled: true,
        hint: None,
        note: None,
        run,
    };
    let set = |tabs: bool, width: u8| -> Run {
        let doc = doc.downgrade();
        Rc::new(move |_, cx| {
            if let Some(doc) = doc.upgrade() {
                doc.update(cx, |d, cx| d.set_indentation(tabs, width, cx));
            }
        })
    };
    let mut items = vec![
        row(t!("Indent using spaces").into(), !tabs, set(false, width)),
        row(t!("Indent using tabs").into(), tabs, set(true, width)),
        Item::Separator,
        Item::Label(t!("Tab size").into()),
    ];
    for w in [1u8, 2, 3, 4, 6, 8] {
        items.push(row(w.to_string(), w == width, set(tabs, w)));
    }
    let redetect = doc.downgrade();
    items.push(Item::Separator);
    items.push(row(
        t!("Detect indentation from content").into(),
        false,
        Rc::new(move |window, cx| {
            if let Some(doc) = redetect.upgrade() {
                doc.update(cx, |d, cx| d.redetect_indentation(window, cx));
            }
        }),
    ));
    items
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
