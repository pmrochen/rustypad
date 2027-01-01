//! One open document: the editor's state plus what Notepad keeps about a file (path, encoding,
//! line ending, unsaved changes), the change markers, Auto Save and the recovery copy.

use std::path::{Path, PathBuf};
use std::time::Duration;

use futures::FutureExt as _;
use futures::channel::oneshot;
use futures::future::Shared;
use gpui_kit::component::Theme;
use gpui_kit::component::input::{
    DisplayPoint, EditorState, GutterDecoration, GutterDecorationCollection, InputEvent, Position, RangeDecoration,
    RangeDecorationCollection, RangeDecorationStyle, TextDecoration, TextDecorationCollection,
};
use gpui_kit::*;
use rp_core::encoding::{self, Eol, TextEncoding};
use rp_core::latest::Turn;
use rp_core::session::{Backups, TabSession, TopRow};

use crate::t;
use crate::workspace::Saved;

/// How often a restored scroll position is corrected at most (`Document::settle_top`); once or twice
/// is enough, unless the text no longer reaches that far.
const TOP_CORRECTIONS: u8 = 4;

pub enum DocEvent {
    /// The text changed (dirty state, counts, title).
    Changed,
    /// Saved, reloaded, renamed: the title and status bar change.
    Meta,
    /// The editor lost focus (Auto Save "on focus change").
    Blurred,
    /// A word count finished off the UI thread: only the status bar changes.
    Words,
}

/// Texts up to this size are counted at once on the UI thread (well under a millisecond in an
/// optimized build); larger ones off it, a moment after the last change.
const WORDS_AT_ONCE: usize = 256 * 1024;
/// The pause after the last change before a large text is counted again.
const WORDS_DELAY: Duration = Duration::from_millis(300);

/// How strong the selection is while the window is inactive, of its colour in an active one.
const INACTIVE_SELECTION: f32 = 0.5;

/// The end of a save: it comes when the file is written, or could not be.
pub type Saving = Shared<oneshot::Receiver<()>>;

/// A file as a save left it.
struct Written {
    path: PathBuf,
    real_path: Option<PathBuf>,
    text: String,
    encoding: TextEncoding,
    eol: Eol,
    stamp: (i64, u64),
    /// The document's `edit_serial` for this text.
    serial: u64,
}

impl Written {
    fn new(path: PathBuf, text: String, encoding: TextEncoding, eol: Eol, serial: u64) -> Self {
        let (real_path, stamp) = (path.canonicalize().ok(), rp_core::session::file_stamp(&path));
        Self { path, real_path, text, encoding, eol, stamp, serial }
    }
}

pub struct Document {
    pub id: u64,
    pub editor: Entity<EditorState>,
    pub path: Option<PathBuf>,
    /// "Untitled N" number of a tab without a file.
    pub untitled: u32,
    /// What the next save writes. It differs from the file's own when another one was chosen, which is an
    /// unsaved change as an edit is.
    pub encoding: TextEncoding,
    pub eol: Eol,
    /// What the file has (`None` for the line ending: another one was chosen for a file with several kinds).
    file_encoding: TextEncoding,
    file_eol: Option<Eol>,
    /// The encoding was chosen for this file: reading it again does not detect another.
    encoding_forced: bool,
    /// Language id for the highlighter ("" = plain text).
    pub language: String,
    /// Chosen in the Language menu (not detected).
    pub language_forced: bool,
    /// The text as it is in the file (normalised to `\n`), for the dirty state and the markers.
    baseline: String,
    pub dirty: bool,
    /// Some bytes could not be decoded when the file was read.
    pub lossy: bool,
    /// The file has line endings of several kinds, which a save makes the same.
    pub mixed_eol: bool,
    /// The file is no text (a program, a picture).
    binary: bool,
    /// That a save changes more than what was edited has been said (`save_notice`), and that Auto Save leaves
    /// the document alone.
    save_notice_given: bool,
    pub autosave_notice_given: bool,
    /// Auto Save's wait after the last edit.
    pub autosave_wait: Option<Task<()>>,
    /// The file as the system names it: one file can be opened by several names (small and capital letters on
    /// Windows, links).
    pub real_path: Option<PathBuf>,
    /// The file changed on disk while there are unsaved changes here: Auto Save stays away.
    pub conflict: bool,
    /// Too large for highlighting, minimap and markers.
    pub large: bool,
    pub file_stamp: (i64, u64),
    /// Word wrap of this tab, when it differs from the setting.
    pub word_wrap: Option<bool>,
    /// The preview is on for this tab: at first as Settings has it for newly opened documents, then
    /// switched for the tab alone. Kept also while the text has no preview (`shown_preview`).
    pub preview_on: bool,
    markers: Option<GutterDecorationCollection>,
    /// The find bar's highlights of every match.
    find_marks: Option<RangeDecorationCollection>,
    /// The selection's paler highlight while the window is inactive (`mark_inactive_selection`),
    /// and its colour.
    inactive_marks: Option<(RangeDecorationCollection, Hsla)>,
    /// Wavy underlines of misspelled words, and the words with the system's suggestions: `None`
    /// until the right-click menu opens on the word (`suggestions_wanted`), as asking for them
    /// costs 7–11 ms a word (Windows) or 10–200 ms (Hunspell); a correction from the user's list
    /// comes with the check.
    spell_marks: Option<TextDecorationCollection>,
    misspellings: Vec<(std::ops::Range<usize>, Option<Vec<String>>)>,
    /// The dictionary of the last check (the language its words are misspelled in).
    spell_lang: Option<String>,
    /// The pending spelling check (a newer one replaces it, which cancels it).
    spell_job: Option<Task<()>>,
    /// The text's length after the last change (auto-correction acts on one typed character).
    prev_len: usize,
    /// Indentation in effect: tab characters or spaces, and columns per level.
    pub indent_tabs: bool,
    pub indent_width: u8,
    /// Chosen in the status bar for this tab (otherwise detected or from the settings).
    pub indent_forced: bool,
    /// Words in the text, for the status bar: `None` when the text is not counted (Word count is
    /// off, not plain text or Markdown, or larger than the Large files setting). While a large text
    /// is being counted again, this is the count from before the change.
    pub word_count: Option<usize>,
    /// The pending count of a large text (a newer one replaces it, which cancels it).
    word_job: Option<Task<()>>,
    /// Words in the selection: `None` when nothing is selected or the text is not counted. While a
    /// large selection is being counted, this is the count of the one before.
    pub selection_words: Option<usize>,
    /// The selection and text (`edit_serial`) the selection's count is for, so that it is counted
    /// once, not on every notification of the editor.
    selection_counted: Option<(std::ops::Range<usize>, u64)>,
    /// The pending count of a large selection, and whether one is running (then the next waits for
    /// a pause, as while a selection is dragged).
    selection_job: Option<Task<()>>,
    selection_busy: bool,
    /// Bumped on every edit; the delayed jobs (markers, recovery copy, Auto Save) check it.
    edit_serial: u64,
    /// A save on its way to the disk.
    saving: Option<Saving>,
    /// The text being brought back to the top of the editor (`settle_top`), and whether that has begun
    /// (it waits for the first layout, which a tab in the background gets when it is shown).
    restoring_top: Option<TopRow>,
    settling_top: bool,
    /// The position in pixels being restored for a session from before the text at the top was kept
    /// (`settle_old_scroll`).
    old_scroll: Option<f64>,
    /// What the preview shows (the Markdown view, the parsed table or JSON), while it shows (`crate::preview`).
    pub preview: Option<crate::preview::Preview>,
    /// The result of the selected expression, shown over it (`crate::calc`).
    pub offer: crate::calc::Offer,
    backup_written: u64,
    _subs: Vec<Subscription>,
}

