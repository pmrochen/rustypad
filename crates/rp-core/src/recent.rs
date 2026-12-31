//! What the Home page's list of recent files shows beside their names: size and age, and its filter by age.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// What the disk says about a recent file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileInfo {
    pub size: u64,
    /// When it was created (ms since 1970).
    pub created: i64,
}

impl FileInfo {
    /// `None` for a file that is gone or cannot be reached. A file system that does not keep when files
    /// were created gives the time of the last change instead.
    pub fn read(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        let created = meta.created().or_else(|_| meta.modified()).map_or(0, millis);
        Some(Self { size: meta.len(), created })
    }
}

fn millis(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// The time now, in ms since 1970.
pub fn now() -> i64 {
    millis(SystemTime::now())
}

/// The list's filter by when the files were created.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Created {
    #[default]
    Any,
    LastDay,
    LastWeek,
    LastMonth,
}

impl Created {
    pub const ALL: [Created; 4] = [Created::Any, Created::LastDay, Created::LastWeek, Created::LastMonth];

    /// Whether the list shows a file. One that is gone, or not looked at yet, has no age: only `Any` shows it.
    pub fn shows(self, file: Option<FileInfo>, now: i64) -> bool {
        let days = match self {
            Created::Any => return true,
            Created::LastDay => 1,
            Created::LastWeek => 7,
            Created::LastMonth => 30,
        };
        file.is_some_and(|f| now - f.created <= days * 24 * 60 * 60 * 1000)
    }
}

/// A file's size in three digits, as rustyfiles writes it: "28.1 KiB", "1.06 KiB", "257 KiB".
pub fn size_text(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let units = ["KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64 / 1024.;
    let mut unit = 0;
    // (what would be rounded up to 1024 is one of the next unit)
    while value >= 1023.5 && unit + 1 < units.len() {
        value /= 1024.;
        unit += 1;
    }
    let digits = if value < 9.995 {
        2
    } else if value < 99.95 {
        1
    } else {
        0
    };
    format!("{value:.digits$} {}", units[unit])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_have_three_digits() {
        for (bytes, text) in [
            (0, "0 B"),
            (1023, "1023 B"),
            (1024, "1.00 KiB"),
            (1085, "1.06 KiB"),
            (28_774, "28.1 KiB"),
            (263_168, "257 KiB"),
            (1024 * 1024 - 1, "1.00 MiB"),
            (1_224_065_679, "1.14 GiB"),
        ] {
            assert_eq!(size_text(bytes), text, "{bytes}");
        }
    }

    #[test]
    fn the_filter_goes_by_age() {
        const HOUR: i64 = 60 * 60 * 1000;
        let now = 1_800_000_000_000;
        let shown = |hours: i64| {
            let file = Some(FileInfo { size: 1, created: now - hours * HOUR });
            Created::ALL.map(|c| c.shows(file, now))
        };
        assert_eq!(shown(23), [true, true, true, true]);
        assert_eq!(shown(25), [true, false, true, true]);
        assert_eq!(shown(8 * 24), [true, false, false, true]);
        assert_eq!(shown(31 * 24), [true, false, false, false]);
        assert_eq!(Created::ALL.map(|c| c.shows(None, now)), [true, false, false, false]);
    }

    #[test]
    fn a_files_size_and_age_come_from_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        assert_eq!(FileInfo::read(&path), None);
        std::fs::write(&path, "hello").unwrap();
        let info = FileInfo::read(&path).unwrap();
        assert_eq!(info.size, 5);
        assert!(Created::LastDay.shows(Some(info), now()));
    }
}
