//! Spell checking with the system's own dictionaries: Windows' Spell Checking API
//! (`ISpellCheckerFactory` / `ISpellChecker`, Windows 8 and later), the one Notepad, Edge and
//! Office use. The dictionaries come with the user's Windows language packs, words added to the
//! dictionary go to the user's shared Windows dictionary (`%AppData%\Microsoft\Spelling`), and the
//! auto-corrections are Windows' own, as in Notepad: the user's own list (`default.acl` there), the
//! dictionary's built-in fixes (Polish has some: "wogóle" → "w ogóle"; English has none) and the
//! corrections Windows is sure of ("recieve" → "receive"). Nothing is downloaded or shipped.
//!
//! The COM objects live on one thread of their own; the functions here send it a request and wait
//! for the answer, so call them off the UI thread.
//!
//! On Linux the system's Hunspell dictionaries are read by `spellbook` (`hunspell.rs`); there is no
//! automatic correction there. On macOS the functions report "not available" (the port will use
//! NSSpellChecker).

use std::ops::Range;

#[cfg(all(unix, not(target_os = "macos")))]
mod hunspell;

/// Whether spell checking is ported to this system (where it is, `available` says whether the
/// system has a dictionary).
pub const PORTED: bool = cfg!(any(windows, all(unix, not(target_os = "macos"))));

/// Whether the system has a list of automatic corrections (Windows' own). Linux has none, and
/// Hunspell neither: one of rustypad's own would be a dictionary of its own, which it never ships.
pub const AUTOCORRECT: bool = cfg!(windows);

/// Whether `check` gives each issue its suggestions. Windows' come with the check; Hunspell's
/// take 10–200 ms a word, so there they are asked for one word at a time with `suggest`.
pub const SUGGESTIONS_WITH_CHECK: bool = cfg!(windows);

/// A word the checker flagged, as byte offsets into the text that was checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub range: Range<usize>,
    /// Windows' automatic correction for it (from the user's list), when `check` gives one.
    pub replacement: Option<String>,
    /// Suggestions (only when asked for).
    pub suggestions: Vec<String>,
}

/// Byte offset in `text` of each UTF-16 offset (the API counts in UTF-16 units). The table has
/// one entry per UTF-16 unit, plus the end.
pub fn utf16_to_byte_table(text: &str) -> Vec<usize> {
    let mut table = Vec::with_capacity(text.len() + 1);
    for (i, c) in text.char_indices() {
        for _ in 0..c.len_utf16() {
            table.push(i);
        }
    }
    table.push(text.len());
    table
}

#[cfg(windows)]
mod imp {
    use std::collections::HashMap;
    use std::sync::OnceLock;
    use std::sync::mpsc::{Sender, channel};

    use windows::Win32::Globalization::{
        CORRECTIVE_ACTION_GET_SUGGESTIONS, CORRECTIVE_ACTION_REPLACE, ISpellChecker, ISpellCheckerFactory, ISpellingError,
        SpellCheckerFactory,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IEnumString,
    };
    use windows::core::{HSTRING, PWSTR};

    use super::Issue;

    type Job = Box<dyn FnOnce(&mut Service) + Send>;

    pub(super) struct Service {
        factory: Option<ISpellCheckerFactory>,
        checkers: HashMap<String, Option<ISpellChecker>>,
    }

    fn take(p: PWSTR) -> String {
        if p.is_null() {
            return String::new();
        }
        let s = unsafe { p.to_string() }.unwrap_or_default();
        unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
        s
    }

    fn strings(e: IEnumString) -> Vec<String> {
        let mut out = Vec::new();
        loop {
            let mut one = [PWSTR::null()];
            let mut fetched = 0u32;
            let hr = unsafe { e.Next(&mut one, Some(&mut fetched)) };
            if hr.is_err() || fetched == 0 {
                break;
            }
            out.push(take(one[0]));
        }
        out
    }

    impl Service {
        fn checker(&mut self, lang: &str) -> Option<ISpellChecker> {
            let factory = self.factory.as_ref()?;
            self.checkers
                .entry(lang.to_string())
                .or_insert_with(|| unsafe {
                    let tag = HSTRING::from(lang);
                    if !factory.IsSupported(&tag).ok()?.as_bool() {
                        return None;
                    }
                    factory.CreateSpellChecker(&tag).ok()
                })
                .clone()
        }

