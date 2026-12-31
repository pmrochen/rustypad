//! The Settings page: the list of pages on the left, one page of cards on the right. Every card is
//! one setting: icon, title, a line that says what it does, and its control (a switch, a list,
//! buttons). The options rustypad shares with rustyfiles look and read the same as there. The search
//! box finds settings on every page and shows them with their controls. It opens in a pop-up over the
//! window, which is dimmed as under the Print dialog (`AS_POPUP`), or as a tab as in rustyfiles.

use std::collections::HashSet;

use gpui_kit::assets::IconName as L;
use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::base::LogicalStyledExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu, PopupMenuItem};
use gpui_kit::component::notification::NotificationType;
use gpui_kit::component::{Icon, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rp_core::autosave::AutoSaveMode;
use rp_core::calc::PowerRules;
use rp_core::encoding::{Eol, TextEncoding};
use rp_core::formats::{DateFormat, SizeFormat};
use rp_core::settings::{
    AnimPref, BackdropPref, LINE_SPACING_DEFAULT, LINE_SPACING_MAX, LINE_SPACING_MIN, LINE_SPACING_NOTEPAD, LineNumberHighlight,
    MenuMaterial, MinimapClick, OpenFilesIn, Settings, StartupPref, ThemePref, WebSearch,
};

use crate::question::Answer;
use crate::settings as cfg;
use crate::t;
use crate::theme::{self, Palette};

// ---------------------------------------------------------------- screen readers

// A setting's words are drawn beside its control, but screen readers know a control only by its
// own name. So each control takes its setting's title as its name and the setting's line as its
// description: `card!` (and the other macros) make the control inside `named`, which the control
// builders (`switch`, `select_field`, `number`, `button`, `words`) read with `setting`.

thread_local! {
    /// The title and the description of the setting whose control is being made.
    static SETTING: std::cell::RefCell<(Option<SharedString>, Option<SharedString>)> = const { std::cell::RefCell::new((None, None)) };
    /// The scroll position of the page whose controls are being made (`in_page`).
    static PAGE: std::cell::RefCell<Option<ScrollHandle>> = const { std::cell::RefCell::new(None) };
}

/// Makes the controls of a page (`make`), which Tab then scrolls into sight there. (Settings can be open over
/// the Home page, each with its own.)
pub fn in_page<T>(scroll: &ScrollHandle, make: impl FnOnce() -> T) -> T {
    let before = PAGE.replace(Some(scroll.clone()));
    let made = make();
    PAGE.set(before);
    made
}

fn page_scroll() -> Option<ScrollHandle> {
    PAGE.with_borrow(|s| s.clone())
}

/// Makes a setting's control (`make`), whose parts screen readers then call `title`.
pub fn named<T>(title: &str, desc: Option<&str>, make: impl FnOnce() -> T) -> T {
    let words = (Some(SharedString::from(title.to_string())), desc.map(|d| SharedString::from(d.to_string())));
    let before = SETTING.replace(words);
    let made = make();
    SETTING.set(before);
    made
}

/// The setting whose control is being made (see `named`).
fn setting() -> (Option<SharedString>, Option<SharedString>) {
    SETTING.with_borrow(|s| s.clone())
}

/// A card (see `card`), whose control screen readers call by the card's title.
macro_rules! card {
    ($p:expr, $icon:expr, $title:expr, $desc:expr, $control:expr $(,)?) => {{
        let (title, desc) = ($title, $desc);
        card($p, $icon, title, desc, named(title, desc, || $control))
    }};
}

/// A card with notes (see `card_with_notes`); screen readers hear the notes after its line.
macro_rules! card_with_notes {
    ($p:expr, $icon:expr, $title:expr, $desc:expr, $control:expr, $notes:expr $(,)?) => {{
        let (title, desc, notes): (&str, Option<&str>, Vec<String>) = ($title, $desc, $notes);
        let heard = desc.into_iter().map(str::to_string).chain(notes.iter().cloned()).collect::<Vec<_>>().join(" ");
        let control = named(title, (!heard.is_empty()).then_some(heard.as_str()), || $control);
        card_with_notes($p, $icon, title, desc, control, notes)
    }};
}

/// A card that opens (see `expander`); its control is named like a card's.
macro_rules! expander {
    ($key:expr, $p:expr, $icon:expr, $title:expr, $desc:expr, $control:expr, $children:expr, $cx:expr $(,)?) => {{
        let (title, desc) = ($title, $desc);
        let control = named(title, desc, || $control);
        expander($key, $p, $icon, title, desc, control, $children, $cx)
    }};
}

/// A row inside an expander (see `SubRow`), its control named like a card's.
macro_rules! sub_row {
    ($title:expr, $desc:expr, $control:expr $(,)?) => {{
        let (title, desc): (&str, Option<&str>) = ($title, $desc);
        SubRow { title: title.to_string(), desc: desc.map(str::to_string), icon: None, control: named(title, desc, || $control) }
    }};
}

/// A setting's words for screen readers where it has no control to carry them (an invisible node;
/// a label's words are its value).
fn words(id: impl Into<ElementId>) -> Stateful<Div> {
    let (title, desc) = setting();
    div().id(id).role(Role::Label).when_some(title, |d, t| d.aria_value(t)).when_some(desc, |d, t| d.aria_description(t))
}

/// Gives an element the setting's title as its name and its line as its description.
fn name_it(el: Stateful<Div>) -> Stateful<Div> {
    let (title, desc) = setting();
    el.when_some(title, |d, t| d.aria_label(t)).when_some(desc, |d, t| d.aria_description(t))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    General,
    Appearance,
    Editor,
    Files,
    Evaluator,
    Actions,
    Advanced,
    About,
    Help,
}

const PAGES: &[(Page, L, &str, &str)] = &[
    (Page::General, L::Settings, "General", "general"),
    (Page::Appearance, L::Palette, "Appearance", "appearance"),
    (Page::Editor, L::SquarePen, "Editor", "editor"),
    (Page::Files, L::Save, "Files and saving", "files"),
    (Page::Evaluator, L::Calculator, "Expression evaluator", "evaluator"),
    (Page::Actions, L::Keyboard, "Actions", "actions"),
    (Page::Advanced, L::Wrench, "Advanced", "advanced"),
    (Page::About, L::Info, "About", "about"),
    (Page::Help, L::Lightbulb, "Help and tips", "help"),
];

/// The pages there are here: the expression evaluator needs a shortcut that works in every app.
fn pages() -> impl Iterator<Item = &'static (Page, L, &'static str, &'static str)> {
    PAGES.iter().filter(|p| p.0 != Page::Evaluator || rp_win::hotkey::available())
}

/// The expression evaluator's shortcut, while it waits for its new keys as a command does (`Ui::capturing`).
const EVALUATOR_KEYS: &str = "evaluator-shortcut";

/// Settings opens in a pop-up over the dimmed window, with a close button in its corner. `false`
/// brings back the earlier look: Settings as a tab beside the documents, as in rustyfiles.
pub const AS_POPUP: bool = true;
/// How much the window under the pop-up is dimmed (the Print dialog's veil, rustyfiles' value).
const POPUP_VEIL: f32 = 0.35;
/// Room around the pop-up inside the window (as around the Print dialog).
const POPUP_OUTER: f32 = 24.;
const POPUP_MAX_W: f32 = 1240.;
/// The pop-up's room between its edge and the list of pages (the Print dialog's 20 px beside its
/// options; the tab keeps 12 px). The list is as much wider, so its entries keep their width.
const POPUP_NAV_EDGE: f32 = 20.;
const NAV_PAD: f32 = 12.;

const NAV_W: f32 = 232.0;
const NAV_STRIP_W: f32 = 60.0;
/// Below this pane width the list of pages becomes a strip of icons.
const NAV_STRIP_BELOW: f32 = 760.0;
/// The narrowest a setting's words are drawn; below it the control wraps under them.
const WORDS_MIN: f32 = 120.0;

/// rustyfiles' accent presets.
const ACCENT_CHOICES: [u32; 9] = [0x0078D4, 0x8764B8, 0xE3008C, 0xE81123, 0xF7630C, 0xFFB900, 0x107C10, 0x00B7C3, 0x69797E];

struct Ui {
    open: HashSet<&'static str>,
    search: Option<Entity<InputState>>,
    /// The command waiting for its new keys (Actions page).
    capturing: Option<&'static str>,
    keys_focus: Option<FocusHandle>,
    /// What had the keyboard before it, to give it back once the keys are typed.
    before_keys: Option<FocusHandle>,
    /// The control last scrolled into sight because Tab came to it (`tab_stop`).
    revealed: Option<FocusHandle>,
}
impl Global for Ui {}

fn ui(cx: &mut App) -> &mut Ui {
    if !cx.has_global::<Ui>() {
        cx.set_global(Ui { open: HashSet::new(), search: None, capturing: None, keys_focus: None, before_keys: None, revealed: None });
    }
    cx.global_mut::<Ui>()
}

fn current_page(cx: &App) -> Page {
    let key = cfg::get(cx).settings_page.clone();
    pages().find(|p| p.3 == key).map_or(Page::General, |p| p.0)
}

fn open_page(page: Page, cx: &mut App) {
    let key = PAGES.iter().find(|p| p.0 == page).map_or("general", |p| p.3);
    cfg::update_quiet(cx, |s| s.settings_page = key.to_string());
}

// ---------------------------------------------------------------- rows

/// One entry of a page: a card or a section heading, with the words a search looks at.
pub struct Row {
    title: String,
    desc: Option<String>,
    el: AnyElement,
    section: bool,
}

fn section(p: &Palette, title: &str) -> Row {
    Row {
        title: title.to_string(),
        desc: None,
        el: div()
            .id(SharedString::from(format!("section-{title}")))
            .role(Role::Heading)
            .aria_level(2)
            .aria_label(title.to_string())
            .pt_5()
            .pb_1()
            .text_sm()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.text)
            .child(title.to_string())
            .into_any_element(),
        section: true,
    }
}

fn beside(control: AnyElement) -> Div {
    let d = h_flex().flex_shrink_0().max_w_full();
    if crate::i18n::rtl() { d.mr_auto() } else { d.ml_auto() }.child(control)
}

fn card_body(p: &Palette, icon: L, title: &str, desc: Option<&str>, control: Option<AnyElement>) -> Div {
    let rtl = crate::i18n::rtl();
    crate::i18n::row()
        .min_h(px(64.))
        .px_4()
        .py_3()
        .gap_x_4()
        .gap_y_2()
        .items_center()
        .flex_wrap()
        .child(
            crate::i18n::row()
                .flex_1()
                .min_w(px(WORDS_MIN + 34.))
                .gap_4()
                .items_center()
                .child(Icon::new(icon).size(px(18.)).flex_shrink_0().text_color(p.text))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .when(rtl, |d| d.items_end())
                        .child(div().text_sm().child(title.to_string()))
                        .children(desc.map(|d| div().text_xs().text_color(p.text_secondary).child(d.to_string()))),
                ),
        )
        .children(control.map(beside))
}

fn shell(p: &Palette) -> Div {
    v_flex().w_full().rounded(theme::RADIUS).bg(p.hover).border_1().border_color(p.border)
}

fn card(p: &Palette, icon: L, title: &str, desc: Option<&str>, control: AnyElement) -> Row {
    Row {
        title: title.to_string(),
        desc: desc.map(str::to_string),
        el: shell(p).child(card_body(p, icon, title, desc, Some(control))).into_any_element(),
        section: false,
    }
}

/// A card with notes under it (in the secondary colour).
fn card_with_notes(p: &Palette, icon: L, title: &str, desc: Option<&str>, control: AnyElement, notes: Vec<String>) -> Row {
    Row {
        title: title.to_string(),
        desc: desc.map(str::to_string),
        el: shell(p)
            .child(card_body(p, icon, title, desc, Some(control)))
            .children(notes.into_iter().map(|n| div().pl(px(56.)).pr_4().pb_3().text_xs().text_color(p.text_secondary).child(n)))
            .into_any_element(),
        section: false,
    }
}

#[allow(clippy::too_many_arguments)]
/// A card that opens to show child settings (its state kept per `key`).
/// A row inside an expander: words, an optional description and icon, and its control.
struct SubRow {
    title: String,
    desc: Option<String>,
    icon: Option<L>,
    control: AnyElement,
}

impl From<(String, Option<String>, AnyElement)> for SubRow {
    fn from((title, desc, control): (String, Option<String>, AnyElement)) -> Self {
        Self { title, desc, icon: None, control }
    }
}

