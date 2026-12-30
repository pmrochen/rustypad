//! The command palette (Ctrl+Shift+P): every command with its shortcut, filtered as you type.
//! The same box picks the document's language (Ctrl+K M).

use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::t;
use crate::theme;
use crate::workspace::Workspace;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Commands,
    Languages,
}

pub struct Palette {
    mode: Mode,
    input: Entity<InputState>,
    selected: usize,
    /// The palette as a whole, for Tab to stay in.
    focus: FocusHandle,
    ws: WeakEntity<Workspace>,
    _subs: Vec<Subscription>,
}

struct Entry {
    label: String,
    detail: String,
    run: Choice,
}

#[derive(Clone)]
enum Choice {
    Command(&'static str),
    Language(&'static str),
}

pub fn open(ws: &mut Workspace, mode: Mode, window: &mut Window, cx: &mut Context<Workspace>) {
    let weak = cx.entity().downgrade();
    let view = cx.new(|cx| Palette::new(mode, weak, window, cx));
    view.read(cx).input.read(cx).focus_handle(cx).focus(window, cx);
    ws.palette_view = Some(view);
    cx.notify();
}

fn close(ws: &WeakEntity<Workspace>, window: &mut Window, cx: &mut App) {
    if let Some(ws) = ws.upgrade() {
        ws.update(cx, |ws, cx| {
            ws.palette_view = None;
            ws.focus_active(window, cx);
            cx.notify();
        });
    }
}

/// Every word of the query appears in the text (case-insensitively).
fn matches(text: &str, query: &str) -> bool {
    let t = text.to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| t.contains(w))
}

impl Palette {
    fn new(mode: Mode, ws: WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let placeholder = match mode {
            Mode::Commands => t!("Type a command"),
            Mode::Languages => t!("Select a language"),
        };
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        let subs = vec![cx.subscribe_in(&input, window, |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                this.selected = 0;
                cx.notify();
            }
            InputEvent::PressEnter { .. } => this.run(window, cx),
            _ => {}
        })];
        Self { mode, input, selected: 0, focus: cx.focus_handle(), ws, _subs: subs }
    }

    fn entries(&self, cx: &App) -> Vec<Entry> {
        let q = self.input.read(cx).value().to_string();
        match self.mode {
            Mode::Commands => {
                let user = crate::settings::get(cx).keybindings.clone();
                rp_core::keymap::effective(&user)
                    .into_iter()
                    .map(|(c, keys)| Entry {
                        label: format!("{}: {}", crate::i18n::t(c.group.label()), crate::actions::label(c, cx)),
                        detail: keys.first().map(|k| rp_core::keymap::pretty(k)).unwrap_or_default(),
                        run: Choice::Command(c.action),
                    })
                    .filter(|e| matches(&e.label, &q))
                    .collect()
            }
            Mode::Languages => rp_core::language::LANGUAGES
                .iter()
                .map(|l| Entry {
                    label: crate::i18n::t(l.name).to_string(),
                    detail: l.extensions.iter().take(4).map(|e| format!(".{e}")).collect::<Vec<_>>().join(" "),
                    run: Choice::Language(l.id),
                })
                .filter(|e| matches(&e.label, &q) || matches(&e.detail, &q))
                .collect(),
        }
    }

    fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entries = self.entries(cx);
        let Some(e) = entries.get(self.selected.min(entries.len().saturating_sub(1))) else {
            return;
        };
        let choice = e.run.clone();
        let ws = self.ws.clone();
        close(&ws, window, cx);
        match choice {
            Choice::Command(name) => {
                if let Some(action) = crate::actions::build(name, cx) {
                    window.dispatch_action(action, cx);
                }
            }
            Choice::Language(id) => {
                if let Some(ws) = ws.upgrade() {
                    ws.update(cx, |ws, cx| ws.set_language(id.to_string(), window, cx));
                }
            }
        }
    }
}

impl Focusable for Palette {
    /// The box's: the palette keeps the keyboard in it.
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = theme::Palette::for_window(window, cx);
        let entries = self.entries(cx);
        let selected = self.selected.min(entries.len().saturating_sub(1));
        let name = match self.mode {
            Mode::Commands => t!("Command palette"),
            Mode::Languages => t!("Select a language"),
        };
        let mut list = v_flex().id("palette-list").role(Role::ListBox).aria_label(name).max_h(px(360.)).overflow_y_scroll().py_1();
        let shown = entries.len().min(200);
        for (i, e) in entries.iter().enumerate().take(200) {
            list = list.child(
                h_flex()
                    .id(("palette-item", i))
                    // (for screen readers: the entry, its shortcut or extensions, and which is chosen)
                    .role(Role::ListBoxOption)
                    .aria_label(e.label.clone())
                    .when(!e.detail.is_empty(), |d| d.aria_description(e.detail.clone()))
                    .aria_selected(i == selected)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(shown)
                    .h(px(30.))
                    .px_3()
                    .mx_1()
                    .gap_3()
                    .items_center()
                    .rounded(theme::RADIUS_SM)
                    .text_sm()
                    .cursor_pointer()
                    .when(i == selected, |d| d.bg(p.selection))
                    .hover(|s| s.bg(p.hover))
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(e.label.clone()))
                    .child(div().text_xs().text_color(p.text_secondary).child(e.detail.clone()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.selected = i;
                        this.run(window, cx);
                    })),
            );
        }
        if entries.is_empty() {
            list = list.child(div().px_4().py_2().text_sm().text_color(p.text_secondary).child(t!("No matches")));
        }
        let count = entries.len();
        // The box keeps the keyboard, so the entry the arrows choose is not focused: screen readers
        // hear it from here as it changes ("Edit: Copy, Ctrl+C").
        let chosen = match entries.get(selected) {
            Some(e) if e.detail.is_empty() => e.label.clone(),
            Some(e) => format!("{}, {}", e.label, e.detail),
            None => t!("No matches").to_string(),
        };
        let announce = div()
            .id("palette-chosen")
            .role(Role::Label)
            .aria_value(chosen)
            .a11y_synthetic_children(|b| b.parent_node().set_live(gpui_kit::accesskit::Live::Polite))
            .absolute()
            .size_0();
        div().absolute().top(px(48.)).left_0().right_0().flex().justify_center().child(
            v_flex()
                // (Tab stays in it: it went on to the editor, where the next one typed into the document)
                .focus_trap("palette", &self.focus)
                .w(px(560.))
                .max_w(relative(0.9))
                .bg(p.card_bg)
                .border_1()
                .border_color(p.border)
                .rounded(theme::RADIUS)
                .shadow_lg()
                .overflow_hidden()
                .capture_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| match ev.keystroke.key.as_str() {
                    "down" => {
                        this.selected = (this.selected + 1).min(count.saturating_sub(1));
                        cx.stop_propagation();
                        cx.notify();
                    }
                    "up" => {
                        this.selected = this.selected.saturating_sub(1);
                        cx.stop_propagation();
                        cx.notify();
                    }
                    "escape" => {
                        cx.stop_propagation();
                        close(&this.ws, window, cx);
                    }
                    _ => {}
                }))
                .child(div().p_2().border_b_1().border_color(p.divider).child(Input::new(&self.input).appearance(false)))
                .child(list)
                .child(announce),
        )
    }
}
