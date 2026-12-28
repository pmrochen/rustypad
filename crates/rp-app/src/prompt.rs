//! The app's own question dialog (a title, a message and buttons), drawn inside the window over a
//! dim veil, as rustyfiles' dialogs are, instead of Windows' task dialog. It is rustyfiles'
//! `prompt.rs` (MIT, Copyright (c) 2026 Özer Güzel; its plain layout), with the same sizes, colours and keys: the main button is
//! filled with the accent (or red when it destroys something), Enter presses the button with the
//! keyboard ring, Tab and the arrows move the ring, Escape puts the dialog away.
//!
//! One dialog per window at a time. The workspace paints it beside (not inside) the element that
//! holds its commands, so the app's shortcuts do nothing while it is open.
//!
//! Screen readers: the focused layer is the dialog (named by the title, described by the message)
//! and the button with the keyboard ring is its active descendant, so moving the ring is heard.

use std::collections::HashMap;
use std::time::Duration;

use futures::channel::oneshot;
use gpui_kit::component::h_flex;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{self, Palette};
use crate::workspace::OnPress as _;

gpui_kit::actions!(prompt, [DialogNext, DialogPrev]);

/// The dialog's key context: Tab and Shift+Tab move between its buttons there.
const CONTEXT: &str = "PromptDialog";

/// The dialog's width (rustyfiles' plain dialog).
const WIDTH: f32 = 440.;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// The accent-filled main button.
    Primary,
    Normal,
    /// A red button for an answer that destroys something.
    Danger,
}

/// The dialogs on show, by window, and the focus each gives back when it goes.
#[derive(Default)]
struct Shown(HashMap<WindowId, (Entity<PromptView>, Option<FocusHandle>)>);
impl Global for Shown {}

/// Tab and Shift+Tab inside the dialog (bound once at start-up).
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("tab", DialogNext, Some(CONTEXT)), KeyBinding::new("shift-tab", DialogPrev, Some(CONTEXT))]);
}

/// Asks a question in `window`. The receiver gets the index of the button pressed; Escape, or a
/// dialog put away some other way, drops the sender, which the waiting side reads as "cancel".
/// A dialog already open in the window is replaced (its question counts as cancelled).
pub fn ask(
    title: impl Into<SharedString>,
    message: Option<String>,
    buttons: Vec<(SharedString, Kind)>,
    window: &mut Window,
    cx: &mut App,
) -> oneshot::Receiver<usize> {
    let (tx, rx) = oneshot::channel();
    let id = window.window_handle().window_id();
    // (the focus to give back: the one before any dialog of this window)
    let restore = match cx.try_global::<Shown>().and_then(|s| s.0.get(&id)) {
        Some((_, restore)) => restore.clone(),
        None => window.focused(cx),
    };
    let main = main_button(&buttons.iter().map(|b| b.1).collect::<Vec<_>>());
    let view = cx.new(|cx| PromptView {
        title: title.into(),
        message: message.map(Into::into),
        buttons,
        keyed: main.or(Some(0)),
        tx: Some(tx),
        focus: cx.focus_handle(),
        animate: theme::animate(cx),
    });
    window.focus(&view.read(cx).focus.clone(), cx);
    cx.default_global::<Shown>().0.insert(id, (view, restore));
    window.refresh();
    rx
}

/// Whether `window` shows a dialog.
pub fn is_open(window: &Window, cx: &App) -> bool {
    cx.try_global::<Shown>().is_some_and(|s| s.0.contains_key(&window.window_handle().window_id()))
}

/// The dialog `window` paints over itself, if any.
pub fn current(window: &Window, cx: &App) -> Option<AnyElement> {
    let (view, _) = cx.try_global::<Shown>()?.0.get(&window.window_handle().window_id())?;
    Some(view.clone().into_any_element())
}

/// Puts the window's dialog away and gives the focus back. Never updates the dialog itself (it
/// may be the one calling).
fn close(window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let Some((_, restore)) = cx.default_global::<Shown>().0.remove(&id) else { return };
    if let Some(f) = restore {
        window.focus(&f, cx);
    }
    window.refresh();
}

pub struct PromptView {
    title: SharedString,
    message: Option<SharedString>,
    buttons: Vec<(SharedString, Kind)>,
    /// The button the keyboard is on: it carries a ring, Enter and Space press it. It starts on
    /// the main button.
    keyed: Option<usize>,
    tx: Option<oneshot::Sender<usize>>,
    focus: FocusHandle,
    animate: bool,
}

impl PromptView {
    fn press(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(ix);
        }
        close(window, cx);
    }

    fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tx = None;
        close(window, cx);
    }

    /// Moves the keyboard to the next (`step` 1) or the previous (-1) button, round.
    fn step(&mut self, step: isize, cx: &mut Context<Self>) {
        let n = self.buttons.len();
        if n > 0 {
            self.keyed = Some(next_button(self.keyed, step, n));
            cx.notify();
        }
    }
}