impl EventEmitter<DocEvent> for Document {}

/// Runs `f` once the window has been drawn again: a frame's callbacks run before its drawing, so
/// after the next drawing is the frame after the next.
fn after_next_layout(
    window: &mut Window,
    cx: &mut Context<Document>,
    f: impl FnOnce(&mut Document, &mut Window, &mut Context<Document>) + 'static,
) {
    cx.on_next_frame(window, move |_, window, cx| cx.on_next_frame(window, f));
}

/// What a file read gives.
#[derive(Clone)]
pub struct Loaded {
    pub text: String,
    pub encoding: TextEncoding,
    pub eol: Eol,
    pub lossy: bool,
    pub mixed_eol: bool,
    /// Zero bytes and the like: not a text in any encoding.
    pub binary: bool,
    /// The encoding was asked for, not detected.
    pub forced: bool,
    pub stamp: (i64, u64),
    pub real_path: Option<PathBuf>,
}

/// Reads a file (off the UI thread). Errors are user-readable.
pub fn read_file(path: &Path, forced: Option<TextEncoding>) -> Result<Loaded, String> {
    let bytes = std::fs::read(path).map_err(|e| match path.is_dir() {
        // (Windows says "Access is denied" of it)
        true => t!("This is a folder, not a file.").to_string(),
        false => crate::formats::io_problem(&e),
    })?;
    let binary = encoding::looks_binary(&bytes);
    if binary {
        log::info!("{} looks binary; opening anyway", path.display());
    }
    let d = encoding::decode(&bytes, forced);
    Ok(Loaded {
        text: d.text,
        encoding: d.encoding,
        eol: d.eol,
        lossy: d.lossy,
        mixed_eol: d.mixed_eol,
        binary,
        forced: forced.is_some(),
        stamp: rp_core::session::file_stamp(path),
        real_path: path.canonicalize().ok(),
    })
}

/// A text's indentation (whether with tabs, and how many columns): its own (Detect indentation) or the
/// settings'.
pub fn indentation(text: &str, s: &rp_core::settings::Settings) -> (bool, u8) {
    match rp_core::indent::detect(text).filter(|_| s.detect_indentation) {
        // a file indented with tabs shows them as wide as the Tab size setting
        Some(i) if i.tabs => (true, s.tab_size),
        Some(i) => (false, i.width),
        None => (!s.insert_spaces, s.tab_size),
    }
}