#[allow(clippy::too_many_arguments)]
fn expander<C: Into<SubRow>>(
    key: &'static str,
    p: &Palette,
    icon: L,
    title: &str,
    desc: Option<&str>,
    control: Option<AnyElement>,
    children: Vec<C>,
    cx: &mut App,
) -> Row {
    let children: Vec<SubRow> = children.into_iter().map(Into::into).collect();
    let open = ui(cx).open.contains(key);
    let chevron = div()
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::RADIUS_SM)
        .child(Icon::new(if open { L::ChevronUp } else { L::ChevronDown }).size(px(14.)));
    let control = control.map(|c| div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(c));
    let header = h_flex().gap_2().items_center().children(control).child(chevron).into_any_element();
    let mut words = String::new();
    for SubRow { title: t, desc: d, .. } in &children {
        words.push_str(t);
        words.push(' ');
        if let Some(d) = d {
            words.push_str(d);
        }
    }
    let flip = move |window: &mut Window, cx: &mut App| {
        let u = ui(cx);
        if !u.open.remove(key) {
            u.open.insert(key);
        }
        window.refresh();
    };
    // (for screen readers a button that shows the rows under it)
    let id = SharedString::from(format!("exp-{key}"));
    let body = div()
        .id(id.clone())
        .role(Role::Button)
        .aria_label(title.to_string())
        .when_some(desc, |d, desc| d.aria_description(desc.to_string()))
        .aria_expanded(open)
        .on_a11y_action(AccessibleAction::Expand, move |_, window, cx| {
            if !open {
                flip(window, cx)
            }
        })
        .on_a11y_action(AccessibleAction::Collapse, move |_, window, cx| {
            if open {
                flip(window, cx)
            }
        })
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| flip(window, cx))
        .rounded(theme::RADIUS)
        .cursor_pointer()
        .hover(|s| s.bg(p.pressed))
        .on_click(move |_, window, cx| flip(window, cx))
        .child(card_body(p, icon, title, desc, Some(header)));
    let pp = *p;
    let el = shell(p)
        .child(stop(id, p, Frame::Inside(theme::RADIUS), body))
        .when(open, |d| {
            d.child(div().h(px(1.)).bg(pp.divider))
                .child(v_flex().py_1().children(children.into_iter().map(|r| sub(&pp, r.icon, &r.title, r.desc.as_deref(), r.control))))
        })
        .into_any_element();
    Row { title: title.to_string(), desc: Some(format!("{} {words}", desc.unwrap_or(""))), el, section: false }
}

fn sub(p: &Palette, icon: Option<L>, title: &str, desc: Option<&str>, control: AnyElement) -> AnyElement {
    let rtl = crate::i18n::rtl();
    // (with an icon, as rustyfiles lists its toolbar buttons: the icon stands where the words would start)
    let inset = if icon.is_some() { px(30.) } else { px(56.) };
    crate::i18n::row()
        .min_h(px(48.))
        .when(!rtl, |d| d.pl(inset).pr_4())
        .when(rtl, |d| d.pr(inset).pl_4())
        .py_2()
        .gap_x_4()
        .gap_y_2()
        .items_center()
        .flex_wrap()
        .children(icon.map(|i| div().w(px(16.)).flex_shrink_0().child(Icon::new(i).size(px(16.)).text_color(p.text_secondary))))
        .child(
            v_flex()
                .flex_1()
                .min_w(px(WORDS_MIN))
                .child(div().text_sm().child(title.to_string()))
                .children(desc.map(|d| div().text_xs().text_color(p.text_secondary).child(d.to_string()))),
        )
        .child(beside(control))
        .into_any_element()
}

fn link_row(p: &Palette, id: &'static str, icon: L, title: &str, desc: Option<&str>, run: impl Fn(&mut Window, &mut App) + 'static) -> Row {
    let run = std::rc::Rc::new(run);
    Row {
        title: title.to_string(),
        desc: desc.map(str::to_string),
        el: stop(
            id,
            p,
            Frame::Inside(theme::RADIUS),
            shell(p)
                .id(id)
                .role(Role::Link)
                .aria_label(title.to_string())
                .when_some(desc, |d, desc| d.aria_description(desc.to_string()))
                .on_a11y_action(AccessibleAction::Click, {
                    let run = run.clone();
                    move |_, window, cx| run(window, cx)
                })
                .cursor_pointer()
                .hover(|s| s.bg(p.pressed))
                .on_click(move |_, window, cx| run(window, cx))
                .child(card_body(
                    p,
                    icon,
                    title,
                    desc,
                    Some(Icon::new(L::SquareArrowOutUpRight).size(px(14.)).text_color(p.text_secondary).into_any_element()),
                )),
        ),
        section: false,
    }
}

// ---------------------------------------------------------------- controls

/// Room left above and below a control that Tab scrolls into sight: above it for its group's heading, below it for
/// the rest of its card.
const REVEAL_ABOVE: f32 = 48.0;
const REVEAL_BELOW: f32 = 40.0;

/// The keyboard's handle of the control `id`, a stop for Tab.
fn stop_focus(id: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> FocusHandle {
    window.use_keyed_state(id, cx, |_, cx| cx.focus_handle().tab_index(0).tab_stop(true)).read(cx).clone()
}

/// Makes a control drawn here a stop for Tab: Enter and Space press it (GPUI's own, for its click), a
/// frame shows that it has the keyboard, and one out of sight is scrolled into it. gpui-kit's controls
/// show it themselves, but its scrolling knows only its own scrolled areas.
fn tab_stop(el: Stateful<Div>, focus: &FocusHandle, p: &Palette, scroll: Option<&ScrollHandle>, window: &Window) -> Stateful<Div> {
    framed_stop(el, focus, Frame::Inside(theme::RADIUS_SM), p, scroll, window)
}

/// Where the frame of a control that has the keyboard is drawn, and how round it is.
#[derive(Clone, Copy)]
pub enum Frame {
    /// On the control's edge: buttons, rows and cards.
    Inside(Pixels),
    /// Around it, for what has an edge or a filling of its own in the accent colour (a switch that is on).
    Around(Pixels),
    /// None, and no stop for Tab: it only holds the keyboard for the control it stands in for.
    Hidden,
}

fn framed_stop(
    el: Stateful<Div>,
    focus: &FocusHandle,
    frame: Frame,
    p: &Palette,
    scroll: Option<&ScrollHandle>,
    window: &Window,
) -> Stateful<Div> {
    let marked = focus.is_focused(window) && window.last_input_was_keyboard();
    let line = match frame {
        Frame::Inside(radius) => div().inset_0().rounded(radius),
        Frame::Around(radius) => div().inset(px(-5.)).rounded(radius),
        Frame::Hidden => return el.track_focus(&focus.clone().tab_stop(false)),
    };
    el.relative()
        .track_focus(focus)
        .when(marked, |d| d.child(line.absolute().border_2().border_color(p.accent)))
        .when_some(scroll.filter(|_| marked), |d, scroll| d.child(reveal_once(focus, scroll)))
}

/// Lets a control be scrolled into sight again when the keyboard comes back to it. For each page as it is drawn.
pub fn forget_revealed(window: &Window, cx: &mut App) {
    if ui(cx).revealed.as_ref().is_some_and(|f| !f.is_focused(window)) {
        ui(cx).revealed = None;
    }
}

/// Scrolls the control it fills into sight, once each time Tab comes to it (`focus`).
fn reveal_once(focus: &FocusHandle, scroll: &ScrollHandle) -> impl IntoElement {
    let (focus, scroll) = (focus.clone(), scroll.clone());
    canvas(
        move |bounds, window, cx| {
            if ui(cx).revealed.as_ref() != Some(&focus) {
                ui(cx).revealed = Some(focus);
                window.defer(cx, move |window, _| reveal(&scroll, bounds, window));
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// A control that is a stop for Tab (`tab_stop`) and makes its keyboard handle itself, as the pages' builders
/// have no window at hand. `key` names the handle: a control drawn in the place of another under the
/// same key takes the keyboard over from it.
#[derive(IntoElement)]
struct Stop {
    key: ElementId,
    el: Stateful<Div>,
    frame: Frame,
    p: Palette,
    scroll: Option<ScrollHandle>,
}

pub fn stop(key: impl Into<ElementId>, p: &Palette, frame: Frame, el: Stateful<Div>) -> AnyElement {
    Stop { key: key.into(), el, frame, p: *p, scroll: page_scroll() }.into_any_element()
}

impl RenderOnce for Stop {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = stop_focus(self.key, window, cx);
        framed_stop(self.el, &focus, self.frame, &self.p, self.scroll.as_ref(), window)
    }
}

/// Scrolls the page just as far as `bounds` needs to be seen.
fn reveal(scroll: &ScrollHandle, bounds: Bounds<Pixels>, window: &mut Window) {
    let page = scroll.bounds();
    let above = page.top() + px(REVEAL_ABOVE) - bounds.top();
    let below = bounds.bottom() + px(REVEAL_BELOW) - page.bottom();
    let by = if above > px(0.) {
        above
    } else if below > px(0.) {
        -below
    } else {
        return;
    };
    scroll_by(scroll, by, window);
}

/// Moves the page's content down by `by`, as far as it goes.
fn scroll_by(scroll: &ScrollHandle, by: Pixels, window: &mut Window) {
    let mut offset = scroll.offset();
    offset.y = (offset.y + by).clamp(-scroll.max_offset().y, px(0.));
    scroll.set_offset(offset);
    window.refresh();
}

/// Page Up and Page Down for a page of settings, wherever on it the keyboard is.
pub fn page_keys(scroll: &ScrollHandle) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
    let scroll = scroll.clone();
    move |ev, window, cx| {
        let page = scroll.bounds().size.height * 0.9;
        let by = match ev.keystroke.key.as_str() {
            "pageup" => page,
            "pagedown" => -page,
            _ => return,
        };
        if !ev.keystroke.modifiers.modified() {
            cx.stop_propagation();
            scroll_by(&scroll, by, window);
        }
    }
}

/// A Windows 11 switch as it is drawn (the Print dialog has one too).
pub fn switch_track(p: &Palette, on: bool) -> Div {
    let knob = if on { p.accent_text } else { p.text_secondary };
    h_flex()
        .w(px(40.))
        .h(px(20.))
        .flex_shrink_0()
        .px(px(3.))
        .items_center()
        .rounded_full()
        .border_1()
        .when(on, |d| d.bg(p.accent).border_color(p.accent).justify_end())
        .when(!on, |d| d.border_color(p.text_secondary).hover(|s| s.bg(p.hover)))
        .child(div().size(px(12.)).rounded_full().bg(knob))
}

/// A Windows 11 switch with its state word ("On"/"Off") on the left.
fn switch(id: impl Into<ElementId>, p: &Palette, on: bool, toggle: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    let id = id.into();
    let toggle = std::rc::Rc::new(toggle);
    let a11y_toggle = toggle.clone();
    let track = name_it(switch_track(p, on).id(id.clone()).role(Role::Switch))
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| a11y_toggle(window, cx))
        .cursor_pointer()
        .on_click(move |_, window, cx| toggle(window, cx));
    h_flex()
        .gap_3()
        .items_center()
        .child(div().text_sm().text_color(p.text_secondary).child(if on { t!("On") } else { t!("Off") }))
        .child(stop(id, p, Frame::Around(px(15.)), track))
        .into_any_element()
}

/// A switch bound to a boolean setting.
pub fn sw(id: &'static str, p: &Palette, on: bool, set: fn(&mut Settings, bool)) -> AnyElement {
    switch(id, p, on, move |_, cx| cfg::update(cx, |s| set(s, !on)))
}

/// A switch that cannot be changed now: drawn dimmed, without a hover or a click, and disabled for
/// screen readers (named by its card, as `switch`).
fn switch_disabled(id: impl Into<ElementId>, p: &Palette, on: bool) -> AnyElement {
    let knob = if on { p.accent_text } else { p.text_tertiary };
    let track = name_it(h_flex().id(id.into()).role(Role::Switch))
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .a11y_synthetic_children(|b| b.parent_node().set_disabled())
        .w(px(40.))
        .h(px(20.))
        .px(px(3.))
        .items_center()
        .rounded_full()
        .border_1()
        .border_color(p.text_tertiary)
        .when(on, |d| d.bg(p.text_tertiary).justify_end())
        .child(div().size(px(12.)).rounded_full().bg(knob));
    h_flex()
        .gap_3()
        .items_center()
        .opacity(0.6)
        .child(div().text_sm().text_color(p.text_tertiary).child(if on { t!("On") } else { t!("Off") }))
        .child(track)
        .into_any_element()
}

/// A field showing the current value; clicking opens the choices.
fn dropdown<T: Copy + PartialEq + 'static>(
    id: &'static str,
    p: &Palette,
    current: T,
    options: Vec<(T, String)>,
    set: fn(&mut Settings, T),
) -> AnyElement {
    let label = options.iter().find(|(v, _)| *v == current).map(|(_, l)| l.clone()).unwrap_or_default();
    select_field(id, p, label, move |menu| {
        let mut menu = menu;
        for (v, l) in options.iter().cloned() {
            menu = menu.item(PopupMenuItem::new(l).checked(v == current).on_click(move |_, _, cx| cfg::update(cx, |s| set(s, v))));
        }
        menu
    })
}

fn select_field(id: &'static str, p: &Palette, label: String, build: impl Fn(PopupMenu) -> PopupMenu + 'static) -> AnyElement {
    select_field_from(180., id, p, label, build)
}

/// A field at least `min_w` wide (inside its padding).
fn select_field_from(
    min_w: f32,
    id: &'static str,
    p: &Palette,
    label: String,
    build: impl Fn(PopupMenu) -> PopupMenu + 'static,
) -> AnyElement {
    let field = Button::new(id)
        .role(None::<Role>)
        .ghost()
        .child(
            h_flex()
                .min_w(px(min_w))
                .max_w(px(320.))
                .h(px(30.))
                .gap_2()
                .items_center()
                .text_sm()
                // (the button's own is too low for Segoe UI: the label, cut at its edges, lost the tails of g and y)
                .line_height(px(20.))
                .text_color(p.text)
                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(label.clone()))
                .child(Icon::new(L::ChevronsUpDown).size(px(14.)).text_color(p.text_secondary)),
        )
        .px_3()
        .rounded(theme::RADIUS_SM)
        .bg(p.hover)
        .border_1()
        .border_color(p.border);
    // For screen readers a combo box: the setting, its value, its line. Opening it (Expand)
    // presses the button inside where it is drawn. (It says closed: the list that opens takes
    // the focus, and closes when it gives it back.)
    let shown = label.clone();
    let at = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
    let seen = at.clone();
    let el = name_it(div().id(SharedString::from(format!("{id}-field"))).role(Role::ComboBox))
        .aria_value(shown)
        .aria_expanded(false)
        .on_a11y_action(AccessibleAction::Expand, move |_, window, cx| press(at.get(), window, cx))
        .relative()
        .child(canvas(move |bounds, _, _| seen.set(bounds), |_, _, _, _| {}).absolute().top_0().left_0().size_full());
    Field { id, el, button: field, build: Box::new(build), scroll: page_scroll() }.into_any_element()
}

