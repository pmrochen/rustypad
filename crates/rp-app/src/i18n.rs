//! UI language. The English source string is the key: `t!("Save as…")` returns the text for the
//! active language. Other languages come from `locales/<code>.json` (`{"English": "translation"}`,
//! embedded at build time, see build.rs); a missing text falls back to English.
//!
//! Everything is looked up at render time, so switching the language only needs a redraw.
//! `locales/_source.json` lists every key (`scripts/i18n_source.py` rebuilds it from the code,
//! `scripts/i18n_check.py` reports what each locale is missing).

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

include!(concat!(env!("OUT_DIR"), "/locales.rs"));

/// `usize::MAX`: English (the source).
static ACTIVE: AtomicUsize = AtomicUsize::new(usize::MAX);

fn tables() -> &'static Vec<HashMap<&'static str, &'static str>> {
    static T: OnceLock<Vec<HashMap<&'static str, &'static str>>> = OnceLock::new();
    T.get_or_init(|| {
        LOCALES
            .iter()
            .map(|(code, json)| {
                let map: HashMap<String, String> = serde_json::from_str(json).unwrap_or_else(|e| {
                    log::error!("locale {code}: {e}");
                    HashMap::new()
                });
                map.into_iter()
                    .filter(|(_, v)| !v.is_empty())
                    .map(|(k, v)| (&*Box::leak(k.into_boxed_str()), &*Box::leak(v.into_boxed_str())))
                    .collect()
            })
            .collect()
    })
}

/// The text of `key` in the active language.
pub fn t(key: &'static str) -> &'static str {
    let i = ACTIVE.load(Ordering::Relaxed);
    if i == usize::MAX {
        return key;
    }
    tables().get(i).and_then(|m| m.get(key).copied()).unwrap_or(key)
}

/// The text of `key` in each UI language but English: (language code, text). For what the app
/// writes for the system in every language at once (the Linux desktop entry).
pub fn all_translations(key: &'static str) -> Vec<(&'static str, &'static str)> {
    LOCALES.iter().zip(tables()).map(|((code, _), table)| (*code, table.get(key).copied().unwrap_or(key))).collect()
}

/// A translated string with `{name}` placeholders filled in.
pub fn tf(key: &'static str, args: &[(&str, &str)]) -> String {
    let mut s = t(key).to_string();
    for (k, v) in args {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

#[macro_export]
macro_rules! t {
    ($s:literal) => {
        $crate::i18n::t($s)
    };
}

/// (code, the language's own name) of every UI language, English first.
pub fn languages() -> Vec<(&'static str, &'static str)> {
    let mut v = vec![("en", "English")];
    for (code, _) in LOCALES {
        v.push((code, native_name(code)));
    }
    v[1..].sort_by_key(|(_, n)| n.to_lowercase());
    v
}

pub fn native_name(code: &str) -> &'static str {
    match code {
        "ar" => "العربية",
        "de-DE" => "Deutsch",
        "en" => "English",
        "es-ES" => "Español",
        "fr-FR" => "Français",
        "he-IL" => "עברית",
        "hi-IN" => "हिन्दी",
        "id-ID" => "Bahasa Indonesia",
        "it-IT" => "Italiano",
        "ja-JP" => "日本語",
        "ko-KR" => "한국어",
        "nl-NL" => "Nederlands",
        "pl-PL" => "Polski",
        "pt-BR" => "Português (Brasil)",
        "ru-RU" => "Русский",
        "th-TH" => "ไทย",
        "tr-TR" => "Türkçe",
        "uk-UA" => "Українська",
        "vi-VN" => "Tiếng Việt",
        "zh-CN" => "简体中文",
        "zh-TW" => "繁體中文",
        _ => "?",
    }
}

/// The locale the system is set to ("pl-PL"), from the OS.
pub fn system_locale() -> String {
    sys_locale::get_locale().unwrap_or_else(|| "en-US".into())
}

/// The best UI language for a locale: an exact match, else the same language ("pt-PT" → "pt-BR",
/// "zh-HK" → "zh-TW"), else English.
pub fn resolve(locale: &str) -> &'static str {
    let locale = locale.replace('_', "-");
    if let Some((code, _)) = LOCALES.iter().find(|(c, _)| c.eq_ignore_ascii_case(&locale)) {
        return code;
    }
    let lang = locale.split('-').next().unwrap_or("").to_ascii_lowercase();
    if lang == "zh" {
        let traditional = ["tw", "hk", "mo", "hant"].iter().any(|r| locale.to_ascii_lowercase().contains(r));
        return if traditional { "zh-TW" } else { "zh-CN" };
    }
    LOCALES.iter().map(|(c, _)| *c).find(|c| c.split('-').next().is_some_and(|l| l.eq_ignore_ascii_case(&lang))).unwrap_or("en")
}

/// Activates a language setting ("system" or a code). Returns the code in use.
pub fn activate(setting: &str) -> &'static str {
    let code = if setting == "system" || setting.is_empty() { resolve(&system_locale()) } else { resolve(setting) };
    let i = LOCALES.iter().position(|(c, _)| *c == code).unwrap_or(usize::MAX);
    ACTIVE.store(i, Ordering::Relaxed);
    code
}

