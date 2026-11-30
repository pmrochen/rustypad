//! One open document: the editor's state plus what Notepad keeps about a file (path, encoding,
//! line ending, unsaved changes), the change markers, Auto Save and the recovery copy.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::component::input::{
    EditorState, GutterDecoration, GutterDecorationCollection, InputEvent, Position, RangeDecoration, RangeDecorationCollection,
    RangeDecorationStyle,
};
use gpui_kit::*;
use rp_core::encoding::{self, Eol, TextEncoding};
use rp_core::session::{Backups, TabSession};

use crate::t;

pub enum DocEvent {
    /// The text changed (dirty state, counts, title).
    Changed,
    /// Saved, reloaded, renamed: the title and status bar change.
    Meta,
    /// The editor lost focus (Auto Save "on focus change").
    Blurred,
}

pub struct Document {
    pub id: u64,
    pub editor: Entity<EditorState>,
    pub path: Option<PathBuf>,
    /// "Untitled N" number of a tab without a file.
    pub untitled: u32,
    pub encoding: TextEncoding,
    pub eol: Eol,
    /// Language id for the highlighter ("" = plain text).
    pub language: String,
    /// Chosen in the Language menu (not detected).
    pub language_forced: bool,
    /// The text as it is in the file (normalised to `\n`), for the dirty state and the markers.
    baseline: String,
    pub dirty: bool,
    /// Some bytes could not be decoded when the file was read.
    pub lossy: bool,
    /// The file changed on disk while there are unsaved changes here: Auto Save stays away.
    pub conflict: bool,
    /// Too large for highlighting, minimap and markers.
    pub large: bool,
    pub file_stamp: (i64, u64),
    /// Word wrap of this tab, when it differs from the setting.
    pub word_wrap: Option<bool>,
    markers: Option<GutterDecorationCollection>,
    /// The find bar's highlights of every match.
    find_marks: Option<RangeDecorationCollection>,
    /// Indentation in effect: tab characters or spaces, and columns per level.
    pub indent_tabs: bool,
    pub indent_width: u8,
    /// Chosen in the status bar for this tab (otherwise detected or from the settings).
    pub indent_forced: bool,
    /// Bumped on every edit; the delayed jobs (markers, recovery copy, Auto Save) check it.
    edit_serial: u64,
    backup_written: u64,
    _subs: Vec<Subscription>,
}

impl EventEmitter<DocEvent> for Document {}

/// What a file read gives.
pub struct Loaded {
    pub text: String,
    pub encoding: TextEncoding,
    pub eol: Eol,
    pub lossy: bool,
    pub stamp: (i64, u64),
}

/// Reads a file (off the UI thread). Errors are user-readable.
pub fn read_file(path: &Path, forced: Option<TextEncoding>) -> Result<Loaded, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if forced.is_none() && encoding::looks_binary(&bytes) {
        log::info!("{} looks binary; opening anyway", path.display());
    }
    let d = encoding::decode(&bytes, forced);
    Ok(Loaded { text: d.text, encoding: d.encoding, eol: d.eol, lossy: d.lossy, stamp: rp_core::session::file_stamp(path) })
}

