//! The expression evaluator: a small window for a quick calculation, opened over any app with a
//! shortcut of its own (Ctrl+Alt+=, `rp_win::hotkey`) while rustypad is open or runs in the background.
//! The clipboard's text is in the box when it is one expression. The result, or in red why there is none,
//! shows under it as it is typed; Enter copies the result and closes the window. Escape, the close button
//! and a click elsewhere only close it.
//!
//! It is a window of GPUI's like any other, but not one of rustypad's: it has no tabs and is no reason for
//! the process to stay, or to save a session (`app::no_windows`).

use std::time::Duration;

use futures::StreamExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::base::Root;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rp_core::calc;
use rp_win::{hotkey, quick_window};

use crate::settings_view::{self, Frame};
use crate::t;
use crate::theme::{self, Palette};
use crate::workspace::OnPress as _;

const WIDTH: f32 = 560.;
const HEIGHT: f32 = 116.;
/// How far it stands over the taskbar.
const GAP: f32 = 112.;
/// Room for the shadow around it on Linux, where the window draws its own.
const SHADOW: f32 = 20.;
/// The room beside its text.
const EDGE: f32 = 20.;
/// The room between its buttons and its edge.
const BUTTON_EDGE: f32 = 8.;
/// The room between the box's text and the window's edge with the close button: clear of the button, and of the one
/// that Grammarly puts on Windows beside the end of every text box, which covered it.
const CLOSE_ROOM: f32 = EDGE + 88.;
/// How long the Copy button shows that it has copied.
const COPIED: Duration = Duration::from_millis(1500);

#[derive(Default)]
struct State {
    window: Window_,
    /// Another app has the shortcut, or the keyboard has no such key.
    refused: bool,
}
impl Global for State {}

#[derive(Default)]
enum Window_ {
    #[default]
    Closed,
    /// GPUI makes a window in a later task.
    Opening,
    Open(WindowHandle<Root>),
}

/// Listens to the shortcut, and asks for it as the settings say.
pub fn init(cx: &mut App) {
    cx.set_global(State::default());
    let (events, mut waiting) = futures::channel::mpsc::unbounded();
    hotkey::set_listener(move |event| {
        // (this fails only while the app is ending)
        events.unbounded_send(event).ok();
    });
    cx.spawn(async move |cx| {
        while let Some(event) = waiting.next().await {
            cx.update(|cx| match event {
                hotkey::Event::Pressed => pressed(cx),
                hotkey::Event::Works(works) => {
                    if std::mem::replace(&mut cx.global_mut::<State>().refused, !works) == works {
                        cx.refresh_windows();
                    }
                }
            });
        }
    })
    .detach();
    sync(cx);
}

/// Asks the system for the shortcut in the settings, or takes it back.
pub fn sync(cx: &mut App) {
    let s = crate::settings::get(cx);
    let keys = s.evaluator.then(|| rp_core::keymap::global_keys(&s.evaluator_shortcut)).flatten();
    hotkey::set(keys);
}

/// Whether the shortcut is wanted and does not work.
pub fn refused(cx: &App) -> bool {
    crate::settings::get(cx).evaluator && cx.try_global::<State>().is_some_and(|s| s.refused)
}

/// Whether a window is the evaluator's.
pub fn owns(id: WindowId, cx: &App) -> bool {
    matches!(cx.try_global::<State>(), Some(State { window: Window_::Open(w), .. }) if w.window_id() == id)
}

/// A window has closed: whether it was the evaluator's.
pub fn closed(id: WindowId, cx: &mut App) -> bool {
    let ours = owns(id, cx);
    if ours {
        cx.global_mut::<State>().window = Window_::Closed;
    }
    ours
}

fn pressed(cx: &mut App) {
    // (one last press can be on its way when the switch goes off or the app ends; and in Settings the shortcut
    // can be typed as its own replacement)
    if !crate::settings::get(cx).evaluator
        || crate::app::state(cx).quitting
        || crate::app::state(cx).leaving
        || crate::settings_view::evaluator_keys_kept(cx)
    {
        return;
    }
    match &cx.global::<State>().window {
        Window_::Closed => open(cx),
        Window_::Opening => {}
        Window_::Open(window) => {
            let window = *window;
            let _ = window.update(cx, |_, window, _| window.activate_window());
        }
    }
}

