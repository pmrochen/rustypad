//! Math expressions in the editor, calculated by `rp_core::calc`, in three ways:
//!
//! - Enter on a line that starts with `=` puts the result in its place, as in Excel (`on_enter`).
//!   Shift+Enter starts a new line and leaves the expression.
//! - The result of a selected expression is shown over the selection (`render`); a click on it or Tab
//!   replaces the selection, Escape hides it.
//! - The command Evaluate expression does the same with the selection, or with the cursor's line
//!   when nothing is selected (`evaluate`), and says why when it cannot.
//!
//! The first two only act on what is an expression from start to end; anything else is left to the
//! editor. Each is one step for Undo.

use std::ops::Range;
use std::time::Duration;

use gpui_kit::component::h_flex;
use gpui_kit::component::input::Enter;
use gpui_kit::component::notification::NotificationType;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rp_core::calc::{self, Error};
use rp_core::text_ops::Edit;

use crate::document::Document;
use crate::t;
use crate::theme::{self, Palette};

/// The pause before the result of a selection shows, so that it does not flicker while the selection
/// is being made.
const DELAY: Duration = Duration::from_millis(200);
/// The result's height, and its distance from the selected text.
const HEIGHT: Pixels = px(28.);
const GAP: Pixels = px(4.);

/// The result offered for the selection of a document.
#[derive(Default)]
pub struct Offer {
    /// The selection it was worked out for, and the text (`Document::edit_serial`).
    of: Option<(Range<usize>, u64)>,
    /// The result, once it shows.
    result: Option<SharedString>,
    /// The pause before it does (a newer selection replaces it, which cancels it).
    wait: Option<Task<()>>,
}

/// The selection, when it is one piece of text on one line.
fn selected_piece(doc: &Document, cx: &App) -> Option<(Range<usize>, String)> {
    let e = doc.editor.read(cx);
    let sel = e.selected_range();
    if sel.is_empty() || sel.len() > calc::MAX_BYTES || e.selections().len() != 1 {
        return None;
    }
    let piece = e.selected_text().to_string();
    (!piece.contains('\n')).then_some((sel, piece))
}

/// Called whenever the editor changed: works out the result of a new selection, to be shown after a
/// pause.
pub fn look_at_selection(doc: &mut Document, cx: &mut Context<Document>) {
    let sel = doc.editor.read(cx).selected_range();
    let of = (sel, doc.edit_serial());
    if doc.offer.of.as_ref() == Some(&of) {
        return;
    }
    let shown = doc.offer.result.is_some();
    doc.offer = Offer { of: Some(of), ..Default::default() };
    if shown {
        cx.notify();
    }
    let Some((_, piece)) = selected_piece(doc, cx) else { return };
    let Some(outcome) = calc::evaluate(&piece).ok().filter(|o| o.worth_offering) else { return };
    doc.offer.wait = Some(cx.spawn(async move |this, cx| {
        cx.background_executor().timer(DELAY).await;
        // (a newer selection would have dropped this task)
        let _ = this.update(cx, |this, cx| {
            this.offer.result = Some(outcome.text.into());
            cx.notify();
        });
    }));
}

/// The result that shows now: of the selection as it is, and only while the editor has the keyboard.
fn offered(doc: &Document, window: &Window, cx: &App) -> Option<SharedString> {
    let e = doc.editor.read(cx);
    let (sel, serial) = doc.offer.of.as_ref()?;
    let current = *sel == e.selected_range() && *serial == doc.edit_serial();
    let result = doc.offer.result.as_ref().filter(|_| current)?;
    (window.is_window_active() && e.focus_handle(cx).is_focused(window)).then(|| result.clone())
}

