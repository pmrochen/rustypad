//! The session (which tabs are open, in which windows) and the recovery store (text that is
//! not saved), so a restart, a crash or Windows Update brings everything back as Notepad does.
//!
//! * `session.json` lists the windows and their tabs: file, position, encoding, line ending.
//! * `backup/<id>.txt` holds the text of each tab that has unsaved changes (or no file at all),
//!   written a moment after the last keystroke (UTF-8, `\n` breaks).
//!
//! Both are written atomically; a backup file no tab refers to is deleted on the next save. They are
//! written from several threads, so each write has its `Turn` (see `latest`).
//!
//! The recovery copies are worth more than the list of tabs: when `session.json` is damaged, gone or
//! older than a copy, loading gives the copies it does not know tabs of their own (`Session::recover`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::encoding::{Eol, TextEncoding};
use crate::latest::{Turn, in_turn};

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
    /// The encoding the file has, where another one was chosen for the next save (None: `encoding`). Its
    /// line ending is read from it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_encoding: Option<TextEncoding>,
    /// The encoding was chosen for the file, not detected.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub encoding_forced: bool,
    /// Cursor as a byte offset into the text.
    pub cursor: usize,
    pub scroll_y: f64,
    /// The text at the top of the editor (None: a session from before it was kept, or a tab that was
    /// never drawn; `scroll_y` decides).
    pub top: Option<TopRow>,
    /// The lines (from 0) whose block is folded away.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folds: Vec<usize>,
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
    /// The Home page, not a document (versions before it skip such a tab, as one without a file or text).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub home: bool,
}

impl TabSession {
    /// The Home page's entry.
    pub fn home() -> Self {
        Self { home: true, ..Self::default() }
    }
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
    /// The saved session, with a tab for every recovery copy that must not be lost (`recover`).
    pub fn load() -> Self {
        let (Some(file), Some(backups)) = (crate::paths::session_file(), crate::paths::backup_dir()) else {
            return Self::default();
        };
        Self::recover(&file, &backups)
    }

    /// Reads the session in `file`, and brings back the unsaved text in `backup_dir` that it does not know
    /// of: the next save would delete it.
    ///
    /// * The file is damaged: what can be read of it is used, each copy it has no tab for becomes an
    ///   untitled tab, and the file is kept as `session.damaged.json`.
    /// * It is gone: the same.
    /// * It is all right, but a copy is newer: the process ended between writing the copy and the session.
    pub fn recover(file: &Path, backup_dir: &Path) -> Self {
        let (mut session, written) = Self::read(file, || {
            if let Err(e) = std::fs::copy(file, file.with_file_name("session.damaged.json")) {
                log::warn!("keeping the damaged session: {e}");
            }
        });
        session.adopt(Backups::new(backup_dir.to_path_buf()).list(written));
        session
    }