/// A list's field with its button, which shows itself that it has the keyboard but does not scroll into sight.
#[derive(IntoElement)]
struct Field {
    id: &'static str,
    el: Stateful<Div>,
    button: Button,
    build: Box<dyn Fn(PopupMenu) -> PopupMenu>,
    scroll: Option<ScrollHandle>,
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, el, button, build, scroll } = self;
        let focus = stop_focus(id, window, cx);
        let scroll = scroll.filter(|_| focus.is_focused(window) && window.last_input_was_keyboard());
        // (the button has no node of its own for screen readers, so the field says that it has the keyboard; as
        // one stop for Tab, not two)
        el.track_focus(&focus.clone().tab_stop(false))
            .child(button.track_focus(&focus).dropdown_menu(move |menu, _, _| build(menu.scrollable(true).max_h(px(420.)))))
            .when_some(scroll, |d, scroll| d.child(reveal_once(&focus, &scroll)))
    }
}

/// A click in the middle of `bounds`, as the mouse makes it (and as GPUI answers a screen
/// reader's Click on an element that has no handler of its own for it).
fn press(bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let position = bounds.center();
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false }), cx);
    window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: 1 }), cx);
}

pub fn button(id: &'static str, p: &Palette, label: impl Into<SharedString>, run: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    stop(id, p, Frame::Inside(theme::RADIUS_SM), button_drawn(id, p, label, run))
}

/// A button without its place in Tab's order.
fn button_drawn(
    id: impl Into<ElementId>,
    p: &Palette,
    label: impl Into<SharedString>,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let label = label.into();
    let run = std::rc::Rc::new(run);
    let a11y_run = run.clone();
    // (its own words are its name; the setting's line describes it)
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .when_some(setting().1, |d, desc| d.aria_description(desc))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| a11y_run(window, cx))
        .h(px(32.))
        .px_4()
        .flex()
        .items_center()
        .rounded(theme::RADIUS_SM)
        .bg(p.hover)
        .border_1()
        .border_color(p.border)
        .text_sm()
        .cursor_pointer()
        .hover(|s| s.bg(p.pressed))
        .active(|s| s.opacity(0.8))
        .child(label)
        .on_click(move |_, window, cx| run(window, cx))
}

