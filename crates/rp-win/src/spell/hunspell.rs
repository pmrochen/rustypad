//! Linux: spell checking with the Hunspell dictionaries the system already has (the ones
//! LibreOffice, Firefox and GNOME's Enchant use), read by `spellbook`, a pure-Rust reader of
//! Hunspell's `.aff` / `.dic` files. Nothing is downloaded or shipped: without an installed
//! dictionary there is no language to check with.
//!
//! - Dictionaries are found in `$DICPATH`, the user's and the system's `hunspell` data folders and
//!   the older `myspell` ones. Their file names (`en_US`, `de_DE_frami`, `pl_PL`) become the
//!   language tags the rest of the app uses (`en-US`, `de-DE`, `pl-PL`), as Windows reports them.
//! - A dictionary is loaded the first time a text is checked in its language (on a background
//!   thread: the callers already run off the UI thread) and kept; at most two stay loaded.
//! - Words the user adds go to Enchant's personal word list, `~/.config/enchant/<tag>.dic` (one
//!   word per line), so rustypad and GNOME's apps share them, as Windows' apps share the user's
//!   Windows dictionary. The list is read again when another app changes it.
//! - Ignored words last until rustypad quits, as `ISpellChecker::Ignore` does on Windows.
//! - Suggestions take 10–200 ms a word, so `check` gives none; `suggest` gives them one word at a
//!   time (kept, so asking again is free), which lets the caller put the word under the cursor
//!   first and stop when the text changes.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use super::Issue;

/// One installed dictionary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Found {
    /// The language tag (`en-US`).
    pub tag: String,
    pub aff: PathBuf,
    pub dic: PathBuf,
}

/// Where Hunspell dictionaries are looked for, in order: the first one found for a language wins.
pub(super) fn search_dirs() -> Vec<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(p) = var("DICPATH") {
        dirs.extend(std::env::split_paths(&p).filter(|p| !p.as_os_str().is_empty()));
    }
    let home = var("HOME").map(PathBuf::from);
    match (var("XDG_DATA_HOME"), &home) {
        (Some(d), _) => dirs.push(PathBuf::from(d).join("hunspell")),
        (None, Some(h)) => dirs.push(h.join(".local/share/hunspell")),
        _ => {}
    }
    // (the default data folders cover /usr/local and /usr; Flatpak and NixOS set their own)
    let data_dirs = var("XDG_DATA_DIRS").unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs.extend(std::env::split_paths(&data_dirs).filter(|p| p.is_absolute()).map(|p| p.join("hunspell")));
    dirs.extend(["/usr/share/hunspell", "/usr/share/myspell", "/usr/share/myspell/dicts"].map(PathBuf::from));
    let mut seen = HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    dirs
}

/// The language tag of a dictionary's file name: `en_US` → `en-US`, `sr_Latn_RS` → `sr-Latn-RS`.
/// The second value says whether the name had more after the region (`de_DE_frami`,
/// `ca_ES-valencia`), which is dropped. `None` for names that are not a language (`hyph_de_DE`).
pub(super) fn tag_from_name(stem: &str) -> Option<(String, bool)> {
    let mut parts = stem.split(['_', '-']);
    let lang = parts.next()?;
    if !(2..=3).contains(&lang.len()) || !lang.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let mut tag = lang.to_ascii_lowercase();
    let mut rest = parts.peekable();
    if let Some(script) = rest.peek().filter(|p| p.len() == 4 && p.bytes().all(|b| b.is_ascii_alphabetic())) {
        tag.push('-');
        tag.push_str(&script[..1].to_ascii_uppercase());
        tag.push_str(&script[1..].to_ascii_lowercase());
        rest.next();
    }
    if let Some(region) = rest
        .peek()
        .filter(|p| (p.len() == 2 && p.bytes().all(|b| b.is_ascii_alphabetic())) || (p.len() == 3 && p.bytes().all(|b| b.is_ascii_digit())))
    {
        tag.push('-');
        tag.push_str(&region.to_ascii_uppercase());
        rest.next();
    }
    Some((tag, rest.next().is_some()))
}