/// Puts the result in the place of the selection.
fn accept(doc: &WeakEntity<Document>, window: &mut Window, cx: &mut App) {
    let _ = doc.update(cx, |doc, cx| {
        let Some(result) = offered(doc, window, cx) else { return };
        let Some((range, piece)) = selected_piece(doc, cx) else { return };
        let replacement = calc::with_spaces_of(&piece, &result);
        let end = range.start + replacement.len();
        doc.offer.result = None;
        doc.apply_edit(Edit { range, replacement, selection: end..end }, window, cx);
        cx.notify();
    });
}

/// Tab replaces the selection while its result shows; otherwise it is the editor's.
pub fn on_tab(doc: &WeakEntity<Document>, window: &mut Window, cx: &mut App) {
    if doc.upgrade().is_some_and(|d| offered(d.read(cx), window, cx).is_some()) {
        cx.stop_propagation();
        accept(doc, window, cx);
    }
}

/// Escape hides the result (Tab is the editor's again); it comes back for a new selection.
pub fn on_escape(doc: &WeakEntity<Document>, cx: &mut App) {
    let hidden = doc.update(cx, |doc, cx| {
        doc.offer.wait = None;
        let shown = doc.offer.result.take().is_some();
        if shown {
            cx.notify();
        }
        shown
    });
    if hidden.unwrap_or(false) {
        cx.stop_propagation();
    }
}

/// Enter on a line that starts with `=`: the result takes its place and a new line starts after it,
/// with the same indentation. (Settings are to get a switch for this one.)
pub fn on_enter(doc: &WeakEntity<Document>, key: &Enter, window: &mut Window, cx: &mut App) {
    if key.shift || key.secondary {
        return;
    }
    let _ = doc.update(cx, |doc, cx| {
        let e = doc.editor.read(cx);
        if !e.selected_range().is_empty() || e.is_composing() || e.selections().len() != 1 {
            return;
        }
        let text = e.text();
        let caret = e.cursor().min(text.len());
        let row = text.byte_to_line_idx(caret, ropey::LineType::LF);
        let start = text.line_to_byte_idx(row, ropey::LineType::LF);
        let next = if row + 1 < text.len_lines(ropey::LineType::LF) {
            text.line_to_byte_idx(row + 1, ropey::LineType::LF) - 1
        } else {
            text.len()
        };
        // (a line can be the whole of a large file)
        if next - start > calc::MAX_BYTES {
            return;
        }
        let line = text.slice(start..next).to_string();
        let Some(result) = calc::resolve_line(&line, caret - start) else { return };
        let indent = &line[..line.len() - line.trim_start().len()];
        let replacement = format!("{result}\n{indent}");
        let end = start + replacement.len();
        cx.stop_propagation();
        doc.apply_edit(Edit { range: start..next, replacement, selection: end..end }, window, cx);
        doc.keep_cursor_in_view(window, cx);
    });
}

/// The command Evaluate expression.
pub fn evaluate(doc: &Entity<Document>, window: &mut Window, cx: &mut App) {
    let (text, sel) = {
        let d = doc.read(cx);
        (d.text(cx), d.editor.read(cx).selected_range())
    };
    match calc::evaluate_edit(&text, sel) {
        Ok((edit, left_out)) => {
            doc.update(cx, |d, cx| d.apply_edit(edit, window, cx));
            if left_out {
                crate::workspace::notice(
                    NotificationType::Info,
                    t!("Some lines are not expressions and were left as they are."),
                    window,
                    cx,
                );
            }
        }
        Err(e) => crate::workspace::notice(NotificationType::Warning, reason(&e), window, cx),
    }
}

fn reason(e: &Error) -> String {
    match e {
        Error::NotAnExpression => t!("This is not a math expression.").to_string(),
        Error::UnknownName(name) => crate::i18n::tf("“{name}” is not a known function or constant.", &[("name", name)]),
        Error::AmbiguousComma(number) => crate::i18n::tf(
            "“{number}” can be a decimal fraction or thousands. Write {fraction} or {thousands}.",
            &[("number", number), ("fraction", &number.replace(',', ".")), ("thousands", &number.replace(',', ""))],
        ),
        Error::DivisionByZero => t!("Division by zero.").to_string(),
        Error::Undefined => t!("The result is not a real number.").to_string(),
        Error::TooLarge => t!("The result is too large.").to_string(),
    }
}