#[allow(clippy::too_many_arguments)]
fn number(
    id: &'static str,
    p: &Palette,
    value: u32,
    step: u32,
    min: u32,
    max: u32,
    suffix: &'static str,
    set: fn(&mut Settings, u32),
) -> AnyElement {
    let b = |id2: &'static str, label: &'static str, v: u32| {
        div()
            .id(id2)
            .size(px(30.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme::RADIUS_SM)
            .bg(p.hover)
            .border_1()
            .border_color(p.border)
            .cursor_pointer()
            .hover(|s| s.bg(p.pressed))
            .child(label)
            .on_click(move |_, _, cx| cfg::update(cx, |s| set(s, v)))
    };
    // for screen readers a spin button with the value; the − and + it is drawn with are not in its tree
    let (down, up) = (value.saturating_sub(step).max(min), (value + step).min(max));
    let field = name_it(h_flex().id(id).role(Role::SpinButton))
        .aria_numeric_value(f64::from(value))
        .aria_min_numeric_value(f64::from(min))
        .aria_max_numeric_value(f64::from(max))
        .aria_numeric_value_step(f64::from(step))
        .aria_value(format!("{value}{suffix}"))
        .on_a11y_action(AccessibleAction::Decrement, move |_, _, cx| cfg::update(cx, |s| set(s, down)))
        .on_a11y_action(AccessibleAction::Increment, move |_, _, cx| cfg::update(cx, |s| set(s, up)))
        .on_a11y_action(AccessibleAction::SetValue, move |data, _, cx| {
            if let Some(v) = crate::workspace::a11y_number(data, f64::from(min), f64::from(max)) {
                cfg::update(cx, |s| set(s, v as u32))
            }
        })
        // the keyboard is on the number, not on each of its buttons (which stand left and right in every language)
        .on_key_down(move |ev, _, cx| {
            let v = match ev.keystroke.key.as_str() {
                "up" | "right" | "+" | "=" => up,
                "down" | "left" | "-" => down,
                _ => return,
            };
            // (+ needs Shift on most keyboards)
            let held = ev.keystroke.modifiers;
            if !held.control && !held.alt && !held.platform {
                cx.stop_propagation();
                cfg::update(cx, |s| set(s, v));
            }
        })
        .gap_2()
        .items_center()
        .child(b(id_minus(id), "−", down))
        .child(div().min_w(px(64.)).text_center().text_sm().child(format!("{value}{suffix}")))
        .child(b(id_plus(id), "+", up));
    stop(id, p, Frame::Around(theme::RADIUS), field)
}

fn id_minus(id: &'static str) -> &'static str {
    Box::leak(format!("{id}-minus").into_boxed_str())
}

fn id_plus(id: &'static str) -> &'static str {
    Box::leak(format!("{id}-plus").into_boxed_str())
}

// ---------------------------------------------------------------- pages

fn general(p: &Palette, s: &Settings, _cx: &mut App) -> Vec<Row> {
    let mut langs = vec![("system".to_string(), t!("Use system setting").to_string())];
    langs.extend(crate::i18n::languages().into_iter().map(|(c, n)| (c.to_string(), n.to_string())));
    let current = s.language.clone();
    let lang_label = langs.iter().find(|(c, _)| *c == current).map(|(_, n)| n.clone()).unwrap_or_default();
    let lang_field = named(t!("Language"), None, || {
        select_field("lang", p, lang_label, move |mut menu| {
            for (code, name) in langs.iter().cloned() {
                let on = code == current;
                menu = menu
                    .item(PopupMenuItem::new(name).checked(on).on_click(move |_, _, cx| cfg::update(cx, |s| s.language = code.clone())));
            }
            menu
        })
    });
    vec![
        card!(p, L::Languages, t!("Language"), None, lang_field),
        // (rustyfiles' two, there on its page Language and region)
        card!(
            p,
            L::CalendarClock,
            t!("Date format"),
            Some(if cfg!(windows) {
                t!(
                    "Application: recent times as \"5 min ago\", older ones in Windows' format; System: always Windows' date and time format; Universal: 2026-11-05 13:45"
                )
            } else {
                t!(
                    "Application: recent times as \"5 min ago\", older ones in the system's format; System: always the system's date and time format; Universal: 2026-11-05 13:45"
                )
            }),
            dropdown(
                "date-format",
                p,
                s.date_format,
                vec![
                    (DateFormat::Application, t!("Application").into()),
                    (DateFormat::System, t!("System").into()),
                    (DateFormat::Universal, t!("Universal").into()),
                ],
                |s, v| s.date_format = v,
            ),
        ),
        card!(
            p,
            L::HardDrive,
            t!("Size format"),
            None,
            dropdown(
                "size-format",
                p,
                s.size_format,
                vec![
                    (SizeFormat::Binary, t!("Binary (1 KB = 1024 bytes)").into()),
                    (SizeFormat::Iec, t!("Binary, IEC names (1 KiB = 1024 bytes)").into()),
                    (SizeFormat::Decimal, t!("Decimal (1 KB = 1000 bytes)").into()),
                ],
                |s, v| s.size_format = v,
            ),
        ),
        card!(
            p,
            L::Power,
            t!("Startup settings"),
            Some(t!("What a start without files to open shows.")),
            dropdown(
                "startup",
                p,
                s.startup,
                vec![
                    (StartupPref::Continue, t!("Continue where you left off").into()),
                    (StartupPref::NewTab, t!("Open the Home page").into())
                ],
                |s, v| s.startup = v,
            ),
        ),
        card!(
            p,
            L::RotateCcw,
            t!("Recover unsaved changes"),
            Some(t!(
                "Unsaved text and untitled tabs are kept and come back after a restart, without asking at close. Off: closing asks to save."
            )),
            sw("recover", p, s.recover_unsaved, |s, v| s.recover_unsaved = v),
        ),
        card!(
            p,
            L::AppWindow,
            t!("Files opened from other programs"),
            Some(if cfg!(windows) {
                t!("Explorer, rustyfiles and the command line open files in the window you used last, or in a window of their own.")
            } else {
                t!("The file manager and the command line open files in the window you used last, or in a window of their own.")
            }),
            dropdown(
                "open-in",
                p,
                s.open_files_in,
                vec![(OpenFilesIn::NewTab, t!("In a new tab").into()), (OpenFilesIn::NewWindow, t!("In a new window").into())],
                |s, v| s.open_files_in = v,
            ),
        ),
        card!(
            p,
            L::SquarePlus,
            t!("Always switch to the newly opened tab"),
            None,
            sw("focus-tab", p, s.focus_new_tab, |s, v| s.focus_new_tab = v),
        ),
        card!(
            p,
            L::Clock,
            t!("Recent files"),
            Some(t!("How many files File > Recent remembers.")),
            number("recent-max", p, s.recent_files_max, 5, 0, 100, "", |s, v| s.recent_files_max = v),
        ),
        // (rustyfiles' Web search, with Perplexity in place of its Yandex)
        card!(
            p,
            L::Globe,
            t!("Web search"),
            None,
            dropdown("web-search", p, s.web_search, WebSearch::ALL.iter().map(|w| (*w, w.name().into())).collect(), |s, v| {
                s.web_search = v
            }),
        ),
    ]
}

/// rustyfiles' "Popup menu material" (without its HyperGlass): the menus' own background.
/// Independent of the window's Background material: Automatic is the system's flyout material
/// (Acrylic), as in rustyfiles. Every choice stays offered where there are no materials: each then
/// shows as its own solid colour (`theme::menu_bg`).
fn menu_material_card(p: &Palette, s: &Settings) -> Row {
    let notes = if !crate::ctx_menu::popup_menus() {
        // (menus drawn inside the window: elsewhere than Windows, or RUSTYPAD_POPUP_MENUS=0)
        vec![t!("Menus are drawn inside the window for now: each material shows as the solid color Windows uses for it when transparency effects are off.").to_string()]
    } else if !theme::materials_available() {
        vec![t!("Window materials need Windows 11 version 22H2 or later.").to_string()]
    } else {
        Vec::new()
    };
    card_with_notes!(
        p,
        L::Layers,
        t!("Popup menu material"),
        Some(t!("Sets the background of context menus and dropdown lists. Colors follow the selected theme.")),
        dropdown(
            "menu-material",
            p,
            s.menu_material,
            vec![
                (MenuMaterial::Automatic, t!("Automatic").into()),
                (MenuMaterial::Mica, "Mica".into()),
                (MenuMaterial::MicaAlt, "Mica Alt".into()),
                (MenuMaterial::Acrylic, t!("Acrylic").into()),
                (MenuMaterial::Solid, t!("Solid").into()),
            ],
            |s, v| s.menu_material = v,
        ),
        notes,
    )
}

fn backdrop_card(p: &Palette, s: &Settings) -> Row {
    let choices = if theme::materials_available() {
        vec![
            (BackdropPref::Mica, "Mica".into()),
            (BackdropPref::MicaAlt, "Mica Alt".into()),
            (BackdropPref::Acrylic, t!("Acrylic").into()),
            (BackdropPref::Solid, t!("Solid").into()),
        ]
    } else {
        vec![(BackdropPref::Solid, t!("Solid").into())]
    };
    let shown = if theme::materials_available() { s.backdrop } else { BackdropPref::Solid };
    let mut notes = Vec::new();
    if !theme::materials_available() {
        notes.push(t!("Window materials need Windows 11 version 22H2 or later.").to_string());
    }
    card_with_notes!(
        p,
        L::Layers,
        t!("Background material"),
        theme::materials_available().then(|| t!("Mica takes a tint from the desktop color; Mica Alt is more colorful.")),
        dropdown("backdrop", p, shown, choices, |s, v| s.backdrop = v),
        notes,
    )
}

fn accent_card(p: &Palette, s: &Settings) -> Row {
    let current = theme::parse_hex(&s.accent_color);
    let chip = |id: &'static str, label: &'static str, on: bool, p: &Palette| {
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .h(px(28.))
            .px_3()
            .flex()
            .items_center()
            .rounded(theme::RADIUS_SM)
            .border_1()
            .border_color(if on { p.accent } else { p.border })
            .bg(p.hover)
            .text_sm()
            .cursor_pointer()
            .hover(|d| d.bg(p.pressed))
            .child(label)
    };
    let title = t!("Accent color");
    let desc = if cfg!(windows) {
        t!("The color of buttons, the selection and highlights: Windows', one of the presets, or a color you write.")
    } else {
        t!("The color of buttons, the selection and highlights: the desktop's, one of the presets, or a color you write.")
    };
    let group = named(title, Some(desc), || name_it(h_flex().id("accent").role(Role::Group)));
    let chip_frame = Frame::Around(theme::RADIUS);
    let system = chip("accent-windows", if cfg!(windows) { t!("Windows' color") } else { t!("System color") }, current.is_none(), p)
        .on_click(|_, _, cx| cfg::update(cx, |s| s.accent_color.clear()));
    let mut row = group.flex_wrap().gap_2().items_center().justify_end().child(stop("accent-windows", p, chip_frame, system));
    for (i, c) in ACCENT_CHOICES.into_iter().enumerate() {
        let on = current == Some(c);
        let choice = div()
            .id(("accent-choice", i))
            // (a preset has no name of its own: screen readers say its color)
            .role(Role::Button)
            .aria_label(format!("#{c:06X}"))
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .size(px(24.))
            .rounded_full()
            .bg(rgb(c))
            .border_2()
            .border_color(if on { p.text } else { transparent_black() })
            .cursor_pointer()
            .on_click(move |_, _, cx| cfg::update(cx, move |s| s.accent_color = format!("#{c:06X}")));
        row = row.child(stop(("accent-choice", i), p, Frame::Around(px(17.)), choice));
    }
    let custom = current.is_some_and(|c| !ACCENT_CHOICES.contains(&c));
    let shown = s.accent_color.clone();
    let own = chip("accent-own", t!("My own color…"), custom, p).on_click(move |_, window, cx| own_color_dialog(shown.clone(), window, cx));
    row = row.child(stop("accent-own", p, chip_frame, own));
    card(p, L::Palette, title, Some(desc), row.into_any_element())
}

fn own_color_dialog(current: String, window: &mut Window, cx: &mut App) {
    let input = cx.new(|cx| InputState::new(window, cx).placeholder("#F7630C").default_value(current));
    let first = std::cell::Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if first.replace(false) {
            input.read(cx).focus_handle(cx).focus(window, cx);
        }
        let input2 = input.clone();
        dialog
            .title(t!("Accent color"))
            .bg(Palette::for_window(window, cx).card_bg)
            .text_start(cx)
            .w(px(380.))
            .child(
                v_flex()
                    .gap_2()
                    .pb(crate::workspace::DIALOG_RING_ROOM)
                    .child(div().text_sm().child(t!("Write the color as #RRGGBB, for example #F7630C.")))
                    .child(Input::new(&input)),
            )
            .footer(crate::workspace::dialog_footer(t!("Save")))
            .on_ok(move |_, _, cx| {
                let v = input2.read(cx).value().to_string();
                match theme::parse_hex(&v) {
                    Some(c) => {
                        cfg::update(cx, move |s| s.accent_color = format!("#{c:06X}"));
                        true
                    }
                    None => false,
                }
            })
    });
}

/// The list of themes (Quick setup has it too, in a narrower field).
pub fn theme_field(id: &'static str, min_w: f32, p: &Palette, s: &Settings) -> AnyElement {
    let themes = [
        (ThemePref::System, t!("Use system setting")),
        (ThemePref::Light, t!("Light")),
        (ThemePref::Dark, t!("Dark")),
        (ThemePref::Black, t!("Black (OLED)")),
    ];
    let current = s.theme;
    let label = themes.iter().find(|(v, _)| *v == current).map(|(_, l)| l.to_string()).unwrap_or_default();
    select_field_from(min_w, id, p, label, move |menu| {
        themes.iter().fold(menu, |menu, &(v, l)| {
            menu.item(PopupMenuItem::new(l).checked(v == current).on_click(move |_, _, cx| cfg::update(cx, |s| s.theme = v)))
        })
    })
}

/// Turns Compact menus on or off, for Appearance and Quick setup.
pub fn set_compact_menus(s: &mut Settings, on: bool) {
    s.compact_menus = on;
    // (the large buttons on top of the right-click menu go off with it: they are not made for the compact rows)
    if on {
        s.large_context_menu_buttons = false;
    }
}

fn appearance(p: &Palette, s: &Settings, cx: &mut App) -> Vec<Row> {
    let mut v = vec![card!(p, L::SunMoon, t!("Theme"), None, theme_field("theme", 180., p, s),), accent_card(p, s)];
    // window and menu materials are Windows' (Mica, Acrylic); elsewhere the window is solid
    if cfg!(windows) {
        v.splice(v.len() - 1..v.len() - 1, [backdrop_card(p, s), menu_material_card(p, s)]);
    }
    v.push(section(p, t!("Window")));
    v.push(card!(
        p,
        L::AppWindow,
        t!("Tabs as wide as their names"),
        Some(t!("When off, all tabs are equally wide. When on, each tab fits its name, from 72 to 220 pixels.")),
        sw("tabs-fit", p, s.tabs_fit_names, |s, v| s.tabs_fit_names = v),
    ));
    v.push(card!(
        p,
        L::Activity,
        t!("Animations"),
        Some(t!("Short transitions when tabs open and close. Never delays anything.")),
        dropdown(
            "anim",
            p,
            s.animations,
            vec![
                (AnimPref::System, if cfg!(windows) { t!("Follow Windows") } else { t!("Follow the system") }.into()),
                (AnimPref::On, t!("On").into()),
                (AnimPref::Off, t!("Off").into()),
            ],
            |s, v| s.animations = v,
        ),
    ));
    v.push(card!(
        p,
        L::Minimize2,
        t!("Compact tab strip"),
        Some(t!("The tab strip gets thinner. Icons and text stay the same size.")),
        sw("compact", p, s.compact_window, |s, v| s.compact_window = v),
    ));
    v.push(card!(
        p,
        L::Menu,
        t!("Menu bar"),
        Some(t!("File, Edit and View under the tabs, as in Notepad. When off, a menu button in the title bar opens them.")),
        sw("menu-bar", p, s.menu_bar, |s, v| s.menu_bar = v),
    ));
    // the buttons after the menus, each on or off (as rustyfiles' Toolbar buttons); they are on the
    // menu bar, so without it the switches keep their state and are grayed out
    let bar = s.menu_bar;
    let pp = *p;
    let buttons: Vec<SubRow> = rp_core::settings::TOOLBAR_BUTTONS
        .iter()
        .map(|&key| {
            let (icon, label) = match key {
                "cut" => (L::Scissors, t!("Cut")),
                "copy" => (L::Copy, t!("Copy")),
                "paste" => (L::ClipboardPaste, t!("Paste")),
                "undo" => (L::Undo2, t!("Undo")),
                _ => (L::Redo2, t!("Redo")),
            };
            let shown = !s.toolbar_hidden.iter().any(|h| h == key);
            let id = SharedString::from(format!("tb-{key}"));
            let control = named(label, None, || {
                if !bar {
                    return switch_disabled(id, &pp, shown);
                }
                switch(id, &pp, shown, move |_, cx| {
                    cfg::update(cx, |s| {
                        s.toolbar_hidden.retain(|h| h != key);
                        if shown {
                            s.toolbar_hidden.push(key.to_string());
                        }
                    })
                })
            });
            SubRow { title: label.to_string(), desc: None, icon: Some(icon), control }
        })
        .collect();
    let why = (!bar).then(|| t!("Not available while Menu bar is off."));
    v.push(expander!("toolbar-buttons", p, L::PanelTop, t!("Toolbar buttons"), why, None, buttons, cx));
    v.push(card!(
        p,
        L::Rows3,
        t!("Compact menus"),
        Some(t!(
            "The menu bar, its buttons and the menus get smaller, with less space around their items. Text and icons stay the same size."
        )),
        sw("compact-menus", p, s.compact_menus, set_compact_menus),
    ));
    // (off and grayed out while the menus are compact, which says why under the line)
    let compact = s.compact_menus;
    v.push(card_with_notes!(
        p,
        L::MouseRight,
        t!("Large icon buttons in the context menu"),
        Some(t!(
            "Each button at the top of the right-click menu shows its name under its icon, and Undo and Redo move to a row of their own."
        )),
        if compact {
            switch_disabled("large-menu-buttons", p, false)
        } else {
            sw("large-menu-buttons", p, s.large_context_menu_buttons, |s, v| s.large_context_menu_buttons = v)
        },
        if compact { vec![t!("Not available while Compact menus is on.").to_string()] } else { Vec::new() },
    ));
    v.push(card!(
        p,
        L::PanelBottom,
        t!("Status bar"),
        Some(t!("Position, characters, zoom, line ending, encoding and language.")),
        sw("status-bar", p, s.status_bar, |s, v| s.status_bar = v),
    ));
    v.push(card!(p, L::ChevronsUpDown, t!("Smooth scrolling"), None, sw("smooth", p, s.smooth_scroll, |s, v| s.smooth_scroll = v)));
    v
}

fn font_choices(window: &Window) -> Vec<String> {
    let mut names = window.text_system().all_font_names();
    names.retain(|n| !n.starts_with('.') && !n.starts_with('@'));
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

/// Line spacing in percent, and the buttons that put back rustypad's (150 %) or Notepad's (130 %).
fn line_spacing(p: &Palette, value: f32) -> AnyElement {
    let percent = |v: f32| (v * 100.).round() as u32;
    let (min, max) = (percent(LINE_SPACING_MIN), percent(LINE_SPACING_MAX));
    let reset = |id: &'static str, name: &str, to: f32| {
        let label = crate::i18n::tf("{name} default", &[("name", name)]);
        button(id, p, label, move |_, cx| cfg::update(cx, |s| s.line_spacing = to))
    };
    h_flex()
        .gap_2()
        .flex_wrap()
        .justify_end()
        .child(number("line-spacing", p, percent(value), 10, min, max, "%", |s, v| s.line_spacing = v as f32 / 100.))
        .child(reset("line-spacing-rustypad", "rustypad", LINE_SPACING_DEFAULT))
        .child(reset("line-spacing-notepad", "Notepad", LINE_SPACING_NOTEPAD))
        .into_any_element()
}

fn editor(p: &Palette, s: &Settings, window: &mut Window, cx: &mut App) -> Vec<Row> {
    let fonts = font_choices(window);
    let current = s.font_family.clone();
    // the default is a stack of fonts: shown as "Default" with the font it comes to here
    let default_label =
        crate::i18n::tf("Default ({font})", &[("font", &crate::theme::editor_font(window.text_system(), rp_core::settings::DEFAULT_FONT))]);
    let is_default = current == rp_core::settings::DEFAULT_FONT;
    let label = if is_default { default_label.clone() } else { current.clone() };
    let font_field = named(
        t!("Font"),
        Some(t!("By default the first installed of the usual monospace fonts, such as Cascadia Mono on Windows 11.")),
        || {
            select_field("font", p, label.clone(), move |mut menu| {
                menu = menu.item(
                    PopupMenuItem::new(default_label.clone())
                        .checked(is_default)
                        .on_click(|_, _, cx| cfg::update(cx, |s| s.font_family = rp_core::settings::DEFAULT_FONT.into())),
                );
                let mut list = fonts.clone();
                if !is_default && !list.contains(&current) {
                    list.insert(0, current.clone());
                }
                for name in list {
                    let on = name == current;
                    let n = name.clone();
                    menu = menu.item(
                        PopupMenuItem::new(name).checked(on).on_click(move |_, _, cx| cfg::update(cx, |s| s.font_family = n.clone())),
                    );
                }
                menu
            })
        },
    );
    let minimap_children = vec![
        sub_row!(
            t!("Only when the file needs a scrollbar"),
            Some(t!("Shows only while the document is longer than the window.")),
            sw("mm-scroll", p, s.minimap_only_with_scrollbar, |s, v| s.minimap_only_with_scrollbar = v),
        ),
        sub_row!(
            t!("Click on the minimap"),
            Some(t!("What a click (not a drag) does. Dragging the marked part always scrolls.")),
            dropdown(
                "mm-click",
                p,
                s.minimap_click,
                vec![
                    (MinimapClick::Line, t!("Jump to the clicked line").into()),
                    (MinimapClick::Proportional, t!("Jump to the same part of the file").into()),
                ],
                |s, v| s.minimap_click = v,
            ),
        ),
    ];
    let mut v = vec![
        section(p, t!("Text")),
        card!(
            p,
            L::Type,
            t!("Font"),
            Some(t!("By default the first installed of the usual monospace fonts, such as Cascadia Mono on Windows 11.")),
            font_field
        ),
        card!(
            p,
            L::ALargeSmall,
            t!("Font size"),
            None,
            number("font-size", p, s.font_size as u32, 1, 6, 72, " pt", |s, v| s.font_size = v as f32),
        ),
        card!(
            p,
            L::UnfoldVertical,
            t!("Line spacing"),
            Some(t!("The height of a line, in percent of the font size. Printing uses it too.")),
            line_spacing(p, s.line_spacing),
        ),
        card!(
            p,
            L::TextWrap,
            t!("Word wrap"),
            Some(t!("Long lines continue on the next row instead of scrolling sideways. Each tab can change it (Alt+Z).")),
            sw("wrap", p, s.word_wrap, |s, v| s.word_wrap = v),
        ),
        card!(
            p,
            L::Pilcrow,
            t!("Show whitespace"),
            Some(t!("Spaces and tabs are drawn as faint dots and arrows.")),
            sw("ws", p, s.show_whitespace, |s, v| s.show_whitespace = v),
        ),
        card!(
            p,
            L::WholeWord,
            t!("Word count"),
            Some(t!(
                "The status bar shows the number of words in the text and in the selection. Works on plain text and Markdown files only."
            )),
            sw("word-count", p, s.word_count, |s, v| s.word_count = v),
        ),
        section(p, t!("Code")),
        card!(
            p,
            L::Highlighter,
            t!("Syntax highlighting"),
            Some(t!("Colors keywords, strings, numbers and comments in over 150 languages, picked from the file's name or first line.")),
            sw("syntax", p, s.syntax_highlighting, |s, v| s.syntax_highlighting = v),
        ),
        card!(
            p,
            L::ListOrdered,
            t!("Line numbers"),
            Some(t!("A column of line numbers on the left. With word wrap, only the first row of a line is numbered.")),
            sw("ln", p, s.line_numbers, |s, v| s.line_numbers = v),
        ),
        card!(
            p,
            L::Bold,
            t!("Current line number"),
            Some(t!("Extra styling for the number of the line the cursor is on.")),
            dropdown(
                "ln-style",
                p,
                s.line_number_highlight,
                vec![
                    (LineNumberHighlight::None, t!("None").into()),
                    (LineNumberHighlight::Bold, t!("Bold").into()),
                    (LineNumberHighlight::Underline, t!("Underline").into()),
                    (LineNumberHighlight::Both, t!("Underline and bold").into()),
                ],
                |s, v| s.line_number_highlight = v,
            ),
        ),
        card!(
            p,
            L::RectangleHorizontal,
            t!("Highlight the current line"),
            Some(t!("A faint band behind the line the cursor is on, also when the editor is not focused.")),
            sw("cur-line", p, s.highlight_current_line, |s, v| s.highlight_current_line = v),
        ),
        card!(
            p,
            L::GitCompare,
            t!("Change markers"),
            Some(t!(
                "Colors the edge of the line numbers next to every line you added, changed or removed since the file was opened or saved."
            )),
            sw("markers", p, s.change_markers, |s, v| s.change_markers = v),
        ),
        card!(
            p,
            L::TextQuote,
            t!("Indent guides"),
            Some(t!("Faint vertical lines inside the indentation, one per level.")),
            sw("guides", p, s.indent_guides, |s, v| s.indent_guides = v),
        ),
        card!(
            p,
            L::Brackets,
            t!("Outline matching brackets"),
            Some(t!("Marks the bracket at the cursor and the one that belongs to it.")),
            sw("match-brackets", p, s.match_brackets, |s, v| s.match_brackets = v),
        ),
        card!(
            p,
            L::FoldVertical,
            t!("Folding"),
            Some(t!("Arrows next to the line numbers fold blocks of code away.")),
            sw("fold", p, s.folding, |s, v| s.folding = v),
        ),
        expander!(
            "minimap",
            p,
            L::Map,
            t!("Minimap"),
            Some(t!("An overview of the whole file beside the scrollbar. Click to jump, drag to scroll.")),
            Some(sw("minimap", p, s.minimap, |s, v| s.minimap = v)),
            minimap_children,
            cx,
        ),
        card!(
            p,
            L::Eye,
            t!("Show the preview of newly opened documents"),
            Some(t!(
                "A live view beside the editor: Markdown rendered, CSV and TSV as a table, JSON as a tree. The eye button on a tab shows or hides it for that tab only."
            )),
            sw("preview", p, s.preview, |s, v| s.preview = v),
        ),
    ];
    // spelling uses the system's dictionaries (rp_win::spell): Windows' own, or Hunspell's on Linux,
    // where there is no Autocorrect (no system list of corrections); NSSpellChecker is still to come
    if rp_win::spell::PORTED {
        v.extend([section(p, t!("Spelling")), spelling_card(p, s)]);
        if rp_win::spell::AUTOCORRECT {
            v.push(card_with_notes!(
                p,
                L::WandSparkles,
                t!("Autocorrect"),
                Some(t!(
                    "Fixes common typos as you finish a word, with Windows' own list of corrections (recieve → receive). Undo puts the word back."
                )),
                sw("autocorrect", p, s.auto_correct, |s, v| s.auto_correct = v),
                spelling_notes(),
            ));
        }
        v.extend([
            spell_language_card(p, s),
            card_with_notes!(
                p,
                L::Quote,
                t!("Check strings in code"),
                Some(t!(
                    "Also underlines misspelled words in the text in quotes in programs and scripts, such as messages. Strings of one word, mostly names and keys, are left out."
                )),
                sw("spellstrings", p, s.spell_check_strings, |s, v| s.spell_check_strings = v),
                spelling_notes(),
            ),
        ]);
    }
    v.extend([
        section(p, t!("Math expressions")),
        card!(
            p,
            L::Calculator,
            t!("Evaluate lines that start with ="),
            Some(t!("The result shows as you type, and Enter puts it in place of the line, as in Excel. Esc hides it, and Enter then only starts a new line.")),
            sw("calc-lines", p, s.evaluate_lines, |s, v| s.evaluate_lines = v),
        ),
        power_rules_card("power-rules", p, s),
        section(p, t!("Typing")),
        card!(
            p,
            L::ListIndentIncrease,
            t!("Tab size"),
            Some(t!("Columns per indent level.")),
            number("tab-size", p, s.tab_size as u32, 1, 1, 16, "", |s, v| s.tab_size = v as u8),
        ),
        card!(
            p,
            L::Space,
            t!("Insert spaces"),
            Some(t!("Tab inserts spaces instead of a tab character.")),
            sw("spaces", p, s.insert_spaces, |s, v| s.insert_spaces = v),
        ),
        card!(
            p,
            L::ScanText,
            t!("Detect indentation"),
            Some(t!("Works out tabs or spaces, and the indent width, from each file.")),
            sw("detect-indent", p, s.detect_indentation, |s, v| s.detect_indentation = v),
        ),
        card!(
            p,
            L::Braces,
            t!("Close brackets and quotes"),
            Some(t!("Typing an opening bracket or quote adds the closing one.")),
            sw("auto-close", p, s.auto_close_brackets, |s, v| s.auto_close_brackets = v),
        ),
        card!(
            p,
            L::CornerDownRight,
            t!("Smart indent"),
            Some(t!("A new line starts at the indentation of the one above, one level deeper after an opening bracket.")),
            sw("smart-indent", p, s.smart_indent, |s, v| s.smart_indent = v),
        ),
        card!(
            p,
            L::ArrowDownToLine,
            t!("Scroll beyond the last line"),
            None,
            sw("beyond", p, s.scroll_beyond_last_line, |s, v| s.scroll_beyond_last_line = v),
        ),
    ]);
    if rp_win::clipboard::AVAILABLE {
        v.push(card!(
            p,
            L::Copy,
            t!("Copy code with colors"),
            Some(t!(
                "Copied code keeps its colors when you paste it into an email or a word processor. Text editors still get plain text. Markdown and CSV are always copied formatted too."
            )),
            sw("copy-colors", p, s.copy_code_colors, |s, v| s.copy_code_colors = v),
        ));
    }
    v.extend([card!(
        p,
        L::Gauge,
        t!("Large files"),
        Some(t!("Files larger than this open without highlighting, minimap, change markers and word count, so they stay fast.")),
        number("large", p, s.large_file_mb, 8, 1, 1024, " MB", |s, v| s.large_file_mb = v),
    )]);
    v
}

/// The notes under the spelling cards where the system has no spell checker.
fn spelling_notes() -> Vec<String> {
    if crate::spelling::languages().is_empty() {
        vec![if cfg!(windows) {
            t!("Uses Windows' own dictionaries, as Notepad does: not available on this system.").to_string()
        } else {
            t!("Uses the Hunspell dictionaries installed on the system, and none is. Install one for your language with your package manager (a hunspell package).").to_string()
        }]
    } else {
        Vec::new()
    }
}

fn spelling_card(p: &Palette, s: &Settings) -> Row {
    card_with_notes!(
        p,
        L::SpellCheck,
        t!("Spell checking"),
        Some(if cfg!(windows) {
            t!(
                "Underlines misspelled words with Windows' own dictionaries, the ones Notepad uses. In code, comments and documentation are checked. Right-click a word for suggestions."
            )
        } else {
            t!(
                "Underlines misspelled words with the Hunspell dictionaries installed on the system, the ones LibreOffice and GNOME's apps use. In code, comments and documentation are checked. Right-click a word for suggestions."
            )
        }),
        sw("spellcheck", p, s.spell_check, |s, v| s.spell_check = v),
        spelling_notes(),
    )
}

fn spell_language_card(p: &Palette, s: &Settings) -> Row {
    let langs = crate::spelling::languages().to_vec();
    let name = crate::spelling::dictionary_name;
    let current = s.spell_language.clone();
    let desc = if cfg!(windows) {
        t!("The dictionary to check with. The list shows the languages installed in Windows.")
    } else {
        t!("The dictionary to check with. The list shows the Hunspell dictionaries installed on the system.")
    };
    let label = if current.is_empty() { t!("Same as the app").to_string() } else { name(&current) };
    let field = named(t!("Spelling language"), Some(desc), || {
        select_field("spell-lang", p, label, move |mut menu| {
            let auto = current.is_empty();
            menu = menu.item(
                PopupMenuItem::new(t!("Same as the app")).checked(auto).on_click(|_, _, cx| cfg::update(cx, |s| s.spell_language.clear())),
            );
            for tag in langs.iter().cloned() {
                let on = tag == current;
                let t2 = tag.clone();
                menu = menu.item(
                    PopupMenuItem::new(name(&tag)).checked(on).on_click(move |_, _, cx| cfg::update(cx, |s| s.spell_language = t2.clone())),
                );
            }
            menu
        })
    });
    card!(p, L::Languages, t!("Spelling language"), Some(desc), field,)
}

fn files(p: &Palette, s: &Settings, cx: &mut App) -> Vec<Row> {
    let delay_children = vec![sub_row!(
        t!("Delay"),
        Some(t!("How long after the last change the file is saved.")),
        dropdown(
            "autosave-delay",
            p,
            s.autosave_delay_ms,
            [500u32, 1000, 2000, 5000, 10000, 30000, 60000]
                .into_iter()
                .map(|ms| (ms, if ms < 1000 { format!("{ms} ms") } else { format!("{} s", ms / 1000) }))
                .collect(),
            |s, v| s.autosave_delay_ms = v,
        ),
    )];
    let enc_choices: Vec<(TextEncoding, String)> =
        TextEncoding::choices().into_iter().take(4).map(|e| (e, crate::menus::encoding_label(e))).collect();
    let assoc_on = rp_win::assoc::is_registered();
    let notepad_on = rp_win::notepad::is_redirected();
    let mut v = vec![
        section(p, t!("Saving")),
        expander!(
            "autosave",
            p,
            L::Timer,
            t!("Auto Save"),
            Some(t!(
                "Saves files by themselves, as in VS Code: after a delay, when you switch to another tab or app, or when the window loses focus. Untitled tabs are kept by recovery instead."
            )),
            Some(dropdown(
                "autosave",
                p,
                s.autosave,
                vec![
                    (AutoSaveMode::Off, t!("Off").into()),
                    (AutoSaveMode::AfterDelay, t!("After a delay").into()),
                    (AutoSaveMode::OnFocusChange, t!("When the editor loses focus").into()),
                    (AutoSaveMode::OnWindowChange, t!("When the window loses focus").into()),
                ],
                |s, v| s.autosave = v,
            )),
            delay_children,
            cx,
        ),
        card!(
            p,
            L::Eraser,
            t!("Trim trailing whitespace on save"),
            None,
            sw("trim", p, s.trim_trailing_whitespace, |s, v| s.trim_trailing_whitespace = v),
        ),
        card!(
            p,
            L::CornerDownLeft,
            t!("End files with a new line on save"),
            None,
            sw("final-nl", p, s.insert_final_newline, |s, v| s.insert_final_newline = v),
        ),
        card!(
            p,
            L::RefreshCw,
            t!("Reload files changed by other programs"),
            Some(t!("When there are no unsaved changes here. With unsaved changes you are asked.")),
            sw("reload", p, s.reload_changed_files, |s, v| s.reload_changed_files = v),
        ),
        section(p, t!("New documents")),
        card!(
            p,
            L::Binary,
            t!("Encoding"),
            Some(t!("Used for new documents. Opened files keep the encoding they are in.")),
            dropdown("def-enc", p, s.default_encoding, enc_choices, |s, v| s.default_encoding = v),
        ),
        card!(
            p,
            L::TextWrap,
            t!("Line ending"),
            Some(t!("Used for new documents. Opened files keep their own.")),
            dropdown("def-eol", p, s.default_eol, Eol::ALL.iter().map(|e| (*e, e.display_name().to_string())).collect(), |s, v| {
                s.default_eol = v
            }),
        ),
    ];
    // Linux: "Open with" goes through the applications menu entry, which only an installed copy
    // writes (rp_win::desktop); the Notepad redirect is Windows' alone
    if !cfg!(windows) && !rp_win::desktop::integrates() {
        return v;
    }
    v.push(section(p, if cfg!(windows) { t!("Windows") } else { t!("Desktop") }));
    v.push(card!(
        p,
        L::FileText,
        t!("Open text and code files with rustypad"),
        Some(if cfg!(windows) {
            t!("rustypad appears in Open with for text and code files and in Default apps, where you can make it the default. Only for this user; undone at any time.")
        } else {
            t!("rustypad appears in Open with for text and code files, where your file manager can make it the default. Only for this user; undone at any time.")
        }),
        h_flex()
            .gap_2()
            .when(cfg!(windows), |row| row.child(button("assoc-defaults", p, t!("Default apps"), |_, _| rp_win::assoc::open_default_apps())))
            .child(switch("assoc", p, assoc_on, move |window, cx| {
                let exts = association_extensions();
                let result = if assoc_on {
                    rp_win::assoc::unregister(&exts)
                } else {
                    std::env::current_exe().map_err(anyhow::Error::from).and_then(|exe| rp_win::assoc::register(&exe, &exts, t!("A fast text editor with syntax highlighting")))
                };
                if let Err(e) = result {
                    crate::workspace::notice(NotificationType::Error, e.to_string(), window, cx);
                }
                window.refresh();
            }))
            .into_any_element(),
    ));
    // an AppImage has no uninstaller: this takes away what it put on the computer, and itself
    if let Some(image) = rp_win::desktop::appimage() {
        v.push(card!(
            p,
            L::Trash,
            t!("Remove rustypad from this computer"),
            Some(t!("Deletes this AppImage, its menu entry, Open with, the start at sign-in and downloaded updates. Settings, tabs and unsaved text stay.")),
            button("remove-appimage", p, t!("Remove…"), move |window, cx| confirm_remove_appimage(image.clone(), window, cx)),
        ));
    }
    if !cfg!(windows) {
        return v;
    }
    v.push(card!(
        p,
        L::Replace,
        t!("Replace Notepad"),
        Some(t!("Windows starts rustypad whenever something opens Notepad. Needs administrator rights: Windows asks for them.")),
        switch("ifeo", p, notepad_on, move |window, cx| {
            let Ok(exe) = std::env::current_exe() else { return };
            let want = !notepad_on;
            cx.background_spawn(async move { rp_win::notepad::set_elevated(want, &exe) }).detach();
            // the elevated helper finishes after the prompt: redraw a few times so the switch shows the result
            window
                .spawn(cx, async move |cx| {
                    for _ in 0..30 {
                        cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                        let _ = cx.update(|window, _| window.refresh());
                    }
                })
                .detach();
        }),
    ));
    v
}

/// Asks, then removes the AppImage and what it put on the computer (`rp_win::desktop`) off the UI
/// thread, and closes rustypad: the session is saved as at any exit, so unsaved text is kept for
/// a later copy.
fn confirm_remove_appimage(image: std::path::PathBuf, window: &mut Window, cx: &mut App) {
    let answer = crate::question::ask(
        t!("Remove rustypad from this computer?"),
        Some(crate::i18n::tf(
            "{file} is deleted, with rustypad's entry in the applications menu. rustypad closes afterwards.",
            &[("file", &image.display().to_string())],
        )),
        [Answer::destructive(t!("Remove")), Answer::plain(t!("Cancel"))],
        window,
        cx,
    );
    window
        .spawn(cx, async move |cx| {
            if answer.await != Ok(0) {
                return;
            }
            let result = cx.background_spawn(async { rp_win::desktop::remove_appimage() }).await;
            let _ = cx.update(|window, cx| match result {
                Ok(()) => {
                    cfg::update(cx, |s| s.start_with_windows = false);
                    // outside this window's update: quitting goes through every window
                    cx.defer(crate::quit_all);
                }
                Err(e) => crate::workspace::notice(NotificationType::Error, e.to_string(), window, cx),
            });
        })
        .detach();
}

/// The expression evaluator's page (`crate::evaluator`).
fn evaluator(p: &Palette, s: &Settings, cx: &mut App) -> Vec<Row> {
    let waiting = ui(cx).capturing == Some(EVALUATOR_KEYS);
    let shown = if waiting { t!("Press keys…").to_string() } else { rp_core::keymap::pretty(&s.evaluator_shortcut) };
    let title = t!("Evaluator shortcut");
    let mut notes = vec![];
    if crate::evaluator::refused(cx) {
        notes.push(t!("Another app already uses this shortcut, or your keyboard has no such key. Choose another one.").to_string());
    }
    // (the evaluator takes the keys before rustypad sees them)
    let keys = rp_core::keymap::global_keys(&s.evaluator_shortcut);
    let same = rp_core::keymap::effective(&s.keybindings)
        .into_iter()
        .find(|(_, all)| s.evaluator && keys.is_some() && all.iter().any(|k| rp_core::keymap::global_keys(k) == keys));
    if let Some((command, _)) = same {
        notes.push(format!("{} {}", t!("Same shortcut:"), crate::actions::label(command, cx)));
    }
    let pick = |window: &mut Window, cx: &mut App| {
        let had_keyboard = window.focused(cx);
        let u = ui(cx);
        u.capturing = Some(EVALUATOR_KEYS);
        u.before_keys = had_keyboard.filter(|f| u.keys_focus.as_ref() != Some(f));
        if let Some(f) = u.keys_focus.clone() {
            window.focus(&f, cx);
        }
        window.refresh();
    };
    vec![
        card!(
            p,
            L::Calculator,
            t!("Expression evaluator: calculate anywhere with one shortcut"),
            Some(t!(
                "Opens a small window over any app, or the desktop, while rustypad is open or runs in the background. Enter copies the result and closes it, Esc only closes it."
            )),
            sw("evaluator", p, s.evaluator, |s, v| s.evaluator = v),
        ),
        card_with_notes!(
            p,
            L::Keyboard,
            title,
            Some(t!("Click and press the new keys to change it.")),
            {
                let button = button_drawn("evaluator-keys", p, shown.clone(), pick)
                    .aria_label(format!("{title}: {shown}"))
                    .when(waiting, |d| d.bg(p.selection).text_color(p.accent));
                stop("evaluator-keys", p, Frame::Inside(theme::RADIUS_SM), button)
            },
            notes,
        ),
        power_rules_card("evaluator-power-rules", p, s),
    ]
}

/// The rules for powers, one setting for the editor's expressions and the evaluator's: on both pages.
fn power_rules_card(id: &'static str, p: &Palette, s: &Settings) -> Row {
    card!(
        p,
        L::Superscript,
        t!("Rules for powers"),
        Some(t!("In Excel, -2^2 is 4 and 2^3^2 is 64. In most programming languages, as in mathematics, they are -4 and 512.")),
        dropdown(
            id,
            p,
            s.power_rules,
            vec![(PowerRules::Excel, "Excel".into()), (PowerRules::Programming, t!("Programming languages").into())],
            |s, v| s.power_rules = v,
        ),
    )
}

/// The extensions "Open with rustypad" registers: every language's, plus a few common text ones.
fn association_extensions() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = rp_core::language::LANGUAGES.iter().flat_map(|l| l.extensions.iter().copied()).collect();
    v.extend(["txt", "log", "nfo", "srt", "conf", "env"]);
    v.sort();
    v.dedup();
    v
}

