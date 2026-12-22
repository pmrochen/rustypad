//! The find and replace bar (Ctrl+F, Ctrl+H) at the top of the editor, as in Notepad, with the
//! options of VS Code's: match case (Alt+C), whole word (Alt+W) and regular expression (Alt+R).
//! Every match is highlighted while the bar is open; Enter and F3 go to the next one, Shift+Enter
//! and Shift+F3 to the previous one, Escape closes the bar. The options are remembered.

use std::ops::Range;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rp_core::find::{FindOptions, Query};

use crate::document::Document;
use crate::t;
use crate::theme::{self, Palette};

pub struct FindBar {
    pub open: bool,
    replace: bool,
    query: Entity<InputState>,
    replacement: Entity<InputState>,
    /// The document whose matches are shown.
    doc: Option<WeakEntity<Document>>,
    matches: Vec<Range<usize>>,
    current: Option<usize>,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

fn options(cx: &App) -> FindOptions {
    let s = crate::settings::get(cx);
    FindOptions { match_case: s.find_match_case, whole_word: s.find_whole_word, regex: s.find_regex }
}

impl FindBar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Find")));
        let replacement = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Replace with")));
        let subs = vec![
            cx.subscribe_in(&query, window, |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    this.refresh(true, cx);
                    if let Some(doc) = this.doc() {
                        doc.update(cx, |d, cx| d.keep_cursor_in_view(window, cx));
                    }
                }
                InputEvent::PressEnter { shift, .. } => this.step(!shift, window, cx),
                _ => {}
            }),
            cx.subscribe_in(&replacement, window, |this: &mut Self, _, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.replace_one(window, cx);
                }
            }),
        ];
        Self { open: false, replace: false, query, replacement, doc: None, matches: Vec::new(), current: None, error: None, _subs: subs }
    }

    fn doc(&self) -> Option<Entity<Document>> {
        self.doc.as_ref().and_then(WeakEntity::upgrade)
    }

    /// Opens the bar for `doc` (with the replace row for Ctrl+H) and puts the selection in the box.
    pub fn show(&mut self, doc: &Entity<Document>, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.retarget(Some(doc), cx);
        let was_open = self.open;
        self.open = true;
        self.replace = replace || (was_open && self.replace);
        // the selection becomes the query, unless it is one of the matches already shown (the bar
        // selected it: copying it back would turn a regular expression into its own match)
        let sel = doc.read(cx).editor.read(cx).selected_range();
        let selected = doc.read(cx).editor.read(cx).selected_text().to_string();
        let is_match = was_open && self.matches.contains(&sel);
        if !is_match && !selected.is_empty() && !selected.contains('\n') && selected.len() < 200 {
            let text = if options(cx).regex { regex_escape(&selected) } else { selected };
            self.query.update(cx, |q, cx| q.set_value(text, window, cx));
        }
        // Ctrl+H goes to the replacement box when there is something to find, Ctrl+F to the query
        let target = if replace && !self.query.read(cx).value().is_empty() { &self.replacement } else { &self.query };
        target.update(cx, |q, cx| {
            q.select_all(window, cx);
            q.focus(window, cx);
        });
        self.refresh(false, cx);
        cx.notify();
    }

    /// The active tab changed (or closed): the highlights follow it.
    pub fn retarget(&mut self, doc: Option<&Entity<Document>>, cx: &mut Context<Self>) {
        let same = match (&self.doc(), doc) {
            (Some(a), Some(b)) => a == b,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        if let Some(old) = self.doc() {
            old.update(cx, |d, cx| d.set_find_marks(&[], None, cx));
        }
        self.doc = doc.map(|d| d.downgrade());
        self.matches.clear();
        self.current = None;
        if self.open {
            self.refresh(false, cx);
        }
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        if let Some(doc) = self.doc() {
            doc.update(cx, |d, cx| {
                d.set_find_marks(&[], None, cx);
                d.editor.update(cx, |e, cx| e.focus(window, cx));
            });
        }
        self.matches.clear();
        self.current = None;
        cx.notify();
    }

    fn compiled(&self, cx: &App) -> Result<Option<Query>, String> {
        Query::new(&self.query.read(cx).value(), options(cx))
    }

    /// Finds every match again (the query, the options or the text changed). `seek`: also select
    /// the first match from the cursor on, as typing in the box does.
    pub fn refresh(&mut self, seek: bool, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        let Some(doc) = self.doc() else { return };
        let text = doc.read(cx).text(cx);
        let (matches, error) = match self.compiled(cx) {
            Ok(Some(q)) => (q.find_all(&text), None),
            Ok(None) => (Vec::new(), None),
            Err(e) => (Vec::new(), Some(e)),
        };
        self.matches = matches;
        self.error = error;
        let sel = doc.read(cx).editor.read(cx).selected_range();
        self.current = if seek {
            let from = sel.start;
            let ix = self.matches.iter().position(|m| m.start >= from).or(if self.matches.is_empty() { None } else { Some(0) });
            if let Some(ix) = ix {
                let r = self.matches[ix].clone();
                doc.update(cx, |d, cx| d.editor.update(cx, |e, cx| e.set_selected_range(r, cx)));
            }
            ix
        } else {
            self.matches.iter().position(|m| *m == sel)
        };
        let (matches, current) = (self.matches.clone(), self.current);
        doc.update(cx, |d, cx| d.set_find_marks(&matches, current, cx));
        cx.notify();
    }

    /// Next (`forward`) or previous match, wrapping around.
    pub fn step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        if self.matches.is_empty() {
            self.refresh(false, cx);
        }
        let sel = doc.read(cx).editor.read(cx).selected_range();
        let Some(ix) = rp_core::find::next_index(&self.matches, &sel, forward) else { return };
        self.current = Some(ix);
        let r = self.matches[ix].clone();
        let (matches, current) = (self.matches.clone(), self.current);
        doc.update(cx, |d, cx| {
            d.editor.update(cx, |e, cx| e.set_selected_range(r, cx));
            d.keep_cursor_in_view(window, cx);
            d.set_find_marks(&matches, current, cx);
        });
        cx.notify();
    }

    /// Replaces the selected match (when the selection is one) and goes to the next.
    pub fn replace_one(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        let Ok(Some(q)) = self.compiled(cx) else { return };
        let sel = doc.read(cx).editor.read(cx).selected_range();
        if self.matches.contains(&sel) {
            let text = doc.read(cx).text(cx);
            let with = q.replacement(&text, sel.clone(), &self.replacement.read(cx).value());
            let end = sel.start + with.len();
            doc.update(cx, |d, cx| {
                d.apply_edit(rp_core::text_ops::Edit { range: sel, replacement: with, selection: end..end }, window, cx)
            });
            self.refresh(false, cx);
        }
        self.step(true, window, cx);
    }

    /// Replaces every match as one undo step.
    pub fn replace_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        let Ok(Some(q)) = self.compiled(cx) else { return };
        let text = doc.read(cx).text(cx);
        let (out, n) = q.replace_all(&text, &self.replacement.read(cx).value());
        if n > 0 {
            let caret = doc.read(cx).editor.read(cx).cursor().min(out.len());
            let caret = (0..=caret).rev().find(|i| out.is_char_boundary(*i)).unwrap_or(0);
            doc.update(cx, |d, cx| {
                d.apply_edit(rp_core::text_ops::Edit { range: 0..text.len(), replacement: out, selection: caret..caret }, window, cx)
            });
        }
        self.refresh(false, cx);
    }

    fn toggle_option(&mut self, which: Opt, cx: &mut Context<Self>) {
        crate::settings::update_quiet(cx, |s| match which {
            Opt::Case => s.find_match_case = !s.find_match_case,
            Opt::Word => s.find_whole_word = !s.find_whole_word,
            Opt::Regex => s.find_regex = !s.find_regex,
        });
        self.refresh(true, cx);
    }

    fn count_label(&self) -> String {
        if let Some(e) = &self.error {
            return e.clone();
        }
        if self.matches.is_empty() {
            return t!("No results").to_string();
        }
        let total = if self.matches.len() >= rp_core::find::MAX_MATCHES {
            format!("{}+", self.matches.len())
        } else {
            self.matches.len().to_string()
        };
        match self.current {
            Some(i) => crate::i18n::tf("{current} of {total}", &[("current", &(i + 1).to_string()), ("total", &total)]),
            None => crate::i18n::tf("{total} results", &[("total", &total)]),
        }
    }
}