        pub(super) fn languages(&self) -> Vec<String> {
            self.factory.as_ref().and_then(|f| unsafe { f.SupportedLanguages() }.ok()).map(strings).unwrap_or_default()
        }

        pub(super) fn check(&mut self, lang: &str, text: &str, suggestions: bool) -> Vec<Issue> {
            let Some(checker) = self.checker(lang) else { return Vec::new() };
            let table = super::utf16_to_byte_table(text);
            let Ok(errors) = (unsafe { checker.Check(&HSTRING::from(text)) }) else { return Vec::new() };
            let mut out = Vec::new();
            loop {
                let mut err: Option<ISpellingError> = None;
                if unsafe { errors.Next(&mut err) }.is_err() {
                    break;
                }
                let Some(err) = err else { break };
                let (Ok(start), Ok(len), Ok(action)) = (unsafe { (err.StartIndex(), err.Length(), err.CorrectiveAction()) }) else {
                    continue;
                };
                let (s, e) = (start as usize, (start + len) as usize);
                let (Some(&bs), Some(&be)) = (table.get(s), table.get(e)) else { continue };
                let replacement =
                    (action == CORRECTIVE_ACTION_REPLACE).then(|| take(unsafe { err.Replacement() }.unwrap_or(PWSTR::null())));
                let suggestions = if suggestions && action == CORRECTIVE_ACTION_GET_SUGGESTIONS {
                    unsafe { checker.Suggest(&HSTRING::from(&text[bs..be])) }.map(strings).unwrap_or_default()
                } else {
                    replacement.iter().cloned().collect()
                };
                out.push(Issue { range: bs..be, replacement, suggestions });
            }
            out
        }

        /// The correction Windows is sure of for the whole of `word`, if any. `ComprehensiveCheck`
        /// gives one for confident English typos ("recieve", "becuase", "thier"; not "teh", which
        /// has three suggestions), as Notepad's Autocorrect does; `Check` gives one only for the
        /// user's list and the dictionary's built-in fixes, none in English. The underlines stay on
        /// `Check`: over a whole document it flags the same words 2.3 times faster.
        ///
        /// Windows is sure only of the word in small letters: "Recieve" gets suggestions, not a
        /// replacement (checked on Windows 11, December 2026). So a capitalised word that Windows
        /// flags is asked again with a small first letter, and `keep_capital` puts the capital back.
        /// One it does not flag is left alone: a name such as "Ive" is spelled right, even where
        /// its small-letter form is a typo with a sure fix ("ive" → "I've").
        pub(super) fn replacement(&mut self, lang: &str, word: &str) -> Option<String> {
            let checker = self.checker(lang)?;
            let (flagged, fix) = Self::sure_fix(&checker, word);
            fix.or_else(|| {
                let mut chars = word.chars();
                let first = chars.next().filter(|c| flagged && c.is_uppercase())?;
                Self::sure_fix(&checker, &first.to_lowercase().chain(chars).collect::<String>()).1
            })
        }

        /// Whether `ComprehensiveCheck` flags `word` at all, and its replacement when it covers the
        /// whole word.
        fn sure_fix(checker: &ISpellChecker, word: &str) -> (bool, Option<String>) {
            let Ok(errors) = (unsafe { checker.ComprehensiveCheck(&HSTRING::from(word)) }) else {
                return (false, None);
            };
            let whole = word.encode_utf16().count() as u32;
            let mut flagged = false;
            loop {
                let mut err: Option<ISpellingError> = None;
                if unsafe { errors.Next(&mut err) }.is_err() {
                    return (flagged, None);
                }
                let Some(err) = err else { return (flagged, None) };
                flagged = true;
                let (Ok(start), Ok(len), Ok(action)) = (unsafe { (err.StartIndex(), err.Length(), err.CorrectiveAction()) }) else {
                    continue;
                };
                if start == 0 && len == whole && action == CORRECTIVE_ACTION_REPLACE {
                    return (true, Some(take(unsafe { err.Replacement() }.unwrap_or(PWSTR::null()))).filter(|r| !r.is_empty()));
                }
            }
        }