fn actions_page(p: &Palette, s: &Settings, scroll: &ScrollHandle, window: &mut Window, cx: &mut App) -> Vec<Row> {
    let capturing = ui(cx).capturing;
    let conflicts = rp_core::keymap::conflicts(&s.keybindings);
    let mut rows = vec![];
    let mut group = None;
    let mut grid = div().px_4().py_3().flex().flex_wrap().gap_x_6().gap_y_0p5();
    let mut all = Vec::new();
    let mut first = None;
    for (i, (cmd, keys)) in rp_core::keymap::effective(&s.keybindings).into_iter().enumerate() {
        if group != Some(cmd.group) {
            if group.is_some() {
                all.push(std::mem::replace(&mut grid, div().px_4().py_3().flex().flex_wrap().gap_x_6().gap_y_0p5()).into_any_element());
            }
            let heading = crate::i18n::t(cmd.group.label());
            all.push(
                div()
                    .id(SharedString::from(format!("kb-group-{heading}")))
                    .role(Role::Heading)
                    .aria_level(3)
                    .aria_label(heading)
                    .px_4()
                    .pt_3()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text_secondary)
                    .child(heading)
                    .into_any_element(),
            );
            group = Some(cmd.group);
        }
        let custom = s.keybindings.contains_key(cmd.action);
        let clash = conflicts
            .get(cmd.action)
            .and_then(|o| rp_core::keymap::command(o))
            .map(|o| format!("{} {}", t!("Same shortcut:"), crate::actions::label(o, cx)));
        let waiting = capturing == Some(cmd.action);
        let shown: SharedString = if waiting {
            t!("Press keys…").into()
        } else if keys.is_empty() {
            "—".into()
        } else {
            keys.iter().map(|k| rp_core::keymap::pretty(k)).collect::<Vec<_>>().join("  ").into()
        };
        let act = cmd.action;
        let row_focus = stop_focus(("kb-stop", i), window, cx);
        let reset_focus = stop_focus(("kb-reset-stop", i), window, cx);
        first.get_or_insert_with(|| row_focus.clone());
        let pick = move |window: &mut Window, cx: &mut App| {
            let had_keyboard = window.focused(cx);
            let u = ui(cx);
            u.capturing = Some(act);
            u.before_keys = had_keyboard.filter(|f| u.keys_focus.as_ref() != Some(f));
            if let Some(f) = u.keys_focus.clone() {
                window.focus(&f, cx);
            }
            window.refresh();
        };
        // (for screen readers a button: the command, then its keys and a clash)
        let heard = match &clash {
            Some(clash) if !waiting => format!("{shown}. {clash}"),
            _ => shown.to_string(),
        };
        let row = h_flex()
            .id(("kb", i))
            .role(Role::Button)
            .aria_label(crate::actions::label(cmd, cx))
            .aria_description(heard)
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| pick(window, cx))
            .w(px(380.))
            .h(px(32.))
            .px_2()
            .rounded(theme::RADIUS_SM)
            .justify_between()
            .items_center()
            .text_sm()
            .cursor_pointer()
            .hover(|st| st.bg(p.pressed))
            .when(waiting, |d| d.bg(p.selection))
            .on_click(move |_, window, cx| pick(window, cx))
            .child(crate::actions::label(cmd, cx))
            .child(
                h_flex()
                    .id(("kb-keys", i))
                    .gap_1()
                    .items_center()
                    .child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded(px(4.))
                            .border_1()
                            .border_color(if clash.is_some() && !waiting { p.danger } else { p.border })
                            .text_xs()
                            .text_color(if clash.is_some() && !waiting {
                                p.danger
                            } else if waiting || custom {
                                p.accent
                            } else {
                                p.text_secondary
                            })
                            .child(shown),
                    )
                    .when_some(clash.filter(|_| !waiting), |d, tip| {
                        d.tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
                    })
                    .when(custom && !waiting, |d| {
                        // (it goes with the change it takes back, so the keyboard goes to the command)
                        let row_focus = row_focus.clone();
                        let restore = move |window: &mut Window, cx: &mut App| {
                            cfg::update(cx, |s| {
                                s.keybindings.remove(act);
                            });
                            window.focus(&row_focus, cx);
                            window.refresh();
                        };
                        let a11y_restore = restore.clone();
                        let button = div()
                            .id(("kb-reset", i))
                            .role(Role::Button)
                            .aria_label(t!("Restore default"))
                            .aria_description(crate::actions::label(cmd, cx))
                            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| a11y_restore(window, cx))
                            .px_1()
                            .rounded(theme::RADIUS_SM)
                            .text_xs()
                            .text_color(p.text_secondary)
                            .hover(|st| st.bg(p.pressed))
                            .child("↺")
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                restore(window, cx);
                            });
                        d.child(tab_stop(button, &reset_focus, p, Some(scroll), window))
                    }),
            );
        grid = grid.child(tab_stop(row, &row_focus, p, Some(scroll), window));
    }
    all.push(grid.into_any_element());
    let restore_all = (!s.keybindings.is_empty()).then(|| {
        let focus = stop_focus("kb-reset-all-stop", window, cx);
        // (it goes when nothing is changed any more: the keyboard goes to the first command)
        let button = button_drawn("kb-reset-all", p, t!("Restore all"), move |window, cx| {
            cfg::update(cx, |s| s.keybindings.clear());
            if let Some(first) = &first {
                window.focus(first, cx);
            }
        });
        tab_stop(button, &focus, p, Some(scroll), window).into_any_element()
    });
    rows.push(Row {
        title: t!("Keyboard shortcuts").to_string(),
        desc: Some(t!("To change a shortcut, click a command and press the new keys (Esc: cancel, Backspace: no shortcut). ↺ restores the default.").to_string()),
        el: shell(p)
            .child(card_body(
                p,
                L::Keyboard,
                t!("Keyboard shortcuts"),
                Some(t!("To change a shortcut, click a command and press the new keys (Esc: cancel, Backspace: no shortcut). ↺ restores the default.")),
                restore_all,
            ))
            .child(div().h(px(1.)).bg(p.divider))
            .children(all)
            .into_any_element(),
        section: false,
    });
    rows
}

