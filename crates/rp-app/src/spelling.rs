//! Spell checking and auto-correction in the editor (opt-in: Settings > Editor > Spelling). The
//! checking is the system's (`rp_win::spell`: Windows' own dictionaries, as in Notepad); which
//! parts of a file are prose is `rp_core::spell`'s. This module picks the dictionary, draws the
//! wavy underlines; the suggestions are in the editor's right-click menu (`ctx_menu`). The Spelling
//! submenu (the switches and the dictionary's language) is made here, for the right-click menu and
//! for the status bar's spelling part, which opens the same items.

use std::rc::Rc;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::*;

use crate::ctx_menu::Item;
use crate::t;
use gpui_kit::assets::IconName as L;

/// Replaces the misspelled word under the cursor (a suggestion from the right-click menu).
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = rustypad, no_json)]
pub struct ReplaceMisspelling(pub String);

/// Adds a word to the user's dictionary (shared with the other apps of the system).
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = rustypad, no_json)]
pub struct AddToDictionary(pub String);

/// Stops flagging a word until rustypad is closed.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = rustypad, no_json)]
pub struct IgnoreWord(pub String);

static LANGS: OnceLock<Vec<String>> = OnceLock::new();

/// The system's dictionary languages, read once (the first call starts the spell service, and
/// waits for it: call `loaded_languages` on the UI thread).
pub fn languages() -> &'static [String] {
    LANGS.get_or_init(rp_win::spell::languages)
}

/// The dictionary languages if they have been read, else `None` while they are read in the
/// background (started by the first call; the windows are drawn again once they are known). On
/// Windows the first read starts the COM spell service, which must not hold up the UI thread.
pub fn loaded_languages(cx: &mut App) -> Option<&'static [String]> {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if let Some(langs) = LANGS.get() {
        return Some(langs);
    }
    if !STARTED.swap(true, Ordering::SeqCst) {
        cx.spawn(async move |cx| {
            cx.background_executor().spawn(async { languages().len() }).await;
            cx.update(|cx| cx.refresh_windows());
        })
        .detach();
    }
    None
}

/// Whether the Spelling submenu and the status bar's part are offered: spell checking is ported to
/// this system and it has a dictionary (on Windows the menu is offered while the list is still
/// being read, as before; Settings says why a system has none).
pub fn offered(cx: &mut App) -> bool {
    rp_win::spell::PORTED && (cfg!(windows) || loaded_languages(cx).is_some_and(|l| !l.is_empty()))
}

/// A dictionary's name in the lists: the language's own name and its tag ("Polski (pl-PL)"), or
/// the tag alone for a language the app has no name for.
pub fn dictionary_name(tag: &str) -> String {
    let native = crate::i18n::native_name(tag);
    if native == "?" { tag.to_string() } else { format!("{native} ({tag})") }
}

/// The dictionary in use, as its tag in the Spelling submenu ("en-US", "pl-PL"), for the status bar
/// once the list is known.
pub fn current_tag(setting: &str, cx: &mut App) -> Option<String> {
    pick(setting, crate::i18n::current_code(), loaded_languages(cx)?)
}

/// The items of the Spelling submenu: Spell checking, Autocorrect where the system has it (Windows),
/// Check strings in code, and at the end the dictionary's language under its heading ("Same as the app" or one of the
/// system's dictionaries). The languages are left out while the dictionaries are still being read.
pub fn menu_items(s: &rp_core::settings::Settings, cx: &mut App) -> Vec<Item> {
    let toggle = |label: &str, icon: L, on: bool, set: fn(&mut rp_core::settings::Settings, bool)| Item::Action {
        label: label.to_string().into(),
        icon: Some(icon),
        checked: on,
        enabled: true,
        hint: None,
        note: None,
        run: Rc::new(move |_, cx| crate::settings::update(cx, |s| set(s, !on))),
    };
    let mut items = vec![toggle(t!("Spell checking"), L::SpellCheck, s.spell_check, |s, v| s.spell_check = v)];
    if rp_win::spell::AUTOCORRECT {
        items.push(toggle(t!("Autocorrect"), L::WandSparkles, s.auto_correct, |s, v| s.auto_correct = v));
    }
    items.push(toggle(t!("Check strings in code"), L::Quote, s.spell_check_strings, |s, v| s.spell_check_strings = v));
    if let Some(langs) = loaded_languages(cx).filter(|l| !l.is_empty()) {
        let choice = |label: String, checked: bool, tag: String| Item::Action {
            label: label.into(),
            icon: None,
            checked,
            enabled: true,
            hint: None,
            note: None,
            run: Rc::new(move |_, cx| {
                let tag = tag.clone();
                crate::settings::update(cx, move |s| s.spell_language = tag)
            }),
        };
        let current = s.spell_language.as_str();
        let mut list = vec![choice(t!("Same as the app").to_string(), current.is_empty(), String::new())];
        list.extend(langs.iter().map(|tag| choice(dictionary_name(tag), tag.eq_ignore_ascii_case(current), tag.clone())));
        // (inline under a heading, not a submenu of its own: in the right-click menu this list is
        // already a submenu, and the app's menus open one level of submenus)
        items.push(Item::Separator);
        items.push(Item::Label(t!("Spelling language").into()));
        items.extend(list);
    }
    items
}

/// The dictionary to use: the one chosen in Settings, else the UI language's, else English,
/// else the first the system has. `None` when the system has no spell checker.
pub fn resolve(setting: &str, ui_code: &str) -> Option<String> {
    pick(setting, ui_code, languages())
}

fn pick(setting: &str, ui_code: &str, available: &[String]) -> Option<String> {
    let has = |tag: &str| available.iter().find(|l| l.eq_ignore_ascii_case(tag)).cloned();
    let same_language = |tag: &str| {
        let lang = tag.split('-').next().unwrap_or("");
        available.iter().find(|l| l.split('-').next().is_some_and(|x| x.eq_ignore_ascii_case(lang))).cloned()
    };
    if !setting.is_empty()
        && let Some(l) = has(setting)
    {
        return Some(l);
    }
    let ui = if ui_code == "en" { "en-US" } else { ui_code };
    has(ui).or_else(|| same_language(ui)).or_else(|| has("en-US")).or_else(|| same_language("en")).or_else(|| available.first().cloned())
}

/// The red of the wavy underlines (misspelled words, and the status bar's spelling part).
pub fn underline_color(dark: bool) -> Hsla {
    rgb(if dark { 0xFF6B6B } else { 0xD13438 }).into()
}

/// The wavy red underline of a misspelled word.
pub fn underline(dark: bool) -> HighlightStyle {
    let red = underline_color(dark);
    HighlightStyle { underline: Some(UnderlineStyle { thickness: px(1.), color: Some(red), wavy: true }), ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::pick;

    #[test]
    fn the_dictionary_follows_the_setting_then_the_ui_language() {
        let avail: Vec<String> = ["en-US", "pl-PL", "de-DE"].map(String::from).to_vec();
        assert_eq!(pick("de-DE", "pl-PL", &avail).as_deref(), Some("de-DE"));
        assert_eq!(pick("", "pl-PL", &avail).as_deref(), Some("pl-PL"));
        assert_eq!(pick("", "en", &avail).as_deref(), Some("en-US"));
        assert_eq!(pick("", "de-AT", &avail).as_deref(), Some("de-DE"), "same language, other region");
        assert_eq!(pick("fr-FR", "ja-JP", &avail).as_deref(), Some("en-US"), "nothing better: English");
        assert_eq!(pick("", "pl-PL", &[]), None);
    }
}
