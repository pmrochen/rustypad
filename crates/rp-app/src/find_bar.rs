//! The find and replace bar (Ctrl+F, Ctrl+H) at the top of the editor, as in Notepad, with the
//! options of VS Code's: match case (Alt+C), whole word (Alt+W) and regular expression (Alt+R).
//! Every match is highlighted while the bar is open; Enter and F3 go to the next one, Shift+Enter
//! and Shift+F3 to the previous one, Escape closes the bar. The options are remembered.
//!
//! A text over `AT_ONCE` is searched in the background. What is pressed meanwhile (`Then`) is done when the
//! matches are there.

use std::ops::Range;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rp_core::find::{FindOptions, Query, index_of};

use crate::controls::{Act as _, Look as _, square};
use crate::document::Document;
use crate::t;
use crate::theme::Palette;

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
    /// The search in the background (or replacing all), with what to do after it.
    job: Option<Task<()>>,
    then: Then,
    _subs: Vec<Subscription>,
}

/// A text up to this size is searched at once: it takes a few milliseconds.
const AT_ONCE: usize = 256 * 1024;
/// As many matches are highlighted, those around the current one.
const MARKED: usize = 10_000;

#[derive(Clone, Copy, PartialEq, Default)]
enum Then {
    #[default]
    Nothing,
    /// Select the first match from the cursor on, as typing in the box does.
    Seek,
    /// Go to the next (or previous) match.
    Step(bool),
    Replace,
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
                InputEvent::Change => this.refresh(true, window, cx),
                InputEvent::PressEnter { shift, .. } => this.step(!shift, window, cx),
                _ => {}
            }),
            cx.subscribe_in(&replacement, window, |this: &mut Self, _, ev: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.replace_one(window, cx);
                }
            }),
        ];
        Self {
            open: false,
            replace: false,
            query,
            replacement,
            doc: None,
            matches: Vec::new(),
            current: None,
            error: None,
            job: None,
            then: Then::Nothing,
            _subs: subs,
        }
    }

    fn doc(&self) -> Option<Entity<Document>> {
        self.doc.as_ref().and_then(WeakEntity::upgrade)
    }

    /// Opens the bar for `doc` (with the replace row for Ctrl+H) and puts the selection in the box.
    pub fn show(&mut self, doc: &Entity<Document>, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.retarget(Some(doc), window, cx);
        let was_open = self.open;
        self.open = true;
        self.replace = replace || (was_open && self.replace);
        // the selection becomes the query, unless it is one of the matches already shown (the bar
        // selected it: copying it back would turn a regular expression into its own match)
        let sel = doc.read(cx).editor.read(cx).selected_range();
        let selected = doc.read(cx).editor.read(cx).selected_text().to_string();
        let is_match = was_open && index_of(&self.matches, &(sel.start..sel.end)).is_some();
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
        self.refresh(false, window, cx);
        cx.notify();
    }

    /// The active tab changed (or closed): the highlights follow it.
    pub fn retarget(&mut self, doc: Option<&Entity<Document>>, window: &mut Window, cx: &mut Context<Self>) {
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
        self.forget();
        if self.open {
            self.refresh(false, window, cx);
        }
    }

    fn forget(&mut self) {
        self.matches = Vec::new();
        self.current = None;
        self.job = None;
        self.then = Then::Nothing;
    }

    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        if let Some(doc) = self.doc() {
            doc.update(cx, |d, cx| {
                d.set_find_marks(&[], None, cx);
                d.editor.update(cx, |e, cx| e.focus(window, cx));
            });
        }
        self.forget();
        cx.notify();
    }

    fn compiled(&self, cx: &App) -> Result<Option<Query>, String> {
        Query::new(&self.query.read(cx).value(), options(cx))
    }

    /// Finds every match again (the query, the options or the text changed). `seek`: also select
    /// the first match from the cursor on, as typing in the box does.
    pub fn refresh(&mut self, seek: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        if seek {
            self.then = Then::Seek;
        }
        let Some(doc) = self.doc() else { return };
        let query = match self.compiled(cx) {
            Ok(query) => query,
            Err(e) => {
                self.job = None;
                self.found(Vec::new(), Some(e), window, cx);
                return;
            }
        };
        let text = doc.read(cx).editor.read(cx).text().clone();
        let find = move || query.map(|q| q.find_all(&text.to_string())).unwrap_or_default();
        if doc.read(cx).editor.read(cx).text().len() <= AT_ONCE {
            self.job = None;
            self.found(find(), None, window, cx);
            return;
        }
        // (one that still runs is for a text or a query that is gone)
        self.job = Some(cx.spawn_in(window, async move |this, cx| {
            let matches = cx.background_spawn(async move { find() }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.job = None;
                this.found(matches, None, window, cx);
            });
        }));
        cx.notify();
    }

    /// The matches are there: shows them, and does what was waiting for them.
    fn found(&mut self, matches: Vec<Range<usize>>, error: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        self.matches = matches;
        self.error = error;
        let sel = doc.read(cx).editor.read(cx).selected_range();
        self.current = index_of(&self.matches, &(sel.start..sel.end));
        match std::mem::take(&mut self.then) {
            Then::Nothing => self.mark(cx),
            Then::Seek if self.matches.is_empty() => self.mark(cx),
            Then::Seek => {
                let next = self.matches.partition_point(|m| m.start < sel.start);
                self.go_to(if next < self.matches.len() { next } else { 0 }, window, cx);
            }
            Then::Step(forward) => self.step(forward, window, cx),
            Then::Replace => self.replace_one(window, cx),
        }
    }

    fn mark(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        let cursor = doc.read(cx).editor.read(cx).cursor();
        let middle = self.current.unwrap_or_else(|| self.matches.partition_point(|m| m.start < cursor));
        let from = middle.saturating_sub(MARKED / 2).min(self.matches.len().saturating_sub(MARKED));
        let shown = &self.matches[from..self.matches.len().min(from + MARKED)];
        let current = self.current.map(|c| c - from);
        doc.update(cx, |d, cx| d.set_find_marks(shown, current, cx));
        cx.notify();
    }

    fn go_to(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        self.current = Some(ix);
        let r = self.matches[ix].clone();
        doc.update(cx, |d, cx| {
            d.editor.update(cx, |e, cx| e.set_selected_range(r, cx));
            d.keep_cursor_in_view(window, cx);
        });
        self.mark(cx);
    }

    /// Next (`forward`) or previous match, wrapping around.
    pub fn step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        if self.job.is_some() {
            self.then = Then::Step(forward);
            return;
        }
        let sel = doc.read(cx).editor.read(cx).selected_range();
        match rp_core::find::next_index(&self.matches, &(sel.start..sel.end), forward) {
            Some(ix) => self.go_to(ix, window, cx),
            None => self.mark(cx),
        }
    }

    /// Replaces the selected match (when the selection is one) and goes to the next.
    pub fn replace_one(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        if self.job.is_some() {
            self.then = Then::Replace;
            return;
        }
        let Ok(Some(q)) = self.compiled(cx) else { return };
        let sel = doc.read(cx).editor.read(cx).selected_range();
        let sel = sel.start..sel.end;
        if index_of(&self.matches, &sel).is_none() {
            self.step(true, window, cx);
            return;
        }
        let text = doc.read(cx).text(cx);
        let with = q.replacement(&text, sel.clone(), &self.replacement.read(cx).value());
        let end = sel.start + with.len();
        doc.update(cx, |d, cx| d.apply_edit(rp_core::text_ops::Edit { range: sel, replacement: with, selection: end..end }, window, cx));
        self.then = Then::Step(true);
        self.refresh(false, window, cx);
    }

    /// Replaces every match as one undo step.
    pub fn replace_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else { return };
        let Ok(Some(q)) = self.compiled(cx) else { return };
        let (text, cursor) = (doc.read(cx).editor.read(cx).text().clone(), doc.read(cx).editor.read(cx).cursor());
        let with = self.replacement.read(cx).value();
        let serial = doc.read(cx).edit_serial();
        let (large, doc) = (text.len() > AT_ONCE, doc.downgrade());
        let replace = move || q.replace_all(&text.to_string(), &with, cursor);
        let done = move |this: &mut Self, edit, window: &mut Window, cx: &mut Context<Self>| {
            this.job = None;
            // (the text was edited meanwhile: what was worked out is for another one)
            if let (Some(edit), Some(doc)) = (edit, doc.upgrade().filter(|d| d.read(cx).edit_serial() == serial)) {
                doc.update(cx, |d, cx| {
                    d.apply_edit(edit, window, cx);
                    d.keep_cursor_in_view(window, cx);
                });
            }
            this.refresh(false, window, cx);
        };
        if !large {
            return done(self, replace(), window, cx);
        }
        self.job = Some(cx.spawn_in(window, async move |this, cx| {
            let edit = cx.background_spawn(async move { replace() }).await;
            let _ = this.update_in(cx, |this, window, cx| done(this, edit, window, cx));
        }));
        cx.notify();
    }

    fn toggle_option(&mut self, which: Opt, window: &mut Window, cx: &mut Context<Self>) {
        crate::settings::update_quiet(cx, |s| match which {
            Opt::Case => s.find_match_case = !s.find_match_case,
            Opt::Word => s.find_whole_word = !s.find_whole_word,
            Opt::Regex => s.find_regex = !s.find_regex,
        });
        self.refresh(true, window, cx);
    }

    fn count_label(&self) -> String {
        if let Some(e) = &self.error {
            return e.clone();
        }
        if self.matches.is_empty() {
            // (while a large text is searched, nothing is known yet)
            return if self.job.is_some() { t!("Searching…").to_string() } else { t!("No results").to_string() };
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
    name: &'static str,
    keys: &'static str,
    kind: Kind,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let el = square(id, name, 24.)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .tip(if keys.is_empty() { name.to_string() } else { format!("{name} ({keys})") })
        .when(!keys.is_empty(), |d| d.aria_keyshortcuts(keys))
        .cursor_pointer()
        .border_1()
        .child(Icon::new(icon).size(px(14.)));
    let el = match kind {
        Kind::Push => el.press(run),
        Kind::Toggle(on) => el.switched(on).press(run),
        Kind::Expand(open) => el.opens(open, run),
    };
    if matches!(kind, Kind::Toggle(true)) {
        el.text_color(p.text).border_color(p.accent).bg(p.accent.opacity(0.22))
    } else {
        el.text_color(p.text_secondary).border_color(transparent_black()).hover(|look| look.bg(p.hover))
    }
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
            move |window: &mut Window, cx: &mut App| {
                if let Some(me) = me.upgrade() {
                    me.update(cx, |b, cx| b.toggle_option(which, window, cx));
                }
            }
        };
        let field = |input: &Entity<InputState>| {
            let text = div().min_w_0().flex_1().child(Input::new(input).appearance(false));
            h_flex().framed(&p).items_center().gap_1().h(px(30.)).px_2().min_w_0().flex_1().child(text)
        };
        let error = self.error.is_some();
        let count = self.count_label();
        v_flex()
            .id("find-bar")
            .w(px(520.))
            .max_w(relative(0.95))
            .raised(&p)
            .bg(p.card_bg)
            .gap_2()
            .p_2()
            .text_sm()
            .font_family(crate::workspace::ui_font())
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                let alt_only = k.modifiers.alt && !k.modifiers.control && !k.modifiers.shift;
                match k.key.as_str() {
                    "escape" if !k.modifiers.modified() => this.close(window, cx),
                    "c" if alt_only => this.toggle_option(Opt::Case, window, cx),
                    "w" if alt_only => this.toggle_option(Opt::Word, window, cx),
                    "r" if alt_only => this.toggle_option(Opt::Regex, window, cx),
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
                            .announced(count.clone())
                            .one_line()
                            .flex_shrink_0()
                            .w(px(86.))
                            .px_1()
                            .text_xs()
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