/// A keystroke typed in any window: whether it was the one that a command waits for.
fn capture_key(k: &Keystroke, window: &mut Window, cx: &mut App) -> bool {
    let Ui { capturing: Some(action), keys_focus: Some(focus), .. } = ui(cx) else {
        return false;
    };
    let (action, focus) = (*action, focus.clone());
    if !focus.is_focused(window) || matches!(k.key.as_str(), "control" | "shift" | "alt" | "platform" | "function" | "") {
        return false;
    }
    if action == EVALUATOR_KEYS && k.modifiers.modified() | (k.key != "escape") && rp_core::keymap::global_keys(&keys_of(k)).is_none() {
        // (every app would lose a key of its own: still waiting)
        return true;
    }
    ui(cx).capturing = None;
    // back to the command, for Tab to go on from there
    if let Some(before) = ui(cx).before_keys.take() {
        window.focus(&before, cx);
    }
    match k.key.as_str() {
        "escape" if !k.modifiers.modified() => {}
        _ if action == EVALUATOR_KEYS => cfg::update(cx, |s| s.evaluator_shortcut = keys_of(k)),
        "backspace" if !k.modifiers.modified() => cfg::update(cx, |s| {
            s.keybindings.insert(action.to_string(), String::new());
        }),
        _ => cfg::update(cx, |s| {
            s.keybindings.insert(action.to_string(), keys_of(k));
        }),
    }
    window.refresh();
    true
}

