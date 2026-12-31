//! Math expressions in the editor, calculated by `rp_core::calc`, in three ways:
//!
//! - The result of a line that starts with `=` shows while it is typed, and Enter puts it in the
//!   line's place, as in Excel (`on_enter`; a setting). Escape hides it, and Enter is then the
//!   editor's until the text changes. Shift+Enter always starts a new line and leaves the expression.
//! - The result of a selected expression is shown over the selection (`render`); a click on it, or
//!   the command below, replaces the selection. No key is taken from the editor for it but Escape,
//!   which hides it.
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
use rp_core::calc::{self, Error, Rules};
use rp_core::text_ops::Edit;

use crate::document::Document;
use crate::t;
use crate::theme::{self, Palette};

/// The pause before the result of a selection shows, so that it does not flicker while the selection
/// is being made.
const DELAY: Duration = Duration::from_millis(200);
/// How many evaluated lines are remembered (`Offer::evaluated`).
const EVALUATED_KEPT: usize = 100;
/// The result's height, and its distance from the selected text.
const HEIGHT: Pixels = px(28.);
const GAP: Pixels = px(4.);

/// The result offered for the selection, or for the cursor's line, of a document.
#[derive(Default)]
pub struct Offer {
    /// The selection it was worked out for, and the text (`Document::edit_serial`).
    of: Option<(Range<usize>, u64)>,
    /// The result, once it shows.
    shown: Option<Shown>,
    /// The pause before that of a selection does (a newer selection replaces it, which cancels it).
    wait: Option<Task<()>>,
    /// The text (`Document::edit_serial`) in which Escape hid the result of a line: as long as it is
    /// unchanged none shows, and Enter only starts a new line.
    dismissed: Option<u64>,
    /// The lines whose result took their place: where they start, and the expression (`undone`).
    evaluated: Vec<(usize, String)>,
}

#[derive(Clone)]
struct Shown {
    /// What the result takes the place of.
    range: Range<usize>,
    result: SharedString,
    /// Of a line that starts with `=`, for Enter; otherwise of the selection.
    line: bool,
}