#[derive(Clone, Copy)]
enum Opt {
    Case,
    Word,
    Regex,
}

/// Characters with a meaning in a regular expression, escaped (the selection put in the box).
fn regex_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if r"\.+*?()|[]{}^$#&-~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// What a button of the bar is to screen readers: pressed, an option on or off, or the
/// replace row shown or not.
#[derive(Clone, Copy)]
enum Kind {
    Push,
    Toggle(bool),
    Expand(bool),
}

/// A button of the bar: its icon, its name with its keys (the tooltip, and for screen readers
/// the name and the shortcut apart).
fn icon_button(
    id: &'static str,
    p: &Palette,
    icon: L,
    name: &str,
    keys: &'static str,
    kind: Kind,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let on = matches!(kind, Kind::Toggle(true));
    let tip = if keys.is_empty() { name.to_string() } else { format!("{name} ({keys})") };
    let run = std::rc::Rc::new(run);
    let a11y_run = run.clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(name.to_string())
        .when(!keys.is_empty(), |d| d.aria_keyshortcuts(keys))
        .map(|d| match kind {
            Kind::Push => d,
            Kind::Toggle(on) => d.aria_toggled(if on { Toggled::True } else { Toggled::False }),
            Kind::Expand(open) => {
                let (expand, collapse) = (run.clone(), run.clone());
                d.aria_expanded(open)
                    .on_a11y_action(AccessibleAction::Expand, move |_, window, cx| {
                        if !open {
                            expand(window, cx)
                        }
                    })
                    .on_a11y_action(AccessibleAction::Collapse, move |_, window, cx| {
                        if open {
                            collapse(window, cx)
                        }
                    })
            }
        })
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| a11y_run(window, cx))
        .size(px(24.))
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .rounded(theme::RADIUS_SM)
        .cursor_pointer()
        .border_1()
        .when(on, |d| d.bg(p.accent.opacity(0.22)).border_color(p.accent).text_color(p.text))
        .when(!on, |d| d.border_color(transparent_black()).text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
        .child(Icon::new(icon).size(px(14.)))
        .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window, cx| run(window, cx))
}

