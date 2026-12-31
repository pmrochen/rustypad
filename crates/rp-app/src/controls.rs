//! The small controls that rustypad draws itself, for its pages, bars and dialogs alike: what they look like
//! (`Look`), what they tell screen readers and what a press does (`Act`), and the layer that a dialog drawn in
//! the window lies on (`modal`).

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::accesskit::Live;
use gpui_kit::assets::IconName;
use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::component::Icon;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{self, Palette};

/// Looks that the controls share.
pub trait Look: Styled + Sized {
    /// The content in the middle, both ways.
    fn centred(self) -> Self {
        self.flex().justify_center().items_center()
    }

    /// Text on one line, with "…" at its end where there is no room for all of it.
    fn one_line(self) -> Self {
        self.whitespace_nowrap().text_ellipsis().overflow_hidden().min_w_0()
    }

    /// What can be changed or pressed: a list's field, a text box, a button.
    fn framed(self, p: &Palette) -> Self {
        self.border_1().border_color(p.border).bg(p.hover).rounded(theme::RADIUS_SM)
    }

    /// What lies over the window: a dialog's card, the command palette, the find bar.
    fn raised(self, p: &Palette) -> Self {
        self.shadow_lg().border_1().border_color(p.border).rounded(theme::RADIUS)
    }

    /// The small second line under a title, and other words that matter less.
    fn quiet(self, p: &Palette) -> Self {
        self.text_color(p.text_secondary).text_xs()
    }
}
impl<E: Styled> Look for E {}

/// What the controls do, and say to screen readers.
pub trait Act: StatefulInteractiveElement {
    /// A press with the mouse, the keyboard or a screen reader runs `run`. (`OnPress` is for one that needs the view.)
    fn press(self, run: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        let (run, heard) = shared(run);
        self.on_a11y_action(AccessibleAction::Click, move |_, window, cx| heard(window, cx)).on_click(move |_, window, cx| run(window, cx))
    }

    /// It shows and hides something, and `flip` does the one or the other.
    fn opens(self, open: bool, flip: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        let (flip, heard) = shared(flip);
        // (only the one of the two that changes something)
        let (now, not_now) = if open {
            (AccessibleAction::Collapse, AccessibleAction::Expand)
        } else {
            (AccessibleAction::Expand, AccessibleAction::Collapse)
        };
        self.aria_expanded(open)
            .on_a11y_action(now, move |_, window, cx| heard(window, cx))
            .on_a11y_action(not_now, |_, _, _| {})
            .press(move |window, cx| flip(window, cx))
    }

    /// On or off: a switch, a tick box, the chosen one of several.
    fn switched(self, on: bool) -> Self {
        self.aria_toggled(if on { Toggled::True } else { Toggled::False })
    }

    /// Screen readers hear that it cannot be used now, when `off`.
    fn grayed(self, off: bool) -> Self {
        if off { self.a11y_synthetic_children(|b| b.parent_node().set_disabled()) } else { self }
    }

    /// Words that screen readers say by themselves whenever they change.
    fn announced(self, words: impl Into<SharedString>) -> Self {
        self.role(Role::Label).aria_value(words).a11y_synthetic_children(|b| b.parent_node().set_live(Live::Polite))
    }

    /// Shown beside the pointer that rests on it.
    fn tip(self, words: impl Into<SharedString>) -> Self {
        let words = words.into();
        self.tooltip(move |window, cx| Tooltip::new(words.clone()).build(window, cx))
    }

    /// A number from `range.0` to `range.1` for screen readers, which they read as `words` and can change by `step` or
    /// to a value of their own; `set` gets the new one.
    fn spins(self, value: u32, range: (u32, u32), step: u32, words: String, set: impl Fn(u32, &mut Window, &mut App) + 'static) -> Self {
        let set = Rc::new(set);
        let (less, more, to) = (set.clone(), set.clone(), set);
        let (down, up) = around(value, range, step);
        let (min, max) = (f64::from(range.0), f64::from(range.1));
        self.role(Role::SpinButton)
            .aria_value(words)
            .aria_numeric_value(f64::from(value))
            .aria_numeric_value_step(f64::from(step))
            .aria_min_numeric_value(min)
            .aria_max_numeric_value(max)
            .on_a11y_action(AccessibleAction::SetValue, move |asked, window, cx| {
                if let Some(v) = crate::workspace::a11y_number(asked, min, max) {
                    to(v as u32, window, cx);
                }
            })
            .on_a11y_action(AccessibleAction::Increment, move |_, window, cx| more(up, window, cx))
            .on_a11y_action(AccessibleAction::Decrement, move |_, window, cx| less(down, window, cx))
    }
}
impl<E: StatefulInteractiveElement> Act for E {}

fn shared<F>(f: F) -> (Rc<F>, Rc<F>) {
    let f = Rc::new(f);
    (f.clone(), f)
}

/// The numbers one step below and above `value`, inside `range`.
pub fn around(value: u32, range: (u32, u32), step: u32) -> (u32, u32) {
    (range.0.max(value.saturating_sub(step)), range.1.min(value + step))
}

