//! The Settings page: the list of pages on the left, one page of cards on the right. Every card is
//! one setting: icon, title, a line that says what it does, and its control (a switch, a list,
//! buttons). The options that the rustyfiles app has too look and read the same as there. The search
//! box finds settings on every page and shows them with their controls. It opens in a pop-up over the
//! window, which is dimmed as under the Print dialog (`AS_POPUP`), or as a tab.

use std::collections::HashSet;

use gpui_kit::assets::IconName as L;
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

use crate::controls::{Act as _, Look as _, around, dialog_card, dialog_size, icon_button, modal, switch_track};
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

/// A card with one setting (see `Face`), whose control screen readers call by the card's title.
macro_rules! card {
    ($p:expr, $icon:expr, $title:expr, $desc:expr, $control:expr $(,)?) => {
        card_with_notes!($p, $icon, $title, $desc, $control, Vec::new())
    };
}

/// A card with notes under it; screen readers hear them after its line.
macro_rules! card_with_notes {
    ($p:expr, $icon:expr, $title:expr, $desc:expr, $control:expr, $notes:expr $(,)?) => {{
        let (face, notes): (Face, Vec<String>) = (Face { icon: $icon, title: $title, desc: $desc }, $notes);
        let heard = face.desc.into_iter().chain(notes.iter().map(String::as_str)).collect::<Vec<_>>().join(" ");
        let control = named(face.title, (!heard.is_empty()).then_some(heard.as_str()), || $control);
        face.card($p, control, notes)
    }};
}

/// A card that opens (see `Face::expander`); its control is named like a card's.
macro_rules! expander {
    ($key:expr, $p:expr, $icon:expr, $title:expr, $desc:expr, $control:expr, $rows:expr, $cx:expr $(,)?) => {{
        let face = Face { icon: $icon, title: $title, desc: $desc };
        let control = named(face.title, face.desc, || $control);
        face.expander($key, $p, control, $rows, $cx)
    }};
}

/// A row inside an expander, its control named like a card's.
macro_rules! sub_row {
    ($title:expr, $desc:expr, $control:expr $(,)?) => {{
        let (title, desc): (&str, Option<&str>) = ($title, $desc);
        Under { icon: None, title: title.to_string(), desc: desc.map(str::to_string), control: named(title, desc, || $control) }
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
/// brings back the earlier look: Settings as a tab beside the documents.
pub const AS_POPUP: bool = true;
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

/// The accent presets, colors of Windows' own list: the same as rustyfiles offers.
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

// ---------------------------------------------------------------- what a page is made of

/// One thing on a page, from the top down: a card, a heading, a picture.
pub struct Entry {
    el: AnyElement,
    /// What the search looks through. A heading, or the logo, is in no result.
    words: Option<String>,
}

impl Entry {
    fn unsearched(el: impl IntoElement) -> Self {
        Self { el: el.into_any_element(), words: None }
    }
}

/// A heading over the cards that follow.
fn heading(p: &Palette, title: &'static str) -> Entry {
    let id = ElementId::from(SharedString::from(format!("section-{title}")));
    let el = div().id(id).role(Role::Heading).aria_level(2).aria_label(title);
    Entry::unsearched(el.font_weight(FontWeight::SEMIBOLD).text_sm().text_color(p.text).pt_5().pb_1().child(title))
}

/// The background and frame of a card.
fn plate(p: &Palette) -> Div {
    v_flex().framed(p).rounded(theme::RADIUS).w_full()
}

/// Where a setting's line is: a card of its own, or among the rows that an expander shows, whose words start under
/// the words of its card.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Card,
    Under,
}

/// The line of a setting: its icon and words, and at the far end its control, which goes under the words
/// where the page is too narrow for both.
fn line(p: &Palette, place: Place, icon: Option<L>, title: &str, desc: Option<&str>, end: Option<AnyElement>) -> Div {
    let rtl = crate::i18n::rtl();
    let card = place == Place::Card;
    let (height, above, glyph) = if card { (64., 12., 18.) } else { (48., 8., 16.) };
    // (a row with an icon has it where the words of the others start, less its own room)
    let start = match (place, icon) {
        (Place::Card, _) => 16.,
        (Place::Under, Some(_)) => 30.,
        (Place::Under, None) => 56.,
    };
    let words = v_flex()
        .min_w_0()
        .flex_1()
        .when(card, |d| d.gap_0p5())
        .when(rtl, |d| d.items_end())
        .child(div().text_sm().child(title.to_string()))
        .children(desc.map(|desc| div().quiet(p).child(desc.to_string())));
    let icon = icon.map(|icon| Icon::new(icon).flex_shrink_0().size(px(glyph)).text_color(if card { p.text } else { p.text_secondary }));
    let room = WORDS_MIN + if icon.is_some() { glyph + 16. } else { 0. };
    let end = end.map(|end| {
        let end = h_flex().max_w_full().flex_shrink_0().child(end);
        if rtl { end.mr_auto() } else { end.ml_auto() }
    });
    crate::i18n::row()
        .flex_wrap()
        .items_center()
        .gap_x(px(16.))
        .gap_y(px(8.))
        .min_h(px(height))
        .py(px(above))
        .map(|d| if rtl { d.pr(px(start)).pl(px(16.)) } else { d.pl(px(start)).pr(px(16.)) })
        .child(crate::i18n::row().items_center().gap(px(16.)).flex_1().min_w(px(room)).children(icon).child(words))
        .children(end)
}

/// What a card shows and says besides its control.
#[derive(Clone, Copy)]
struct Face<'a> {
    icon: L,
    title: &'a str,
    desc: Option<&'a str>,
}

impl Face<'_> {
    fn line(&self, p: &Palette, end: AnyElement) -> Div {
        line(p, Place::Card, Some(self.icon), self.title, self.desc, Some(end))
    }

    /// The card itself is `el`, found by its own words.
    fn entry(&self, el: impl IntoElement) -> Entry {
        self.entry_with(el, "")
    }

    /// The same, found by `more` too.
    fn entry_with(&self, el: impl IntoElement, more: &str) -> Entry {
        let words = [self.title, self.desc.unwrap_or_default(), more].join(" ");
        Entry { el: el.into_any_element(), words: Some(words) }
    }

    /// A card with `control`, and `notes` under its words.
    fn card(&self, p: &Palette, control: AnyElement, notes: Vec<String>) -> Entry {
        let notes = notes.into_iter().map(|note| div().quiet(p).pb_3().pr_4().pl(px(56.)).child(note));
        self.entry(plate(p).child(self.line(p, control)).children(notes))
    }

    /// A card that is a link as a whole.
    fn link(&self, p: &Palette, id: &'static str, run: impl Fn(&mut Window, &mut App) + 'static) -> Entry {
        let sign = Icon::new(L::SquareArrowOutUpRight).text_color(p.text_secondary).size(px(14.));
        let el = plate(p)
            .id(id)
            .role(Role::Link)
            .aria_label(self.title.to_string())
            .when_some(self.desc, |d, desc| d.aria_description(desc.to_string()))
            .press(run)
            .cursor_pointer()
            .hover(|look| look.bg(p.pressed))
            .child(self.line(p, sign.into_any_element()));
        self.entry(stop(id, p, Frame::Inside(theme::RADIUS), el))
    }

    /// A card that shows the rows under it when it is pressed; whether it does is kept under `key`.
    fn expander(&self, key: &'static str, p: &Palette, control: Option<AnyElement>, rows: Vec<Under>, cx: &mut App) -> Entry {
        let open = ui(cx).open.contains(key);
        let words = rows.iter().flat_map(|row| [Some(row.title.as_str()), row.desc.as_deref()]).flatten().collect::<Vec<_>>().join(" ");
        let arrow = Icon::new(if open { L::ChevronUp } else { L::ChevronDown }).size(px(14.));
        let end = h_flex()
            .items_center()
            .gap_2()
            // (its own presses are not the card's)
            .children(control.map(|c| div().child(c).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())))
            .child(div().centred().size(px(28.)).child(arrow));
        let id = SharedString::from(format!("exp-{key}"));
        let head = div()
            .id(id.clone())
            .role(Role::Button)
            .aria_label(self.title.to_string())
            .when_some(self.desc, |d, desc| d.aria_description(desc.to_string()))
            .opens(open, move |window, cx| {
                let shown = &mut ui(cx).open;
                if open {
                    shown.remove(key);
                } else {
                    shown.insert(key);
                }
                window.refresh();
            })
            .cursor_pointer()
            .rounded(theme::RADIUS)
            .hover(|look| look.bg(p.pressed))
            .child(self.line(p, end.into_any_element()));
        let mut el = plate(p).child(stop(id, p, Frame::Inside(theme::RADIUS), head));
        if open {
            let rows = rows.into_iter().map(|r| line(p, Place::Under, r.icon, &r.title, r.desc.as_deref(), Some(r.control)));
            el = el.child(div().bg(p.divider).h(px(1.))).child(v_flex().py_1().children(rows));
        }
        self.entry_with(el, &words)
    }
}