/// The UI language in use ("pl-PL", or "en" for the English source).
pub fn current_code() -> &'static str {
    let i = ACTIVE.load(Ordering::Relaxed);
    LOCALES.get(i).map_or("en", |(c, _)| *c)
}

/// Whether the UI is in a right-to-left language now (rows are mirrored then).
pub fn rtl() -> bool {
    let i = ACTIVE.load(Ordering::Relaxed);
    i != usize::MAX && LOCALES.get(i).is_some_and(|(c, _)| is_rtl(c))
}

/// A row that runs right to left in Arabic and Hebrew (`h_flex` with its children reversed).
pub fn row() -> gpui_kit::Div {
    use gpui_kit::Styled as _;
    let r = gpui_kit::component::h_flex();
    if rtl() { r.flex_row_reverse() } else { r }
}

/// Whether a language is written right to left (the whole UI is mirrored then).
pub fn is_rtl(code: &str) -> bool {
    matches!(code.split('-').next(), Some("ar" | "he" | "fa" | "ur"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_locale_parses_and_has_no_unknown_placeholders() {
        for (code, json) in LOCALES {
            let map: HashMap<String, String> = serde_json::from_str(json).unwrap_or_else(|e| panic!("{code}: {e}"));
            for (k, v) in &map {
                if v.is_empty() {
                    continue;
                }
                let holes = |s: &str| {
                    let mut h: Vec<String> =
                        s.match_indices('{').filter_map(|(i, _)| s[i..].find('}').map(|j| s[i..i + j + 1].to_string())).collect();
                    h.sort();
                    h
                };
                assert_eq!(holes(k), holes(v), "{code}: placeholders of {k:?}");
            }
        }
    }

    #[test]
    fn locales_resolve() {
        assert_eq!(resolve("en-US"), "en");
        assert_eq!(resolve("xx-YY"), "en");
        if LOCALES.iter().any(|(c, _)| *c == "pl-PL") {
            assert_eq!(resolve("pl"), "pl-PL");
            assert_eq!(resolve("pl_PL"), "pl-PL");
        }
        if LOCALES.iter().any(|(c, _)| *c == "zh-TW") {
            assert_eq!(resolve("zh-Hant-HK"), "zh-TW");
            assert_eq!(resolve("zh-Hans"), "zh-CN");
        }
    }

    #[test]
    fn every_locale_has_a_native_name() {
        for (code, _) in LOCALES {
            assert_ne!(native_name(code), "?", "{code} needs its name in native_name");
        }
    }

    #[test]
    fn rtl_languages() {
        assert!(is_rtl("ar") && is_rtl("he-IL"));
        assert!(!is_rtl("pl-PL"));
    }
}