/// How expressions are read: the setting for powers and the system's decimal separator.
pub fn rules(cx: &App) -> Rules {
    Rules { powers: crate::settings::get(cx).power_rules, decimal_comma: rp_win::system::decimal_comma() }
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

/// The cursor's line without its indentation, and its result, when Enter would put that in its
/// place: the setting is on, the line starts with `=` and is an expression, and Escape was not pressed.
fn line_to_resolve(doc: &Document, cx: &App) -> Option<(Range<usize>, String)> {
    if !crate::settings::get(cx).evaluate_lines || doc.offer.dismissed == Some(doc.edit_serial()) {
        return None;
    }
    let e = doc.editor.read(cx);
    if !e.selected_range().is_empty() || e.is_composing() || e.selections().len() != 1 {
        return None;
    }
    let text = e.text();
    let caret = e.cursor().min(text.len());
    let row = text.byte_to_line_idx(caret, ropey::LineType::LF);
    let start = text.line_to_byte_idx(row, ropey::LineType::LF);
    let next =
        if row + 1 < text.len_lines(ropey::LineType::LF) { text.line_to_byte_idx(row + 1, ropey::LineType::LF) - 1 } else { text.len() };
    // (a line can be the whole of a large file)
    if next - start > calc::MAX_BYTES {
        return None;
    }
    let line = text.slice(start..next).to_string();
    let result = calc::resolve_line(&line, caret - start, rules(cx))?;
    Some((start + line.len() - line.trim_start().len()..next, result))
}

/// Notes the line about to be replaced by its result, for `undone`.
fn remember(doc: &mut Document, range: &Range<usize>, cx: &App) {
    let line = (range.start, doc.editor.read(cx).text().slice(range.clone()).to_string());
    let lines = &mut doc.offer.evaluated;
    if !lines.contains(&line) {
        if lines.len() == EVALUATED_KEPT {
            lines.remove(0);
        }
        lines.push(line);
    }
}

/// Called when the text changed. Undo selects what it brings back, and Enter, which has just been
/// used to evaluate the line, would then delete it: such a line gets the cursor at its end instead,
/// so that its result shows and Enter evaluates it again.
pub fn undone(doc: &mut Document, cx: &mut Context<Document>) {
    let e = doc.editor.read(cx);
    let sel = e.selected_range();
    // (typing leaves nothing selected)
    if sel.is_empty() || sel.len() > calc::MAX_BYTES || e.selections().len() != 1 {
        return;
    }
    let selected = e.selected_text().to_string();
    if doc.offer.evaluated.iter().any(|(start, line)| *start == sel.start && *line == selected) {
        doc.editor.update(cx, |e, cx| e.set_selected_range(sel.end..sel.end, cx));
    }
}

/// Called whenever the editor changed: works out the result of a new selection, to be shown after a
/// pause, or that of the cursor's line, which shows at once.
pub fn look(doc: &mut Document, cx: &mut Context<Document>) {
    let of = (doc.editor.read(cx).selected_range(), doc.edit_serial());
    if doc.offer.of.as_ref() != Some(&of) {
        look_again(doc, cx);
    }
}

/// The same when the settings changed, with the text and the selection as they were.
pub fn look_again(doc: &mut Document, cx: &mut Context<Document>) {
    let of = (doc.editor.read(cx).selected_range(), doc.edit_serial());
    let shown = doc.offer.shown.is_some();
    doc.offer =
        Offer { of: Some(of), dismissed: doc.offer.dismissed, evaluated: std::mem::take(&mut doc.offer.evaluated), ..Default::default() };
    if let Some((range, result)) = line_to_resolve(doc, cx) {
        doc.offer.shown = Some(Shown { range, result: result.into(), line: true });
    }
    if shown || doc.offer.shown.is_some() {
        cx.notify();
    }
    let Some((range, piece)) = selected_piece(doc, cx) else { return };
    let Some(outcome) = calc::evaluate(&piece, rules(cx)).ok().filter(|o| o.worth_offering) else { return };
    let shown = Shown { range, result: calc::with_spaces_of(&piece, &outcome.text).into(), line: false };
    doc.offer.wait = Some(cx.spawn(async move |this, cx| {
        cx.background_executor().timer(DELAY).await;
        // (a newer selection would have dropped this task)
        let _ = this.update(cx, |this, cx| {
            this.offer.shown = Some(shown);
            cx.notify();
        });
    }));
}

/// The result that shows now: of the text and the selection as they are, and only while the editor
/// has the keyboard.
fn offered(doc: &Document, window: &Window, cx: &App) -> Option<Shown> {
    let e = doc.editor.read(cx);
    let (sel, serial) = doc.offer.of.as_ref()?;
    let current = *sel == e.selected_range() && *serial == doc.edit_serial() && !e.is_composing();
    let shown = doc.offer.shown.as_ref().filter(|_| current)?;
    (window.is_window_active() && e.focus_handle(cx).is_focused(window)).then(|| shown.clone())
}

/// A click on the result: it takes the place of the selection, or of the line (without the new line
/// that Enter starts after it).
fn accept(doc: &WeakEntity<Document>, window: &mut Window, cx: &mut App) {
    let _ = doc.update(cx, |doc, cx| {
        let Some(Shown { range, result, line }) = offered(doc, window, cx) else { return };
        if line {
            remember(doc, &range, cx);
        }
        let end = range.start + result.len();
        doc.offer.shown = None;
        doc.apply_edit(Edit { range, replacement: result.into(), selection: end..end }, window, cx);
        cx.notify();
    });
}

/// Escape hides the result: that of a selection until there is a new one, that of a line, and with it
/// what Enter does there, until the text changes.
pub fn on_escape(doc: &WeakEntity<Document>, window: &mut Window, cx: &mut App) {
    let hidden = doc.update(cx, |doc, cx| {
        doc.offer.wait = None;
        let Some(shown) = offered(doc, window, cx) else { return false };
        doc.offer.shown = None;
        if shown.line {
            doc.offer.dismissed = Some(doc.edit_serial());
        }
        cx.notify();
        true
    });
    if hidden.unwrap_or(false) {
        cx.stop_propagation();
    }
}

/// Enter on a line that starts with `=`: the result takes its place and a new line starts after it,
/// with the same indentation.
pub fn on_enter(doc: &WeakEntity<Document>, key: &Enter, window: &mut Window, cx: &mut App) {
    if key.shift || key.secondary {
        return;
    }
    let _ = doc.update(cx, |doc, cx| {
        let Some((range, result)) = line_to_resolve(doc, cx) else { return };
        let indent = {
            let text = doc.editor.read(cx).text();
            let row = text.byte_to_line_idx(range.start, ropey::LineType::LF);
            text.slice(text.line_to_byte_idx(row, ropey::LineType::LF)..range.start).to_string()
        };
        let replacement = format!("{result}\n{indent}");
        let end = range.start + replacement.len();
        cx.stop_propagation();
        remember(doc, &range, cx);
        doc.apply_edit(Edit { range, replacement, selection: end..end }, window, cx);
        doc.keep_cursor_in_view(window, cx);
    });
}

/// The command Evaluate expression.
pub fn evaluate(doc: &Entity<Document>, window: &mut Window, cx: &mut App) {
    let (text, sel) = {
        let d = doc.read(cx);
        (d.text(cx), d.editor.read(cx).selected_range())
    };
    let line = sel.is_empty();
    match calc::evaluate_edit(&text, sel, rules(cx)) {
        Ok((edit, left_out)) => {
            doc.update(cx, |d, cx| {
                // (what was selected is selected again by Undo)
                if line {
                    remember(d, &edit.range, cx);
                }
                d.apply_edit(edit, window, cx);
            });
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

pub fn reason(e: &Error) -> String {
    match e {
        Error::NotAnExpression => t!("This is not a math expression.").to_string(),
        Error::UnknownName(name) => crate::i18n::tf("“{name}” is not a known function or constant.", &[("name", name)]),
        Error::DivisionByZero => t!("Division by zero.").to_string(),
        Error::Undefined => t!("The result is not a real number.").to_string(),
        Error::TooLarge => t!("The result is too large.").to_string(),
    }
}

/// Where the result goes: over the start of the expression (`of`), or under its end when there is no
/// room above. `None` while that is scrolled out of sight.
fn place(doc: &Document, of: &Range<usize>, cx: &App) -> Option<(Point<Pixels>, Anchor)> {
    let e = doc.editor.read(cx);
    let seen = e.input_bounds();
    let inside = |b: &Bounds<Pixels>| b.top() >= seen.top() && b.bottom() <= seen.bottom();
    let x = |b: &Bounds<Pixels>| b.left().max(seen.left()).min(seen.right());
    let start = e.range_to_bounds(&(of.start..of.start)).filter(inside);
    if let Some(b) = start.filter(|b| b.top() - GAP - HEIGHT >= seen.top()) {
        return Some((point(x(&b), b.top() - GAP), Anchor::BottomLeft));
    }
    let end = e.range_to_bounds(&(of.end..of.end)).filter(inside)?;
    // (under the start when both are on one row)
    let left = start.filter(|s| s.top() == end.top()).unwrap_or(end);
    Some((point(x(&left), end.bottom() + GAP), Anchor::TopLeft))
}

/// The result over its expression, with the live region that says it to screen readers (always there,
/// so that a result is a change of its words).
pub fn render(doc: &Entity<Document>, p: &Palette, window: &mut Window, cx: &mut App) -> AnyElement {
    let shown = offered(doc.read(cx), window, cx);
    // (without a shortcut for the command there is the click)
    let key = shown.as_ref().and_then(|s| match s.line {
        true => Some(rp_core::keymap::pretty("enter").into()),
        false => crate::ctx_menu::hint("EvaluateExpression", cx),
    });
    let name = shown.as_ref().map(|s| SharedString::from(crate::i18n::tf("Replace with {result}", &[("result", s.result.trim())])));
    let said = {
        let words = name.as_ref().map(|n| key.as_ref().map_or_else(|| n.clone(), |k: &SharedString| format!("{n} ({k})").into()));
        div()
            .id("calc-said")
            .role(Role::Label)
            .when_some(words, |d, words| d.aria_value(words))
            .a11y_synthetic_children(|b| b.parent_node().set_live(gpui_kit::accesskit::Live::Polite))
            .absolute()
            .size_0()
    };
    let region = div().absolute().size_0().child(said);
    let (Some(Shown { range, result, .. }), Some(name)) = (shown, name) else { return region.into_any_element() };
    let at = place(doc.read(cx), &range, cx);
    // The editor's layout is that of the last frame. When this frame moves the selected text
    // (scrolling, a resized window), the next one puts the result where the text is now.
    let follow = {
        let doc = doc.downgrade();
        canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                if doc.upgrade().is_some_and(|d| place(d.read(cx), &range, cx) != at) {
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
        .when_some(key.clone(), |d, key| d.aria_keyshortcuts(key))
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
        .child(div().text_color(p.text).child(format!("= {}", result.trim())))
        .when_some(key, |d, key| d.child(div().text_xs().text_color(p.text_tertiary).child(key)));
    region.child(deferred(anchored().anchor(anchor).position(position).snap_to_window_with_margin(px(4.)).child(chip))).into_any_element()
}