/// One of the rows that an expander shows.
struct Under {
    icon: Option<L>,
    title: String,
    desc: Option<String>,
    control: AnyElement,
}

// ---------------------------------------------------------------- the keyboard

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

// ---------------------------------------------------------------- controls

/// What a press on a control does.
type Press = Box<dyn Fn(&mut Window, &mut App)>;

/// A switch with "On" or "Off" before it. Without `flip` it cannot be changed now: it is dimmed, and screen readers
/// say so.
fn switch_or_not(id: ElementId, p: &Palette, on: bool, flip: Option<Press>) -> AnyElement {
    let word = if on { t!("On") } else { t!("Off") };
    let track = name_it(switch_track(p, on, flip.is_some()).id(id.clone()).role(Role::Switch)).switched(on).grayed(flip.is_none());
    let row = h_flex().items_center().gap_3();
    let word = div().text_sm().child(word);
    match flip {
        Some(flip) => {
            let track = track.cursor_pointer().press(flip);
            row.child(word.text_color(p.text_secondary)).child(stop(id, p, Frame::Around(px(15.)), track))
        }
        None => row.opacity(0.6).child(word.text_color(p.text_tertiary)).child(track),
    }
    .into_any_element()
}

fn switch(id: impl Into<ElementId>, p: &Palette, on: bool, flip: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    switch_or_not(id.into(), p, on, Some(Box::new(flip)))
}

fn switch_disabled(id: impl Into<ElementId>, p: &Palette, on: bool) -> AnyElement {
    switch_or_not(id.into(), p, on, None)
}

/// The switch of a setting that is on or off.
pub fn sw(id: &'static str, p: &Palette, on: bool, set: fn(&mut Settings, bool)) -> AnyElement {
    switch(id, p, on, move |_, cx| cfg::update(cx, |s| set(s, !on)))
}

/// The narrowest a list's field is, inside its padding; Quick setup has a narrower one.
const FIELD_MIN: f32 = 180.;

/// A setting that is one of a few values, each with its name.
fn dropdown<T: Copy + PartialEq + 'static, N: Into<SharedString>>(
    id: &'static str,
    p: &Palette,
    current: T,
    values: impl IntoIterator<Item = (T, N)>,
    set: fn(&mut Settings, T),
) -> AnyElement {
    let (values, names): (Vec<T>, Vec<SharedString>) = values.into_iter().map(|(v, name)| (v, name.into())).unzip();
    let chosen = values.iter().position(|v| *v == current);
    list(id, FIELD_MIN, p, names, chosen, move |i, cx| cfg::update(cx, |s| set(s, values[i])))
}

/// A field with the chosen one of `names`, which opens the list of all; `pick` gets the place of the one picked.
fn list(
    id: &'static str,
    min_w: f32,
    p: &Palette,
    names: Vec<SharedString>,
    chosen: Option<usize>,
    pick: impl Fn(usize, &mut App) + 'static,
) -> AnyElement {
    let shown = chosen.map(|i| names[i].clone()).unwrap_or_default();
    let words = h_flex()
        .items_center()
        .gap_2()
        .h(px(30.))
        .min_w(px(min_w))
        .max_w(px(320.))
        .text_color(p.text)
        .text_sm()
        // (the button's own is too low for Segoe UI: the name, cut at its edges, lost the tails of g and y)
        .line_height(px(20.))
        .child(div().flex_1().one_line().child(shown.clone()))
        .child(Icon::new(L::ChevronsUpDown).text_color(p.text_secondary).size(px(14.)));
    let button = Button::new(id).ghost().role(None::<Role>).child(words).framed(p).px_3();
    // For screen readers it is a combo box: the setting, its value and its line. To open it (Expand), the button is
    // pressed where it is drawn. It is always said to be closed, as an open list has the focus itself.
    let place = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
    let opened_at = place.clone();
    let el = name_it(div().id(SharedString::from(format!("{id}-field"))))
        .role(Role::ComboBox)
        .aria_value(shown)
        .aria_expanded(false)
        .on_a11y_action(AccessibleAction::Expand, move |_, window, cx| click_at(opened_at.get().center(), window, cx))
        .relative()
        .child(canvas(move |bounds, _, _| place.set(bounds), |_, _, _, _| {}).absolute().inset_0());
    let pick = std::rc::Rc::new(pick);
    let fill = move |menu: PopupMenu| {
        names.iter().enumerate().fold(menu, |menu, (i, name)| {
            let pick = pick.clone();
            menu.item(PopupMenuItem::new(name.clone()).checked(chosen == Some(i)).on_click(move |_, _, cx| pick(i, cx)))
        })
    };
    Field { id, el, button, fill: Box::new(fill), scroll: page_scroll() }.into_any_element()
}

/// A list's field with its button, which shows itself that it has the keyboard but does not scroll into sight.
#[derive(IntoElement)]
struct Field {
    id: &'static str,
    el: Stateful<Div>,
    button: Button,
    fill: Box<dyn Fn(PopupMenu) -> PopupMenu>,
    scroll: Option<ScrollHandle>,
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { id, el, button, fill, scroll } = self;
        let focus = stop_focus(id, window, cx);
        let scroll = scroll.filter(|_| focus.is_focused(window) && window.last_input_was_keyboard());
        // (the button has no node of its own for screen readers, so the field says that it has the keyboard; as
        // one stop for Tab, not two)
        el.track_focus(&focus.clone().tab_stop(false))
            .child(button.track_focus(&focus).dropdown_menu(move |menu, _, _| fill(menu.scrollable(true).max_h(px(420.)))))
            .when_some(scroll, |d, scroll| d.child(reveal_once(&focus, &scroll)))
    }
}

/// A click with the mouse at `position`, as GPUI makes one for a screen reader's Click where nothing handles that.
fn click_at(position: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    let down = MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false };
    let up = MouseUpEvent { button, position, modifiers, click_count: 1 };
    window.dispatch_event(PlatformInput::MouseDown(down), cx);
    window.dispatch_event(PlatformInput::MouseUp(up), cx);
}

pub fn button(id: &'static str, p: &Palette, label: impl Into<SharedString>, run: impl Fn(&mut Window, &mut App) + 'static) -> AnyElement {
    stop(id, p, Frame::Inside(theme::RADIUS_SM), button_drawn(id, p, label, run))
}