fn open(cx: &mut App) {
    cx.global_mut::<State>().window = Window_::Opening;
    let front = quick_window::front();
    let display = quick_window::display_in_use().and_then(|id| cx.displays().into_iter().find(|d| u64::from(d.id()) == id));
    let shadow = if cfg!(all(unix, not(target_os = "macos"))) { SHADOW } else { 0. };
    let asked = size(px(WIDTH + 2. * shadow), px(HEIGHT + 2. * shadow));
    let bounds = match display.clone().or_else(|| cx.primary_display()).map(|d| d.visible_bounds()) {
        Some(free) => {
            let x = free.left() + (free.size.width - asked.width) / 2.;
            let y = free.bottom() - px(GAP) - asked.height;
            Bounds::new(point(x, y.max(free.top())), asked)
        }
        None => Bounds::centered(None, asked, cx),
    };
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        // on Windows this is a window without a place in the taskbar; on X11 one that the window manager leaves
        // alone, which then has not got the keyboard (`quick_window::prepare` does the rest there)
        kind: if cfg!(windows) { WindowKind::PopUp } else { WindowKind::Floating },
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: display.map(|d| d.id()),
        window_background: if shadow > 0. { WindowBackgroundAppearance::Transparent } else { WindowBackgroundAppearance::Opaque },
        app_id: Some("rustypad".into()),
        window_decorations: (shadow > 0.).then_some(WindowDecorations::Client),
        ..Default::default()
    };
    let opening = cx.open_window(options, move |window, cx| {
        let p = theme::apply_colors(window, cx);
        window.set_window_title(t!("Expression evaluator"));
        // (without a compositor X11 has nothing see-through: no shadow and no round corners)
        let shadow = if matches!(window.window_decorations(), Decorations::Client { .. }) { shadow } else { 0. };
        if shadow > 0. {
            // gpui-component would draw its own frame around it, with square corners; `prepare` takes the title
            // bar away that this asks for
            window.request_decorations(WindowDecorations::Server);
            window.set_client_inset(px(shadow));
        }
        if let Some(id) = quick_window::id(window) {
            let pixels = |v: f32| (v * window.scale_factor()).round() as i32;
            let size = [pixels(WIDTH + 2. * shadow), pixels(HEIGHT + 2. * shadow)];
            quick_window::prepare(id, p.dark, size, pixels(shadow), pixels(GAP - shadow));
        }
        let view = cx.new(|cx| Evaluator::new(shadow, front, window, cx));
        if let Some(handle) = window.window_handle().downcast::<Root>() {
            cx.global_mut::<State>().window = Window_::Open(handle);
        }
        // (the view draws its own background, with the corners)
        cx.new(|cx| Root::new(view, window, cx).bg(transparent_black()))
    });
    cx.spawn(async move |cx| match opening.await {
        Ok(window) => {
            // Windows keeps the keyboard where it is when something was typed meanwhile, if only a key let go
            let id = window.update(cx, |_, window, _| {
                let id = quick_window::id(window);
                if id.and_then(quick_window::has_keyboard) != Some(true) {
                    window.activate_window();
                }
                id
            });
            let Some(id) = id.ok().flatten().filter(|_| cfg!(windows)) else { return };
            // (Windows may take a moment)
            for _ in 0..25 {
                if quick_window::has_keyboard(id) == Some(true) {
                    return quick_window::tell_active(id);
                }
                cx.background_executor().timer(Duration::from_millis(20)).await;
            }
        }
        Err(error) => {
            log::error!("opening the expression evaluator: {error:#}");
            cx.update(|cx| cx.global_mut::<State>().window = Window_::Closed);
        }
    })
    .detach();
}

struct Evaluator {
    input: Entity<InputState>,
    /// The result, or why there is none; nothing for an empty box.
    outcome: Option<Result<String, String>>,
    /// The Copy button has just been used.
    copied: Option<Task<()>>,
    shadow: f32,
    /// The window that had the keyboard before.
    front: u64,
    closing: bool,
    _subscriptions: [Subscription; 2],
}