        pub(super) fn suggest(&mut self, lang: &str, word: &str) -> Vec<String> {
            self.checker(lang).and_then(|c| unsafe { c.Suggest(&HSTRING::from(word)) }.ok()).map(strings).unwrap_or_default()
        }

        pub(super) fn add(&mut self, lang: &str, word: &str) {
            if let Some(c) = self.checker(lang) {
                let _ = unsafe { c.Add(&HSTRING::from(word)) };
            }
        }

        pub(super) fn ignore(&mut self, lang: &str, word: &str) {
            if let Some(c) = self.checker(lang) {
                let _ = unsafe { c.Ignore(&HSTRING::from(word)) };
            }
        }
    }

    /// Runs `job` on the spell thread and waits for its answer.
    pub(super) fn run<R: Send + 'static>(job: impl FnOnce(&mut Service) -> R + Send + 'static) -> Option<R> {
        static QUEUE: OnceLock<Option<Sender<Job>>> = OnceLock::new();
        let queue = QUEUE.get_or_init(|| {
            let (tx, rx) = channel::<Job>();
            std::thread::Builder::new()
                .name("rp-spell".into())
                .spawn(move || {
                    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                    let factory: Option<ISpellCheckerFactory> =
                        unsafe { CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER) }.ok();
                    let mut service = Service { factory, checkers: HashMap::new() };
                    for job in rx {
                        job(&mut service);
                    }
                })
                .ok()
                .map(|_| tx)
        });
        let (reply, answer) = channel();
        queue
            .as_ref()?
            .send(Box::new(move |s: &mut Service| {
                let _ = reply.send(job(s));
            }))
            .ok()?;
        answer.recv().ok()
    }
}

/// Whether the system can check spelling at all.
pub fn available() -> bool {
    !languages().is_empty()
}