/// Where the result goes: over the start of the selection, or under its end when there is no room
/// above. `None` while the selection is scrolled out of sight.
fn place(doc: &Document, cx: &App) -> Option<(Point<Pixels>, Anchor)> {
    let e = doc.editor.read(cx);
    let sel = e.selected_range();
    let seen = e.input_bounds();
    let inside = |b: &Bounds<Pixels>| b.top() >= seen.top() && b.bottom() <= seen.bottom();
    let x = |b: &Bounds<Pixels>| b.left().max(seen.left()).min(seen.right());
    let start = e.range_to_bounds(&(sel.start..sel.start)).filter(inside);
    if let Some(b) = start.filter(|b| b.top() - GAP - HEIGHT >= seen.top()) {
        return Some((point(x(&b), b.top() - GAP), Anchor::BottomLeft));
    }
    let end = e.range_to_bounds(&(sel.end..sel.end)).filter(inside)?;
    // (under the start when both are on one row)
    let left = start.filter(|s| s.top() == end.top()).unwrap_or(end);
    Some((point(x(&left), end.bottom() + GAP), Anchor::TopLeft))
}

/// The result over the selection, with the live region that says it to screen readers (always there,
/// so that a result is a change of its words).
pub fn render(doc: &Entity<Document>, p: &Palette, window: &mut Window, cx: &mut App) -> AnyElement {
    let shown = offered(doc.read(cx), window, cx);
    let name = shown.as_ref().map(|r| SharedString::from(crate::i18n::tf("Replace with {result}", &[("result", r)])));
    let said = {
        let words = name.as_ref().map(|n| SharedString::from(format!("{n} (Tab)")));
        div()
            .id("calc-said")
            .role(Role::Label)
            .when_some(words, |d, words| d.aria_value(words))
            .a11y_synthetic_children(|b| b.parent_node().set_live(gpui_kit::accesskit::Live::Polite))
            .absolute()
            .size_0()
    };
    let region = div().absolute().size_0().child(said);
    let (Some(result), Some(name)) = (shown, name) else { return region.into_any_element() };
    let at = place(doc.read(cx), cx);
    // The editor's layout is that of the last frame. When this frame moves the selected text
    // (scrolling, a resized window), the next one puts the result where the text is now.
    let follow = {
        let doc = doc.downgrade();
        canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                if doc.upgrade().is_some_and(|d| place(d.read(cx), cx) != at) {
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
        )
        .absolute()
        .size_0()
    };
    let region = region.child(follow);
    let Some((position, anchor)) = at else { return region.into_any_element() };
    let (clicked, pressed) = (doc.downgrade(), doc.downgrade());
    let chip = h_flex()
        .id("calc-result")
        .role(Role::Button)
        .aria_label(name)
        .aria_keyshortcuts("Tab")
        .h(HEIGHT)
        .px_2()
        .gap_2()
        .items_center()
        .rounded(theme::RADIUS_SM)
        .bg(p.card_bg)
        .border_1()
        .border_color(p.border)
        .shadow_md()
        .text_sm()
        .font_family(crate::workspace::ui_font())
        .cursor_pointer()
        // (over the text: a press on it must not reach the editor, which would drop the selection, nor
        // take the keyboard from it)
        .occlude()
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        .on_click(move |_, window, cx| accept(&clicked, window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| accept(&pressed, window, cx))
        .child(div().text_color(p.text).child(format!("= {result}")))
        .child(div().text_xs().text_color(p.text_tertiary).child("Tab"));
    region.child(deferred(anchored().anchor(anchor).position(position).snap_to_window_with_margin(px(4.)).child(chip))).into_any_element()
}
