//! The session (which tabs are open, in which windows) and the recovery store (text that is
//! not saved), so a restart, a crash or Windows Update brings everything back as Notepad does.
//!
//! * `session.json` lists the windows and their tabs: file, position, encoding, line ending.
//! * `backup/<id>.txt` holds the text of each tab that has unsaved changes (or no file at all),
//!   written a moment after the last keystroke (UTF-8, `\n` breaks).
//!
//! Both are written atomically; a backup file no tab refers to is deleted on the next save.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::encoding::{Eol, TextEncoding};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TabSession {
    /// Stable id of the tab; names its backup file.
    pub id: u64,
    pub path: Option<String>,
    /// "Untitled 3" numbering for tabs without a file.
    pub untitled: u32,
    /// Chosen in the Language menu (None: detected).
    pub language: Option<String>,
    pub encoding: TextEncoding,
    pub eol: Eol,
    /// Cursor as a byte offset into the text.
    pub cursor: usize,
    pub scroll_y: f64,
    /// The text at the top of the editor (None: a session from before it was kept, or a tab that was
    /// never drawn; `scroll_y` decides).
    pub top: Option<TopRow>,
    pub word_wrap: Option<bool>,
    /// The preview is on for this tab (None: a session from before tabs had their own switch, or a
    /// file still being opened; the setting for newly opened documents decides).
    pub preview: Option<bool>,
    /// The text differs from the file: it is in `backup/<id>.txt`.
    pub dirty: bool,
    /// The file's modification time (ms since 1970) and size when it was last loaded or saved,
    /// to notice that it changed while rustypad was closed.
    pub file_mtime_ms: i64,
    pub file_len: u64,
    pub pinned: bool,
}

/// The place in the text where the editor's first visible row starts. The scroll position in pixels
/// (`TabSession::scroll_y`) says too little on its own: the editor wraps a large text over many
/// frames, and until then the height of the lines above is only estimated. It also changes with the
/// window's width and the zoom.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct TopRow {
    /// Line, from 0.
    pub line: usize,
    /// Byte offset in the line (a wrapped line has several rows).
    pub column: usize,
    /// How far the view is scrolled past the row's top, in rows (0 to 1).
    pub past: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct WindowSession {
    pub tabs: Vec<TabSession>,
    pub active: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Session {
    pub windows: Vec<WindowSession>,
    /// The next tab id to hand out (ids are never reused within a profile).
    pub next_id: u64,
}

impl Session {
    pub fn load() -> Self {
        crate::paths::session_file().map(|p| Self::load_from(&p)).unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Self {
        std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let (Some(file), Some(backups)) = (crate::paths::session_file(), crate::paths::backup_dir()) else {
            return Ok(());
        };
        self.save_to(&file, &backups)
    }

    /// Writes the session and deletes backups no tab refers to any more.
    pub fn save_to(&self, file: &Path, backup_dir: &Path) -> std::io::Result<()> {
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        crate::paths::write_atomic(file, &json)?;
        let live: HashSet<u64> = self.windows.iter().flat_map(|w| &w.tabs).filter(|t| t.dirty || t.path.is_none()).map(|t| t.id).collect();
        if let Ok(rd) = std::fs::read_dir(backup_dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let id = name.strip_suffix(".txt").and_then(|n| n.parse::<u64>().ok());
                if id.is_some_and(|id| !live.contains(&id)) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.windows.iter().all(|w| w.tabs.is_empty())
    }

    pub fn take_id(&mut self) -> u64 {
        self.next_id = self.next_id.max(1);
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// The highest tab id in use, so ids handed out later never collide with restored ones.
    pub fn max_id(&self) -> u64 {
        self.windows.iter().flat_map(|w| &w.tabs).map(|t| t.id).max().unwrap_or(0)
    }
}

/// The recovery store: one file per tab id.
pub struct Backups {
    dir: PathBuf,
}

impl Backups {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn default_store() -> Option<Self> {
        crate::paths::backup_dir().map(Self::new)
    }

    fn file(&self, id: u64) -> PathBuf {
        self.dir.join(format!("{id}.txt"))
    }

    pub fn write(&self, id: u64, text: &str) -> std::io::Result<()> {
        crate::paths::write_atomic(&self.file(id), text.as_bytes())
    }

    pub fn read(&self, id: u64) -> Option<String> {
        std::fs::read_to_string(self.file(id)).ok()
    }

    pub fn remove(&self, id: u64) {
        let _ = std::fs::remove_file(self.file(id));
    }
}

/// A file's modification time in ms since 1970 and its length (0, 0 when it cannot be read).
pub fn file_stamp(path: &Path) -> (i64, u64) {
    let Ok(meta) = std::fs::metadata(path) else {
        return (0, 0);
    };
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
    (mtime, meta.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_round_trips_and_orphan_backups_go() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("session.json");
        let bdir = dir.path().join("backup");
        let store = Backups::new(bdir.clone());
        store.write(1, "untitled text").unwrap();
        store.write(2, "unsaved edit").unwrap();
        store.write(3, "closed tab").unwrap();
        let mut s = Session::default();
        s.windows.push(WindowSession {
            tabs: vec![
                TabSession { id: 1, untitled: 1, ..Default::default() },
                TabSession { id: 2, path: Some("a.txt".into()), dirty: true, cursor: 5, ..Default::default() },
                TabSession {
                    id: 4,
                    path: Some("b.md".into()),
                    preview: Some(true),
                    top: Some(TopRow { line: 12, column: 80, past: 0.5 }),
                    ..Default::default()
                },
            ],
            active: 1,
        });
        s.save_to(&file, &bdir).unwrap();
        assert_eq!(Session::load_from(&file), s);
        assert_eq!(store.read(1).as_deref(), Some("untitled text"));
        assert_eq!(store.read(2).as_deref(), Some("unsaved edit"));
        assert_eq!(store.read(3), None, "no tab refers to it");
    }

    #[test]
    fn ids_are_never_reused() {
        let mut s = Session::default();
        assert_eq!((s.take_id(), s.take_id()), (1, 2));
        s.next_id = 0;
        s.windows.push(WindowSession { tabs: vec![TabSession { id: 9, ..Default::default() }], active: 0 });
        s.next_id = s.max_id() + 1;
        assert_eq!(s.take_id(), 10);
    }

    #[test]
    fn a_broken_session_file_is_an_empty_session() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("s.json");
        std::fs::write(&f, "{ not json").unwrap();
        assert!(Session::load_from(&f).is_empty());
    }
}
