//! `settings.toml` on the disk. People edit it by hand, in rustypad or elsewhere, also while rustypad runs,
//! and rustypad writes it whenever a setting or something it remembers changes. So that neither loses the
//! other's changes:
//!
//! * A line that cannot be read (a typing mistake) costs that line only (`read`). The file as it was is kept as
//!   `settings.damaged.toml`, as the next save writes what was understood.
//! * Before the file is written, it is compared with what rustypad last read or wrote. When it is another
//!   text, it is not written over: the values that differ are taken into the settings first (`Settings::edited`).

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use crate::latest::{Turn, in_turn};
use crate::settings::Settings;

/// A line of a settings file that was left out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// From 1.
    pub line: usize,
    pub text: String,
    /// The setting it is part of, which keeps the value it had.
    key: String,
}

/// What a settings file says: the values that make sense.
#[derive(Debug, Clone, Default)]
pub struct Read {
    table: toml::Table,
    pub problems: Vec<Problem>,
}

impl Read {
    /// The settings, with the defaults for what the file does not say.
    pub fn settings(&self) -> Settings {
        self.table.clone().try_into::<Settings>().unwrap_or_default().sanitized()
    }

    fn broken(&self, key: &str) -> bool {
        self.problems.iter().any(|p| p.key == key)
    }
}

/// The first place in `text` that cannot be read.
fn error_at(text: &str) -> Option<usize> {
    let error = toml::from_str::<Settings>(text).err()?;
    Some(error.span().map_or(0, |span| span.start).min(text.len()))
}

/// Reads a settings file, leaving out the lines that cannot be read.
pub fn read(text: &str) -> Read {
    let mut lines: Vec<&str> = text.split('\n').collect();
    let mut problems = Vec::new();
    let mut rest = text.to_string();
    while let Some(at) = error_at(&rest) {
        let line = rest.as_bytes()[..at].iter().filter(|b| **b == b'\n').count();
        // An open quote or bracket is often noticed only on the lines after it: of the line the error is in
        // and those before it, the one that is wrong is the one without which the most can be read.
        let without = |n: usize| lines.iter().enumerate().map(|(i, l)| if i == n { "" } else { *l }).collect::<Vec<_>>().join("\n");
        let suspects = (0..=line.min(lines.len() - 1)).rev().filter(|n| !lines[*n].trim().is_empty()).take(3);
        let reach = |n: usize| (error_at(&without(n)).map_or(usize::MAX, |e| e + lines[n].len()), n);
        let Some((_, wrong)) = suspects.map(reach).reduce(|best, next| if next.0 > best.0 { next } else { best }) else {
            return Read { table: toml::Table::new(), problems };
        };
        let text = lines[wrong].trim().to_string();
        log::warn!("settings.toml: line {} cannot be read: {text}", wrong + 1);
        problems.push(Problem { line: wrong + 1, text, key: key_of(&lines, wrong) });
        lines[wrong] = "";
        rest = lines.join("\n");
    }
    Read { table: rest.parse().unwrap_or_default(), problems }
}

/// The setting line `n` belongs to: the name before its "=", or the table it is in.
fn key_of(lines: &[&str], n: usize) -> String {
    let name = |s: &str| s.trim().trim_matches(['"', '\'']).to_string();
    let table = lines[..=n].iter().rev().find_map(|l| l.trim().strip_prefix('['));
    match table {
        Some(t) => name(t.trim_start_matches('[').split([']', '.']).next().unwrap_or_default()),
        // (a line inside a list over several lines: the last name above it)
        None => lines[..=n].iter().rev().find_map(|l| l.split_once('=')).map(|(k, _)| name(k)).unwrap_or_default(),
    }
}

impl Settings {
    /// These settings with what somebody changed in the file's text, from `before` to `after`. A value that is
    /// the same in both stays as it is here, and so does one that cannot be read in `after`.
    pub fn edited(&self, before: &Read, after: &Read) -> Self {
        let Ok(mut table) = toml::Table::try_from(self) else { return self.clone() };
        let keys = before.table.keys().chain(after.table.keys()).chain(before.problems.iter().map(|p| &p.key));
        for key in keys.collect::<std::collections::BTreeSet<_>>() {
            let value = after.table.get(key);
            if after.broken(key) || (value == before.table.get(key) && !before.broken(key)) {
                continue;
            }
            match value {
                Some(value) => table.insert(key.clone(), value.clone()),
                // (the line was deleted: back to the default)
                None => table.remove(key),
            };
        }
        table.try_into::<Self>().map_or_else(|_| self.clone(), Self::sanitized)
    }
}

