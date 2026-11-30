//! Spell checking and auto-correction in the editor (opt-in: Settings > Editor > Spelling). The
//! checking is the system's (`rp_win::spell`: Windows' own dictionaries, as in Notepad); which
//! parts of a file are prose is `rp_core::spell`'s. This module picks the dictionary, draws the
//! wavy underlines and builds the editor's right-click menu with the suggestions.

use std::sync::OnceLock;

use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::*;

use crate::document::Document;
use crate::t;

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

/// The system's dictionary languages, read once (the first call starts the spell service).
pub fn languages() -> &'static [String] {
    static LANGS: OnceLock<Vec<String>> = OnceLock::new();
    LANGS.get_or_init(rp_win::spell::languages)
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

/// The wavy red underline of a misspelled word.
pub fn underline(dark: bool) -> HighlightStyle {
    let red: Hsla = rgb(if dark { 0xFF6B6B } else { 0xD13438 }).into();
    HighlightStyle { underline: Some(UnderlineStyle { thickness: px(1.), color: Some(red), wavy: true }), ..Default::default() }
}

/// The editor's right-click menu: the suggestions for the misspelled word under the cursor (with
/// Add to dictionary and Ignore), then the usual editing commands.
pub fn context_menu(doc: &WeakEntity<Document>, cx: &App) -> NativeMenu {
    use gpui_kit::component::input as ed;
    let mut menu = NativeMenu::new();
    if let Some(doc) = doc.upgrade() {
        let d = doc.read(cx);
        let cursor = d.editor.read(cx).cursor();
        if let Some((range, suggestions)) = d.misspelling_at(cursor) {
            let word = d.editor.read(cx).text().slice(range.clone()).to_string();
            if suggestions.is_empty() {
                menu = menu.menu_with_disabled(t!("No suggestions"), true, Box::new(NoAction));
            }
            for s in suggestions.iter().take(6) {
                menu = menu.menu(s.clone(), Box::new(ReplaceMisspelling(s.clone())));
            }
            menu = menu
                .separator()
                .menu(t!("Add to dictionary"), Box::new(AddToDictionary(word.clone())))
                .menu(t!("Ignore"), Box::new(IgnoreWord(word)))
                .separator();
        }
    }
    menu.menu(t!("Undo"), Box::new(ed::Undo))
        .menu(t!("Redo"), Box::new(ed::Redo))
        .separator()
        .menu(t!("Cut"), Box::new(ed::Cut))
        .menu(t!("Copy"), Box::new(ed::Copy))
        .menu(t!("Paste"), Box::new(ed::Paste))
        .separator()
        .menu(t!("Select all"), Box::new(ed::SelectAll))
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