impl Document {
    /// A new, empty document (or one restored from the session when `text` is given).
    pub fn new(id: u64, untitled: u32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let s = crate::settings::get(cx).clone();
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .line_number(s.line_numbers)
                // rustypad has its own find bar (regex, whole word): the editor's panel stays off
                .searchable(false)
                .soft_wrap(s.word_wrap)
                .folding(s.folding)
                .indent_guides(s.indent_guides)
                .auto_close(s.auto_close_brackets)
                .smart_indent(s.smart_indent)
                .show_whitespaces(s.show_whitespace)
                .scroll_beyond_last_line(beyond_rows(s.scroll_beyond_last_line))
                .active_line_only_when_focused(!s.highlight_current_line)
        });
        let subs = vec![cx.subscribe_in(&editor, window, |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => this.on_change(window, cx),
            InputEvent::Blur => cx.emit(DocEvent::Blurred),
            _ => {}
        })];
        Self {
            id,
            editor,
            path: None,
            untitled,
            encoding: s.default_encoding,
            eol: s.default_eol,
            language: String::new(),
            language_forced: false,
            baseline: String::new(),
            dirty: false,
            lossy: false,
            conflict: false,
            large: false,
            file_stamp: (0, 0),
            word_wrap: None,
            markers: None,
            find_marks: None,
            indent_tabs: !s.insert_spaces,
            indent_width: s.tab_size,
            indent_forced: false,
            edit_serial: 0,
            backup_written: 0,
            _subs: subs,
        }
    }

    /// Fills the document with a file's contents.
    pub fn load(&mut self, path: PathBuf, loaded: Loaded, window: &mut Window, cx: &mut Context<Self>) {
        let large_limit = crate::settings::get(cx).large_file_mb as usize * 1024 * 1024;
        self.large = loaded.text.len() > large_limit;
        self.encoding = loaded.encoding;
        self.eol = loaded.eol;
        self.lossy = loaded.lossy;
        self.file_stamp = loaded.stamp;
        self.path = Some(path);
        self.untitled = 0;
        self.conflict = false;
        self.baseline = loaded.text;
        let text = self.baseline.clone();
        self.apply_indentation(&text, window, cx);
        self.editor.update(cx, |e, cx| e.set_value(text, window, cx));
        self.detect_language(cx);
        self.dirty = false;
        self.clear_markers(cx);
        cx.emit(DocEvent::Meta);
    }

    /// Restores a tab of the last session: the file (or the recovery copy of its unsaved text).
    pub fn restore(&mut self, tab: &TabSession, file: Option<Loaded>, backup: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.encoding = tab.encoding;
        self.eol = tab.eol;
        self.word_wrap = tab.word_wrap;
        self.untitled = tab.untitled;
        self.path = tab.path.as_ref().map(PathBuf::from);
        if let Some(f) = file {
            self.baseline = f.text;
            self.lossy = f.lossy;
            // the file changed while rustypad was closed: its text is the new baseline; unsaved edits stay a conflict
            self.conflict = tab.dirty && f.stamp != (tab.file_mtime_ms, tab.file_len) && tab.file_mtime_ms != 0;
            self.file_stamp = if tab.dirty { (tab.file_mtime_ms, tab.file_len) } else { f.stamp };
            if !tab.dirty {
                self.encoding = f.encoding;
                self.eol = f.eol;
            }
        }
        let text = backup.unwrap_or_else(|| self.baseline.clone());
        self.large = text.len() > crate::settings::get(cx).large_file_mb as usize * 1024 * 1024;
        self.apply_indentation(&text, window, cx);
        self.editor.update(cx, |e, cx| {
            e.set_value(text.clone(), window, cx);
            let cursor = tab.cursor.min(text.len());
            e.set_selected_range(cursor..cursor, cx);
            e.set_scroll_y_f64(tab.scroll_y, cx);
        });
        match &tab.language {
            Some(l) => self.set_language(l.clone(), true, cx),
            None => self.detect_language(cx),
        }
        self.backup_written = 0;
        self.refresh_dirty(cx);
        self.edit_serial += 1;
        self.schedule_markers(cx);
    }

    pub fn text(&self, cx: &App) -> String {
        self.editor.read(cx).text().to_string()
    }

    pub fn title(&self) -> String {
        match &self.path {
            Some(p) => p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string()),
            None if self.untitled <= 1 => t!("Untitled").to_string(),
            None => format!("{} {}", t!("Untitled"), self.untitled),
        }
    }

    pub fn is_untitled(&self) -> bool {
        self.path.is_none()
    }

    /// A fresh, empty, unchanged untitled tab (replaced when a file is opened into it).
    pub fn is_pristine(&self, cx: &App) -> bool {
        self.path.is_none() && !self.dirty && self.editor.read(cx).text().len() == 0
    }

    fn on_change(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.edit_serial += 1;
        self.refresh_dirty(cx);
        self.schedule_markers(cx);
        self.schedule_backup(cx);
        cx.emit(DocEvent::Changed);
    }

    fn refresh_dirty(&mut self, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text();
        self.dirty = if self.path.is_none() { text.len() > 0 } else { text.len() != self.baseline.len() || *text != self.baseline };
    }

    // ------------------------------------------------------------ language

    pub fn detect_language(&mut self, cx: &mut Context<Self>) {
        if self.language_forced {
            return;
        }
        let first_line = {
            let text = self.editor.read(cx).text();
            let end = text.len().min(512);
            let head = text.slice(..text.floor_char_boundary(end)).to_string();
            head.lines().next().unwrap_or("").to_string()
        };
        let name = self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string());
        let id = rp_core::language::detect(name.as_deref(), &first_line);
        self.set_language(id, false, cx);
    }

    pub fn set_language(&mut self, id: String, forced: bool, cx: &mut Context<Self>) {
        self.language_forced = forced;
        self.language = id;
        let highlight = crate::settings::get(cx).syntax_highlighting && !self.large;
        let token = if highlight && !self.language.is_empty() { self.language.clone() } else { "text".to_string() };
        self.editor.update(cx, |e, cx| e.set_highlighter(token, cx));
        cx.emit(DocEvent::Meta);
    }

    /// Works out the indentation from the text (Detect indentation) or takes it from the settings,
    /// unless this tab's indentation was chosen by hand.
    fn apply_indentation(&mut self, text: &str, _window: &mut Window, cx: &mut Context<Self>) {
        if self.indent_forced {
            return;
        }
        let s = crate::settings::get(cx);
        let (tabs, width) = match rp_core::indent::detect(text).filter(|_| s.detect_indentation) {
            // a file indented with tabs shows them as wide as the Tab size setting
            Some(i) if i.tabs => (true, s.tab_size),
            Some(i) => (false, i.width),
            None => (!s.insert_spaces, s.tab_size),
        };
        self.set_tab_size(tabs, width, cx);
    }

    fn set_tab_size(&mut self, tabs: bool, width: u8, cx: &mut Context<Self>) {
        self.indent_tabs = tabs;
        self.indent_width = width.clamp(1, 16);
        let size = gpui_kit::component::input::TabSize { tab_size: self.indent_width as usize, hard_tabs: tabs };
        self.editor.update(cx, |e, cx| e.set_tab_size(size, cx));
        cx.emit(DocEvent::Meta);
    }

    /// The status bar's indentation menu: this tab indents with tabs or spaces of `width` columns.
    pub fn set_indentation(&mut self, tabs: bool, width: u8, cx: &mut Context<Self>) {
        self.indent_forced = true;
        self.set_tab_size(tabs, width, cx);
    }

    /// The status bar's "Detect indentation from content": back to what the file and the settings say.
    pub fn redetect_indentation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.indent_forced = false;
        let text = self.text(cx);
        self.apply_indentation(&text, window, cx);
    }

    // ------------------------------------------------------------ find highlights

    /// Highlights every match of the find bar, the current one stronger. An empty list clears them.
    pub fn set_find_marks(&mut self, matches: &[std::ops::Range<usize>], current: Option<usize>, cx: &mut Context<Self>) {
        let p = crate::app::palette(cx);
        let marks: Vec<RangeDecoration> = matches
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let color = if Some(i) == current { p.accent.opacity(0.45) } else { p.modified.opacity(if p.dark { 0.30 } else { 0.28 }) };
                RangeDecoration::new(r.clone()).with_style(RangeDecorationStyle::Fill).with_color(color)
            })
            .collect();
        match &self.find_marks {
            Some(m) => m.set(marks, cx),
            None if marks.is_empty() => {}
            None => {
                let m = self.editor.update(cx, |e, cx| e.create_range_decorations_collection(marks, cx));
                self.find_marks = Some(m);
            }
        }
    }

    // ------------------------------------------------------------ saving

    /// The bytes to write, after the save-time clean-ups (trim, final newline). The second value:
    /// characters the encoding cannot hold.
    fn bytes_for_save(&mut self, window: &mut Window, cx: &mut Context<Self>) -> (Vec<u8>, bool) {
        let s = crate::settings::get(cx).clone();
        let mut text = self.text(cx);
        let mut changed = false;
        if s.trim_trailing_whitespace
            && let Some(t) = rp_core::text_ops::trim_trailing_whitespace(&text)
        {
            text = t;
            changed = true;
        }
        if s.insert_final_newline && !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
            changed = true;
        }
        if changed {
            let sel = self.editor.read(cx).selected_range();
            self.editor.update(cx, |e, cx| {
                e.select_all(window, cx);
                e.replace(text.clone(), window, cx);
                let end = sel.end.min(text.len());
                e.set_selected_range(sel.start.min(end)..end, cx);
            });
        }
        let (bytes, lossy) = encoding::encode(&text, self.encoding, self.eol);
        (bytes, lossy)
    }

    /// Writes the document to `path` (its own file when `None`). Returns an error message.
    pub fn save_to(&mut self, path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let target = path.clone().or_else(|| self.path.clone()).ok_or_else(|| t!("The document has no file yet.").to_string())?;
        let (bytes, lossy) = self.bytes_for_save(window, cx);
        if lossy {
            log::warn!("{}: some characters cannot be written in {}", target.display(), self.encoding);
        }
        write_file(&target, &bytes).map_err(|e| e.to_string())?;
        let renamed = self.path.as_ref() != Some(&target);
        self.path = Some(target.clone());
        self.untitled = 0;
        self.baseline = self.text(cx);
        self.dirty = false;
        self.conflict = false;
        self.file_stamp = rp_core::session::file_stamp(&target);
        if let Some(store) = Backups::default_store() {
            store.remove(self.id);
        }
        if renamed {
            self.detect_language(cx);
        }
        self.clear_markers(cx);
        crate::settings::update_quiet(cx, |s| s.note_recent(&target.display().to_string()));
        cx.emit(DocEvent::Meta);
        Ok(())
    }

    /// Reloads the file from disk (Revert, or an outside change while there are no unsaved edits).
    pub fn reload(&mut self, forced: Option<TextEncoding>, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let path = self.path.clone().ok_or_else(|| t!("The document has no file yet.").to_string())?;
        let loaded = read_file(&path, forced)?;
        let sel = self.editor.read(cx).selected_range();
        let scroll = self.editor.read(cx).scroll_y_f64();
        self.load(path, loaded, window, cx);
        self.editor.update(cx, |e, cx| {
            let len = e.text().len();
            e.set_selected_range(sel.start.min(len)..sel.end.min(len), cx);
            e.set_scroll_y_f64(scroll, cx);
        });
        Ok(())
    }

    /// Whether the file changed on disk since it was read or saved.
    pub fn changed_on_disk(&self) -> bool {
        match &self.path {
            Some(p) => {
                let now = rp_core::session::file_stamp(p);
                now != (0, 0) && now != self.file_stamp
            }
            None => false,
        }
    }

    /// Notices an outside change: reloads when there are no unsaved changes, else marks a conflict.
    /// Returns true when the user should be asked.
    pub fn check_disk(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.changed_on_disk() {
            return false;
        }
        if !self.dirty && crate::settings::get(cx).reload_changed_files {
            if let Err(e) = self.reload(None, window, cx) {
                log::warn!("reload: {e}");
            }
            return false;
        }
        self.conflict = true;
        self.file_stamp = self.path.as_deref().map(rp_core::session::file_stamp).unwrap_or_default();
        cx.emit(DocEvent::Meta);
        true
    }

    pub fn autosave_state(&self) -> rp_core::autosave::DocState {
        rp_core::autosave::DocState { has_path: self.path.is_some(), dirty: self.dirty, read_only: false, conflict: self.conflict }
    }

    // ------------------------------------------------------------ change markers

    fn clear_markers(&mut self, cx: &mut Context<Self>) {
        if let Some(m) = &self.markers {
            m.set(Vec::new(), cx);
        }
    }

    fn schedule_markers(&mut self, cx: &mut Context<Self>) {
        if !crate::settings::get(cx).change_markers || self.large || self.path.is_none() {
            self.clear_markers(cx);
            return;
        }
        let serial = self.edit_serial;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let Some((baseline, current)) =
                this.update(cx, |this, cx| (this.edit_serial == serial).then(|| (this.baseline.clone(), this.text(cx)))).ok().flatten()
            else {
                return;
            };
            let changes = cx.background_executor().spawn(async move { (rp_core::markers::diff(&baseline, &current), current) }).await;
            let _ = this.update(cx, |this, cx| {
                if this.edit_serial == serial {
                    this.paint_markers(&changes.0, &changes.1, cx);
                }
            });
        })
        .detach();
    }

    fn paint_markers(&mut self, changes: &[(usize, rp_core::markers::Change)], text: &str, cx: &mut Context<Self>) {
        let p = crate::app::palette(cx);
        // byte offset of each line start
        let mut starts = vec![0usize];
        starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        let decorations: Vec<GutterDecoration> = changes
            .iter()
            .filter_map(|(line, kind)| {
                let start = *starts.get(*line)?;
                let end = starts.get(line + 1).map_or(text.len(), |n| n.saturating_sub(1)).max(start);
                let color = match kind {
                    rp_core::markers::Change::Added => p.added,
                    rp_core::markers::Change::Modified => p.modified,
                    rp_core::markers::Change::Removed => p.removed,
                };
                let range = if *kind == rp_core::markers::Change::Removed { start..start } else { start..end };
                Some(GutterDecoration::new(range).with_color(color))
            })
            .collect();
        match &self.markers {
            Some(m) => m.set(decorations, cx),
            None => {
                let m = self.editor.update(cx, |e, cx| e.create_gutter_decorations_collection(decorations, cx));
                self.markers = Some(m);
            }
        }
    }

    // ------------------------------------------------------------ recovery copy

    /// Writes the unsaved text to the recovery store a moment after the last keystroke.
    fn schedule_backup(&mut self, cx: &mut Context<Self>) {
        if !crate::settings::get(cx).recover_unsaved {
            return;
        }
        let serial = self.edit_serial;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let Some(job) = this
                .update(cx, |this, cx| {
                    (this.edit_serial == serial && this.backup_written != serial).then(|| {
                        this.backup_written = serial;
                        (this.id, this.dirty, this.text(cx))
                    })
                })
                .ok()
                .flatten()
            else {
                return;
            };
            cx.background_executor()
                .spawn(async move {
                    let Some(store) = Backups::default_store() else {
                        return;
                    };
                    let (id, dirty, text) = job;
                    if dirty {
                        if let Err(e) = store.write(id, &text) {
                            log::error!("recovery copy: {e}");
                        }
                    } else {
                        store.remove(id);
                    }
                })
                .await;
            let _ = this.update(cx, |_, cx| crate::app::session_dirty(cx));
        })
        .detach();
    }

    /// Writes the recovery copy now (on quit), when it is behind.
    pub fn flush_backup(&mut self, cx: &mut Context<Self>) {
        if self.backup_written == self.edit_serial {
            return;
        }
        self.backup_written = self.edit_serial;
        if let Some(store) = Backups::default_store() {
            if self.dirty {
                let _ = store.write(self.id, &self.text(cx));
            } else {
                store.remove(self.id);
            }
        }
    }

    /// The tab's entry in the session file.
    pub fn session_entry(&self, cx: &App) -> TabSession {
        let e = self.editor.read(cx);
        TabSession {
            id: self.id,
            path: self.path.as_ref().map(|p| p.display().to_string()),
            untitled: self.untitled,
            language: self.language_forced.then(|| self.language.clone()),
            encoding: self.encoding,
            eol: self.eol,
            cursor: e.cursor(),
            scroll_y: e.scroll_y_f64(),
            word_wrap: self.word_wrap,
            dirty: self.dirty,
            file_mtime_ms: self.file_stamp.0,
            file_len: self.file_stamp.1,
            pinned: false,
        }
    }

    // ------------------------------------------------------------ editing helpers

    /// Applies a line operation as one undo step.
    pub fn apply_edit(&mut self, edit: rp_core::text_ops::Edit, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |e, cx| {
            e.set_selected_range(edit.range.clone(), cx);
            e.replace(edit.replacement, window, cx);
            e.set_selected_range(edit.selection, cx);
        });
    }

    pub fn go_to(&mut self, line: u32, column: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |e, cx| {
            e.set_cursor_position(Position { line: line.saturating_sub(1), character: column.saturating_sub(1) }, window, cx);
        });
    }

    /// Applies settings that live in the editor state (called when the settings change).
    pub fn apply_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = crate::settings::get(cx).clone();
        let wrap = self.word_wrap.unwrap_or(s.word_wrap);
        self.editor.update(cx, |e, cx| {
            e.set_line_number(s.line_numbers, window, cx);
            e.set_soft_wrap(wrap, window, cx);
            e.set_folding(s.folding, window, cx);
            e.set_indent_guides(s.indent_guides, window, cx);
            e.set_auto_close(s.auto_close_brackets, window, cx);
            e.set_smart_indent(s.smart_indent, window, cx);
            e.set_show_whitespaces(s.show_whitespace, window, cx);
            e.set_scroll_beyond_last_line(beyond_rows(s.scroll_beyond_last_line), window, cx);
            e.set_active_line_only_when_focused(!s.highlight_current_line, window, cx);
        });
        let text = self.text(cx);
        self.apply_indentation(&text, window, cx);
        let lang = self.language.clone();
        let forced = self.language_forced;
        self.set_language(lang, forced, cx);
        self.edit_serial += 1;
        self.schedule_markers(cx);
    }

    pub fn set_word_wrap(&mut self, wrap: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.word_wrap = Some(wrap);
        self.editor.update(cx, |e, cx| e.set_soft_wrap(wrap, window, cx));
        cx.emit(DocEvent::Meta);
    }

    pub fn word_wrap_on(&self, cx: &App) -> bool {
        self.word_wrap.unwrap_or(crate::settings::get(cx).word_wrap)
    }
}

/// "Scroll beyond the last line": half a window (the editor's default) or none.
fn beyond_rows(on: bool) -> Option<usize> {
    if on { None } else { Some(0) }
}

/// Writes a file in place (keeping its permissions, links and alternate streams), after
/// creating its folder.
fn write_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, bytes)
}