/// What came of a save.
#[derive(Debug)]
pub enum Saved {
    Written,
    /// Not yet: somebody has just made a typing mistake in the file, and is to find their line there.
    Waiting,
    /// Somebody else changed the file: it was not written. Their changes are to be taken over (`Settings::edited`),
    /// and the settings saved again.
    Edited(Read, Read),
}

/// The settings file, with the text rustypad last saw in it.
pub struct SettingsFile {
    path: PathBuf,
    known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    text: Option<String>,
    /// It was edited while rustypad runs, and has a line that cannot be read.
    mistaken: bool,
}

impl SettingsFile {
    pub fn new(path: PathBuf) -> Self {
        Self { path, known: Mutex::default() }
    }

    fn text(&self) -> Option<String> {
        let bytes = std::fs::read(&self.path).ok()?;
        // (Notepad and others may put a byte order mark there)
        Some(String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).into_owned())
    }

    fn known(&self) -> std::sync::MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is(&self, path: &std::path::Path) -> bool {
        path == self.path || (cfg!(windows) && path.as_os_str().eq_ignore_ascii_case(&self.path))
    }

    /// Keeps a file with lines that could not be read as it is, beside it.
    fn keep_damaged(&self, read: &Read, text: &str) {
        if !read.problems.is_empty()
            && let Err(e) = crate::paths::write_atomic(&self.path.with_file_name("settings.damaged.toml"), text.as_bytes())
        {
            log::warn!("keeping the damaged settings: {e}");
        }
    }

    /// Reads the file; a missing one gives the defaults.
    pub fn load(&self) -> Read {
        let text = self.text();
        let read = read(text.as_deref().unwrap_or_default());
        self.keep_damaged(&read, text.as_deref().unwrap_or_default());
        *self.known() = Known { text, mistaken: false };
        read
    }

    /// Whether the file has what rustypad last saw in it.
    pub fn is_known(&self) -> bool {
        self.text() == self.known().text
    }

    /// What was changed in the file since rustypad last saw it: the file before and after.
    pub fn look(&self) -> Option<(Read, Read)> {
        self.changes(&mut self.known())
    }

    fn changes(&self, known: &mut Known) -> Option<(Read, Read)> {
        let mut text = self.text().filter(|t| Some(t) != known.text.as_ref())?;
        // (another program may be in the middle of writing it)
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            let now = self.text()?;
            if std::mem::replace(&mut text, now) == text && !text.is_empty() {
                break;
            }
        }
        if text.trim().is_empty() {
            return None;
        }
        let after = read(&text);
        self.keep_damaged(&after, &text);
        let before = read(known.text.as_deref().unwrap_or_default());
        *known = Known { text: Some(text), mistaken: !after.problems.is_empty() };
        Some((before, after))
    }

    /// Writes the file with `write`, as its text was edited in rustypad itself. Its changes are to be taken over
    /// with `Settings::edited`.
    pub fn edit<T>(&self, write: impl FnOnce() -> std::io::Result<T>) -> std::io::Result<T> {
        let mut known = self.known();
        let done = write()?;
        let text = self.text().unwrap_or_default();
        let read = read(&text);
        self.keep_damaged(&read, &text);
        *known = Known { text: Some(text), mistaken: !read.problems.is_empty() };
        Ok(done)
    }

    /// Writes the settings, unless somebody else has changed the file. `turn`: when they were read from the
    /// app's state (see `latest`). `now`: also over a line with a mistake (the app ends).
    pub fn save(&self, settings: &Settings, turn: Turn, now: bool) -> std::io::Result<Saved> {
        let mut saved = Saved::Written;
        in_turn(&self.path, turn, || {
            let mut known = self.known();
            if let Some((before, after)) = self.changes(&mut known) {
                saved = Saved::Edited(before, after);
            } else if known.mistaken && !now {
                saved = Saved::Waiting;
            } else {
                let text = settings.to_toml();
                crate::paths::write_atomic(&self.path, text.as_bytes())?;
                *known = Known { text: Some(text), mistaken: false };
            }
            Ok(())
        })?;
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(read: &Read) -> Vec<usize> {
        read.problems.iter().map(|p| p.line).collect()
    }

    #[test]
    fn a_typing_mistake_costs_one_line() {
        for (wrong, line) in [
            ("tab_size = 8\nword_wrap = tru\nfont_size = 18.0\n", 2),
            ("tab_size = 8\nfont_family = \"Fira\nfont_size = 18.0\n", 2),
            ("tab_size = 8\nrecent_files = [\nfont_size = 18.0\nline_numbers = false\n", 2),
            ("tab_size = 8\r\nfont_size = 18.0\r\nthis is no setting\r\n", 3),
            ("tab_size = 8\nfont_size = 18.0\ntab_size = 9\n", 3),
            ("tab_size = 8\nfont_size = 18.0\n[print]\nscale = \"big\"\nlandscape = true\n", 4),
        ] {
            let r = read(wrong);
            let s = r.settings();
            assert_eq!(lines(&r), [line], "{wrong}");
            assert_eq!((s.tab_size, s.font_size), (8, 18.0), "{wrong}");
            assert_eq!(s.print.landscape, wrong.contains("landscape"));
        }
        assert!(read("").problems.is_empty());
        assert!(read(&Settings::default().to_toml()).problems.is_empty());
        // and something that is no settings file at all ends, with the defaults
        assert_eq!(read("<html>\n<p>x</p>\n\u{0}\u{1}").settings(), Settings::default());
    }

    #[test]
    fn edits_by_hand_are_taken_over_one_by_one() {
        let was = Settings { tab_size: 2, zoom: 120, ..Default::default() };
        let text = was.to_toml();
        // rustypad has changed since, and the one who edits has an older text in front of them
        let now = Settings { zoom: 150, word_wrap: false, ..was.clone() };
        let edit = |from: &str, to: &str| now.edited(&read(&text), &read(&text.replace(from, to)));
        assert_eq!(edit("tab_size = 2", "tab_size = 7"), Settings { tab_size: 7, ..now.clone() });
        assert_eq!(edit("tab_size = 2\n", ""), Settings { tab_size: 4, ..now.clone() });
        // a mistake changes nothing, and mending it counts as a change
        assert_eq!(edit("tab_size = 2", "tab_size = seven"), now);
        let (wrong, right) = (read(&text.replace("tab_size = 2", "tab_size = ")), read(&text.replace("tab_size = 2", "tab_size = 4")));
        assert_eq!(now.edited(&wrong, &right), Settings { tab_size: 4, ..now.clone() });
    }

    #[test]
    fn the_file_is_not_written_over_somebody_elses_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let file = SettingsFile::new(path.clone());
        assert_eq!(file.load().settings(), Settings::default());
        let mut s = Settings { zoom: 130, ..Default::default() };
        assert!(matches!(file.save(&s, Turn::next(), false).unwrap(), Saved::Written));
        assert!(file.look().is_none());
        std::fs::write(&path, s.to_toml().replace("tab_size = 4", "tab_size = 7").replace("theme = \"system\"", "theme = dark")).unwrap();
        s.word_wrap = false;
        let Saved::Edited(before, after) = file.save(&s, Turn::next(), false).unwrap() else { panic!("written over") };
        assert_eq!(after.problems.len(), 1);
        assert!(std::fs::read_to_string(dir.path().join("settings.damaged.toml")).unwrap().contains("theme = dark"));
        s = s.edited(&before, &after);
        assert_eq!((s.tab_size, s.zoom, s.word_wrap), (7, 130, false));
        // the line with the mistake stays until it is mended, or the app ends
        assert!(matches!(file.save(&s, Turn::next(), false).unwrap(), Saved::Waiting));
        assert!(file.is_known());
        let text = s.to_toml().replace(r#"theme = "system""#, r#"theme = "dark""#);
        file.edit(|| std::fs::write(&path, &text)).unwrap();
        s = s.edited(&after, &read(&text));
        assert_eq!(s.theme, crate::settings::ThemePref::Dark);
        assert!(matches!(file.save(&s, Turn::next(), false).unwrap(), Saved::Written));
        assert_eq!(SettingsFile::new(path).load().settings(), s);
    }
}