/// A keystroke as the settings keep it.
fn keys_of(k: &Keystroke) -> String {
    let m = &k.modifiers;
    let held = [(m.control, "ctrl-"), (m.alt, "alt-"), (m.shift, "shift-"), (m.platform, "cmd-")];
    held.into_iter().filter(|(held, _)| *held).map(|(_, name)| name).chain([k.key.as_str()]).collect()
}

/// The expression evaluator's shortcut was pressed: whether that was in Settings, as its own new keys. The
/// system keeps those keys from every window, this one too, so `capture_key` does not see them.
pub fn evaluator_keys_kept(cx: &mut App) -> bool {
    if ui(cx).capturing != Some(EVALUATOR_KEYS) {
        return false;
    }
    let front = rp_win::quick_window::front();
    for window in cx.windows() {
        let kept = window.update(cx, |_, window, cx| {
            let here = rp_win::quick_window::id(window) == Some(front);
            if here {
                ui(cx).capturing = None;
                if let Some(before) = ui(cx).before_keys.take() {
                    window.focus(&before, cx);
                }
                window.refresh();
            }
            here
        });
        if kept.unwrap_or(false) {
            return true;
        }
    }
    false
}

fn advanced(p: &Palette, s: &Settings, _cx: &mut App) -> Vec<Row> {
    let mut v = vec![];
    if !cfg!(target_os = "macos") {
        // (Linux: an XDG autostart entry, and the icon is the desktop's tray, where it has one)
        v.push(card!(
            p,
            L::Power,
            if cfg!(windows) { t!("Open rustypad when Windows starts") } else { t!("Open rustypad when you sign in") },
            Some(t!("It starts in the notification area, so the first window opens instantly.")),
            sw("startup-win", p, s.start_with_windows, |s, v| s.start_with_windows = v),
        ));
        v.push(card!(
            p,
            L::PanelBottom,
            t!("Keep running in the background when the window is closed"),
            Some(t!("An icon stays in the notification area; new windows open instantly")),
            sw("background", p, s.run_in_background, |s, v| s.run_in_background = v),
        ));
    }
    v.push(section(p, t!("Settings")));
    v.push(link_row(p, "edit-file", L::FilePen, t!("Edit settings file"), Some(t!("settings.toml opens in rustypad")), |window, cx| {
        if let Some(path) = rp_core::paths::settings_file() {
            let _ = cfg::get(cx).save(rp_core::latest::Turn::next());
            window.dispatch_action(Box::new(crate::OpenPath(path.display().to_string())), cx);
        }
    }));
    v.push(link_row(p, "export", L::Upload, t!("Export settings"), None, |_, cx| export_settings(cx)));
    v.push(link_row(p, "import", L::Download, t!("Import settings"), None, |_, cx| import_settings(cx)));
    v.push(card!(
        p,
        L::RotateCcw,
        t!("Reset all settings"),
        Some(t!("Every setting goes back to its default. Open tabs and unsaved text are kept.")),
        button("reset-all", p, t!("Reset"), |_, cx| {
            cfg::update(cx, |s| {
                *s = Settings {
                    recent_files: s.recent_files.clone(),
                    recent_opened: s.recent_opened.clone(),
                    window: s.window,
                    ..Settings::default()
                }
            })
        }),
    ));
    v.push(link_row(
        p,
        "open-data",
        L::FolderOpen,
        t!("Open log and settings folder"),
        rp_core::paths::local_dir().map(|d| d.display().to_string()).as_deref(),
        |_, _| {
            if let Some(d) = rp_core::paths::local_dir() {
                let _ = std::fs::create_dir_all(&d);
                rp_win::system::open_url(&d.display().to_string());
            }
        },
    ));
    v
}

fn export_settings(cx: &mut App) {
    let toml = cfg::get(cx).to_toml();
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(std::path::PathBuf::from).unwrap_or_default();
    let rx = cx.prompt_for_new_path(&home, Some("rustypad-settings.toml"));
    cx.background_spawn(async move {
        if let Ok(Ok(Some(path))) = rx.await
            && let Err(e) = std::fs::write(&path, toml)
        {
            log::error!("export settings: {e}");
        }
    })
    .detach();
}

fn import_settings(cx: &mut App) {
    let rx = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = rx.await else {
            return;
        };
        let Some(path) = paths.first() else { return };
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let imported = Settings::parse_lenient(&text);
        cx.update(|cx| cfg::update(cx, |s| *s = imported));
    })
    .detach();
}

/// The About page's top: the logo beside the name (the wordmark, as rustyfiles' About page has
/// its own), in the theme's ink. Screen readers hear it as a picture named rustypad.
fn about_wordmark(p: &Palette) -> Row {
    use crate::assets::{WORDMARK, WORDMARK_HEIGHT, WORDMARK_ON_LIGHT, wordmark_aspect};
    Row {
        title: "rustypad".into(),
        desc: None,
        el: div()
            .id("about-wordmark")
            .role(Role::Image)
            .aria_label("rustypad")
            .px_1()
            .pt_2()
            .pb_3()
            .child(img(if p.dark { WORDMARK } else { WORDMARK_ON_LIGHT }).h(px(WORDMARK_HEIGHT)).w(px(WORDMARK_HEIGHT * wordmark_aspect())))
            .into_any_element(),
        section: false,
    }
}

fn about(p: &Palette, s: &Settings, cx: &mut App) -> Vec<Row> {
    let ver = crate::installer::version_full();
    let version = format!("{} {ver}", t!("Version:"));
    let version_heard = format!("{version}. {}", t!("A fast text editor with syntax highlighting."));
    let ver2 = ver.clone();
    let pp = *p;
    let libs: Vec<(String, Option<String>, AnyElement)> = [
        ("GPUI", "Apache-2.0"),
        ("gpui-kit, gpui-component", "Apache-2.0"),
        ("syntect, two-face (bat's grammars)", "MIT"),
        ("ropey", "MIT"),
        ("encoding_rs, chardetng", "MIT / Apache-2.0"),
        ("Velopack", "MIT"),
        ("windows-rs", "MIT / Apache-2.0"),
        ("Lucide icons", "ISC"),
        ("Cascadia Mono", "SIL OFL 1.1"),
        ("Bricolage Grotesque", "SIL OFL 1.1"),
        ("serde, toml, similar, csv, interprocess", "MIT / Apache-2.0"),
        ("spellbook", "MPL-2.0"),
        ("FreeType", "FreeType License"),
        ("rustyfiles", "MIT"),
    ]
    .iter()
    // only the Linux program has these two in it
    .filter(|(name, _)| cfg!(target_os = "linux") || !matches!(*name, "spellbook" | "FreeType"))
    .enumerate()
    .map(|(i, (n, l))| (n.to_string(), Some(l.to_string()), named(n, Some(l), || words(("lib", i)).into_any_element())))
    .collect();
    let mut v = vec![
        about_wordmark(p),
        Row {
            title: "rustypad".into(),
            desc: Some(version.clone()),
            el: shell(p)
                .child(
                    h_flex()
                        .px_4()
                        .py_3()
                        .gap_4()
                        .items_center()
                        .child(Icon::new(L::FileCode).size(px(18.)).flex_shrink_0().text_color(p.text))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(div().text_base().font_weight(FontWeight::SEMIBOLD).child("rustypad"))
                                .child(div().text_xs().text_color(p.text_secondary).child(version))
                                .child(
                                    div().text_xs().text_color(p.text_secondary).child(t!("A fast text editor with syntax highlighting.")),
                                ),
                        )
                        .child(named("rustypad", Some(&version_heard), || words("about-words")))
                        .child(named("rustypad", Some(&version_heard), || {
                            button("copy-ver", p, t!("Copy"), move |_, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(format!("rustypad {ver2}")))
                            })
                        })),
                )
                .into_any_element(),
            section: false,
        },
        update_card(p),
        card!(
            p,
            L::Download,
            t!("Download updates automatically"),
            Some(t!("Checked and downloaded in the background; applied at the next start.")),
            sw("auto-upd", p, s.auto_update, |s, v| s.auto_update = v),
        ),
        card!(
            p,
            L::Sparkles,
            t!("Take beta versions too"),
            Some(if crate::installer::is_beta(env!("CARGO_PKG_VERSION")) && !s.beta_updates {
                t!("This copy is a beta version: it takes the next betas with the switch off too, and moves to the release when it is out.")
            } else {
                t!(
                    "Versions that are tried before a release: new things arrive early, and so may bugs. With this off, only releases are downloaded."
                )
            }),
            sw("beta-upd", p, s.beta_updates, |s, v| s.beta_updates = v),
        ),
        section(p, "GitHub"),
        link_row(
            p,
            "gh-star",
            L::Star,
            t!("Star it on GitHub"),
            Some(t!("If rustypad is useful to you, it helps others find it.")),
            |_, _| rp_win::system::open_url(rp_core::REPO_URL),
        ),
        link_row(
            p,
            "coffee",
            L::Coffee,
            t!("Buy a coffee for the developer"),
            Some(t!("I build rustypad on my own; every bit of support helps me keep going.")),
            |_, _| rp_win::system::open_url(rp_core::DONATE_URL),
        ),
        link_row(p, "gh-issue", L::MessageSquare, t!("Report a bug or suggest something"), None, |_, _| {
            rp_win::system::open_url(&format!("{}/issues/new", rp_core::REPO_URL))
        }),
        link_row(p, "gh-notes", L::ScrollText, t!("Release notes"), None, |_, _| {
            rp_win::system::open_url(&format!("{}/releases", rp_core::REPO_URL))
        }),
        section(p, t!("Companion")),
        link_row(p, "rustyfiles", L::FolderOpen, "rustyfiles", Some(t!("The fast file manager rustypad is made to go with.")), |_, _| {
            rp_win::system::open_url("https://rustyfiles.com")
        }),
        section(p, t!("Open source")),
    ];
    let _ = pp;
    v.push(expander!("libs", p, L::Library, t!("Third-party libraries"), None, None, libs, cx));
    v
}