impl Document {
    /// A new, empty document (or one restored from the session when `text` is given).
    pub fn new(id: u64, untitled: u32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let s = crate::settings::get(cx).clone();
        let editor = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx)
                .line_number(s.line_numbers)
                // rustypad has its own find bar (regex, whole word): the editor's panel stays off
                .searchable(false)
                .soft_wrap(s.word_wrap)
                .folding(s.folding)
                .indent_guides(s.indent_guides)
                .match_brackets(s.match_brackets)
                .auto_close(s.auto_close_brackets)
                .smart_indent(s.smart_indent)
                .show_whitespaces(s.show_whitespace)
                .scroll_beyond_last_line(beyond_rows(s.scroll_beyond_last_line));
            crate::scrollbar::in_editor(&mut editor);
            crate::control_signs::in_editor(&mut editor);
            editor
        });
        let subs = vec![
            cx.subscribe_in(&editor, window, |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => this.on_change(window, cx),
                InputEvent::Blur => cx.emit(DocEvent::Blurred),
                _ => {}
            }),
            // (the editor has no event for a selection that changed: it only notifies)
            cx.observe_in(&editor, window, |this: &mut Self, _, window, cx| {
                let restoring = this.restoring_top.is_some() || this.old_scroll.is_some();
                if restoring && !this.settling_top && this.editor.read(cx).line_height().is_some() {
                    this.settling_top = true;
                    if this.restoring_top.is_some() {
                        this.settle_top(0, window, cx);
                    } else {
                        this.settle_old_scroll(0, window, cx);
                    }
                }
                this.recount_selection(cx);
                this.mark_inactive_selection(window, cx);
                crate::calc::look(this, cx);
            }),
            cx.observe_window_activation(window, |this: &mut Self, window, cx| this.mark_inactive_selection(window, cx)),
            // (the theme can change while the window is inactive)
            cx.observe_global_in::<Theme>(window, |this: &mut Self, window, cx| this.mark_inactive_selection(window, cx)),
        ];
        Self {
            id,
            editor,
            path: None,
            untitled,
            encoding: s.default_encoding,
            eol: s.default_eol,
            file_encoding: s.default_encoding,
            file_eol: Some(s.default_eol),
            encoding_forced: false,
            language: String::new(),
            language_forced: false,
            baseline: String::new(),
            dirty: false,
            lossy: false,
            mixed_eol: false,
            binary: false,
            save_notice_given: false,
            autosave_notice_given: false,
            autosave_wait: None,
            real_path: None,
            conflict: false,
            large: false,
            file_stamp: (0, 0),
            word_wrap: None,
            preview_on: s.preview,
            markers: None,
            find_marks: None,
            inactive_marks: None,
            spell_marks: None,
            misspellings: Vec::new(),
            spell_lang: None,
            spell_job: None,
            prev_len: 0,
            indent_tabs: !s.insert_spaces,
            indent_width: s.tab_size,
            indent_forced: false,
            word_count: None,
            word_job: None,
            selection_words: None,
            selection_counted: None,
            selection_job: None,
            selection_busy: false,
            edit_serial: 0,
            saving: None,
            restoring_top: None,
            settling_top: false,
            old_scroll: None,
            preview: None,
            offer: Default::default(),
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
        self.encoding_forced = loaded.forced;
        self.read_from(&loaded);
        self.file_stamp = loaded.stamp;
        self.path = Some(path);
        self.untitled = 0;
        self.conflict = false;
        // (another text: the old count must not show while the new one is counted)
        self.word_count = None;
        self.baseline = loaded.text;
        let text = self.baseline.clone();
        self.apply_indentation(&text, window, cx);
        self.editor.update(cx, |e, cx| e.set_value(text, window, cx));
        self.restoring_top = None;
        self.old_scroll = None;
        self.detect_language(cx);
        self.dirty = false;
        // (setting the text is not an edit: the delayed jobs and the spelling start over here)
        self.edit_serial += 1;
        self.clear_markers(cx);
        self.recheck_spelling(cx);
        cx.emit(DocEvent::Meta);
    }

    /// Notes what the file has besides its text.
    fn read_from(&mut self, file: &Loaded) {
        self.file_encoding = file.encoding;
        self.file_eol = Some(file.eol);
        self.lossy = file.lossy;
        self.mixed_eol = file.mixed_eol;
        self.real_path = file.real_path.clone();
        self.binary = file.binary;
        self.save_notice_given = false;
        self.autosave_notice_given = false;
    }

    /// The encoding to read the file of a saved tab in: `None` to detect it.
    pub fn encoding_to_read(tab: &TabSession) -> Option<TextEncoding> {
        (tab.dirty || tab.encoding_forced).then(|| tab.file_encoding.unwrap_or(tab.encoding))
    }

    /// Restores a tab of the last session: the file (or the recovery copy of its unsaved text).
    pub fn restore(&mut self, tab: &TabSession, file: Option<Loaded>, backup: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.encoding = tab.encoding;
        self.eol = tab.eol;
        self.file_encoding = tab.encoding;
        self.file_eol = Some(tab.eol);
        self.encoding_forced = tab.encoding_forced;
        self.word_wrap = tab.word_wrap;
        if let Some(on) = tab.preview {
            self.preview_on = on;
        }
        self.untitled = tab.untitled;
        self.path = tab.path.as_ref().map(PathBuf::from);
        self.word_count = None;
        // (when the file is out of reach now: whether it is the same is asked before it is written over)
        self.file_stamp = (tab.file_mtime_ms, tab.file_len);
        if let Some(f) = file {
            self.read_from(&f);
            self.baseline = f.text;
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
            // (right at once in a text that needs no wrapping; `settle_top` corrects the rest)
            e.set_scroll_y_f64(tab.scroll_y, cx);
        });
        self.restoring_top = tab.top;
        self.old_scroll = (tab.top.is_none() && tab.scroll_y < 0.).then_some(tab.scroll_y);
        match &tab.language {
            Some(l) => self.set_language(l.clone(), true, cx),
            None => self.detect_language(cx),
        }
        self.backup_written = 0;
        self.refresh_dirty(cx);
        if tab.dirty && !self.dirty && self.conflict {
            // (the process ended between the file and the session: the file has the text already)
            self.conflict = false;
            self.file_stamp = self.path.as_deref().map(rp_core::session::file_stamp).unwrap_or_default();
        }
        if tab.dirty && !self.dirty && self.mixed_eol {
            // (all there was to save: one line ending for a file with several kinds, which is the one most of
            // its lines have)
            self.file_eol = None;
            self.refresh_dirty(cx);
        }
        self.edit_serial += 1;
        self.schedule_markers(cx);
        self.recheck_spelling(cx);
    }

    /// Counts the changes of the text (edits, a file loaded or restored): what was worked out from
    /// the text at one serial still holds while it stays.
    pub fn edit_serial(&self) -> u64 {
        self.edit_serial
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

    fn on_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_serial += 1;
        self.restoring_top = None;
        self.old_scroll = None;
        self.refresh_dirty(cx);
        self.schedule_markers(cx);
        self.schedule_backup(cx);
        self.auto_correct(window, cx);
        self.recheck_spelling(cx);
        self.recount_words(cx);
        crate::calc::undone(self, cx);
        crate::calc::look(self, cx);
        cx.emit(DocEvent::Changed);
    }

    fn refresh_dirty(&mut self, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text();
        self.dirty = if self.path.is_none() {
            text.len() > 0
        } else {
            self.encoding != self.file_encoding
                || Some(self.eol) != self.file_eol
                || text.len() != self.baseline.len()
                || *text != self.baseline
        };
    }

    /// Chooses the line ending of the next save. It is part of the file: a changed one is an unsaved change.
    pub fn set_eol(&mut self, eol: Eol, cx: &mut Context<Self>) {
        if self.eol == eol && !self.mixed_eol {
            return;
        }
        self.eol = eol;
        if self.mixed_eol {
            self.file_eol = None;
            self.save_notice_given = true;
        }
        self.refresh_dirty(cx);
        cx.emit(DocEvent::Meta);
    }

    /// Chooses the encoding of the next save, an unsaved change as the line ending is.
    pub fn set_encoding(&mut self, encoding: TextEncoding, cx: &mut Context<Self>) {
        self.encoding = encoding;
        self.encoding_forced = true;
        self.autosave_notice_given = false;
        self.refresh_dirty(cx);
        cx.emit(DocEvent::Meta);
    }

    /// Whether a save writes other bytes over some that were not edited, which nothing brings back: bytes that
    /// are no text in this encoding, or the line ending bytes in a program or a picture.
    pub fn save_damages_file(&self) -> bool {
        self.lossy || (self.binary && self.mixed_eol)
    }

    /// The first character of the text that the next save cannot write in the chosen encoding.
    pub fn unmappable(&self, cx: &App) -> Option<char> {
        // (the Unicode ones have them all: no copy of the text for these)
        if self.encoding.is_unicode() { None } else { encoding::unmappable(&self.text(cx), self.encoding) }
    }

    /// The bytes that are no text have been given up (Save anyway).
    pub fn accept_damage(&mut self) {
        self.lossy = false;
        self.binary = false;
    }

    /// The line of the first character that could not be read, from 1.
    pub fn first_damaged_line(&self) -> Option<usize> {
        let at = self.baseline.find(char::REPLACEMENT_CHARACTER).filter(|_| self.lossy)?;
        Some(self.baseline[..at].bytes().filter(|b| *b == b'\n').count() + 1)
    }

    /// What to say at the first edit: that saving changes more than that. Only once.
    pub fn save_notice(&mut self) -> Option<String> {
        if !self.dirty || !self.mixed_eol || self.save_notice_given {
            return None;
        }
        self.save_notice_given = true;
        let name = self.title();
        Some(if self.binary {
            crate::i18n::tf("{name} doesn't look like a text file. Saving it can damage it.", &[("name", &name)])
        } else {
            let eol = self.eol.display_name();
            crate::i18n::tf("{name} has different line endings. Saving makes them all {eol}.", &[("name", &name), ("eol", eol)])
        })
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
        // another language has other prose to check
        let changed = self.language != id;
        self.language = id;
        if changed {
            self.recheck_spelling(cx);
        }
        // (also when the language stays: the text was replaced, or the Large files setting changed)
        self.recount_words(cx);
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
        let (tabs, width) = indentation(text, crate::settings::get(cx));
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

    // ------------------------------------------------------------ word count

    /// Counts the words again for the status bar, in plain text and Markdown below the Large files
    /// size: at once when the text is small, otherwise off the UI thread after a pause in typing.
    fn recount_words(&mut self, cx: &mut Context<Self>) {
        // (the selection's words depend on the same things, and on the text)
        self.recount_selection(cx);
        if !self.counts_words(cx) {
            self.word_job = None;
            self.word_count = None;
            return;
        }
        let rope = self.editor.read(cx).text();
        if rope.len() <= WORDS_AT_ONCE {
            self.word_job = None;
            self.word_count = Some(rp_core::words::count_pieces(rope.chunks()));
            return;
        }
        // (a rope's clone shares its pieces: nothing is copied)
        let rope = rope.clone();
        let delay = if self.word_count.is_some() { WORDS_DELAY } else { Duration::ZERO };
        self.word_job = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let words = cx
                .background_executor()
                .spawn(async move {
                    let started = std::time::Instant::now();
                    let words = rp_core::words::count_pieces(rope.chunks());
                    log::debug!("{words} words in {} bytes counted in {:?}", rope.len(), started.elapsed());
                    words
                })
                .await;
            // (a newer count would have dropped this task, so this one is still wanted)
            let _ = this.update(cx, |this, cx| {
                this.word_count = Some(words);
                cx.emit(DocEvent::Words);
            });
        }));
    }

    /// Whether the words are counted: Word count is on, the text is plain text or Markdown and
    /// not larger than the Large files setting.
    fn counts_words(&self, cx: &App) -> bool {
        let s = crate::settings::get(cx);
        s.word_count
            && rp_core::words::counts_words(&self.language)
            && self.editor.read(cx).text().len() <= s.large_file_mb as usize * 1024 * 1024
    }

    /// Counts the selection's words when the selection or the text changed: at once when it is
    /// small, otherwise off the UI thread (after a pause when a count is already running, so that
    /// dragging a selection over a large text does not count it on every move).
    fn recount_selection(&mut self, cx: &mut Context<Self>) {
        let sel = self.editor.read(cx).selected_range();
        if sel.is_empty() || !self.counts_words(cx) {
            self.selection_counted = None;
            self.selection_words = None;
            self.selection_job = None;
            self.selection_busy = false;
            return;
        }
        let key = (sel.clone(), self.edit_serial);
        if self.selection_counted.as_ref() == Some(&key) {
            return;
        }
        self.selection_counted = Some(key);
        let rope = self.editor.read(cx).text();
        let end = rope.floor_char_boundary(sel.end.min(rope.len()));
        let start = rope.floor_char_boundary(sel.start.min(end));
        if end - start <= WORDS_AT_ONCE {
            self.selection_job = None;
            self.selection_busy = false;
            self.selection_words = Some(rp_core::words::count_pieces(rope.slice(start..end).chunks()));
            return;
        }
        let rope = rope.clone();
        let delay = if self.selection_busy { WORDS_DELAY } else { Duration::ZERO };
        self.selection_busy = true;
        self.selection_job = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let words = cx.background_executor().spawn(async move { rp_core::words::count_pieces(rope.slice(start..end).chunks()) }).await;
            let _ = this.update(cx, |this, cx| {
                this.selection_busy = false;
                this.selection_words = Some(words);
                cx.emit(DocEvent::Words);
            });
        }));
    }

    // ------------------------------------------------------------ spelling

    /// The misspelled word at `offset` and the system's suggestions for it.
    pub fn misspelling_at(&self, offset: usize) -> Option<(std::ops::Range<usize>, Option<&[String]>)> {
        self.misspellings.iter().find(|(r, _)| r.start <= offset && offset <= r.end).map(|(r, s)| (r.clone(), s.as_deref()))
    }

    /// The dictionary and the word to ask suggestions for before the right-click menu opens at
    /// `offset`: a misspelled word there that has none yet.
    pub fn suggestions_wanted(&self, offset: usize, cx: &App) -> Option<(String, String)> {
        let (range, suggestions) = self.misspelling_at(offset)?;
        let text = self.editor.read(cx).text();
        let word = (suggestions.is_none() && range.end <= text.len()).then(|| text.slice(range).to_string())?;
        Some((self.spell_lang.clone()?, word))
    }

    fn clear_spelling(&mut self, cx: &mut Context<Self>) {
        self.misspellings.clear();
        if let Some(m) = &self.spell_marks {
            m.set(Vec::new(), cx);
        }
    }

    /// Checks the spelling again a moment after the last change (off the UI thread), when
    /// Spell checking is on.
    pub fn recheck_spelling(&mut self, cx: &mut Context<Self>) {
        let s = crate::settings::get(cx);
        let len = self.editor.read(cx).text().len();
        if !s.spell_check || self.large || len > rp_core::spell::MAX_BYTES {
            self.spell_job = None;
            self.clear_spelling(cx);
            return;
        }
        let setting = s.spell_language.clone();
        let strings = s.spell_check_strings;
        let serial = self.edit_serial;
        self.spell_job = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let Some((text, language)) =
                this.update(cx, |this, cx| (this.edit_serial == serial).then(|| (this.text(cx), this.language.clone()))).ok().flatten()
            else {
                return;
            };
            let ui = crate::i18n::current_code();
            let (lang, found) = cx
                .background_executor()
                .spawn(async move {
                    let Some(lang) = crate::spelling::resolve(&setting, ui) else { return (None, Vec::new()) };
                    let started = std::time::Instant::now();
                    let mut out = Vec::new();
                    let ranges = rp_core::spell::prose_ranges(&text, &language, strings);
                    // (no suggestions: they are asked for when the menu opens on a word)
                    for issue in rp_win::spell::check_ranges(&lang, &text, &ranges) {
                        if !rp_core::spell::ignorable(&text, &issue.range) {
                            out.push((issue.range, issue.replacement.filter(|r| !r.is_empty()).map(|r| vec![r])));
                        }
                    }
                    log::debug!(
                        "spelling: {} KB checked in {} ms, {} words flagged",
                        text.len() / 1024,
                        started.elapsed().as_millis(),
                        out.len()
                    );
                    (Some(lang), out)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.edit_serial == serial {
                    let started = std::time::Instant::now();
                    let count = found.len();
                    this.spell_lang = lang;
                    this.paint_spelling(found, cx);
                    log::debug!("spelling: {count} underlines set in {} ms", started.elapsed().as_millis());
                }
            });
        }));
    }

    fn paint_spelling(&mut self, found: Vec<(std::ops::Range<usize>, Option<Vec<String>>)>, cx: &mut Context<Self>) {
        let style = crate::spelling::underline(crate::app::palette(cx).dark);
        let marks: Vec<TextDecoration> = found.iter().map(|(r, _)| TextDecoration::new(r.clone(), style)).collect();
        self.misspellings = found;
        match &self.spell_marks {
            Some(m) => m.set(marks, cx),
            None if marks.is_empty() => {}
            None => {
                let m = self.editor.update(cx, |e, cx| e.create_decorations_collection(marks, cx));
                self.spell_marks = Some(m);
            }
        }
    }

    /// Replaces the misspelled word under the cursor with `with` (a suggestion).
    pub fn replace_misspelling(&mut self, with: &str, window: &mut Window, cx: &mut Context<Self>) {
        let cursor = self.editor.read(cx).cursor();
        let Some((range, _)) = self.misspelling_at(cursor) else { return };
        let end = range.start + with.len();
        self.apply_edit(rp_core::text_ops::Edit { range, replacement: with.to_string(), selection: end..end }, window, cx);
    }

    /// Auto-correction: when a word was just finished by typing a space or punctuation, the
    /// system's correction for it (if it has one) replaces it. Only one typed character counts, so
    /// pasting or undoing never corrects anything.
    fn auto_correct(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (len, cursor) = {
            let e = self.editor.read(cx);
            (e.text().len(), e.cursor())
        };
        let typed_one = len > self.prev_len && len - self.prev_len <= 4;
        self.prev_len = len;
        let s = crate::settings::get(cx);
        if !s.auto_correct || !typed_one || cursor == 0 || self.large {
            return;
        }
        // the current line up to the cursor is enough to find the word
        let (line_start, line) = {
            let rope = self.editor.read(cx).text();
            let cursor = cursor.min(rope.len());
            let row = rope.byte_to_line_idx(cursor, ropey::LineType::LF);
            let start = rope.line_to_byte_idx(row, ropey::LineType::LF);
            (start, rope.slice(start..cursor).to_string())
        };
        let Some(last) = line.chars().next_back() else { return };
        if !rp_core::spell::ends_word(last) {
            return;
        }
        let before = line.len() - last.len_utf8();
        let Some(word_range) = rp_core::spell::word_before(&line, before) else { return };
        if rp_core::spell::ignorable(&line, &word_range) {
            return;
        }
        // whether the word is prose (in a comment, outside a Markdown code block) depends on what
        // comes before it, from the top: up to the size spelling is checked at, else this line
        let in_prose = {
            let rope = self.editor.read(cx).text();
            let from = if cursor <= rp_core::spell::MAX_BYTES { 0 } else { line_start };
            let head = rope.slice(from..cursor.min(rope.len())).to_string();
            rp_core::spell::is_prose_at(&head, &self.language, line_start - from + word_range.start, s.spell_check_strings)
        };
        if !in_prose {
            return;
        }
        let word = line[word_range.clone()].to_string();
        let range = line_start + word_range.start..line_start + word_range.end;
        let setting = s.spell_language.clone();
        let ui = crate::i18n::current_code();
        cx.spawn_in(window, async move |this, cx| {
            let w = word.clone();
            let fix = cx
                .background_executor()
                .spawn(async move { crate::spelling::resolve(&setting, ui).and_then(|lang| rp_win::spell::auto_correction(&lang, &w)) })
                .await;
            let Some(fix) = fix.filter(|f| *f != word) else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                // only if the word is still there as it was typed
                let rope = this.editor.read(cx).text();
                let still = range.end <= rope.len()
                    && rope.is_char_boundary(range.start)
                    && rope.is_char_boundary(range.end)
                    && rope.slice(range.clone()) == word.as_str();
                if !still {
                    return;
                }
                let cursor = this.editor.read(cx).cursor();
                let shift = fix.len() as isize - word.len() as isize;
                let caret = if cursor >= range.end { (cursor as isize + shift).max(0) as usize } else { cursor };
                let edit = rp_core::text_ops::Edit { range: range.clone(), replacement: fix, selection: caret..caret };
                this.apply_edit(edit, window, cx);
            });
        })
        .detach();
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

    // ------------------------------------------------------------ selection in an inactive window

    /// The editor paints the selection only while its window is active (gpui-base's
    /// `input/base/element.rs`). While it is not, the selection is drawn as a decoration, paler, so
    /// that it stays in sight, as in other editors. Only what the editor would show itself: with
    /// the keyboard elsewhere (the find bar), it shows no selection in an active window either.
    fn mark_inactive_selection(&mut self, window: &Window, cx: &mut Context<Self>) {
        let inactive = !window.is_window_active();
        if !inactive && self.inactive_marks.is_none() {
            return;
        }
        let mut ranges = Vec::new();
        if inactive && self.editor.read(cx).has_selection_focus(window, cx) {
            ranges = self.editor.read(cx).selections().into_iter().map(|(r, _)| r).filter(|r| !r.is_empty()).collect();
        }
        let color = Theme::global(cx).selection.opacity(INACTIVE_SELECTION);
        // Nothing changed: leave the marks alone. Setting them notifies the editor, whose every
        // notification comes back here.
        let same = match &self.inactive_marks {
            Some((m, c)) => m.get_ranges(cx) == ranges && (ranges.is_empty() || *c == color),
            None => ranges.is_empty(),
        };
        if same {
            return;
        }
        let marks: Vec<RangeDecoration> =
            ranges.into_iter().map(|r| RangeDecoration::new(r).with_style(RangeDecorationStyle::Fill).with_color(color)).collect();
        let m = match self.inactive_marks.take() {
            Some((m, _)) => {
                m.set(marks, cx);
                m
            }
            None => self.editor.update(cx, |e, cx| e.create_range_decorations_collection(marks, cx)),
        };
        self.inactive_marks = Some((m, color));
    }

    // ------------------------------------------------------------ saving

    /// The text made ready for the file by the settings (spaces at the ends of lines, a line break at the end).
    fn tidy(&mut self, typing: bool, window: &mut Window, cx: &mut Context<Self>) {
        let s = crate::settings::get(cx);
        let (trim, newline) = (s.trim_trailing_whitespace, s.insert_final_newline);
        if !trim && !newline {
            return;
        }
        let text = self.text(cx);
        let e = self.editor.read(cx);
        let (sel, scroll) = (e.selected_range(), e.scroll_y_f64());
        if let Some(edit) = rp_core::text_ops::tidy_for_save(&text, sel.start..sel.end, trim, newline, typing) {
            self.apply_edit(edit, window, cx);
            self.editor.update(cx, |e, cx| e.set_scroll_y_f64(scroll, cx));
        }
    }

    /// Writes the document to `path` (its own file when `None`), in the background: a large text or a slow drive
    /// does not hold up the window, and the process does not end under it. The task gives an error message; the
    /// document counts as saved only once its file is written, and what was typed meanwhile is unsaved then.
    /// Not to be called during another save (`saving`). `typing`: it is Auto Save, in a pause between two words.
    pub fn save_to(
        &mut self,
        path: Option<PathBuf>,
        typing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<Saved, String>> {
        let Some(target) = path.or_else(|| self.path.clone()) else {
            return Task::ready(Err(t!("The document has no file yet.").to_string()));
        };
        self.tidy(typing, window, cx);
        let (encoding, eol, serial) = (self.encoding, self.eol, self.edit_serial);
        // (rustypad's own settings are read from it in the same step)
        if crate::settings::is_file(&target) {
            let text = self.text(cx);
            let bytes = encoding::encode(&text, encoding, eol).0;
            let read = (self.path.as_ref() == Some(&target)).then_some(self.baseline.as_str());
            let written = crate::settings::write_edited(read, &text, cx, || rp_win::files::save(&target, &bytes));
            return Task::ready(written.map_err(|e| crate::formats::io_problem(&e)).map(|()| {
                self.written(Written::new(target, text, encoding, eol, serial), cx);
                Saved::Done
            }));
        }
        let text = self.editor.read(cx).text().clone();
        let name = target.file_name().unwrap_or_default().to_string_lossy().to_string();
        let title = crate::i18n::tf("Saving {name}", &[("name", &name)]);
        let progress = crate::tasks::begin(title, String::new(), |_, _| String::new(), cx);
        let job = cx.background_spawn(async move {
            let text = text.to_string();
            let (bytes, replaced) = encoding::encode(&text, encoding, eol);
            if replaced {
                log::warn!("{}: some characters cannot be written in {encoding}", target.display());
            }
            if progress.cancelled() {
                return Ok(None);
            }
            rp_win::files::save(&target, &bytes).map_err(|e| crate::formats::io_problem(&e))?;
            Ok(Some((Written::new(target, text, encoding, eol, serial), progress)))
        });
        let (ended, saving) = oneshot::channel();
        self.saving = Some(saving.shared());
        let (tell, result) = oneshot::channel();
        // (detached: the file is written also when the tab is gone by then)
        cx.spawn(async move |this, cx| {
            let end = match job.await {
                // (the process must not end before the document knows it is saved)
                Ok(Some((written, _progress))) => this.update(cx, |this, cx| this.written(written, cx)).map(|()| Saved::Done),
                Ok(None) => Ok(Saved::Cancelled),
                Err(e) => {
                    let _ = tell.send(Err(e));
                    let _ = this.update(cx, |this, _| this.saving = None);
                    return;
                }
            };
            let _ = this.update(cx, |this, _| this.saving = None);
            let _ = tell.send(Ok(end.unwrap_or(Saved::Done)));
            let _ = ended.send(());
        })
        .detach();
        cx.background_spawn(async move { result.await.unwrap_or(Ok(Saved::Cancelled)) })
    }

    /// The end of the save that is going on, if there is one.
    pub fn saving(&self) -> Option<Saving> {
        self.saving.clone()
    }

    /// The document's text, as it was when the save began, is in the file.
    fn written(&mut self, file: Written, cx: &mut Context<Self>) {
        let renamed = self.path.as_ref() != Some(&file.path);
        self.real_path = file.real_path;
        self.untitled = 0;
        self.baseline = file.text;
        self.file_encoding = file.encoding;
        self.file_eol = Some(file.eol);
        self.lossy = false;
        self.mixed_eol = false;
        self.autosave_notice_given = false;
        self.conflict = false;
        self.file_stamp = file.stamp;
        crate::settings::update_quiet(cx, |s| s.note_recent(&file.path.display().to_string(), rp_core::recent::now()));
        self.path = Some(file.path);
        if self.edit_serial == file.serial {
            self.dirty = self.encoding != file.encoding || self.eol != file.eol;
            self.clear_markers(cx);
        } else {
            self.refresh_dirty(cx);
            self.schedule_markers(cx);
        }
        if !self.dirty
            && let Some(store) = Backups::default_store()
        {
            store.remove(self.id, Turn::next());
        }
        if renamed {
            self.detect_language(cx);
        }
        cx.emit(DocEvent::Meta);
    }

    /// Reloads the file from disk (Revert, or an outside change while there are no unsaved edits).
    pub fn reload(&mut self, forced: Option<TextEncoding>, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let path = self.path.clone().ok_or_else(|| t!("The document has no file yet.").to_string())?;
        // (the file is being written with the text shown here)
        if self.saving.is_some() {
            return Ok(());
        }
        let loaded = read_file(&path, forced.or(self.encoding_forced.then_some(self.file_encoding)))?;
        let sel = self.editor.read(cx).selected_range();
        let scroll = self.editor.read(cx).scroll_y_f64();
        let top = self.top_row(cx);
        self.load(path, loaded, window, cx);
        self.editor.update(cx, |e, cx| {
            let len = e.text().len();
            e.set_selected_range(sel.start.min(len)..sel.end.min(len), cx);
            e.set_scroll_y_f64(scroll, cx);
        });
        self.restoring_top = top;
        Ok(())
    }

    /// Whether the file changed on disk since it was read or saved.
    pub fn changed_on_disk(&self) -> bool {
        if self.saving.is_some() {
            return false;
        }
        match &self.path {
            Some(p) => {
                let now = rp_core::session::file_stamp(p);
                // (rustypad writes its settings file itself: that is nobody else's change to ask about)
                now != (0, 0) && now != self.file_stamp && !(self.dirty && crate::settings::is_own_text(p))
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

    /// Whether this tab shows change markers: a file, not too large, with Change markers on.
    fn shows_markers(&self, cx: &App) -> bool {
        crate::settings::get(cx).change_markers && !self.large && self.path.is_some()
    }

    /// Empties the change markers. The editor widens its gutter by the markers' strip while a
    /// marker collection exists, so the collection is made as soon as the tab can show markers,
    /// with nothing in it yet: made only at the first marker, it moved the text 7 px to the right
    /// at the first edit or settings change. A tab that cannot show markers gives the strip back.
    fn clear_markers(&mut self, cx: &mut Context<Self>) {
        if self.shows_markers(cx) {
            match &self.markers {
                Some(m) => m.clear(cx),
                None => self.markers = Some(self.editor.update(cx, |e, cx| e.create_gutter_decorations_collection(Vec::new(), cx))),
            }
        } else if let Some(m) = self.markers.take() {
            m.dispose(cx);
        }
    }

    fn schedule_markers(&mut self, cx: &mut Context<Self>) {
        if !self.shows_markers(cx) {
            self.clear_markers(cx);
            return;
        }
        // (the strip is there before the markers are worked out)
        if self.markers.is_none() {
            self.clear_markers(cx);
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
            let _ = this.update(cx, |this, cx| {
                if this.edit_serial == serial && this.backup_written != serial {
                    this.back_up(cx).detach();
                }
            });
        })
        .detach();
    }

    /// Writes the recovery copy in the background; whether it is on the disk.
    pub fn back_up(&mut self, cx: &mut Context<Self>) -> Task<bool> {
        let (id, serial, turn) = (self.id, self.edit_serial, Turn::next());
        let text = self.dirty.then(|| self.text(cx));
        let write = cx.background_spawn(async move { write_backup(id, text.as_ref(), turn) });
        cx.spawn(async move |this, cx| {
            let written = write.await;
            let _ = this.update(cx, |this, cx| {
                // (only now: a quit while the copy is on its way to the disk writes it itself, as the
                // process would end under this one)
                if written {
                    this.backup_written = this.backup_written.max(serial);
                }
                crate::app::session_dirty(cx);
            });
            written
        })
    }

    /// Writes the recovery copy now (on quit), when it is behind.
    pub fn flush_backup(&mut self, cx: &mut Context<Self>) {
        if self.backup_written == self.edit_serial {
            return;
        }
        let text = self.dirty.then(|| self.text(cx));
        if write_backup(self.id, text.as_ref(), Turn::next()) {
            self.backup_written = self.edit_serial;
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
            file_encoding: (self.file_encoding != self.encoding).then_some(self.file_encoding),
            encoding_forced: self.encoding_forced,
            cursor: e.cursor(),
            // (a tab that was not drawn since the start has not scrolled there yet)
            scroll_y: self.old_scroll.unwrap_or_else(|| e.scroll_y_f64()),
            top: self.top_row(cx),
            word_wrap: self.word_wrap,
            preview: Some(self.preview_on),
            dirty: self.dirty,
            file_mtime_ms: self.file_stamp.0,
            file_len: self.file_stamp.1,
            pinned: false,
            home: false,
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
        self.keep_cursor_in_view(window, cx);
    }

    // ------------------------------------------------------------ scroll position

    /// The text at the top of the editor: what is being restored while it is, else what the last
    /// layout shows there (None before the first one).
    fn top_row(&self, cx: &App) -> Option<TopRow> {
        if self.restoring_top.is_some() {
            return self.restoring_top;
        }
        if self.old_scroll.is_some() {
            return None;
        }
        let e = self.editor.read(cx);
        let row_h = f64::from(f32::from(e.line_height()?));
        let map = e.display_map();
        let rows = (-e.scroll_y_f64()).max(0.) / row_h;
        let row = (rows.floor() as usize).min(map.display_row_count().saturating_sub(1));
        let at = map.display_pos_to_buffer_pos(DisplayPoint::new(row, 0));
        Some(TopRow { line: at.line, column: at.col, past: (rows - row as f64).clamp(0., 1.) })
    }

    /// Puts the text being restored at the top of the editor, once the editor has been laid out.
    /// gpui-base wraps the lines on screen first and the rest over the next frames, their rows
    /// estimated until then, so a position in pixels is not where the text was. The first correction
    /// can still go by an estimate of the text's own line; the layout after it wraps that line, so the
    /// position is looked at again then (`round` counts). From then on the editor keeps the text in
    /// place itself while it wraps the lines above.
    fn settle_top(&mut self, round: u8, window: &mut Window, cx: &mut Context<Self>) {
        let e = self.editor.read(cx);
        let (Some(top), Some(row_h)) = (self.restoring_top, e.line_height()) else {
            self.settling_top = false;
            return;
        };
        let text = e.text();
        let lines = text.len_lines(ropey::LineType::LF);
        let line = top.line.min(lines.saturating_sub(1));
        let start = text.line_to_byte_idx(line, ropey::LineType::LF);
        let end = if line + 1 < lines { text.line_to_byte_idx(line + 1, ropey::LineType::LF) - 1 } else { text.len() };
        let offset = text.floor_char_boundary((start + top.column).min(end));
        let row = e.display_map().offset_to_display_row(offset, false);
        let delta = -(row as f64 + top.past) * f64::from(f32::from(row_h)) - e.scroll_y_f64();
        let off = delta.abs() > 0.5;
        if off {
            // (not `set_scroll_y_f64`: a position that waits for the next layout is off by the rows
            // that layout wraps above it)
            self.editor.update(cx, |e, cx| e.scroll_by_y_f64(delta, cx));
        }
        if round == 0 || (off && round < TOP_CORRECTIONS) {
            after_next_layout(window, cx, move |this, window, cx| this.settle_top(round + 1, window, cx));
        } else {
            self.restoring_top = None;
            self.settling_top = false;
        }
    }

    /// A session saved by 0.8.1 or older has only a position in pixels. It is right when the first
    /// layout wraps the whole text; when the number of rows still changes in the next ones, the
    /// position went by estimates and shows some other text, so the cursor's line is shown instead.
    fn settle_old_scroll(&mut self, round: u8, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.editor.read(cx).display_map().display_row_count();
        after_next_layout(window, cx, move |this, window, cx| {
            let same = this.editor.read(cx).display_map().display_row_count() == rows;
            if this.old_scroll.is_some() && same && round < 2 {
                this.settle_old_scroll(round + 1, window, cx);
                return;
            }
            this.settling_top = false;
            if this.old_scroll.take().is_some() && !same {
                this.show_cursor(0, window, cx);
            }
        });
    }

    /// After a jump of the cursor (Go to line, Find): the editor scrolls to where the cursor's row was
    /// before it wraps the lines around it, which can leave the row outside the view in a large text
    /// that is still being wrapped. Looks again once that layout is done.
    pub fn keep_cursor_in_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.restoring_top = None;
        self.old_scroll = None;
        after_next_layout(window, cx, |this, window, cx| this.show_cursor(0, window, cx));
    }

    /// Scrolls just as far as it takes to show the cursor's row, and looks again after the layout,
    /// which wraps the lines that have come into view (`round` counts).
    fn show_cursor(&mut self, round: u8, window: &mut Window, cx: &mut Context<Self>) {
        let e = self.editor.read(cx);
        let Some(row_h) = e.line_height() else { return };
        let row_h = f64::from(f32::from(row_h));
        let view_h = f64::from(f32::from(e.input_bounds().size.height));
        let y = e.display_map().offset_to_display_row(e.cursor(), false) as f64 * row_h + e.scroll_y_f64();
        let delta = if y < 0. { -y } else { (view_h - row_h - y).min(0.) };
        if delta.abs() > 0.5 && round < TOP_CORRECTIONS {
            self.editor.update(cx, |e, cx| e.scroll_by_y_f64(delta, cx));
            after_next_layout(window, cx, move |this, window, cx| this.show_cursor(round + 1, window, cx));
        }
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
            e.set_match_brackets(s.match_brackets, window, cx);
            e.set_auto_close(s.auto_close_brackets, window, cx);
            e.set_smart_indent(s.smart_indent, window, cx);
            e.set_show_whitespaces(s.show_whitespace, window, cx);
            e.set_scroll_beyond_last_line(beyond_rows(s.scroll_beyond_last_line), window, cx);
        });
        let text = self.text(cx);
        self.apply_indentation(&text, window, cx);
        let lang = self.language.clone();
        let forced = self.language_forced;
        self.set_language(lang, forced, cx);
        self.edit_serial += 1;
        self.schedule_markers(cx);
        self.recheck_spelling(cx);
    }

    pub fn set_word_wrap(&mut self, wrap: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.word_wrap = Some(wrap);
        self.editor.update(cx, |e, cx| e.set_soft_wrap(wrap, window, cx));
        cx.emit(DocEvent::Meta);
    }

    pub fn word_wrap_on(&self, cx: &App) -> bool {
        self.word_wrap.unwrap_or(crate::settings::get(cx).word_wrap)
    }

    /// The preview this document can have (Markdown, CSV, TSV, JSON), shown or not.
    pub fn preview_kind(&self) -> Option<rp_core::language::PreviewKind> {
        let name = self.path.as_ref().and_then(|p| p.file_name()).and_then(|n| n.to_str());
        rp_core::language::preview_kind(&self.language, name)
    }

    /// The preview shown beside the editor now.
    pub fn shown_preview(&self) -> Option<rp_core::language::PreviewKind> {
        self.preview_kind().filter(|_| self.preview_on)
    }

    /// Shows or hides the preview of this tab. A document that has none stays as it is.
    pub fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        if self.preview_kind().is_some() {
            self.preview_on = !self.preview_on;
            cx.emit(DocEvent::Meta);
        }
    }
}

/// "Scroll beyond the last line": half a window (the editor's default) or none.
fn beyond_rows(on: bool) -> Option<usize> {
    if on { None } else { Some(0) }
}

/// Writes tab `id`'s recovery copy, or deletes it when there is no unsaved text. Returns whether it is
/// up to date now; when not, the next quit or closing window tries again.
fn write_backup(id: u64, text: Option<&String>, turn: Turn) -> bool {
    let Some(store) = Backups::default_store() else { return false };
    match text {
        Some(text) => store.write(id, text, turn).inspect_err(|e| log::error!("recovery copy: {e}")).is_ok(),
        None => {
            store.remove(id, turn);
            true
        }
    }
}