impl Render for FindBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        let p = Palette::for_window(window, cx);
        let o = options(cx);
        let me = cx.entity().downgrade();
        let act = |f: fn(&mut FindBar, &mut Window, &mut Context<FindBar>)| {
            let me = me.clone();
            move |window: &mut Window, cx: &mut App| {
                if let Some(me) = me.upgrade() {
                    me.update(cx, |b, cx| f(b, window, cx));
                }
            }
        };
        let opt = |which: Opt| {
            let me = me.clone();
            move |_: &mut Window, cx: &mut App| {
                if let Some(me) = me.upgrade() {
                    me.update(cx, |b, cx| b.toggle_option(which, cx));
                }
            }
        };
        let field = |input: &Entity<InputState>| {
            h_flex()
                .flex_1()
                .min_w_0()
                .h(px(30.))
                .px_2()
                .gap_1()
                .items_center()
                .rounded(theme::RADIUS_SM)
                .bg(p.hover)
                .border_1()
                .border_color(p.border)
                .child(div().flex_1().min_w_0().child(Input::new(input).appearance(false)))
        };
        let error = self.error.is_some();
        let count = self.count_label();
        v_flex()
            .id("find-bar")
            .w(px(520.))
            .max_w(relative(0.95))
            .p_2()
            .gap_2()
            .bg(p.card_bg)
            .border_1()
            .border_color(p.border)
            .rounded(theme::RADIUS)
            .shadow_lg()
            .text_sm()
            .font_family(crate::workspace::ui_font())
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                let alt_only = k.modifiers.alt && !k.modifiers.control && !k.modifiers.shift;
                match k.key.as_str() {
                    "escape" if !k.modifiers.modified() => this.close(window, cx),
                    "c" if alt_only => this.toggle_option(Opt::Case, cx),
                    "w" if alt_only => this.toggle_option(Opt::Word, cx),
                    "r" if alt_only => this.toggle_option(Opt::Regex, cx),
                    "enter" if k.modifiers.control && k.modifiers.alt => this.replace_all(window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(icon_button(
                        "find-toggle-replace",
                        &p,
                        if self.replace { L::ChevronDown } else { L::ChevronRight },
                        t!("Replace"),
                        "",
                        Kind::Expand(self.replace),
                        {
                            let me = me.clone();
                            move |_, cx| {
                                if let Some(me) = me.upgrade() {
                                    me.update(cx, |b, cx| {
                                        b.replace = !b.replace;
                                        cx.notify();
                                    });
                                }
                            }
                        },
                    ))
                    .child(
                        field(&self.query)
                            .when(error, |d| d.border_color(p.danger))
                            .child(icon_button(
                                "find-case",
                                &p,
                                L::CaseSensitive,
                                t!("Match case"),
                                "Alt+C",
                                Kind::Toggle(o.match_case),
                                opt(Opt::Case),
                            ))
                            .child(icon_button(
                                "find-word",
                                &p,
                                L::WholeWord,
                                t!("Match whole word"),
                                "Alt+W",
                                Kind::Toggle(o.whole_word),
                                opt(Opt::Word),
                            ))
                            .child(icon_button(
                                "find-regex",
                                &p,
                                L::Regex,
                                t!("Use regular expression"),
                                "Alt+R",
                                Kind::Toggle(o.regex),
                                opt(Opt::Regex),
                            )),
                    )
                    .child(
                        // the count ("3 of 12", "No results", the expression's error), which screen
                        // readers say as it changes
                        div()
                            .id("find-count")
                            .role(Role::Label)
                            .aria_value(count.clone())
                            .a11y_synthetic_children(|b| b.parent_node().set_live(gpui_kit::accesskit::Live::Polite))
                            .w(px(86.))
                            .flex_shrink_0()
                            .px_1()
                            .text_xs()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_color(if error || (self.matches.is_empty() && !self.query.read(cx).value().is_empty()) {
                                p.danger
                            } else {
                                p.text_secondary
                            })
                            .child(count),
                    )
                    .child(icon_button(
                        "find-prev",
                        &p,
                        L::ArrowUp,
                        t!("Previous match"),
                        "Shift+Enter",
                        Kind::Push,
                        act(|b, w, cx| b.step(false, w, cx)),
                    ))
                    .child(icon_button(
                        "find-next",
                        &p,
                        L::ArrowDown,
                        t!("Next match"),
                        "Enter",
                        Kind::Push,
                        act(|b, w, cx| b.step(true, w, cx)),
                    ))
                    .child(icon_button("find-close", &p, L::X, t!("Close"), "Esc", Kind::Push, act(|b, w, cx| b.close(w, cx)))),
            )
            .when(self.replace, |d| {
                d.child(
                    h_flex()
                        .gap_1()
                        .items_center()
                        .child(div().w(px(24.)).flex_shrink_0())
                        .child(field(&self.replacement))
                        .child(icon_button(
                            "find-replace-one",
                            &p,
                            L::Replace,
                            t!("Replace"),
                            "Enter",
                            Kind::Push,
                            act(|b, w, cx| b.replace_one(w, cx)),
                        ))
                        .child(icon_button(
                            "find-replace-all",
                            &p,
                            L::ReplaceAll,
                            t!("Replace all"),
                            "Ctrl+Alt+Enter",
                            Kind::Push,
                            act(|b, w, cx| b.replace_all(w, cx)),
                        ))
                        // (the same room as the count and three buttons of the row above, so both boxes line up)
                        .child(div().w(px(114.)).flex_shrink_0()),
                )
            })
            .into_any_element()
    }
}
