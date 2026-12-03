//! Spell checking and auto-correction in the editor (opt-in: Settings > Editor > Spelling). The
//! checking is the system's (`rp_win::spell`: Windows' own dictionaries, as in Notepad); which
//! parts of a file are prose is `rp_core::spell`'s. This module picks the dictionary, draws the
//! wavy underlines; the suggestions are in the editor's right-click menu (`ctx_menu`).

use std::sync::OnceLock;

use gpui_kit::*;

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