/// A button without its place in Tab's order. Its own words are its name, and the setting's line describes it.
fn button_drawn(
    id: impl Into<ElementId>,
    p: &Palette,
    label: impl Into<SharedString>,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (label, (_, about)) = (label.into(), setting());
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .when_some(about, |d, about| d.aria_description(about))
        .press(run)
        .centred()
        .framed(p)
        .px_4()
        .h(px(32.))
        .cursor_pointer()
        .hover(|look| look.bg(p.pressed))
        .active(|look| look.opacity(0.8))
        .text_sm()
        .child(label)
}

/// The numbers a setting can have: from the first to the second, by the third, written with what follows it.
struct Steps(u32, u32, u32, &'static str);

/// A number between a − and a +. For the keyboard and for screen readers it is one control, the two signs being only
/// for the mouse (left and right of the number in every language).
fn number(id: &'static str, p: &Palette, value: u32, steps: Steps, set: fn(&mut Settings, u32)) -> AnyElement {
    let Steps(min, max, step, unit) = steps;
    let words = format!("{value}{unit}");
    let (down, up) = around(value, (min, max), step);
    let to = move |v: u32, cx: &mut App| cfg::update(cx, |s| set(s, v));
    let sign = |sign: &'static str, v: u32| {
        div()
            .id((id, u32::from(v == up) + 1))
            .centred()
            .framed(p)
            .size(px(30.))
            .cursor_pointer()
            .hover(|look| look.bg(p.pressed))
            .on_click(move |_, _, cx| to(v, cx))
            .child(sign)
    };
    let el = name_it(h_flex().id(id))
        .spins(value, (min, max), step, words.clone(), move |v, _, cx| to(v, cx))
        .on_key_down(move |ev, _, cx| {
            let held = ev.keystroke.modifiers;
            // (+ needs Shift on most keyboards)
            if held.control || held.alt || held.platform {
                return;
            }
            let v = match ev.keystroke.key.as_str() {
                "left" | "down" | "-" => down,
                "right" | "up" | "+" | "=" => up,
                _ => return,
            };
            cx.stop_propagation();
            to(v, cx);
        })
        .items_center()
        .gap_2()
        .child(sign("−", down))
        .child(div().text_sm().text_center().min_w(px(64.)).child(words))
        .child(sign("+", up));
    stop(id, p, Frame::Around(theme::RADIUS), el)
}

// ---------------------------------------------------------------- pages