fn help(p: &Palette) -> Vec<Row> {
    vec![card!(
        p,
        L::WandSparkles,
        t!("Quick setup"),
        Some(t!("At the top of the Home page, a few settings to start with.")),
        button("quick-setup", p, t!("Show on Home"), |window, cx| window.dispatch_action(Box::new(crate::ShowQuickSetup), cx)),
    )]
}

fn update_card(p: &Palette) -> Row {
    use crate::installer::State;
    let state = crate::installer::state();
    let text = match &state {
        State::NotInstalled if cfg!(windows) => t!("This copy wasn't installed with the setup: get updates from GitHub.").to_string(),
        // on Linux only the AppImage updates itself; the tar.gz and other copies do not
        State::NotInstalled => t!("Only the AppImage updates itself: get updates for this copy from GitHub.").to_string(),
        State::InOtherApp => {
            t!("Another app started rustypad, so it can't update now. Exit rustypad and open it from the Start menu.").to_string()
        }
        State::Idle => t!("Updates come from GitHub.").to_string(),
        State::Checking => t!("Checking…").to_string(),
        State::UpToDate => t!("rustypad is up to date.").to_string(),
        State::Downloading(v, pct) => format!("{} {v} · {pct}%", t!("Downloading:")),
        State::Ready(v) => format!("{} {v}. {}", t!("Downloaded:"), t!("It is applied when you restart.")),
        State::Failed(e) => format!("{} {e}", t!("Could not check:")),
    };
    let (title, desc) = (t!("Updates"), text);
    let control = named(title, Some(&desc), || match state {
        State::NotInstalled => {
            button("upd", p, t!("Releases page"), |_, _| rp_win::system::open_url(&format!("{}/releases", rp_core::REPO_URL)))
        }
        State::Ready(_) => button("upd", p, t!("Restart and update"), |_, cx| crate::installer::restart_to_update(cx)),
        // (in the button's place, so that the keyboard is on the button again when it is back)
        State::InOtherApp | State::Checking | State::Downloading(..) => stop("upd", p, Frame::Hidden, words("upd-words")),
        _ => button("upd", p, t!("Check for updates"), |window, cx| {
            crate::installer::check_now(cx);
            window.refresh();
        }),
    });
    let icon = match state {
        State::Downloading(..) => L::Download,
        State::Ready(_) => L::CircleCheck,
        _ => L::RefreshCw,
    };
    let ready = matches!(state, State::Ready(_));
    let pct = if let State::Downloading(_, pct) = state { Some(pct) } else { None };
    Row {
        title: title.to_string(),
        desc: Some(desc.clone()),
        el: shell(p)
            .relative()
            .overflow_hidden()
            .when(ready, |d| d.border_color(p.accent.opacity(0.6)).bg(p.accent.opacity(0.10)))
            .when_some(pct, |d, pct| {
                d.child(div().absolute().top_0().bottom_0().left_0().w(relative(pct as f32 / 100.)).bg(p.accent.opacity(0.16)))
            })
            .child(card_body(p, icon, title, Some(&desc), Some(control)))
            .into_any_element(),
        section: false,
    }
}

fn build_page(page: Page, p: &Palette, s: &Settings, scroll: &ScrollHandle, window: &mut Window, cx: &mut App) -> Vec<Row> {
    match page {
        Page::General => general(p, s, cx),
        Page::Appearance => appearance(p, s, cx),
        Page::Editor => editor(p, s, window, cx),
        Page::Files => files(p, s, cx),
        Page::Evaluator => evaluator(p, s, cx),
        Page::Actions => actions_page(p, s, scroll, window, cx),
        Page::Advanced => advanced(p, s, cx),
        Page::About => about(p, s, cx),
        Page::Help => help(p),
    }
}

fn matches(row: &Row, query: &str) -> bool {
    let hay = format!("{} {}", row.title, row.desc.as_deref().unwrap_or("")).to_lowercase();
    query.to_lowercase().split_whitespace().all(|w| hay.contains(w))
}

// ---------------------------------------------------------------- the page

pub fn render(p: &Palette, scroll: &ScrollHandle, window: &mut Window, cx: &mut App) -> AnyElement {
    render_page(p, scroll, false, window, cx)
}

/// The page, in a tab or in the pop-up (`in_popup`: more room at the window's side of the list).
fn render_page(p: &Palette, scroll: &ScrollHandle, in_popup: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let page = current_page(cx);
    let s = cfg::get(cx).clone();
    let search = match ui(cx).search.clone() {
        Some(e) => e,
        None => {
            let e = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Search settings")));
            cx.observe(&e, |_, cx| cx.refresh_windows()).detach();
            ui(cx).search = Some(e.clone());
            e
        }
    };
    let keys_focus = match ui(cx).keys_focus.clone() {
        Some(f) => f,
        None => {
            let f = cx.focus_handle();
            ui(cx).keys_focus = Some(f.clone());
            // before the shortcuts: a key that a command has already would run it otherwise
            cx.intercept_keystrokes(|ev, window, cx| {
                if capture_key(&ev.keystroke, window, cx) {
                    cx.stop_propagation();
                }
            })
            .detach();
            f
        }
    };
    // the keyboard went elsewhere (the search box, Settings closed and opened again): no longer waiting
    if ui(cx).capturing.is_some() && window.is_window_active() && !keys_focus.is_focused(window) {
        ui(cx).capturing = None;
    }
    forget_revealed(window, cx);
    let query = search.read(cx).value().trim().to_string();
    let pane_w = f32::from(window.viewport_size().width);
    let strip = pane_w < NAV_STRIP_BELOW;
    let edge = if in_popup { POPUP_NAV_EDGE } else { NAV_PAD };
    let mut nav = v_flex()
        .id("settings-nav")
        // (for screen readers a list of tabs, one per page)
        .role(Role::TabList)
        .aria_label(t!("Settings"))
        .w(px(if strip { NAV_STRIP_W } else { NAV_W } + edge - NAV_PAD))
        .flex_shrink_0()
        .h_full()
        .overflow_y_scroll()
        .px_3()
        .map(|d| if crate::i18n::rtl() { d.pr(px(edge)) } else { d.pl(px(edge)) })
        .pt_5()
        .gap_0p5();
    if !strip {
        nav = nav.child(div().px_2().pb_3().text_xl().font_weight(FontWeight::SEMIBOLD).child(t!("Settings"))).child(
            h_flex()
                .h(px(32.))
                .mb_2()
                .px_2()
                .gap_1()
                .items_center()
                .rounded(theme::RADIUS_SM)
                .bg(p.hover)
                .border_1()
                .border_color(p.border)
                .child(Icon::new(L::Search).size(px(14.)).flex_shrink_0().text_color(p.text_secondary))
                .child(Input::new(&search).appearance(false).cleanable(true)),
        );
    }
    for (i, (pg, icon, label, _)) in pages().copied().enumerate() {
        let on = pg == page && query.is_empty();
        let label_t = crate::i18n::t(label);
        let go = {
            let (search, scroll) = (search.clone(), scroll.clone());
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                open_page(pg, cx);
                // (the pages share one scroll position: a new one starts at its top)
                scroll.set_offset(Point::default());
                search.update(cx, |s, cx| s.set_value("", window, cx));
                window.refresh();
            })
        };
        let a11y_go = go.clone();
        let focus = stop_focus(("set-nav-stop", i), window, cx);
        let item = crate::i18n::row()
            .id(("set-nav", i))
            .role(Role::Tab)
            .aria_label(label_t)
            .aria_selected(on)
            .aria_position_in_set(i + 1)
            .aria_size_of_set(pages().count())
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| a11y_go(window, cx))
            .h(px(36.))
            .when(!strip, |d| d.px_3())
            .when(strip, |d| d.justify_center().tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(label_t).build(w, cx)))
            .gap_3()
            .items_center()
            .relative()
            .rounded(theme::RADIUS_SM)
            .text_sm()
            .cursor_pointer()
            .when(on, |d| {
                let pill = div().absolute().top(px(8.)).bottom(px(8.)).w(px(3.)).rounded(px(1.5)).bg(p.accent);
                d.bg(p.selection).child(if crate::i18n::rtl() { pill.right(px(0.)) } else { pill.left(px(0.)) })
            })
            .when(!on, |d| d.hover(|s| s.bg(p.hover)))
            .child(Icon::new(icon).size(px(16.)).text_color(if on { p.accent } else { p.text_secondary }))
            .when(!strip, |d| d.child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(label_t)))
            .on_click(move |_, window, cx| go(window, cx));
        nav = nav.child(tab_stop(item, &focus, p, None, window));
    }
    let (title, rows): (String, Vec<Row>) = in_page(scroll, || {
        if query.is_empty() {
            (
                PAGES.iter().find(|x| x.0 == page).map(|x| crate::i18n::t(x.2).to_string()).unwrap_or_default(),
                build_page(page, p, &s, scroll, window, cx),
            )
        } else {
            let mut found: Vec<Row> = Vec::new();
            for (pg, _, _, _) in pages() {
                for row in build_page(*pg, p, &s, scroll, window, cx) {
                    // (a setting that is on two pages shows once)
                    let shown = found.iter().any(|f| f.title == row.title && f.desc == row.desc);
                    if !row.section && !shown && matches(&row, &query) {
                        found.push(row);
                    }
                }
            }
            if found.is_empty() {
                found.push(Row {
                    title: String::new(),
                    desc: None,
                    el: div().py_4().text_sm().text_color(p.text_secondary).child(t!("No setting matches")).into_any_element(),
                    section: true,
                });
            }
            (t!("Search results").to_string(), found)
        }
    });
    crate::i18n::row()
        .size_full()
        .track_focus(&keys_focus)
        // for what Tab does not stop at (notes, the list of libraries)
        .on_key_down(page_keys(scroll))
        .child(nav)
        .child(
            div().relative().flex_1().min_w_0().h_full().child(
                div().id("settings-page").size_full().overflow_y_scroll().track_scroll(scroll).child(
                    v_flex()
                        .w_full()
                        .max_w(px(980.))
                        .px_6()
                        .pt_5()
                        .pb_8()
                        .gap_2()
                        .child(
                            div()
                                .id("settings-title")
                                .role(Role::Heading)
                                .aria_level(1)
                                .aria_label(title.clone())
                                .pb_2()
                                .text_xl()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .children(rows.into_iter().map(|r| r.el)),
                ),
            ),
        )
        .into_any_element()
}

/// The Settings page in a pop-up over the window (`AS_POPUP`), the window dimmed under it as under
/// the Print dialog. The page inside is the tab's, unchanged; the pop-up adds only a close button in
/// its corner. Escape closes it too.
pub fn popup(
    p: &Palette,
    scroll: &ScrollHandle,
    focus: &FocusHandle,
    window: &mut Window,
    cx: &mut Context<crate::workspace::Workspace>,
) -> AnyElement {
    use crate::workspace::OnPress as _;
    let viewport = window.viewport_size();
    let w = (f32::from(viewport.width) - 2. * POPUP_OUTER).clamp(320., POPUP_MAX_W);
    let h = (f32::from(viewport.height) - 2. * POPUP_OUTER).max(300.);
    let close = div()
        .id("settings-close")
        .role(Role::Button)
        .aria_label(t!("Close"))
        .aria_keyshortcuts("Escape")
        .absolute()
        .top_2()
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::RADIUS_SM)
        .text_color(p.text_secondary)
        .hover(|st| st.bg(p.hover).text_color(p.text))
        .cursor_pointer()
        .tooltip(|w, cx| gpui_kit::component::tooltip::Tooltip::new(t!("Close")).build(w, cx))
        .child(Icon::new(L::X).size(px(16.)))
        .on_press(cx, |ws, window, cx| ws.close_settings(window, cx));
    let close = if crate::i18n::rtl() { close.left_2() } else { close.right_2() };
    let card = div()
        .id("settings-card")
        .relative()
        .w(px(w))
        .h(px(h))
        .rounded(theme::RADIUS)
        .bg(theme::popup_bg(p))
        .border_1()
        .border_color(p.border)
        .shadow_lg()
        .overflow_hidden()
        .text_color(p.text)
        .occlude()
        .child(render_page(p, scroll, true, window, cx))
        .child(close);
    div()
        .id("settings-layer")
        .role(Role::Dialog)
        .aria_label(t!("Settings"))
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(hsla(0., 0., 0., POPUP_VEIL))
        .occlude()
        // (Tab stays in the pop-up: it went on to the status bar's buttons under it)
        .focus_trap("settings-layer", focus)
        .key_context("SettingsPopup")
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        // (an open list takes its Escape itself by a binding, the shortcut being recorded by `capture_key`)
        .on_key_down(cx.listener(|ws, ev: &KeyDownEvent, window, cx| {
            if ev.keystroke.key == "escape" && !ev.keystroke.modifiers.modified() {
                cx.stop_propagation();
                ws.close_settings(window, cx);
            }
        }))
        .child(if theme::animate(cx) {
            card.with_animation(
                "settings-in",
                Animation::new(std::time::Duration::from_millis(160)).with_easing(ease_out_quint()),
                |el, t| el.opacity(t).mt(px(10. * (1. - t))),
            )
            .into_any_element()
        } else {
            card.into_any_element()
        })
        .into_any_element()
}