impl Render for PromptView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window, cx);
        let mut buttons = h_flex().gap_2().justify_end();
        for (ix, (label, kind)) in self.buttons.iter().enumerate() {
            let (bg, fg) = match kind {
                Kind::Primary => (p.accent, p.accent_text),
                Kind::Danger => (p.danger, p.accent_text),
                Kind::Normal => (p.hover, p.text),
            };
            let keyed = self.keyed == Some(ix);
            buttons = buttons.child(
                div()
                    .id(("prompt-btn", ix))
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .when(keyed, |d| d.aria_active_descendant())
                    // the keyboard's button: a ring in the text's colour around it
                    .when(keyed, |d| d.border_2().border_color(p.text))
                    .when(*kind == Kind::Normal && !keyed, |d| d.border_1().border_color(p.border))
                    .min_w(px(96.))
                    .h(px(32.))
                    .px_4()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme::RADIUS_SM)
                    .text_sm()
                    .bg(bg)
                    .text_color(fg)
                    .hover(|s| s.opacity(0.9))
                    .active(|s| s.opacity(0.8))
                    .child(label.clone())
                    .on_press(cx, move |this, window, cx| this.press(ix, window, cx)),
            );
        }
        let card = v_flex()
            .id("prompt-card")
            .w(px(WIDTH))
            .max_w(relative(0.92))
            .rounded(theme::RADIUS)
            .bg(p.card_bg)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .overflow_hidden()
            .text_color(p.text)
            .child(v_flex().p_6().gap_3().child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child(self.title.clone())).children(
                self.message.clone().map(|m| {
                    // (a node of its own as well, for a screen reader reading the window's text)
                    div().id("prompt-message").role(Role::Label).aria_value(m.clone()).text_sm().text_color(p.text_secondary).child(m)
                }),
            ))
            .child(div().px_6().py_4().bg(p.hover).border_t_1().border_color(p.divider).child(buttons));
        // Fluent's entrance: a short fade with a few pixels of rise (none with animations off)
        let card = if self.animate {
            card.with_animation("prompt-in", Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()), |el, t| {
                el.opacity(t).mt(px(10. * (1. - t)))
            })
            .into_any_element()
        } else {
            card.into_any_element()
        };
        div()
            .id("prompt-layer")
            .role(Role::AlertDialog)
            .aria_label(self.title.clone())
            .when_some(self.message.clone(), |d, m| d.aria_description(m))
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            // the app underneath is greyed out and takes no clicks meanwhile
            .bg(hsla(0., 0., 0., 0.35))
            .occlude()
            .track_focus(&self.focus)
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &DialogNext, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &DialogPrev, _, cx| this.step(-1, cx)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                match ev.keystroke.key.as_str() {
                    "escape" => this.dismiss(window, cx),
                    "left" | "up" => this.step(-1, cx),
                    "right" | "down" => this.step(1, cx),
                    // (not a HELD Enter: the press that asked the question, still down, must not answer it)
                    "enter" | "space" if !ev.is_held => {
                        if let Some(ix) = this.keyed {
                            this.press(ix, window, cx);
                        }
                    }
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(card)
    }
}

/// The button after `from` going `step` (round); from none: the first going forward, the last going back.
fn next_button(from: Option<usize>, step: isize, n: usize) -> usize {
    match from {
        None if step >= 0 => 0,
        None => n - 1,
        Some(i) => (i as isize + step).rem_euclid(n as isize) as usize,
    }
}

/// The button the keyboard starts on: the first `Primary`, else the first `Danger`, else none.
fn main_button(kinds: &[Kind]) -> Option<usize> {
    kinds.iter().position(|k| *k == Kind::Primary).or_else(|| kinds.iter().position(|k| *k == Kind::Danger))
}

#[cfg(test)]
mod tests {
    use super::{Kind, main_button, next_button};

    #[test]
    fn the_keyboard_goes_round_the_buttons() {
        assert_eq!((next_button(Some(0), 1, 2), next_button(Some(1), 1, 2)), (1, 0));
        assert_eq!((next_button(Some(0), -1, 2), next_button(None, 1, 3), next_button(None, -1, 3)), (1, 0, 2));
    }

    #[test]
    fn the_keyboard_starts_on_the_primary_button_else_the_danger_one() {
        assert_eq!(main_button(&[Kind::Normal, Kind::Primary]), Some(1));
        assert_eq!(main_button(&[Kind::Danger, Kind::Normal]), Some(0));
        assert_eq!(main_button(&[Kind::Danger, Kind::Primary]), Some(1));
        assert_eq!(main_button(&[Kind::Normal]), None);
    }
}