    /// What `file` holds, and when it was written if it is all right. `damaged` is called when it is not.
    fn read(file: &Path, damaged: impl FnOnce()) -> (Self, Option<SystemTime>) {
        match std::fs::read(file) {
            Ok(bytes) => match serde_json::from_slice::<Self>(&bytes) {
                Ok(session) => (session, std::fs::metadata(file).and_then(|m| m.modified()).ok()),
                Err(e) => {
                    log::error!("{} is damaged ({e}): the tabs are made from the recovery copies", file.display());
                    damaged();
                    (Self::salvage(&bytes), None)
                }
            },
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    log::error!("reading {}: {e}", file.display());
                }
                (Self::default(), None)
            }
        }
    }

    /// The tabs with unsaved text of a session that is not this copy's own, in `folder` with its recovery copies, and
    /// the file with each one's text. Only reads.
    pub fn unsaved_in(folder: &Path) -> Vec<(TabSession, PathBuf)> {
        let store = Backups::new(folder.join("backup"));
        let copies = store.list(None);
        if copies.is_empty() {
            return Vec::new();
        }
        let (mut session, written) = Self::read(&folder.join("session.json"), || {});
        session.adopt(store.list(written));
        let tabs = session.windows.into_iter().flat_map(|w| w.tabs);
        tabs.filter(|t| (t.dirty || t.path.is_none()) && copies.contains(&t.id))
            .map(|tab| {
                let copy = store.file(tab.id);
                (tab, copy)
            })
            .collect()
    }

    /// What can be read of a session that is JSON, but not as this version writes it: every tab, without
    /// the values that make no sense.
    fn salvage(bytes: &[u8]) -> Self {
        use serde_json::{Map, Value};
        fn sound<T: serde::de::DeserializeOwned + Default>(value: &Value) -> T {
            let fits = |k: &String, v: &Value| serde_json::from_value::<T>(Map::from_iter([(k.clone(), v.clone())]).into()).is_ok();
            let kept = value.as_object().into_iter().flatten().filter(|(k, v)| fits(k, v));
            serde_json::from_value(Value::Object(kept.map(|(k, v)| (k.clone(), v.clone())).collect())).unwrap_or_default()
        }
        let list = |v: &Value, key: &str| v.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
        let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
            return Self::default();
        };
        let window = |w: &Value| WindowSession {
            tabs: list(w, "tabs").iter().map(sound::<TabSession>).filter(|t| t.home || t.id > 0).collect(),
            ..sound(w)
        };
        Self { windows: list(&value, "windows").iter().map(window).collect(), ..sound(&value) }
    }

    /// Gives the recovery copies `found` their tabs: one that is there has unsaved text then, the others are
    /// new untitled ones in the last window.
    fn adopt(&mut self, found: Vec<u64>) {
        let mut tabs: HashMap<u64, &mut TabSession> = self.windows.iter_mut().flat_map(|w| &mut w.tabs).map(|t| (t.id, t)).collect();
        let mut lost = Vec::new();
        for id in found {
            match tabs.get_mut(&id) {
                Some(tab) => tab.dirty = true,
                None => lost.push(id),
            }
        }
        if !lost.is_empty() {
            log::warn!("{} recovery copies had no tab in the session", lost.len());
            let named = self.windows.iter().flat_map(|w| &w.tabs).filter(|t| t.path.is_none()).map(|t| t.untitled).max().unwrap_or(0);
            if self.windows.is_empty() {
                self.windows.push(WindowSession::default());
            }
            let window = self.windows.last_mut().expect("there is one");
            window.tabs.extend((named + 1..).zip(lost).map(|(untitled, id)| TabSession {
                id,
                untitled,
                dirty: true,
                ..TabSession::default()
            }));
        }
        self.next_id = self.next_id.max(self.max_id() + 1);
    }

    /// The tabs with unsaved text only, behind the Home page: for a start that does not continue where the
    /// last one ended.
    pub fn only_unsaved(mut self) -> Self {
        for w in &mut self.windows {
            w.tabs.retain(|t| !t.home && (t.dirty || t.path.is_none()));
            w.active = 0;
        }
        self.windows.retain(|w| !w.tabs.is_empty());
        if let Some(first) = self.windows.first_mut() {
            first.tabs.insert(0, TabSession::home());
        }
        self
    }

    /// `turn`: when the session was collected.
    pub fn save(&self, turn: Turn) -> std::io::Result<()> {
        let (Some(file), Some(backups)) = (crate::paths::session_file(), crate::paths::backup_dir()) else {
            return Ok(());
        };
        self.save_to(&file, &backups, turn)
    }

    /// Writes the session and deletes backups no tab refers to any more, but not those written since
    /// the session was collected: it does not know of their text yet. Does nothing when a later
    /// session has been saved.
    pub fn save_to(&self, file: &Path, backup_dir: &Path, turn: Turn) -> std::io::Result<()> {
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        in_turn(file, turn, || {
            crate::paths::write_atomic(file, &json)?;
            self.delete_orphans(backup_dir, turn);
            Ok(())
        })
    }

    fn delete_orphans(&self, backup_dir: &Path, turn: Turn) {
        let live: HashSet<u64> = self.windows.iter().flat_map(|w| &w.tabs).filter(|t| t.dirty || t.path.is_none()).map(|t| t.id).collect();
        if let Ok(rd) = std::fs::read_dir(backup_dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let id = name.strip_suffix(".txt").and_then(|n| n.parse::<u64>().ok());
                if let Some(id) = id.filter(|id| !live.contains(id)) {
                    Backups::new(backup_dir.to_path_buf()).remove(id, turn);
                }
            }
        }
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

    /// `turn`: when the text was read from the tab.
    pub fn write(&self, id: u64, text: &str, turn: Turn) -> std::io::Result<()> {
        let file = self.file(id);
        in_turn(&file, turn, || crate::paths::write_atomic(&file, text.as_bytes()))
    }

    /// The copy's text. One that is damaged is still shown, as far as it can be read.
    pub fn read(&self, id: u64) -> Option<String> {
        let bytes = std::fs::read(self.file(id)).inspect_err(|e| {
            if e.kind() != std::io::ErrorKind::NotFound {
                log::error!("reading recovery copy {id}: {e}");
            }
        });
        bytes.ok().map(|b| String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
    }

    /// The ids of the copies that have text, or only of those written after `since`, in order.
    fn list(&self, since: Option<SystemTime>) -> Vec<u64> {
        let newer = |m: &std::fs::Metadata| since.is_none_or(|since| m.modified().is_ok_and(|t| t > since));
        let files = std::fs::read_dir(&self.dir).into_iter().flatten().flatten();
        let mut ids: Vec<u64> = files
            .filter(|e| e.metadata().is_ok_and(|m| m.len() > 0 && newer(&m)))
            .filter_map(|e| e.file_name().to_str()?.strip_suffix(".txt")?.parse().ok())
            .collect();
        ids.sort_unstable();
        ids
    }

    /// A text read from the tab before `turn` and still on its way to the disk is not written after this.
    pub fn remove(&self, id: u64, turn: Turn) {
        let file = self.file(id);
        let _ = in_turn(&file, turn, || match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        });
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
        store.write(1, "untitled text", Turn::next()).unwrap();
        store.write(2, "unsaved edit", Turn::next()).unwrap();
        store.write(3, "closed tab", Turn::next()).unwrap();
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
                    folds: vec![0, 7],
                    ..Default::default()
                },
            ],
            active: 1,
        });
        s.next_id = 5;
        s.save_to(&file, &bdir, Turn::next()).unwrap();
        assert_eq!(Session::recover(&file, &bdir), s);
        assert_eq!(store.read(1).as_deref(), Some("untitled text"));
        assert_eq!(store.read(2).as_deref(), Some("unsaved edit"));
        assert_eq!(store.read(3), None, "no tab refers to it");
    }

    /// A session of one tab.
    fn one_tab(dirty: bool) -> Session {
        let tab = TabSession { id: 1, path: Some("a.txt".into()), dirty, ..Default::default() };
        Session { windows: vec![WindowSession { tabs: vec![tab], active: 0 }], next_id: 2 }
    }

    #[test]
    fn a_session_saved_late_does_not_undo_a_later_one() {
        let dir = tempfile::tempdir().unwrap();
        let (file, bdir) = (dir.path().join("session.json"), dir.path().join("backup"));
        let store = Backups::new(bdir.clone());
        // collected before the tab was edited, held up on its way to the disk
        let early = Turn::next();
        store.write(1, "typed since", Turn::next()).unwrap();
        one_tab(true).save_to(&file, &bdir, Turn::next()).unwrap();
        one_tab(false).save_to(&file, &bdir, early).unwrap();
        assert_eq!(Session::recover(&file, &bdir), one_tab(true));
        assert_eq!(store.read(1).as_deref(), Some("typed since"));
    }

    #[test]
    fn a_session_keeps_backups_written_after_it_was_collected() {
        let dir = tempfile::tempdir().unwrap();
        let (file, bdir) = (dir.path().join("session.json"), dir.path().join("backup"));
        let store = Backups::new(bdir.clone());
        let early = Turn::next();
        store.write(1, "typed since", Turn::next()).unwrap();
        one_tab(false).save_to(&file, &bdir, early).unwrap();
        assert_eq!(store.read(1).as_deref(), Some("typed since"));
        one_tab(false).save_to(&file, &bdir, Turn::next()).unwrap();
        assert_eq!(store.read(1), None, "no tab refers to it");
    }

    #[test]
    fn a_backup_on_its_way_does_not_come_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = Backups::new(dir.path().join("backup"));
        // (nothing was there to remove yet: the first copy was still being written)
        let early = Turn::next();
        store.remove(1, Turn::next());
        store.write(1, "saved to its file meanwhile", early).unwrap();
        assert_eq!(store.read(1), None);
        store.write(1, "edited again", Turn::next()).unwrap();
        assert_eq!(store.read(1).as_deref(), Some("edited again"));
    }

    #[test]
    fn the_home_page_is_a_tab_of_the_session() {
        let window = |tabs| Session { windows: vec![WindowSession { tabs, active: 0 }], next_id: 1 };
        let s = window(vec![TabSession::home()]);
        assert!(!s.is_empty());
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Session>(&json).unwrap(), s);
        // (only its own entry says so)
        assert!(!serde_json::to_string(&window(vec![TabSession::default()])).unwrap().contains("home"));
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

    /// A profile with the recovery copies 1 and 7, and `session` as its session file.
    fn profile(session: Option<&str>) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let (file, bdir) = (dir.path().join("session.json"), dir.path().join("backup"));
        for id in [1, 7] {
            Backups::new(bdir.clone()).write(id, "unsaved", Turn::next()).unwrap();
        }
        if let Some(text) = session {
            std::fs::write(&file, text).unwrap();
        }
        (dir, file, bdir)
    }

    fn tabs(s: &Session) -> Vec<(u64, bool, Option<&str>)> {
        s.windows.iter().flat_map(|w| &w.tabs).map(|t| (t.id, t.dirty, t.path.as_deref())).collect()
    }

    #[test]
    fn unsaved_text_outlives_a_damaged_or_missing_session() {
        let zeros = "\0".repeat(300);
        for damaged in [Some("{ \"windows\": [ { \"tabs\": [ { \"id\": 1, \"pa"), Some(""), Some(zeros.as_str()), None] {
            let (_dir, file, bdir) = profile(damaged);
            let s = Session::recover(&file, &bdir);
            assert_eq!(tabs(&s), [(1, true, None), (7, true, None)], "{damaged:?}");
            assert_eq!(s.windows[0].tabs.iter().map(|t| t.untitled).collect::<Vec<_>>(), [1, 2]);
            assert_eq!(s.next_id, 8);
            let kept = std::fs::read_to_string(file.with_file_name("session.damaged.json")).ok();
            assert_eq!(kept.as_deref(), damaged);
            // and the next save keeps the copies
            s.save_to(&file, &bdir, Turn::next()).unwrap();
            assert_eq!(Backups::new(bdir).read(7).as_deref(), Some("unsaved"));
        }
    }

    #[test]
    fn a_value_that_makes_no_sense_costs_no_tab() {
        let json = r#"{ "windows": [ { "active": 1, "tabs": [
            { "id": 1, "path": "a.txt", "dirty": true, "encoding": "klingon", "cursor": 5 },
            { "id": 2, "path": "b.txt", "cursor": -3 } ] } ], "next_id": 12 }"#;
        let (_dir, file, bdir) = profile(Some(json));
        let s = Session::recover(&file, &bdir);
        assert_eq!(tabs(&s), [(1, true, Some("a.txt")), (2, false, Some("b.txt")), (7, true, None)]);
        assert_eq!((s.windows[0].active, s.windows[0].tabs[0].cursor, s.next_id), (1, 5, 12));
    }

    #[test]
    fn only_copies_newer_than_a_sound_session_get_a_tab() {
        let (_dir, file, bdir) = profile(None);
        let store = Backups::new(bdir.clone());
        let at = |path: &Path, secs: u64| {
            let time = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000 + secs);
            std::fs::File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
        };
        store.write(8, "", Turn::next()).unwrap();
        std::fs::write(&file, serde_json::to_vec(&one_tab(false)).unwrap()).unwrap();
        at(&file, 50);
        // left behind long ago (its deletion failed), and typed just before the process ended
        at(&store.file(7), 10);
        at(&store.file(1), 60);
        assert_eq!(tabs(&Session::recover(&file, &bdir)), [(1, true, Some("a.txt"))]);
        at(&store.file(7), 60);
        assert_eq!(tabs(&Session::recover(&file, &bdir)), [(1, true, Some("a.txt")), (7, true, None)]);
    }

    #[test]
    fn a_start_on_the_home_page_keeps_unsaved_text() {
        let tab = |id, path: Option<&str>, dirty| TabSession { id, path: path.map(Into::into), dirty, ..Default::default() };
        let window = |tabs| WindowSession { tabs, active: 1 };
        let windows = vec![
            window(vec![tab(1, Some("saved.txt"), false), TabSession::home()]),
            window(vec![tab(2, Some("saved.txt"), false), tab(3, Some("edited.txt"), true), tab(4, None, true)]),
        ];
        let s = Session { windows, next_id: 5 }.only_unsaved();
        assert_eq!(tabs(&s), [(0, false, None), (3, true, Some("edited.txt")), (4, true, None)]);
        assert!(s.windows[0].tabs[0].home && s.windows[0].active == 0 && s.next_id == 5);
        assert!(one_tab(false).only_unsaved().is_empty());
    }
}