/// The dictionaries in `dirs`: each `.dic` with its `.aff` beside it. A pair missing either file
/// (or a dangling link) is skipped. Names that lead to the same file are one dictionary: Debian
/// links `de_BE` and `de_LU` to `de_DE`, `fr_FR` and five others to `fr`, and puts links in
/// `myspell/dicts` to `hunspell`; the real file's name is kept, or `fr_FR` for `fr`.
pub(super) fn discover(dirs: &[PathBuf]) -> Vec<Found> {
    struct Candidate {
        found: Found,
        variant: bool,
        link: bool,
    }
    // the candidates grouped by the file they lead to, in the order they were found
    let mut groups: Vec<(PathBuf, Vec<Candidate>)> = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let mut names: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "dic")).collect();
        names.sort();
        for dic in names {
            let aff = dic.with_extension("aff");
            // (is_file follows links, so a dangling one fails here)
            if !dic.is_file() || !aff.is_file() {
                continue;
            }
            let Some((tag, variant)) = dic.file_stem().and_then(|s| s.to_str()).and_then(tag_from_name) else { continue };
            let Ok(real) = std::fs::canonicalize(&dic) else { continue };
            let link = std::fs::symlink_metadata(&dic).is_ok_and(|m| m.file_type().is_symlink());
            let candidate = Candidate { found: Found { tag, aff, dic }, variant, link };
            match groups.iter_mut().find(|(r, _)| *r == real) {
                Some((_, list)) => list.push(candidate),
                None => groups.push((real, vec![candidate])),
            }
        }
    }
    // one name for each file
    let picked: Vec<Candidate> = groups
        .into_iter()
        .map(|(_, mut list)| {
            let first_real = list.iter().position(|c| !c.link).unwrap_or(0);
            let chosen = list.swap_remove(first_real);
            // a dictionary named only by its language (`fr`) takes the name of its main region
            // (`fr_FR`) when it has one, so that a French UI finds it by its exact tag
            if !chosen.found.tag.contains('-') {
                let main = format!("{}-{}", chosen.found.tag, chosen.found.tag.to_ascii_uppercase());
                if list.iter().any(|c| c.found.tag == main) {
                    return Candidate { found: Found { tag: main, ..chosen.found }, ..chosen };
                }
            }
            chosen
        })
        .collect();
    // one file for each language: the first found, a plain name before one with a variant
    let mut out: Vec<(Found, bool)> = Vec::new();
    for c in picked {
        match out.iter_mut().find(|(f, _)| f.tag == c.found.tag) {
            Some(slot) if slot.1 && !c.variant => *slot = (c.found, c.variant),
            Some(_) => {}
            None => out.push((c.found, c.variant)),
        }
    }
    let mut out: Vec<Found> = out.into_iter().map(|(f, _)| f).collect();
    out.sort_by(|a, b| a.tag.cmp(&b.tag));
    out
}

/// The installed dictionaries, looked for once (a few folder listings, under a millisecond).
pub(super) fn installed() -> &'static [Found] {
    static FOUND: OnceLock<Vec<Found>> = OnceLock::new();
    FOUND.get_or_init(|| {
        let found = discover(&search_dirs());
        log::info!(
            "spelling: {} Hunspell dictionaries ({})",
            found.len(),
            found.iter().map(|f| f.tag.as_str()).collect::<Vec<_>>().join(", ")
        );
        found
    })
}

/// Reads a dictionary file in the character set its `.aff` names (`SET ISO8859-2` for Polish,
/// `SET KOI8-R`, `SET microsoft-cp1251`); UTF-8 when it names none.
fn decode(bytes: &[u8], set: Option<&str>) -> Option<String> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let label = set.unwrap_or("UTF-8").to_ascii_lowercase();
    let label = label.replace("microsoft-cp", "windows-");
    let encoding = encoding_rs::Encoding::for_label(label.as_bytes())?;
    let (text, _) = encoding.decode_without_bom_handling(bytes);
    Some(text.into_owned())
}

/// The character set an `.aff` file names in its `SET` line.
fn charset(aff: &[u8]) -> Option<String> {
    aff.split(|&b| b == b'\n').find_map(|line| {
        let line = std::str::from_utf8(line.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(line)).ok()?.trim();
        let rest = line.strip_prefix("SET")?;
        rest.starts_with(char::is_whitespace).then(|| rest.trim().to_string())
    })
}

/// Loads a dictionary from its files.
fn load(found: &Found) -> Result<spellbook::Dictionary, String> {
    let aff = std::fs::read(&found.aff).map_err(|e| e.to_string())?;
    let dic = std::fs::read(&found.dic).map_err(|e| e.to_string())?;
    let set = charset(&aff);
    let unknown = || format!("unknown character set {set:?}");
    let aff = decode(&aff, set.as_deref()).ok_or_else(unknown)?;
    let dic = decode(&dic, set.as_deref()).ok_or_else(unknown)?;
    spellbook::Dictionary::new(&aff, &dic).map_err(|e| e.to_string())
}

// ------------------------------------------------------------ the personal word list