impl Evaluator {
    fn new(shadow: f32, front: u64, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("2+2"));
        let subscriptions = [
            cx.subscribe_in(&input, window, |this: &mut Self, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.evaluate(cx),
                InputEvent::PressEnter { .. } => this.accept(window, cx),
                _ => {}
            }),
            cx.observe_window_activation(window, Self::on_activation),
        ];
        let mut this = Self { input, outcome: None, copied: None, shadow, front, closing: false, _subscriptions: subscriptions };
        let clipboard = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
        if let Some(line) = calc::only_line(&clipboard, crate::calc::rules(cx)).map(str::to_string) {
            this.input.update(cx, |input, cx| {
                input.set_value(line, window, cx);
                // (so that typing takes its place)
                input.select_all(window, cx);
            });
            this.evaluate(cx);
        }
        this.input.read(cx).focus_handle(cx).focus(window, cx);
        this
    }

    fn evaluate(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value();
        self.outcome = (!text.trim().is_empty())
            .then(|| calc::evaluate(&text, crate::calc::rules(cx)).map(|o| o.text).map_err(|e| crate::calc::reason(&e)));
        self.copied = None;
        cx.notify();
    }

    /// Puts the result on the clipboard, if there is one.
    fn copy(&self, cx: &App) -> bool {
        let Some(Ok(result)) = &self.outcome else { return false };
        cx.write_to_clipboard(ClipboardItem::new_string(result.clone()));
        true
    }

    /// Enter: the result is copied and the window goes. Without a result it stays.
    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.copy(cx) {
            self.close(window);
        }
    }

    /// The Copy button. The keyboard goes back to the box, for the next expression, or Enter to close.
    fn copy_and_stay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.read(cx).focus_handle(cx).focus(window, cx);
        if self.copy(cx) {
            self.copied = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(COPIED).await;
                let _ = this.update(cx, |this, cx| {
                    this.copied = None;
                    cx.notify();
                });
            }));
            cx.notify();
        }
    }

    /// Closes the window, and the app used before has the keyboard again.
    fn close(&mut self, window: &mut Window) {
        if !std::mem::replace(&mut self.closing, true) {
            quick_window::give_back(self.front);
            window.remove_window();
        }
    }

    /// The keyboard has gone to another window: this one goes too. (A desktop's own shortcut can borrow the
    /// keyboard for a moment, which GPUI is told of in the same way.)
    fn on_activation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.is_window_active() || self.closing {
            return;
        }
        let Some(id) = quick_window::id(window) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let still_here = cx.background_spawn(async move { quick_window::has_keyboard(id) }).await == Some(true);
            let _ = this.update_in(cx, |this, window, _| {
                if !still_here && !std::mem::replace(&mut this.closing, true) {
                    window.remove_window();
                }
            });
        })
        .detach();
    }

    fn render_outcome(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let words: SharedString = match &self.outcome {
            Some(Ok(result)) => format!("= {result}").into(),
            Some(Err(reason)) => reason.clone().into(),
            None => "".into(),
        };
        let failed = matches!(self.outcome, Some(Err(_)));
        let text = div()
            .id("evaluator-outcome")
            // (heard as it changes, while the keyboard is in the box)
            .role(Role::Label)
            .aria_value(words.clone())
            .a11y_synthetic_children(|b| b.parent_node().set_live(gpui_kit::accesskit::Live::Polite))
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            // (told apart from what was typed)
            .text_color(p.accent)
            .when(failed, |d| d.text_base().text_color(p.danger))
            .child(words);
        let copy = matches!(self.outcome, Some(Ok(_))).then(|| {
            let (label, icon) = if self.copied.is_some() { (t!("Copied"), IconName::Check) } else { (t!("Copy"), IconName::Copy) };
            let button = icon_button("evaluator-copy", label, icon, p)
                .tooltip(move |window, cx| Tooltip::new(label).build(window, cx))
                .on_press(cx, Self::copy_and_stay);
            settings_view::stop("evaluator-copy", p, Frame::Inside(theme::RADIUS_SM), button)
        });
        // (the button is under the close button)
        let end = px(if copy.is_some() { BUTTON_EDGE } else { EDGE });
        crate::i18n::row()
            .h(px(32.))
            .px(px(EDGE))
            .map(|d| if crate::i18n::rtl() { d.pl(end) } else { d.pr(end) })
            .gap_3()
            .items_center()
            .justify_between()
            .child(text)
            .children(copy)
    }
}

/// The close and the Copy button: the look of the Settings pop-up's close button.
fn icon_button(id: &'static str, label: &'static str, icon: IconName, p: &Palette) -> Stateful<Div> {
    let (hover, text) = (p.hover, p.text);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .size(px(32.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::RADIUS_SM)
        .text_color(p.text_secondary)
        .hover(move |st| st.bg(hover).text_color(text))
        .cursor_pointer()
        .child(Icon::new(icon).size(px(16.)))
}

impl Render for Evaluator {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window, cx);
        let close = icon_button("evaluator-close", t!("Close"), IconName::X, &p)
            .aria_keyshortcuts("Escape")
            .absolute()
            .top(px(BUTTON_EDGE))
            .map(|d| if crate::i18n::rtl() { d.left(px(BUTTON_EDGE)) } else { d.right(px(BUTTON_EDGE)) })
            .on_press(cx, |this, window, _| this.close(window));
        // (Windows cuts the corners and draws the frame and the shadow itself)
        let drawn = cfg!(not(windows));
        let card = v_flex()
            .id("evaluator")
            .role(Role::Dialog)
            .aria_label(t!("Expression evaluator"))
            .relative()
            .size_full()
            .bg(theme::popup_bg(&p))
            .when(drawn, |d| d.border_1().border_color(p.border))
            .when(self.shadow > 0., |d| d.rounded(theme::RADIUS).shadow_lg())
            .font_family(crate::workspace::ui_font())
            .text_color(p.text)
            .text_xl()
            .pt_5()
            .gap_2()
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                // (an input method's own Escape takes back what is being composed)
                if ev.keystroke.key == "escape" && !this.input.read(cx).is_composing() {
                    cx.stop_propagation();
                    this.close(window);
                }
            }))
            .child(
                div()
                    .px(px(EDGE))
                    .map(|d| if crate::i18n::rtl() { d.pl(px(CLOSE_ROOM)) } else { d.pr(px(CLOSE_ROOM)) })
                    .child(Input::new(&self.input).appearance(false).aria_label(t!("Expression")).px_0().text_xl()),
            )
            .child(self.render_outcome(&p, cx))
            .child(close);
        div().size_full().p(px(self.shadow)).child(card)
    }
}