/// A square button of `side` pixels without a look of its own, for one icon. `name` is what it does.
pub fn square(id: impl Into<ElementId>, name: &'static str, side: f32) -> Stateful<Div> {
    div().id(id).role(Role::Button).aria_label(name).centred().flex_shrink_0().size(px(side)).rounded(theme::RADIUS_SM)
}

/// A `square` with an icon that is darker, on a light fill, under the pointer: a close button and the like.
pub fn icon_button(id: impl Into<ElementId>, p: &Palette, icon: IconName, name: &'static str, side: f32, glyph: f32) -> Stateful<Div> {
    let (fill, ink) = (p.hover, p.text);
    square(id, name, side)
        .text_color(p.text_secondary)
        .cursor_pointer()
        .hover(move |look| look.text_color(ink).bg(fill))
        .child(Icon::new(icon).size(px(glyph)))
}

/// The switch of Windows 11 as it is drawn: 40 × 20, its knob at the end of the side it is on. One that is not
/// `enabled` is gray.
pub fn switch_track(p: &Palette, on: bool, enabled: bool) -> Div {
    let line = match (enabled, on) {
        (false, _) => p.text_tertiary,
        (true, false) => p.text_secondary,
        (true, true) => p.accent,
    };
    // Put in the middle by the layout, not by a distance from the top, which is a pixel off at 150 %.
    let knob = |colour| div().absolute().top_0().bottom_0().flex().items_center().child(div().size(px(12.)).rounded_full().bg(colour));
    let track = div().relative().flex_shrink_0().w(px(40.)).h(px(20.)).rounded_full().border_1().border_color(line);
    if on {
        track.bg(line).child(knob(p.accent_text).right(px(3.)))
    } else {
        track.when(enabled, |d| d.hover(|look| look.bg(p.hover))).child(knob(line).left(px(3.)))
    }
}

/// A tick box as it is drawn, `edge` its frame's colour without the tick.
pub fn tick_box(p: &Palette, on: bool, edge: Hsla) -> Div {
    let square = div().flex_shrink_0().size(px(16.)).rounded(px(4.)).border_1();
    if !on {
        return square.border_color(edge);
    }
    let tick = Icon::new(IconName::Check).text_color(p.accent_text).size(px(12.));
    square.centred().border_color(p.accent).bg(p.accent).child(tick)
}

// ---------------------------------------------------------------- dialogs drawn in the window

/// How much black lies over the window under a dialog.
const VEIL: f32 = 0.35;
/// Room between a dialog and the window's edges, and how wide and small a large one gets.
const MARGIN: f32 = 24.;
const WIDEST: f32 = 1240.;
const SMALLEST: (f32, f32) = (320., 300.);
/// A dialog comes from a little below its place, in this time.
const ENTRANCE: Duration = Duration::from_millis(160);
const RISE: f32 = 10.;

/// The size of a dialog that takes the window's room (Settings, Print).
pub fn dialog_size(window: &Window) -> Size<Pixels> {
    let room = window.viewport_size().map(|side| f32::from(side) - 2. * MARGIN);
    size(px(room.width.min(WIDEST).max(SMALLEST.0)), px(room.height.max(SMALLEST.1)))
}

/// A dialog's card, which clips what it holds at its rounded corners' box and keeps presses from what is under it.
pub fn dialog_card(id: &'static str, p: &Palette, fill: Hsla) -> Stateful<Div> {
    div().id(id).occlude().overflow_hidden().raised(p).bg(fill).text_color(p.text)
}

/// The layer of a dialog drawn in the window: it dims the window, has `card` in the middle, and keeps the keyboard
/// (`focus`) and the mouse. Tab stays in it: without the trap it went on to the editor under it, where the next one
/// typed into the document. `keys`: what the dialog does with a key.
pub fn modal(
    id: &'static str,
    name: &'static str,
    context: &'static str,
    focus: &FocusHandle,
    card: Stateful<Div>,
    keys: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let card = if theme::animate(cx) {
        let comes = Animation::new(ENTRANCE).with_easing(ease_out_quint());
        card.with_animation(SharedString::from(format!("{id}-in")), comes, |card, part| card.mt(px(RISE * (1. - part))).opacity(part))
            .into_any_element()
    } else {
        card.into_any_element()
    };
    div()
        .id(id)
        .role(Role::Dialog)
        .aria_label(name)
        .key_context(context)
        .absolute()
        .left_0()
        .top_0()
        .size_full()
        .centred()
        .bg(black().opacity(VEIL))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_key_down(keys)
        .child(card)
        .focus_trap(id, focus)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::around;

    #[test]
    fn a_step_stays_in_the_range() {
        assert_eq!(around(5, (0, 100), 5), (0, 10));
        assert_eq!(around(3, (1, 16), 8), (1, 11));
        assert_eq!(around(98, (0, 100), 5), (93, 100));
    }
}