/// Enchant's folder of personal word lists (`$XDG_CONFIG_HOME/enchant`, else `~/.config/enchant`).
pub(super) fn enchant_dir() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config"))).map(|c| c.join("enchant"))
}

/// The personal word list of a language, in Enchant's form of the tag (`en-US` → `en_US.dic`).
pub(super) fn personal_file(dir: &Path, tag: &str) -> PathBuf {
    dir.join(format!("{}.dic", tag.replace('-', "_")))
}

/// The words of a personal word list (one a line; Enchant skips lines starting with `#`).
pub(super) fn read_words(text: &str) -> HashSet<String> {
    text.lines()
        .map(|l| l.trim_start_matches('\u{FEFF}').trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect()
}

/// Adds a word at the end of a personal word list, making the file (and its folder) if needed.
pub(super) fn append_word(file: &Path, word: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // a file written by hand may not end with a line break
    let needs_break = std::fs::read(file).is_ok_and(|b| b.last().is_some_and(|&c| c != b'\n'));
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(file)?;
    let line = if needs_break { format!("\n{word}\n") } else { format!("{word}\n") };
    f.write_all(line.as_bytes())
}

/// Whether `word` is in a word list, the way Hunspell matches its own: a word in lower case also
/// allows it capitalised and in capitals, a capitalised one in capitals.
pub(super) fn in_list(list: &HashSet<String>, word: &str) -> bool {
    if list.contains(word) {
        return true;
    }
    let lower = word.to_lowercase();
    let mut chars = lower.chars();
    let title: String = chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default();
    let is_upper = word == word.to_uppercase();
    (word == title || is_upper) && list.contains(&lower) || is_upper && list.contains(&title)
}

/// A personal word list as loaded, read again when its file changes.
struct Personal {
    file: Option<PathBuf>,
    words: HashSet<String>,
    stamp: Option<SystemTime>,
    looked: Instant,
}

impl Personal {
    fn open(tag: &str) -> Self {
        let mut p =
            Personal { file: enchant_dir().map(|d| personal_file(&d, tag)), words: HashSet::new(), stamp: None, looked: Instant::now() };
        p.reload();
        p
    }

    fn reload(&mut self) {
        let Some(file) = &self.file else { return };
        self.stamp = std::fs::metadata(file).and_then(|m| m.modified()).ok();
        self.words = std::fs::read_to_string(file).map(|t| read_words(&t)).unwrap_or_default();
    }

    /// Reads the list again if another app (or rustypad) changed it; looks at most every 2 s.
    fn refresh(&mut self) {
        if self.looked.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.looked = Instant::now();
        let stamp = self.file.as_ref().and_then(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok());
        if stamp != self.stamp {
            self.reload();
        }
    }
}

// ------------------------------------------------------------ checking

/// The words of `text`, as byte ranges: letters and digits, with apostrophes and hyphens inside a
/// word (`don't`, `well-known`; the dictionary decides about the parts of the latter).
pub(super) fn words(text: &str) -> Vec<std::ops::Range<usize>> {
    let is_letter = |c: char| c.is_alphanumeric();
    let joins = |c: char| matches!(c, '\'' | '\u{2019}' | '-' | '\u{00AD}');
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some((start, c)) = chars.next() {
        if !is_letter(c) {
            continue;
        }
        let mut end = start + c.len_utf8();
        while let Some(&(i, c)) = chars.peek() {
            if is_letter(c) {
                end = i + c.len_utf8();
                chars.next();
            } else if joins(c) && text[i + c.len_utf8()..].chars().next().is_some_and(is_letter) {
                chars.next();
            } else {
                break;
            }
        }
        out.push(start..end);
    }
    out
}

/// Words longer than this are not checked (a hash, a long run of letters), nor given suggestions
/// when longer than `SUGGEST_MAX_CHARS` (the time grows with the length).
const CHECK_MAX_CHARS: usize = 64;
const SUGGEST_MAX_CHARS: usize = 32;
/// Suggestions kept per dictionary before the list starts over.
const SUGGESTIONS_KEPT: usize = 4096;
/// Dictionaries kept loaded (one is in use; the second spares a reload when switching back).
const LOADED: usize = 2;

struct Loaded {
    tag: String,
    dict: Option<spellbook::Dictionary>,
    personal: Personal,
    suggestions: HashMap<String, Vec<String>>,
}

impl Loaded {
    fn known(&self, word: &str) -> bool {
        let Some(dict) = &self.dict else { return true };
        // a typographic apostrophe, for dictionaries that list only the straight one
        dict.check(word) || (word.contains('\u{2019}') && dict.check(&word.replace('\u{2019}', "'"))) || in_list(&self.personal.words, word)
    }
}

#[derive(Default)]
struct Service {
    /// Most recently used last.
    loaded: Vec<Loaded>,
    /// Ignored words per language, for this run.
    ignored: HashMap<String, HashSet<String>>,
}

impl Service {
    /// The dictionary for `tag`, loaded on first use.
    fn get(&mut self, tag: &str) -> Option<&mut Loaded> {
        match self.loaded.iter().position(|l| l.tag == tag) {
            Some(i) => {
                let l = self.loaded.remove(i);
                self.loaded.push(l);
            }
            None => {
                let found = installed().iter().find(|f| f.tag == tag)?;
                let t = Instant::now();
                let dict = match load(found) {
                    Ok(d) => {
                        log::info!("spelling: loaded {} ({}) in {} ms", tag, found.dic.display(), t.elapsed().as_millis());
                        Some(d)
                    }
                    Err(e) => {
                        log::warn!("spelling: cannot read {}: {e}", found.dic.display());
                        None
                    }
                };
                if self.loaded.len() >= LOADED {
                    self.loaded.remove(0);
                }
                self.loaded.push(Loaded { tag: tag.to_string(), dict, personal: Personal::open(tag), suggestions: HashMap::new() });
            }
        }
        let l = self.loaded.last_mut()?;
        l.personal.refresh();
        Some(l)
    }
}

fn service() -> std::sync::MutexGuard<'static, Service> {
    static SERVICE: OnceLock<Mutex<Service>> = OnceLock::new();
    SERVICE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn check(lang: &str, text: &str) -> Vec<Issue> {
    let mut s = service();
    let ignored = s.ignored.get(lang).cloned().unwrap_or_default();
    let Some(l) = s.get(lang) else { return Vec::new() };
    words(text)
        .into_iter()
        .filter(|r| {
            let w = &text[r.clone()];
            // numbers are not words; Windows does not flag them either
            !w.chars().any(|c| c.is_numeric()) && w.chars().count() <= CHECK_MAX_CHARS && !ignored.contains(w) && !l.known(w)
        })
        .map(|range| Issue { range, replacement: None, suggestions: Vec::new() })
        .collect()
}

pub(super) fn suggest(lang: &str, word: &str) -> Vec<String> {
    let mut s = service();
    let Some(l) = s.get(lang) else { return Vec::new() };
    if let Some(found) = l.suggestions.get(word) {
        return found.clone();
    }
    let mut out = Vec::new();
    if let Some(dict) = &l.dict
        && word.chars().count() <= SUGGEST_MAX_CHARS
    {
        dict.suggest(&word.replace('\u{2019}', "'"), &mut out);
    }
    if l.suggestions.len() >= SUGGESTIONS_KEPT {
        l.suggestions.clear();
    }
    l.suggestions.insert(word.to_string(), out.clone());
    out
}

pub(super) fn add(lang: &str, word: &str) {
    let mut s = service();
    let Some(l) = s.get(lang) else { return };
    let Some(file) = l.personal.file.clone() else { return };
    if in_list(&l.personal.words, word) {
        return;
    }
    match append_word(&file, word) {
        Ok(()) => {
            l.personal.words.insert(word.to_string());
            l.personal.stamp = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        }
        Err(e) => log::warn!("spelling: cannot add a word to {}: {e}", file.display()),
    }
}

pub(super) fn ignore(lang: &str, word: &str) {
    service().ignored.entry(lang.to_string()).or_default().insert(word.to_string());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rp-spell-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn file_names_become_language_tags() {
        let tag = |s| tag_from_name(s);
        assert_eq!(tag("en_US"), Some(("en-US".into(), false)));
        assert_eq!(tag("pl_PL"), Some(("pl-PL".into(), false)));
        assert_eq!(tag("de_DE_frami"), Some(("de-DE".into(), true)));
        assert_eq!(tag("ca_ES-valencia"), Some(("ca-ES".into(), true)));
        assert_eq!(tag("sr_Latn_RS"), Some(("sr-Latn-RS".into(), false)));
        assert_eq!(tag("es_419"), Some(("es-419".into(), false)));
        assert_eq!(tag("fr"), Some(("fr".into(), false)));
        assert_eq!(tag("en-gb"), Some(("en-GB".into(), false)));
        assert_eq!(tag("hyph_de_DE"), None);
        assert_eq!(tag("x"), None);
    }

    #[test]
    fn dictionaries_are_found_once_each() {
        let root = scratch("discover");
        let (sys, user, links) = (root.join("hunspell"), root.join("user"), root.join("myspell"));
        for d in [&sys, &user, &links] {
            std::fs::create_dir_all(d).unwrap();
        }
        let pair = |dir: &Path, name: &str| {
            std::fs::write(dir.join(format!("{name}.aff")), "SET UTF-8\n").unwrap();
            std::fs::write(dir.join(format!("{name}.dic")), "1\nword\n").unwrap();
        };
        let link = |dir: &Path, name: &str, to: &Path| {
            for ext in ["aff", "dic"] {
                std::os::unix::fs::symlink(to.with_extension(ext), dir.join(format!("{name}.{ext}"))).unwrap();
            }
        };
        pair(&sys, "de_DE");
        link(&sys, "de_BE", &sys.join("de_DE"));
        pair(&sys, "fr");
        link(&sys, "fr_BE", &sys.join("fr"));
        link(&sys, "fr_FR", &sys.join("fr"));
        pair(&sys, "pl_PL");
        // the same language under another name, and a variant
        pair(&sys, "en_US");
        pair(&sys, "en_US_large");
        // links from the old folder to the new one
        link(&links, "pl_PL", &sys.join("pl_PL"));
        // a broken pair (no .aff), a dangling link, not a language
        std::fs::write(sys.join("it_IT.dic"), "1\nparola\n").unwrap();
        link(&sys, "es_ES", &sys.join("nothing"));
        pair(&sys, "hyph_de_DE");
        // the user's own wins over the system's
        pair(&user, "pl_PL");

        let found = discover(&[user.clone(), sys.clone(), links.clone()]);
        let tags: Vec<&str> = found.iter().map(|f| f.tag.as_str()).collect();
        assert_eq!(tags, ["de-DE", "en-US", "fr-FR", "pl-PL"]);
        let by = |t: &str| found.iter().find(|f| f.tag == t).unwrap();
        assert_eq!(by("pl-PL").dic, user.join("pl_PL.dic"));
        assert_eq!(by("de-DE").dic, sys.join("de_DE.dic"));
        assert_eq!(by("fr-FR").dic, sys.join("fr.dic"), "the real file, under its main region's name");
        assert_eq!(by("en-US").dic, sys.join("en_US.dic"), "the plain name before the variant");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn dictionaries_load_in_their_character_set() {
        let root = scratch("charset");
        // Polish in ISO 8859-2: "żółw" is 0xBF 0xF3 0xB3 0x77
        std::fs::write(root.join("pl_PL.aff"), b"SET ISO8859-2\nTRY a\n").unwrap();
        std::fs::write(root.join("pl_PL.dic"), b"1\n\xBF\xF3\xB3w\n").unwrap();
        let found = Found { tag: "pl-PL".into(), aff: root.join("pl_PL.aff"), dic: root.join("pl_PL.dic") };
        let dict = load(&found).unwrap();
        assert!(dict.check("żółw") && dict.check("Żółw") && !dict.check("zolw"));
        assert_eq!(charset(b"# comment\nSET microsoft-cp1251\n").as_deref(), Some("microsoft-cp1251"));
        assert!(decode(b"\xE0", Some("microsoft-cp1251")).is_some_and(|s| s == "а"));
        assert!(decode(b"x", Some("ISCII-DEVANAGARI")).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_personal_word_list_is_enchants() {
        let root = scratch("personal");
        let file = personal_file(&root.join("enchant"), "en-US");
        assert_eq!(file, root.join("enchant/en_US.dic"));
        append_word(&file, "rustypad").unwrap();
        // a file without a line break at its end, as written by hand
        std::fs::write(&file, "rustypad\n# note\nGPUI").unwrap();
        append_word(&file, "zażółć").unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text, "rustypad\n# note\nGPUI\nzażółć\n");
        let words = read_words(&text);
        assert_eq!(words.len(), 3);
        assert!(in_list(&words, "rustypad") && in_list(&words, "Rustypad") && in_list(&words, "RUSTYPAD"));
        assert!(in_list(&words, "GPUI") && !in_list(&words, "gpui"), "capitals stay capitals");
        assert!(!in_list(&words, "note"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn words_are_split_like_hunspell() {
        let t = "Don't re-use  e-mail’s 'quoted' x2 zażółć -dash- привет";
        let w: Vec<&str> = words(t).into_iter().map(|r| &t[r]).collect();
        assert_eq!(w, ["Don't", "re-use", "e-mail’s", "quoted", "x2", "zażółć", "dash", "привет"]);
    }
}
