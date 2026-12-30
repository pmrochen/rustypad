//! The app's questions ("Do you want to save changes to …?"): gpui-component's alert dialog with a
//! row of our own buttons, as its own footer has only OK and Cancel. The dialog keeps the keyboard and
//! the focus, dims the window, closes with Escape and tells screen readers its title and message; the
//! app's shortcuts do nothing under it, as it is drawn beside the workspace, not inside it.
//!
//! Added here: which button has the keyboard first, the arrow keys, and that an Enter still held down
//! from asking the question does not answer it.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use futures::channel::oneshot::{Receiver, Sender, channel};
use gpui_kit::base::{LayoutDirection, LogicalStyledExt as _};
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::dialog::{DialogEntrance, DialogFooter, DialogId};
use gpui_kit::component::{FocusableExt as _, TITLE_BAR_HEIGHT, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{self, Palette};

/// The space around the dialog's text, and at the sides of its buttons.
const PADDING: Pixels = px(24.);

/// One of the answers to a question: a button with its name.
pub struct Answer {
    name: SharedString,
    look: Look,
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Main,
    Plain,
    Destructive,
}

impl Answer {
    /// The answer in the accent colour. The keyboard starts on it, so it must be a safe one for Enter.
    pub fn main(name: impl Into<SharedString>) -> Self {
        Self { name: name.into(), look: Look::Main }
    }

    pub fn plain(name: impl Into<SharedString>) -> Self {
        Self { name: name.into(), look: Look::Plain }
    }

    /// A red answer, for one that deletes something.
    pub fn destructive(name: impl Into<SharedString>) -> Self {
        Self { name: name.into(), look: Look::Destructive }
    }

    /// The button's fill (at rest, under the pointer, pressed) and its text.
    fn colors(&self, p: &Palette) -> ([Hsla; 3], Hsla) {
        let shades = |c: Hsla| [c, c.opacity(0.9), c.opacity(0.8)];
        match self.look {
            Look::Main => (shades(p.accent), p.accent_text),
            Look::Destructive => (shades(p.danger), p.accent_text),
            Look::Plain => ([p.hover, p.pressed, p.selection], p.text),
        }
    }
}

/// A question on the screen. Its dialog owns it, so it goes with the dialog, however that closes; the
/// one who asked then reads "no answer".
struct Pending {
    reply: Cell<Option<Sender<usize>>>,
    answers: Vec<Answer>,
    focus: Vec<FocusHandle>,
    /// The button that has, or last had, the keyboard.
    current: Cell<usize>,
    /// Enter or Space is down, and has been long enough to repeat.
    key_down: Cell<bool>,
    key_repeats: Cell<bool>,
}

impl Pending {
    /// Answers with the button `chosen`, or with nothing. From here on the question no longer counts as
    /// open, although its dialog is still fading out.
    fn settle(&self, chosen: Option<usize>) {
        if let (Some(reply), Some(ix)) = (self.reply.take(), chosen) {
            let _ = reply.send(ix);
        }
    }

    fn is_open(&self) -> bool {
        let reply = self.reply.take();
        let open = reply.is_some();
        self.reply.set(reply);
        open
    }

    /// Whether this Enter or Space going down is one that was down already. GPUI does not say so on X11
    /// (`is_held` is never set there), so a second one without a release between counts too.
    fn repeats(&self, is_held: bool) -> bool {
        let repeats = self.key_down.replace(true) || is_held;
        self.key_repeats.set(self.key_repeats.get() || repeats);
        repeats
    }

    /// Whether the Enter or Space going up was held down.
    fn was_held(&self) -> bool {
        self.key_down.set(false);
        self.key_repeats.take()
    }
}

/// The question each window was asked last, open or not.
#[derive(Default)]
struct Questions(HashMap<WindowId, (DialogId, Weak<Pending>)>);
impl Global for Questions {}

impl Questions {
    fn open_in(window: &Window, cx: &App) -> Option<(DialogId, Rc<Pending>)> {
        let (id, question) = cx.try_global::<Self>()?.0.get(&window.window_handle().window_id())?;
        question.upgrade().filter(|q| q.is_open()).map(|q| (*id, q))
    }
}

/// Whether `window` shows a question that waits for its answer.
pub fn is_open(window: &Window, cx: &App) -> bool {
    Questions::open_in(window, cx).is_some()
}

/// Asks a question in `window`. The receiver gets the number of the answer chosen, or an error when
/// there is none: Escape, the window closed, or another question took this one's place.
pub fn ask(
    title: impl Into<SharedString>,
    message: Option<String>,
    answers: impl IntoIterator<Item = Answer>,
    window: &mut Window,
    cx: &mut App,
) -> Receiver<usize> {
    if let Some((id, question)) = Questions::open_in(window, cx) {
        question.settle(None);
        window.close_dialog_by_id(id, cx);
    }
    let title = title.into();
    let message = message.map(SharedString::from);
    let answers: Vec<Answer> = answers.into_iter().collect();
    let focus: Vec<FocusHandle> = answers.iter().map(|_| cx.focus_handle()).collect();
    let current = first_answer(&answers);
    let first = focus.get(current).cloned();
    let (reply, answer) = channel();
    let question = Rc::new(Pending {
        reply: Cell::new(Some(reply)),
        answers,
        focus,
        current: Cell::new(current),
        key_down: Cell::default(),
        key_repeats: Cell::default(),
    });
    let weak = Rc::downgrade(&question);

    let id = window.open_alert_dialog(cx, move |dialog, window, cx| {
        let p = Palette::for_window(window, cx);
        let escaped = question.clone();
        dialog
            .title(title.clone())
            .when_some(message.clone(), |d, m| d.description(m))
            .width(px(440.))
            .centered()
            .entrance(if theme::animate(cx) { DialogEntrance::Fade } else { DialogEntrance::None })
            // (the row of buttons brings its own space at the bottom)
            .p(PADDING)
            .pb_0()
            .bg(p.card_bg)
            .text_color(p.text)
            .text_start(cx)
            .shadow_lg()
            .footer(buttons(&question, &p, window, cx))
            // (Enter off the buttons: nothing is chosen, so nothing happens)
            .on_ok(|_, _, _| false)
            .on_cancel(move |_, _, _| {
                escaped.settle(None);
                true
            })
    });
    // the dialog keeps a focus that is set while it opens
    if let Some(first) = first {
        first.focus(window, cx);
    }
    let questions = &mut cx.default_global::<Questions>().0;
    questions.retain(|_, (_, q)| q.strong_count() > 0);
    questions.insert(window.window_handle().window_id(), (id, weak));
    answer
}

/// The strip with the answers at the dialog's bottom, as wide as the dialog.
fn buttons(question: &Rc<Pending>, p: &Palette, window: &mut Window, cx: &mut App) -> impl IntoElement {
    // A click beside the buttons takes the keyboard off them: it goes back to the one it was on.
    match question.focus.iter().position(|f| f.is_focused(window)) {
        Some(ix) => question.current.set(ix),
        None if question.is_open() => {
            if let Some(focus) = question.focus.get(question.current.get()) {
                focus.focus(window, cx);
            }
        }
        None => {}
    }
    let (down, up, keys) = (question.clone(), question.clone(), question.clone());
    let row = DialogFooter::new().children(question.answers.iter().zip(&question.focus).enumerate().map(|(ix, (answer, focus))| {
        let ([fill, hover, pressed], text) = answer.colors(p);
        let question = question.clone();
        let focused = focus.is_focused(window);
        Button::new(("answer", ix))
            .label(answer.name.clone())
            .custom(
                ButtonCustomVariant::new(cx)
                    // (the variant's own colour is that of its border, also under the pointer; the fill is below)
                    .color(if focused { p.text } else { p.border })
                    .foreground(text)
                    .hover(hover)
                    .active(pressed),
            )
            .bg(fill)
            .min_w(px(96.))
            .px_4()
            .track_focus(focus)
            // The button that Enter presses is always marked, also when the question was asked with the
            // mouse; gpui-component's own ring comes only once a key was used.
            .focus_ring(false)
            .map(|b| match (focused, answer.look) {
                (true, _) => b.border_2(),
                (false, Look::Plain) => b.border_1(),
                (false, _) => b,
            })
            .on_click(move |_, window, cx| {
                question.settle(Some(ix));
                window.close_dialog(cx);
            })
    }));
    div()
        .mx(-PADDING)
        .px(PADDING)
        .py_4()
        .bg(p.hover)
        .border_t_1()
        .border_color(p.divider)
        .rounded_b(theme::RADIUS - px(1.))
        // A held key is not an answer. A button is pressed when the key goes up, so both are kept from it.
        .capture_key_down(move |ev, window, cx| {
            if presses(&ev.keystroke) && down.repeats(ev.is_held) {
                window.prevent_default();
                cx.stop_propagation();
            }
        })
        .capture_key_up(move |ev, window, cx| {
            if presses(&ev.keystroke) && up.was_held() {
                window.prevent_default();
                cx.stop_propagation();
            }
        })
        .on_key_down(move |ev, window, cx| {
            let forward = match ev.keystroke.key.as_str() {
                "down" => true,
                "up" => false,
                // the row runs from the right in Arabic and Hebrew
                "right" => !LayoutDirection::global(cx).is_rtl(),
                "left" => LayoutDirection::global(cx).is_rtl(),
                _ => return,
            };
            cx.stop_propagation();
            if let Some(now) = keys.focus.iter().position(|f| f.is_focused(window)) {
                keys.focus[neighbour(now, forward, keys.focus.len())].focus(window, cx);
            }
        })
        .child(row)
        .when(question.is_open(), |strip| strip.child(title_bar_guard()))
}

/// Keeps presses off the dimmed title bar. gpui-component lets them through there, so that a window can be
/// moved under a dialog, and on Windows a double-click then maximized it, even one on the Close button.
fn title_bar_guard() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |_, _, window, _| {
            window.on_mouse_event(|ev: &MouseDownEvent, phase, _, cx| {
                if phase.capture() && ev.position.y < TITLE_BAR_HEIGHT {
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .size_0()
}

/// Whether the key presses the button that has the keyboard.
fn presses(key: &Keystroke) -> bool {
    matches!(key.key.as_str(), "enter" | "space")
}

/// The answer the keyboard starts on: the main one, wherever it stands, or the first when none is.
fn first_answer(answers: &[Answer]) -> usize {
    answers.iter().position(|a| a.look == Look::Main).unwrap_or(0)
}

/// The button beside `now` in a row of `count`; the ends of the row are joined.
fn neighbour(now: usize, forward: bool, count: usize) -> usize {
    (now + if forward { 1 } else { count - 1 }) % count
}

#[cfg(test)]
mod tests {
    // (not `super::*`: GPUI's own `test` would take the place of Rust's)
    use super::{Answer, Cell, Pending, channel, first_answer, neighbour};

    #[test]
    fn enter_never_replaces_a_file_at_once() {
        // (as asked in export.rs)
        assert_eq!(first_answer(&[Answer::plain("Replace"), Answer::main("Cancel")]), 1);
        assert_eq!(first_answer(&[Answer::main("Save"), Answer::plain("Don't save"), Answer::plain("Cancel")]), 0);
        assert_eq!(first_answer(&[Answer::destructive("Remove"), Answer::plain("Cancel")]), 0);
    }

    #[test]
    fn a_held_enter_is_no_answer() {
        let (reply, _answer) = channel();
        let (current, key_down, key_repeats) = Default::default();
        let q = Pending { reply: Cell::new(Some(reply)), answers: vec![], focus: vec![], current, key_down, key_repeats };
        // a short press
        assert!(!q.repeats(false));
        assert!(!q.was_held());
        // the release of the key that asked the question
        assert!(!q.was_held());
        // held since before the question, as Windows and Wayland tell it, then as X11 does
        assert!(q.repeats(true));
        assert!(q.was_held());
        assert!(!q.repeats(false));
        assert!(q.repeats(false));
        assert!(q.was_held());
        assert!(!q.repeats(false) && !q.was_held());
    }

    #[test]
    fn the_arrows_go_round_the_row() {
        assert_eq!([0, 1, 2].map(|i| neighbour(i, true, 3)), [1, 2, 0]);
        assert_eq!([0, 1, 2].map(|i| neighbour(i, false, 3)), [2, 0, 1]);
        assert_eq!(neighbour(0, true, 1), 0);
    }
}