fn general(p: &Palette, s: &Settings) -> Vec<Entry> {
    let languages = crate::i18n::languages();
    let codes: Vec<&str> = std::iter::once("system").chain(languages.iter().map(|language| language.0)).collect();
    let names = std::iter::once(t!("Use system setting")).chain(languages.iter().map(|language| language.1));
    let names = names.map(SharedString::from).collect();
    let chosen = codes.iter().position(|code| *code == s.language);
    vec![
        card!(
            p,
            L::Languages,
            t!("Language"),
            None,
            list("lang", FIELD_MIN, p, names, chosen, move |i, cx| cfg::update(cx, |s| s.language = codes[i].to_string())),
        ),
        // (rustyfiles' two, there on its page Language and region)
        card!(
            p,
            L::CalendarClock,
            t!("Date format"),
            Some(if cfg!(windows) {
                t!(
                    "Application shows \"5 min ago\" for what is recent and Windows' format for the rest. System uses that format throughout, and Universal looks like this: 2026-11-05 13:45."
                )
            } else {
                t!(
                    "Application shows \"5 min ago\" for what is recent and the system's format for the rest. System uses that format throughout, and Universal looks like this: 2026-11-05 13:45."
                )
            }),
            dropdown(
                "date-format",
                p,
                s.date_format,
                [
                    (DateFormat::Application, t!("Application")),
                    (DateFormat::System, t!("System")),
                    (DateFormat::Universal, t!("Universal")),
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
                [
                    (SizeFormat::Binary, t!("Binary (1 KB = 1024 bytes)")),
                    (SizeFormat::Iec, t!("Binary, IEC names (1 KiB = 1024 bytes)")),
                    (SizeFormat::Decimal, t!("Decimal (1 KB = 1000 bytes)")),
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
                [(StartupPref::Continue, t!("Continue where you left off")), (StartupPref::NewTab, t!("Open the Home page"))],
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
                [(OpenFilesIn::NewTab, t!("In a new tab")), (OpenFilesIn::NewWindow, t!("In a new window"))],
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
            number("recent-max", p, s.recent_files_max, Steps(0, 100, 5, ""), |s, v| s.recent_files_max = v),
        ),
        // (rustyfiles' Web search, with Perplexity in place of its Yandex)
        card!(
            p,
            L::Globe,
            t!("Web search"),
            None,
            dropdown("web-search", p, s.web_search, WebSearch::ALL.iter().map(|w| (*w, w.name())), |s, v| s.web_search = v),
        ),
    ]
}

/// rustyfiles' "Popup menu material" (without its HyperGlass): the menus' own background.
/// Independent of the window's Background material: Automatic is the system's flyout material
/// (Acrylic), as in rustyfiles. Every choice stays offered where there are no materials: each then
/// shows as its own solid colour (`theme::menu_bg`).
fn menu_material_card(p: &Palette, s: &Settings) -> Entry {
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
        Some(t!("The material behind menus and dropdown lists, light or dark like the theme.")),
        dropdown(
            "menu-material",
            p,
            s.menu_material,
            [
                (MenuMaterial::Automatic, t!("Automatic")),
                (MenuMaterial::Mica, "Mica"),
                (MenuMaterial::MicaAlt, "Mica Alt"),
                (MenuMaterial::Acrylic, t!("Acrylic")),
                (MenuMaterial::Solid, t!("Solid")),
            ],
            |s, v| s.menu_material = v,
        ),
        notes,
    )
}

fn backdrop_card(p: &Palette, s: &Settings) -> Entry {
    // (without them the window has its solid color, whatever is chosen)
    let there = theme::materials_available();
    let all = [
        (BackdropPref::Mica, "Mica"),
        (BackdropPref::MicaAlt, "Mica Alt"),
        (BackdropPref::Acrylic, t!("Acrylic")),
        (BackdropPref::Solid, t!("Solid")),
    ];
    let choices = all.into_iter().filter(move |(material, _)| there || *material == BackdropPref::Solid);
    let shown = if there { s.backdrop } else { BackdropPref::Solid };
    let notes = if there { Vec::new() } else { vec![t!("Window materials need Windows 11 version 22H2 or later.").to_string()] };
    card_with_notes!(
        p,
        L::Layers,
        t!("Background material"),
        there.then(|| t!("Mica picks up the color of your wallpaper, and Mica Alt shows more of it.")),
        dropdown("backdrop", p, shown, choices, |s, v| s.backdrop = v),
        notes,
    )
}

/// One of the accent color's choices, `on` the one in use: `look` gives it its shape. Its frame for the keyboard has
/// `round` corners.
fn accent_choice(
    id: impl Into<ElementId>,
    p: &Palette,
    on: bool,
    round: f32,
    look: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
) -> AnyElement {
    let id = id.into();
    stop(id.clone(), p, Frame::Around(px(round)), look(div().id(id).role(Role::Button).switched(on).cursor_pointer()))
}

fn accent_card(p: &Palette, s: &Settings) -> Entry {
    let face = Face {
        icon: L::Palette,
        title: t!("Accent color"),
        desc: Some(if cfg!(windows) {
            t!("The color of buttons, the selection and highlights: Windows', one of the presets, or a color you write.")
        } else {
            t!("The color of buttons, the selection and highlights: the desktop's, one of the presets, or a color you write.")
        }),
    };
    let chosen = theme::parse_hex(&s.accent_color);
    let words = |id: &'static str, name: &'static str, on: bool, run: Press| {
        accent_choice(id, p, on, 8., |d| {
            let d = d.aria_label(name).press(run).centred().framed(p).px_3().h(px(28.)).text_sm().child(name);
            d.when(on, |d| d.border_color(p.accent)).hover(|look| look.bg(p.pressed))
        })
    };
    let system = words(
        "accent-windows",
        if cfg!(windows) { t!("Windows' color") } else { t!("System color") },
        chosen.is_none(),
        Box::new(|_, cx| cfg::update(cx, |s| s.accent_color.clear())),
    );
    let presets = ACCENT_CHOICES.iter().enumerate().map(|(i, &color)| {
        let (name, on) = (format!("#{color:06X}"), chosen == Some(color));
        accent_choice(("accent-choice", i), p, on, 17., |d| {
            // (a preset has no name of its own: screen readers say its color)
            d.aria_label(name.clone())
                .press(move |_, cx| cfg::update(cx, |s| s.accent_color.clone_from(&name)))
                .size(px(24.))
                .rounded_full()
                .bg(rgb(color))
                .border_2()
                .border_color(if on { p.text } else { transparent_black() })
        })
    });
    let written = s.accent_color.clone();
    let own = words(
        "accent-own",
        t!("My own color…"),
        chosen.is_some_and(|color| !ACCENT_CHOICES.contains(&color)),
        Box::new(move |window, cx| own_color_dialog(&written, window, cx)),
    );
    let all = named(face.title, face.desc, || name_it(div().id("accent"))).role(Role::Group);
    let all = all.flex().flex_wrap().justify_end().items_center().gap_2().child(system).children(presets).child(own);
    face.card(p, all.into_any_element(), Vec::new())
}

/// Asks for a color, `written` the one there is. Save leaves the dialog open while what is in its box is none.
fn own_color_dialog(written: &str, window: &mut Window, cx: &mut App) {
    let color = cx.new(|cx| InputState::new(window, cx).default_value(written.to_string()).placeholder("#F7630C"));
    let keyboard = std::cell::Cell::new(Some(color.read(cx).focus_handle(cx)));
    window.open_dialog(cx, move |dialog, window, cx| {
        // (once: the dialog is made again with each frame)
        if let Some(keyboard) = keyboard.take() {
            keyboard.focus(window, cx);
        }
        let words = v_flex()
            .pb(crate::workspace::DIALOG_RING_ROOM)
            .gap_2()
            .child(div().text_sm().child(t!("Six hexadecimal digits after a #, like #F7630C.")))
            .child(Input::new(&color));
        let color = color.clone();
        dialog
            .w(px(380.))
            .bg(Palette::for_window(window, cx).card_bg)
            .text_start(cx)
            .title(t!("Accent color"))
            .child(words)
            .footer(crate::workspace::dialog_footer(t!("Save")))
            .on_ok(move |_, _, cx| {
                let color = theme::parse_hex(&color.read(cx).value());
                if let Some(color) = color {
                    cfg::update(cx, |s| s.accent_color = format!("#{color:06X}"));
                }
                color.is_some()
            })
    });
}

/// The list of themes (Quick setup has it too, in a narrower field).
pub fn theme_field(id: &'static str, min_w: f32, p: &Palette, s: &Settings) -> AnyElement {
    const THEMES: [ThemePref; 4] = [ThemePref::System, ThemePref::Light, ThemePref::Dark, ThemePref::Black];
    let names = [t!("Use system setting"), t!("Light"), t!("Dark"), t!("Black (OLED)")];
    let chosen = THEMES.iter().position(|theme| *theme == s.theme);
    list(id, min_w, p, names.map(SharedString::from).into(), chosen, |i, cx| cfg::update(cx, |s| s.theme = THEMES[i]))
}

/// Turns Compact menus on or off, for Appearance and Quick setup.
pub fn set_compact_menus(s: &mut Settings, on: bool) {
    s.compact_menus = on;
    // (the large buttons on top of the right-click menu go off with it: they are not made for the compact rows)
    if on {
        s.large_context_menu_buttons = false;
    }
}

fn appearance(p: &Palette, s: &Settings, cx: &mut App) -> Vec<Entry> {
    let mut v = vec![card!(p, L::SunMoon, t!("Theme"), None, theme_field("theme", 180., p, s),), accent_card(p, s)];
    // window and menu materials are Windows' (Mica, Acrylic); elsewhere the window is solid
    if cfg!(windows) {
        v.splice(v.len() - 1..v.len() - 1, [backdrop_card(p, s), menu_material_card(p, s)]);
    }
    v.push(heading(p, t!("Window")));
    v.push(card!(
        p,
        L::AppWindow,
        t!("Tabs as wide as their names"),
        Some(t!("Each tab takes the room its name needs, between 72 and 220 pixels, instead of all having the same width.")),
        sw("tabs-fit", p, s.tabs_fit_names, |s, v| s.tabs_fit_names = v),
    ));
    v.push(card!(
        p,
        L::Activity,
        t!("Animations"),
        Some(t!("Tabs open and close smoothly, without keeping you waiting.")),
        dropdown(
            "anim",
            p,
            s.animations,
            [
                (AnimPref::System, if cfg!(windows) { t!("Follow Windows") } else { t!("Follow the system") }),
                (AnimPref::On, t!("On")),
                (AnimPref::Off, t!("Off")),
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
    let buttons: Vec<Under> = rp_core::settings::TOOLBAR_BUTTONS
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
            Under { icon: Some(icon), title: label.to_string(), desc: None, control }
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
        .child(number("line-spacing", p, percent(value), Steps(min, max, 10, "%"), |s, v| s.line_spacing = v as f32 / 100.))
        .child(reset("line-spacing-rustypad", "rustypad", LINE_SPACING_DEFAULT))
        .child(reset("line-spacing-notepad", "Notepad", LINE_SPACING_NOTEPAD))
        .into_any_element()
}

fn editor(p: &Palette, s: &Settings, window: &mut Window, cx: &mut App) -> Vec<Entry> {
    let mut fonts = font_choices(window);
    // the default is a stack of fonts: shown as "Default" with the font it comes to here
    let stack = rp_core::settings::DEFAULT_FONT;
    let default = crate::i18n::tf("Default ({font})", &[("font", &theme::editor_font(window.text_system(), stack))]);
    if s.font_family != stack && !fonts.contains(&s.font_family) {
        fonts.insert(0, s.font_family.clone());
    }
    let shown = std::iter::once(default).chain(fonts.iter().cloned()).map(SharedString::from).collect();
    fonts.insert(0, stack.to_string());
    let chosen = fonts.iter().position(|font| *font == s.font_family);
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
                [
                    (MinimapClick::Line, t!("Jump to the clicked line")),
                    (MinimapClick::Proportional, t!("Jump to the same part of the file")),
                ],
                |s, v| s.minimap_click = v,
            ),
        ),
    ];
    let mut v = vec![
        heading(p, t!("Text")),
        card!(
            p,
            L::Type,
            t!("Font"),
            Some(t!("By default the first installed of the usual monospace fonts, such as Cascadia Mono on Windows 11.")),
            list("font", FIELD_MIN, p, shown, chosen, move |i, cx| cfg::update(cx, |s| s.font_family.clone_from(&fonts[i]))),
        ),
        card!(
            p,
            L::ALargeSmall,
            t!("Font size"),
            None,
            number("font-size", p, s.font_size as u32, Steps(6, 72, 1, " pt"), |s, v| s.font_size = v as f32),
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
        heading(p, t!("Code")),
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
                [
                    (LineNumberHighlight::None, t!("None")),
                    (LineNumberHighlight::Bold, t!("Bold")),
                    (LineNumberHighlight::Underline, t!("Underline")),
                    (LineNumberHighlight::Both, t!("Underline and bold")),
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
        v.extend([heading(p, t!("Spelling")), spelling_card(p, s)]);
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
        heading(p, t!("Math expressions")),
        card!(
            p,
            L::Calculator,
            t!("Evaluate lines that start with ="),
            Some(t!("The result shows as you type, and Enter puts it in place of the line, as in Excel. Esc hides it, and Enter then only starts a new line.")),
            sw("calc-lines", p, s.evaluate_lines, |s, v| s.evaluate_lines = v),
        ),
        power_rules_card("power-rules", p, s),
        heading(p, t!("Typing")),
        card!(
            p,
            L::ListIndentIncrease,
            t!("Tab size"),
            Some(t!("Columns per indent level.")),
            number("tab-size", p, s.tab_size as u32, Steps(1, 16, 1, ""), |s, v| s.tab_size = v as u8),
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
        number("large", p, s.large_file_mb, Steps(1, 1024, 8, " MB"), |s, v| s.large_file_mb = v),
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

fn spelling_card(p: &Palette, s: &Settings) -> Entry {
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

fn spell_language_card(p: &Palette, s: &Settings) -> Entry {
    // (the first: none of its own; one that is no longer installed stays on the list while it is chosen)
    let mut tags = vec![String::new()];
    tags.extend_from_slice(crate::spelling::languages());
    if !tags.contains(&s.spell_language) {
        tags.push(s.spell_language.clone());
    }
    let desc = if cfg!(windows) {
        t!("The dictionary to check with. The list shows the languages installed in Windows.")
    } else {
        t!("The dictionary to check with. The list shows the Hunspell dictionaries installed on the system.")
    };
    let names =
        tags.iter().map(|tag| if tag.is_empty() { t!("Same as the app").into() } else { crate::spelling::dictionary_name(tag).into() });
    let (names, chosen) = (names.collect(), tags.iter().position(|tag| *tag == s.spell_language));
    let field = || list("spell-lang", FIELD_MIN, p, names, chosen, move |i, cx| cfg::update(cx, |s| s.spell_language.clone_from(&tags[i])));
    card!(p, L::Languages, t!("Spelling language"), Some(desc), field())
}

fn files(p: &Palette, s: &Settings, cx: &mut App) -> Vec<Entry> {
    let delay_children = vec![sub_row!(
        t!("Delay"),
        Some(t!("How long after the last change the file is saved.")),
        dropdown(
            "autosave-delay",
            p,
            s.autosave_delay_ms,
            [500u32, 1000, 2000, 5000, 10000, 30000, 60000]
                .into_iter()
                .map(|ms| (ms, if ms < 1000 { format!("{ms} ms") } else { format!("{} s", ms / 1000) })),
            |s, v| s.autosave_delay_ms = v,
        ),
    )];
    let assoc_on = rp_win::assoc::is_registered();
    let notepad_on = rp_win::notepad::is_redirected();
    let mut v = vec![
        heading(p, t!("Saving")),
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
                [
                    (AutoSaveMode::Off, t!("Off")),
                    (AutoSaveMode::AfterDelay, t!("After a delay")),
                    (AutoSaveMode::OnFocusChange, t!("When the editor loses focus")),
                    (AutoSaveMode::OnWindowChange, t!("When the window loses focus")),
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
        heading(p, t!("New documents")),
        card!(
            p,
            L::Binary,
            t!("Encoding"),
            Some(t!("Used for new documents. Opened files keep the encoding they are in.")),
            dropdown(
                "def-enc",
                p,
                s.default_encoding,
                TextEncoding::choices().into_iter().take(4).map(|e| (e, crate::menus::encoding_label(e))),
                |s, v| s.default_encoding = v
            ),
        ),
        card!(
            p,
            L::TextWrap,
            t!("Line ending"),
            Some(t!("Used for new documents. Opened files keep their own.")),
            dropdown("def-eol", p, s.default_eol, Eol::ALL.iter().map(|e| (*e, e.display_name())), |s, v| s.default_eol = v),
        ),
    ];
    // Linux: "Open with" goes through the applications menu entry, which only an installed copy
    // writes (rp_win::desktop); the Notepad redirect is Windows' alone
    if !cfg!(windows) && !rp_win::desktop::integrates() {
        return v;
    }
    v.push(heading(p, if cfg!(windows) { t!("Windows") } else { t!("Desktop") }));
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
fn evaluator(p: &Palette, s: &Settings, cx: &mut App) -> Vec<Entry> {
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
                let button = button_drawn("evaluator-keys", p, shown.clone(), |window, cx| wait_for_keys(EVALUATOR_KEYS, window, cx))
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
fn power_rules_card(id: &'static str, p: &Palette, s: &Settings) -> Entry {
    card!(
        p,
        L::Superscript,
        t!("Rules for powers"),
        Some(t!("In Excel, -2^2 is 4 and 2^3^2 is 64. In most programming languages, as in mathematics, they are -4 and 512.")),
        dropdown(id, p, s.power_rules, [(PowerRules::Excel, "Excel"), (PowerRules::Programming, t!("Programming languages"))], |s, v| s
            .power_rules =
            v,),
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

/// Waits for the new keys of `what`, a command or the evaluator's shortcut (`Ui::capturing`): the keyboard goes to
/// Settings itself, and comes back to where it was with the keys (`capture_key`).
fn wait_for_keys(what: &'static str, window: &mut Window, cx: &mut App) {
    let from = window.focused(cx);
    let ui = ui(cx);
    ui.capturing = Some(what);
    ui.before_keys = from.filter(|from| ui.keys_focus.as_ref() != Some(from));
    let to = ui.keys_focus.clone();
    if let Some(to) = to {
        window.focus(&to, cx);
    }
    window.refresh();
}

/// The Actions page: one card with every command and its keys, group by group.
fn actions_page(p: &Palette, s: &Settings, scroll: &ScrollHandle, window: &mut Window, cx: &mut App) -> Vec<Entry> {
    let face = Face {
        icon: L::Keyboard,
        title: t!("Keyboard shortcuts"),
        desc: Some(t!(
            "Click a command, then press the keys you want for it. Backspace removes its shortcut, Esc leaves it as it is, and ↺ brings back the original."
        )),
    };
    let taken = rp_core::keymap::conflicts(&s.keybindings);
    let commands = rp_core::keymap::effective(&s.keybindings);
    let first = stop_focus(("kb-stop", 0usize), window, cx);
    let mut groups = v_flex();
    let mut at = 0;
    for commands in commands.chunk_by(|a, b| a.0.group == b.0.group) {
        let name = crate::i18n::t(commands[0].0.group.label());
        let title = div()
            .id(SharedString::from(format!("kb-group-{name}")))
            .role(Role::Heading)
            .aria_level(3)
            .aria_label(name)
            .quiet(p)
            .font_weight(FontWeight::SEMIBOLD)
            .pt_3()
            .px_4()
            .child(name);
        let mut rows = div().flex().flex_wrap().gap_y_0p5().gap_x_6().py_3().px_4();
        for (command, keys) in commands {
            let other = taken.get(command.action).and_then(|other| rp_core::keymap::command(other));
            let shortcut = Shortcut {
                command,
                keys: keys.iter().map(|k| rp_core::keymap::pretty(k)).collect::<Vec<_>>().join("  "),
                changed: s.keybindings.contains_key(command.action),
                clash: other.map(|other| format!("{} {}", t!("Same shortcut:"), crate::actions::label(other, cx))),
                waiting: ui(cx).capturing == Some(command.action),
            };
            rows = rows.child(shortcut.row(at, p, scroll, window, cx));
            at += 1;
        }
        groups = groups.child(title).child(rows);
    }
    let restore_all = (!s.keybindings.is_empty()).then(|| {
        let keyboard = stop_focus("kb-reset-all-stop", window, cx);
        // (it goes when nothing is changed any more: the keyboard goes to the first command)
        let button = button_drawn("kb-reset-all", p, t!("Restore all"), move |window, cx| {
            cfg::update(cx, |s| s.keybindings.clear());
            window.focus(&first, cx);
        });
        tab_stop(button, &keyboard, p, Some(scroll), window).into_any_element()
    });
    let head = line(p, Place::Card, Some(face.icon), face.title, face.desc, restore_all);
    vec![face.entry(plate(p).child(head).child(div().bg(p.divider).h(px(1.))).child(groups))]
}

/// A command on the Actions page.
struct Shortcut {
    command: &'static rp_core::keymap::Command,
    /// Its keys as they are written, none when it has no shortcut.
    keys: String,
    /// They are not its default ones.
    changed: bool,
    /// Which other command has them too.
    clash: Option<String>,
    /// The next keys pressed will be its own.
    waiting: bool,
}

impl Shortcut {
    /// The command's row, a button that waits for new keys, the `i`th on the page.
    fn row(self, i: usize, p: &Palette, scroll: &ScrollHandle, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let (action, name) = (self.command.action, crate::actions::label(self.command, cx));
        let shown = match self.keys.as_str() {
            _ if self.waiting => t!("Press keys…").to_string(),
            "" => "—".to_string(),
            keys => keys.to_string(),
        };
        let clash = self.clash.filter(|_| !self.waiting);
        let (edge, ink) = match clash {
            Some(_) => (p.danger, p.danger),
            None if self.waiting || self.changed => (p.border, p.accent),
            None => (p.border, p.text_secondary),
        };
        let heard = [Some(shown.clone()), clash.clone()].into_iter().flatten().collect::<Vec<_>>().join(". ");
        let keyboard = stop_focus(("kb-stop", i), window, cx);
        let undo_keyboard = stop_focus(("kb-reset-stop", i), window, cx);
        let undo = (self.changed && !self.waiting).then(|| {
            // (it goes with the change it takes back, so the keyboard goes to the command)
            let back_to = keyboard.clone();
            let undo = div()
                .id(("kb-reset", i))
                .role(Role::Button)
                .aria_label(t!("Restore default"))
                .aria_description(name.clone())
                .press(move |window, cx| {
                    // (the row's own press would wait for new keys)
                    cx.stop_propagation();
                    cfg::update(cx, |s| {
                        s.keybindings.remove(action);
                    });
                    window.focus(&back_to, cx);
                    window.refresh();
                })
                .quiet(p)
                .px_1()
                .rounded(theme::RADIUS_SM)
                .hover(|look| look.bg(p.pressed))
                .child("↺");
            tab_stop(undo, &undo_keyboard, p, Some(scroll), window)
        });
        let keys = div().border_1().border_color(edge).rounded(px(4.)).py_0p5().px_2().text_xs().text_color(ink).child(shown);
        let keys = h_flex().id(("kb-keys", i)).items_center().gap_1().when_some(clash, |d, clash| d.tip(clash)).child(keys).children(undo);
        let row = h_flex()
            .id(("kb", i))
            .role(Role::Button)
            .aria_label(name.clone())
            .aria_description(heard)
            .press(move |window, cx| wait_for_keys(action, window, cx))
            .items_center()
            .justify_between()
            .h(px(32.))
            .w(px(380.))
            .px_2()
            .rounded(theme::RADIUS_SM)
            .cursor_pointer()
            .hover(|look| look.bg(p.pressed))
            .when(self.waiting, |d| d.bg(p.selection))
            .text_sm()
            .child(name)
            .child(keys);
        tab_stop(row, &keyboard, p, Some(scroll), window)
    }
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

fn advanced(p: &Palette, s: &Settings) -> Vec<Entry> {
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
            Some(t!("rustypad waits in the notification area, ready to open a window at once")),
            sw("background", p, s.run_in_background, |s, v| s.run_in_background = v),
        ));
    }
    v.push(heading(p, t!("Settings")));
    let link = |id, icon, title, desc, run: fn(&mut Window, &mut App)| Face { icon, title, desc }.link(p, id, run);
    v.push(link("edit-file", L::FilePen, t!("Edit settings file"), Some(t!("settings.toml opens in rustypad")), |window, cx| {
        let Some(path) = rp_core::paths::settings_file() else { return };
        // (as they are now, also when nothing was changed yet and there is no file)
        let _ = cfg::get(cx).save(rp_core::latest::Turn::next());
        window.dispatch_action(Box::new(crate::OpenPath(path.display().to_string())), cx);
    }));
    v.push(link("export", L::Upload, t!("Export settings"), None, |_, cx| export_settings(cx)));
    v.push(link("import", L::Download, t!("Import settings"), None, |_, cx| import_settings(cx)));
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
    let folder = rp_core::paths::local_dir().map(|dir| dir.display().to_string());
    v.push(link("open-data", L::FolderOpen, t!("Open log and settings folder"), folder.as_deref(), |_, _| {
        if let Some(dir) = rp_core::paths::local_dir() {
            let _ = std::fs::create_dir_all(&dir);
            rp_win::system::open_url(&dir.display().to_string());
        }
    }));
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
fn about_wordmark(p: &Palette) -> Entry {
    use crate::assets::{WORDMARK, WORDMARK_HEIGHT, WORDMARK_ON_LIGHT, wordmark_aspect};
    Entry::unsearched(
        div().id("about-wordmark").role(Role::Image).aria_label("rustypad").px_1().pt_2().pb_3().child(
            img(if p.dark { WORDMARK } else { WORDMARK_ON_LIGHT }).h(px(WORDMARK_HEIGHT)).w(px(WORDMARK_HEIGHT * wordmark_aspect())),
        ),
    )
}

/// What Settings › About names of what others made, with its license. `THIRD_PARTY_NOTICES` has all of it.
const LIBRARIES: &[(&str, &str)] = &[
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
    // (the Linux program alone has these two in it)
    #[cfg(target_os = "linux")]
    ("spellbook", "MPL-2.0"),
    #[cfg(target_os = "linux")]
    ("FreeType", "FreeType License"),
];

/// The app's name with its version, which Copy puts on the clipboard for a bug report.
fn version_card(p: &Palette) -> Entry {
    const APP: &str = "rustypad";
    let number = crate::installer::version_full();
    let version = format!("{} {number}", t!("Version:"));
    let about = t!("A fast text editor with syntax highlighting.");
    let heard = format!("{version}. {about}");
    let (heard, copy) = named(APP, Some(&heard), || {
        let copied = format!("{APP} {number}");
        let copy = move |_: &mut Window, cx: &mut App| cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
        (words("about-words"), button("copy-ver", p, t!("Copy"), copy))
    });
    let shown = v_flex()
        .min_w_0()
        .flex_1()
        .child(div().font_weight(FontWeight::SEMIBOLD).text_base().child(APP))
        .children([version.clone(), about.to_string()].map(|line| div().quiet(p).child(line)));
    let icon = Icon::new(L::FileCode).flex_shrink_0().text_color(p.text).size(px(18.));
    let row = h_flex().items_center().gap_4().py_3().px_4().child(icon).child(shown).child(heard).child(copy);
    Entry { el: plate(p).child(row).into_any_element(), words: Some(format!("{APP} {version}")) }
}

fn about(p: &Palette, s: &Settings, cx: &mut App) -> Vec<Entry> {
    let web = |page: &'static str| move |_: &mut Window, _: &mut App| rp_win::system::open_url(&format!("{}{page}", rp_core::REPO_URL));
    let link = |id, icon, title, desc, page| Face { icon, title, desc }.link(p, id, web(page));
    let next_betas_too = crate::installer::is_beta(env!("CARGO_PKG_VERSION")) && !s.beta_updates;
    let libraries = LIBRARIES.iter().enumerate().map(|(i, &(name, license))| Under {
        icon: None,
        title: name.to_string(),
        desc: Some(license.to_string()),
        control: named(name, Some(license), || words(("lib", i)).into_any_element()),
    });
    vec![
        about_wordmark(p),
        version_card(p),
        update_card(p),
        card!(
            p,
            L::Download,
            t!("Download updates automatically"),
            Some(t!("rustypad looks for new versions while you work. What it has downloaded is installed the next time it starts.")),
            sw("auto-upd", p, s.auto_update, |s, v| s.auto_update = v),
        ),
        card!(
            p,
            L::Sparkles,
            t!("Take beta versions too"),
            Some(if next_betas_too {
                t!("You are running a beta. Until the stable version is out you get newer betas, even with this off.")
            } else {
                t!("Try what is new before everyone else, at the risk of a few bugs. Otherwise you get stable versions only.")
            }),
            sw("beta-upd", p, s.beta_updates, |s, v| s.beta_updates = v),
        ),
        heading(p, "GitHub"),
        link("gh-star", L::Star, t!("Star it on GitHub"), Some(t!("If rustypad is useful to you, it helps others find it.")), ""),
        Face {
            icon: L::Coffee,
            title: t!("Buy a coffee for the developer"),
            desc: Some(t!("rustypad is the work of one person. A coffee is a nice way to say thanks.")),
        }
        .link(p, "coffee", |_, _| rp_win::system::open_url(rp_core::DONATE_URL)),
        link("gh-issue", L::MessageSquare, t!("Report a bug or suggest something"), None, "/issues/new"),
        link("gh-notes", L::ScrollText, t!("Release notes"), None, RELEASES),
        heading(p, t!("Companion")),
        Face { icon: L::FolderOpen, title: "rustyfiles", desc: Some(t!("The fast file manager rustypad is made to go with.")) }.link(
            p,
            "rustyfiles",
            |_, _| rp_win::system::open_url("https://rustyfiles.com"),
        ),
        heading(p, t!("Open source")),
        expander!("libs", p, L::Library, t!("Third-party libraries"), None, None, libraries.collect(), cx),
    ]
}

/// The releases' page in the repository.
const RELEASES: &str = "/releases";

fn help(p: &Palette) -> Vec<Entry> {
    vec![card!(
        p,
        L::WandSparkles,
        t!("Quick setup"),
        Some(t!("At the top of the Home page, a few settings to start with.")),
        button("quick-setup", p, t!("Show on Home"), |window, cx| window.dispatch_action(Box::new(crate::ShowQuickSetup), cx)),
    )]
}

/// How the updates stand, with the button for what can be done about it. A download fills the card's
/// background from the left as it comes; an update that is ready has the whole card in the accent colour.
fn update_card(p: &Palette) -> Entry {
    use crate::installer::State;
    /// The button's words and what it does.
    type Offer = Option<(&'static str, fn(&mut Window, &mut App))>;
    const ID: &str = "upd";
    let state = crate::installer::state();
    let check: Offer = Some((t!("Check for updates"), |window, cx| {
        crate::installer::check_now(cx);
        window.refresh();
    }));
    let get: Offer = Some((t!("Releases page"), |_, _| rp_win::system::open_url(&format!("{}{RELEASES}", rp_core::REPO_URL))));
    let restart: Offer = Some((t!("Restart and update"), |_, cx| crate::installer::restart_to_update(cx)));
    let (icon, words_shown, offer) = match &state {
        // on Linux only the AppImage updates itself; the tar.gz and other copies do not
        State::NotInstalled if cfg!(not(windows)) => {
            (L::RefreshCw, t!("Only the AppImage updates itself: get updates for this copy from GitHub.").to_string(), get)
        }
        State::NotInstalled => (
            L::RefreshCw,
            t!("rustypad can't update itself here because the setup didn't install it. New versions are on GitHub.").to_string(),
            get,
        ),
        State::InOtherApp => (
            L::RefreshCw,
            t!("Another app started rustypad, so it can't update now. Exit rustypad and open it from the Start menu.").to_string(),
            None,
        ),
        State::Idle => (L::RefreshCw, t!("Updates come from GitHub.").to_string(), check),
        State::UpToDate => (L::RefreshCw, t!("rustypad is up to date.").to_string(), check),
        State::Failed(why) => (L::RefreshCw, format!("{} {why}", t!("Could not check:")), check),
        State::Checking => (L::RefreshCw, t!("Checking…").to_string(), None),
        State::Downloading(version, percent) => (L::Download, format!("{} {version} · {percent}%", t!("Downloading:")), None),
        State::Ready(version) => {
            (L::CircleCheck, format!("{} {version}. {}", t!("Downloaded:"), t!("It is applied when you restart.")), restart)
        }
    };
    let face = Face { icon, title: t!("Updates"), desc: Some(&words_shown) };
    let control = named(face.title, face.desc, || match offer {
        Some((label, run)) => button(ID, p, label, run),
        // (in the button's place, so that the keyboard is on the button again when it is back)
        None => stop(ID, p, Frame::Hidden, words("upd-words")),
    });
    let mut el = plate(p).relative().overflow_hidden();
    match state {
        State::Ready(_) => el = el.bg(p.accent.opacity(0.10)).border_color(p.accent.opacity(0.6)),
        State::Downloading(_, percent) => {
            let come = relative(f32::from(percent) / 100.);
            el = el.child(div().absolute().left_0().top_0().bottom_0().w(come).bg(p.accent.opacity(0.16)));
        }
        _ => {}
    }
    face.entry(el.child(face.line(p, control)))
}

fn build_page(page: Page, p: &Palette, s: &Settings, scroll: &ScrollHandle, window: &mut Window, cx: &mut App) -> Vec<Entry> {
    match page {
        Page::General => general(p, s),
        Page::Appearance => appearance(p, s, cx),
        Page::Editor => editor(p, s, window, cx),
        Page::Files => files(p, s, cx),
        Page::Evaluator => evaluator(p, s, cx),
        Page::Actions => actions_page(p, s, scroll, window, cx),
        Page::Advanced => advanced(p, s),
        Page::About => about(p, s, cx),
        Page::Help => help(p),
    }
}

/// The settings on every page whose words have all of `query`'s in them, one that is on two pages only once.
fn found(query: &str, p: &Palette, s: &Settings, scroll: &ScrollHandle, window: &mut Window, cx: &mut App) -> Vec<Entry> {
    let query = query.to_lowercase();
    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    for (page, ..) in pages() {
        entries.extend(build_page(*page, p, s, scroll, window, cx).into_iter().filter(|entry| {
            let Some(words) = entry.words.as_ref().map(|words| words.to_lowercase()) else { return false };
            query.split_whitespace().all(|word| words.contains(word)) && seen.insert(words)
        }));
    }
    if entries.is_empty() {
        entries.push(Entry::unsearched(div().text_sm().text_color(p.text_secondary).py_4().child(t!("No setting matches"))));
    }
    entries
}

// ---------------------------------------------------------------- the page

pub fn render(p: &Palette, scroll: &ScrollHandle, window: &mut Window, cx: &mut App) -> AnyElement {
    render_page(p, scroll, false, window, cx)
}

/// The search box, made once for all windows.
fn search_box(window: &mut Window, cx: &mut App) -> Entity<InputState> {
    if let Some(made) = &ui(cx).search {
        return made.clone();
    }
    let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Search settings")));
    cx.observe(&input, |_, cx| cx.refresh_windows()).detach();
    ui(cx).search.insert(input).clone()
}

/// What has the keyboard while a command waits for its keys, made once with what looks at every key.
fn keys_focus(cx: &mut App) -> FocusHandle {
    if let Some(made) = &ui(cx).keys_focus {
        return made.clone();
    }
    // before the shortcuts: a key that a command has already would run it otherwise
    let looks = cx.intercept_keystrokes(|ev, window, cx| {
        if capture_key(&ev.keystroke, window, cx) {
            cx.stop_propagation();
        }
    });
    looks.detach();
    let handle = cx.focus_handle();
    ui(cx).keys_focus.insert(handle).clone()
}

/// The page, in a tab or in the pop-up (`in_popup`: more room at the window's side of the list).
fn render_page(p: &Palette, scroll: &ScrollHandle, in_popup: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let keyboard = keys_focus(cx);
    // the keyboard went elsewhere (the search box, Settings closed and opened again): no longer waiting
    if window.is_window_active() && ui(cx).capturing.is_some() && !keyboard.is_focused(window) {
        ui(cx).capturing = None;
    }
    forget_revealed(window, cx);
    let search = search_box(window, cx);
    let query = search.read(cx).value().trim().to_string();
    let page = current_page(cx);
    let s = cfg::get(cx).clone();
    let (title, entries) = in_page(scroll, || {
        if query.is_empty() {
            let name = pages().find(|entry| entry.0 == page).map_or("", |entry| entry.2);
            (crate::i18n::t(name), build_page(page, p, &s, scroll, window, cx))
        } else {
            (t!("Search results"), found(&query, p, &s, scroll, window, cx))
        }
    });
    let heading = div()
        .id("settings-title")
        .role(Role::Heading)
        .aria_level(1)
        .aria_label(title)
        .font_weight(FontWeight::SEMIBOLD)
        .text_xl()
        .pb_2()
        .child(title);
    let column = v_flex().max_w(px(980.)).w_full().gap_2().px_6().pt_5().pb_8().child(heading).children(entries.into_iter().map(|e| e.el));
    let nav = Nav { p, search: &search, scroll, open: query.is_empty().then_some(page), in_popup };
    crate::i18n::row()
        .size_full()
        .track_focus(&keyboard)
        // for what Tab does not stop at (notes, the list of libraries)
        .on_key_down(page_keys(scroll))
        .child(nav.render(window, cx))
        .child(
            div()
                .relative()
                .h_full()
                .min_w_0()
                .flex_1()
                .child(div().id("settings-page").track_scroll(scroll).overflow_y_scroll().size_full().child(column)),
        )
        .into_any_element()
}

/// The list of pages with the search box over it, or in a narrow window only the pages' icons.
struct Nav<'a> {
    p: &'a Palette,
    search: &'a Entity<InputState>,
    scroll: &'a ScrollHandle,
    /// The page shown, none while the search's results are.
    open: Option<Page>,
    in_popup: bool,
}

impl Nav<'_> {
    fn render(&self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = self.p;
        let icons_only = f32::from(window.viewport_size().width) < NAV_STRIP_BELOW;
        let edge = if self.in_popup { POPUP_NAV_EDGE } else { NAV_PAD };
        let width = edge + if icons_only { NAV_STRIP_W } else { NAV_W } - NAV_PAD;
        let entries: Vec<_> = pages().enumerate().map(|(i, page)| self.entry(i, page, icons_only, window, cx)).collect();
        let top = (!icons_only).then(|| {
            let title = div().font_weight(FontWeight::SEMIBOLD).text_xl().px_2().pb_3().child(t!("Settings"));
            let glass = Icon::new(L::Search).flex_shrink_0().text_color(p.text_secondary).size(px(14.));
            let input = Input::new(self.search).cleanable(true).appearance(false);
            [title, h_flex().framed(p).items_center().gap_1().h(px(32.)).px_2().mb_2().child(glass).child(input)]
        });
        // (for screen readers a list of tabs, one per page)
        v_flex()
            .id("settings-nav")
            .role(Role::TabList)
            .aria_label(t!("Settings"))
            .overflow_y_scroll()
            .flex_shrink_0()
            .h_full()
            .w(px(width))
            .gap_0p5()
            .pt_5()
            .px(px(NAV_PAD))
            .map(|d| if crate::i18n::rtl() { d.pr(px(edge)) } else { d.pl(px(edge)) })
            .children(top.into_iter().flatten())
            .children(entries)
    }

    fn entry(
        &self,
        i: usize,
        &(page, icon, name, _): &(Page, L, &'static str, &'static str),
        icons_only: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let (p, on, name) = (self.p, self.open == Some(page), crate::i18n::t(name));
        let keyboard = stop_focus(("set-nav-stop", i), window, cx);
        let (search, scroll) = (self.search.clone(), self.scroll.clone());
        let el = crate::i18n::row()
            .id(("set-nav", i))
            .role(Role::Tab)
            .aria_label(name)
            .aria_selected(on)
            .aria_position_in_set(i + 1)
            .aria_size_of_set(pages().count())
            .press(move |window, cx| {
                search.update(cx, |search, cx| search.set_value("", window, cx));
                // (the pages share one scroll position: a new one starts at its top)
                scroll.set_offset(Point::default());
                open_page(page, cx);
                window.refresh();
            })
            .relative()
            .items_center()
            .gap_3()
            .h(px(36.))
            .rounded(theme::RADIUS_SM)
            .cursor_pointer()
            .text_sm()
            .child(Icon::new(icon).text_color(if on { p.accent } else { p.text_secondary }).size(px(16.)));
        let el = if icons_only { el.justify_center().tip(name) } else { el.px_3().child(div().one_line().child(name)) };
        let el = if on {
            let mark = div().absolute().top(px(8.)).bottom(px(8.)).w(px(3.)).rounded(px(1.5)).bg(p.accent);
            el.bg(p.selection).child(if crate::i18n::rtl() { mark.right_0() } else { mark.left_0() })
        } else {
            el.hover(|look| look.bg(p.hover))
        };
        tab_stop(el, &keyboard, p, None, window)
    }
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
    let close = icon_button("settings-close", p, L::X, t!("Close"), 32., 16.)
        .aria_keyshortcuts("Escape")
        .tip(t!("Close"))
        .on_press(cx, |ws, window, cx| ws.close_settings(window, cx))
        .absolute()
        .top_2();
    let close = if crate::i18n::rtl() { close.left_2() } else { close.right_2() };
    let size = dialog_size(window);
    let card = dialog_card("settings-card", p, theme::popup_bg(p))
        .relative()
        .w(size.width)
        .h(size.height)
        .child(render_page(p, scroll, true, window, cx))
        .child(close);
    // (an open list takes its Escape itself by a binding, the shortcut being recorded by `capture_key`)
    let keys = cx.listener(|ws, ev: &KeyDownEvent, window, cx| {
        if ev.keystroke.key == "escape" && !ev.keystroke.modifiers.modified() {
            cx.stop_propagation();
            ws.close_settings(window, cx);
        }
    });
    modal("settings-layer", t!("Settings"), "SettingsPopup", focus, card, keys, cx)
}