/// The languages the system has dictionaries for ("en-US", "pl-PL").
pub fn languages() -> Vec<String> {
    #[cfg(windows)]
    {
        imp::run(|s| s.languages()).unwrap_or_default()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        hunspell::installed().iter().map(|f| f.tag.clone()).collect()
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    {
        Vec::new()
    }
}

/// Checks `text` in `lang`. With `suggestions`, each issue carries the system's suggestions where
/// the check gives them (`SUGGESTIONS_WITH_CHECK`).
pub fn check(lang: &str, text: &str, suggestions: bool) -> Vec<Issue> {
    #[cfg(windows)]
    {
        let (lang, text) = (lang.to_string(), text.to_string());
        imp::run(move |s| s.check(&lang, &text, suggestions)).unwrap_or_default()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = suggestions;
        hunspell::check(lang, text)
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    {
        let _ = (lang, text, suggestions);
        Vec::new()
    }
}

/// Checks the pieces `ranges` of `text` (the prose of a document: its comments, the text of a
/// Markdown file) in one go, which on Windows is one trip to the spell thread instead of one per
/// piece. The issues' ranges are in `text`.
pub fn check_ranges(lang: &str, text: &str, ranges: &[Range<usize>], suggestions: bool) -> Vec<Issue> {
    #[cfg(windows)]
    {
        let (lang, pieces) = (lang.to_string(), ranges.iter().map(|r| (r.start, text[r.clone()].to_string())).collect::<Vec<_>>());
        imp::run(move |s| {
            let mut out = Vec::new();
            for (start, piece) in &pieces {
                out.extend(
                    s.check(&lang, piece, suggestions)
                        .into_iter()
                        .map(|i| Issue { range: start + i.range.start..start + i.range.end, ..i }),
                );
            }
            out
        })
        .unwrap_or_default()
    }
    #[cfg(not(windows))]
    {
        let mut out = Vec::new();
        for r in ranges {
            out.extend(
                check(lang, &text[r.clone()], suggestions)
                    .into_iter()
                    .map(|i| Issue { range: r.start + i.range.start..r.start + i.range.end, ..i }),
            );
        }
        out
    }
}

/// The system's suggestions for one misspelled word (kept on Linux, so asking again is free).
pub fn suggest(lang: &str, word: &str) -> Vec<String> {
    #[cfg(windows)]
    {
        let (lang, word) = (lang.to_string(), word.to_string());
        imp::run(move |s| s.suggest(&lang, &word)).unwrap_or_default()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        hunspell::suggest(lang, word)
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    {
        let _ = (lang, word);
        Vec::new()
    }
}

/// Windows' automatic correction of one word, if it has one (none elsewhere: `AUTOCORRECT`), with
/// the word's capital kept: a typo at the start of a sentence stays capitalised.
pub fn auto_correction(lang: &str, word: &str) -> Option<String> {
    #[cfg(windows)]
    {
        let (lang, w) = (lang.to_string(), word.to_string());
        let fix = imp::run(move |s| s.replacement(&lang, &w)).flatten()?;
        Some(keep_capital(word, fix))
    }
    #[cfg(not(windows))]
    {
        let _ = (lang, word);
        None
    }
}

/// `fix` with a capital first letter when `word` has one and `fix` lost it ("Recieve" →
/// "Receive", not "receive"). A fix that changes the case itself ("github" → "GitHub") is kept.
#[cfg_attr(not(windows), allow(dead_code))]
fn keep_capital(word: &str, fix: String) -> String {
    let capital = word.chars().next().is_some_and(char::is_uppercase);
    let mut chars = fix.chars();
    match chars.next() {
        Some(first) if capital && first.is_lowercase() => first.to_uppercase().chain(chars).collect(),
        _ => fix,
    }
}

/// Adds a word to the user's dictionary, shared with other apps: Windows' own; on Linux Enchant's
/// personal word list (`~/.config/enchant/<lang>.dic`), which GNOME's apps use.
pub fn add_to_dictionary(lang: &str, word: &str) {
    #[cfg(windows)]
    {
        let (lang, word) = (lang.to_string(), word.to_string());
        let _ = imp::run(move |s| s.add(&lang, &word));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    hunspell::add(lang, word);
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    let _ = (lang, word);
}

/// Ignores a word for the rest of this session.
pub fn ignore(lang: &str, word: &str) {
    #[cfg(windows)]
    {
        let (lang, word) = (lang.to_string(), word.to_string());
        let _ = imp::run(move |s| s.ignore(&lang, &word));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    hunspell::ignore(lang, word);
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    let _ = (lang, word);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_offsets_map_to_bytes() {
        // 'ż' is one UTF-16 unit and two bytes; '😀' is two units and four bytes
        let t = utf16_to_byte_table("aż😀b");
        assert_eq!(t, vec![0, 1, 3, 3, 7, 8]);
    }

    #[test]
    fn a_correction_keeps_the_capital() {
        assert_eq!(keep_capital("Recieve", "receive".into()), "Receive");
        assert_eq!(keep_capital("recieve", "receive".into()), "receive");
        assert_eq!(keep_capital("github", "GitHub".into()), "GitHub");
        assert_eq!(keep_capital("Ździeblo", "ździebło".into()), "Ździebło");
    }

    /// Windows' confident corrections, as Notepad's Autocorrect makes them (only where Windows has
    /// an English dictionary: CI's runners may not).
    #[cfg(windows)]
    #[test]
    fn windows_corrects_what_it_is_sure_of() {
        if !languages().iter().any(|l| l.eq_ignore_ascii_case("en-US")) {
            return;
        }
        assert_eq!(auto_correction("en-US", "recieve").as_deref(), Some("receive"));
        assert_eq!(auto_correction("en-US", "becuase").as_deref(), Some("because"));
        assert_eq!(auto_correction("en-US", "Recieve").as_deref(), Some("Receive"));
        assert_eq!(auto_correction("en-US", "Thier").as_deref(), Some("Their"));
        assert_eq!(auto_correction("en-US", "seperate").as_deref(), Some("separate"));
        assert_eq!(auto_correction("en-US", "accross").as_deref(), Some("across"));
        assert_eq!(auto_correction("en-US", "adn"), None);
        // several suggestions: no automatic fix
        assert_eq!(auto_correction("en-US", "teh"), None);
        assert_eq!(auto_correction("en-US", "receive"), None);
        // spelled right with a capital: not asked again in small letters
        assert_eq!(auto_correction("en-US", "Paris"), None);
    }
}
