//! `settings.toml`: every option of the Settings page.
//!
//! Every field has a default (`#[serde(default)]` on the struct), so an older or partial file is
//! always read: a missing key takes its default, an unknown one is ignored. A value that no longer
//! parses (say, an enum variant from a newer version) does not throw the whole file away either:
//! [`Settings::parse_lenient`] drops just that key.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::autosave::AutoSaveMode;
use crate::encoding::{Eol, TextEncoding};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
    /// Pure black for OLED screens.
    Black,
}

/// The window's background material (Windows 11 22H2+; older systems are always Solid).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BackdropPref {
    #[default]
    Mica,
    MicaAlt,
    Acrylic,
    Solid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AnimPref {
    /// Follow Windows (Accessibility > Visual effects > Animation effects).
    #[default]
    System,
    On,
    Off,
}

/// What a start without files to open shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum StartupPref {
    /// The tabs of the last session come back, unsaved text included (Notepad's default).
    #[default]
    Continue,
    /// The Home page. (An empty tab until December 2026, whose name in settings.toml stays.)
    NewTab,
}

/// Where files opened from Explorer, rustyfiles or the command line go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum OpenFilesIn {
    #[default]
    NewTab,
    NewWindow,
}

/// The background of the app's menus (the editor's context menu, the menu bar's menus and the
/// lists), rustyfiles' "Popup menu material" without its HyperGlass. The menus are drawn inside
/// the window for now, so the materials show as the solid colours Windows uses for them when
/// transparency effects are off; real materials need menus in popup windows of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MenuMaterial {
    #[default]
    #[serde(alias = "auto")]
    Automatic,
    Mica,
    MicaAlt,
    Acrylic,
    Solid,
}

/// Where Edit > "Search with …" sends the selected text (rustyfiles' Web search, with Perplexity
/// in place of its Yandex).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum WebSearch {
    #[default]
    Google,
    Bing,
    DuckDuckGo,
    Perplexity,
}

impl WebSearch {
    pub const ALL: [WebSearch; 4] = [WebSearch::Google, WebSearch::Bing, WebSearch::DuckDuckGo, WebSearch::Perplexity];

    /// The engine's name (a product name: not translated).
    pub fn name(self) -> &'static str {
        match self {
            WebSearch::Google => "Google",
            WebSearch::Bing => "Bing",
            WebSearch::DuckDuckGo => "DuckDuckGo",
            WebSearch::Perplexity => "Perplexity",
        }
    }

    /// The address that searches for `query` (form-encoded, as browsers send it).
    pub fn url(self, query: &str) -> String {
        let mut q = String::new();
        for b in query.trim().bytes() {
            match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => q.push(b as char),
                b' ' => q.push('+'),
                _ => q.push_str(&format!("%{b:02X}")),
            }
        }
        match self {
            WebSearch::Google => format!("https://www.google.com/search?q={q}"),
            WebSearch::Bing => format!("https://www.bing.com/search?q={q}"),
            WebSearch::DuckDuckGo => format!("https://duckduckgo.com/?q={q}"),
            WebSearch::Perplexity => format!("https://www.perplexity.ai/search?q={q}"),
        }
    }
}

/// Notepad Pro's "current line highlight style" for the line-number gutter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LineNumberHighlight {
    None,
    Underline,
    #[default]
    Bold,
    Both,
}

/// What a click (not a drag) on the minimap does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MinimapClick {
    /// Jump to the clicked line.
    #[default]
    Line,
    /// Jump to the same fraction of the file.
    Proportional,
}

/// The window as it was last closed.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowGeom {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub maximized: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    // ---------------------------------------------------------------- General
    /// "system" or a locale code ("pl-PL", "en").
    pub language: String,
    /// How times and sizes of files are written (the Home page).
    pub date_format: crate::formats::DateFormat,
    pub size_format: crate::formats::SizeFormat,
    pub startup: StartupPref,
    /// Unsaved changes and untitled tabs come back after a restart, without asking at close
    /// (Notepad's "continue where you left off" behaviour). Off: closing asks to save.
    pub recover_unsaved: bool,
    pub open_files_in: OpenFilesIn,
    /// The search engine of Edit > "Search with …".
    pub web_search: WebSearch,
    pub focus_new_tab: bool,
    pub recent_files_max: u32,
    /// Quick setup is at the top of the Home page, until it is closed there. Settings › Help and tips
    /// brings it back.
    pub quick_setup: bool,

    // ---------------------------------------------------------------- Appearance
    pub theme: ThemePref,
    pub backdrop: BackdropPref,
    /// The menus' background, independent of the window's.
    pub menu_material: MenuMaterial,
    /// "#RRGGBB" or empty for the Windows accent.
    pub accent_color: String,
    pub tabs_fit_names: bool,
    pub animations: AnimPref,
    /// "Compact tab strip" in Settings: a thinner tab strip. Called "Compact window" until December 2026;
    /// the key in settings.toml stays, so that saved settings keep working.
    pub compact_window: bool,
    /// Smaller menus: the menu bar and its buttons, the menus' rows, padding and separators (the
    /// sizes are `rp-app`'s `menu_metrics`). Off on Windows, where the menus match rustyfiles', on
    /// elsewhere. While on, the large buttons on top of the right-click menu are off.
    pub compact_menus: bool,
    /// The buttons on top of the editor's right-click menu large, each with its name under its icon,
    /// and Undo and Redo on a row of their own; off, small icon-only buttons with Undo and Redo among them.
    pub large_context_menu_buttons: bool,
    /// The same choice the other way round, as 0.7.0-beta.1 and 0.7.1-beta.1 saved it ("Compact
    /// context menu toolbar": `false` meant large buttons). Read once by `sanitized`, never written.
    #[serde(skip_serializing)]
    pub compact_context_menu: Option<bool>,
    pub smooth_scroll: bool,
    pub status_bar: bool,
    /// The Notepad menu (File, Edit, View) under the tabs, with the toolbar's buttons. Off, a menu
    /// button in the title bar has the menus, in the place of the app's icon.
    pub menu_bar: bool,
    /// The menu bar's buttons that are turned off (keys of [`TOOLBAR_BUTTONS`]); all are shown by default.
    pub toolbar_hidden: Vec<String>,

    // ---------------------------------------------------------------- Editor
    pub font_family: String,
    pub font_size: f32,
    /// The distance between lines, in multiples of the font size (1.5 = 150 %); the editor and printing.
    pub line_spacing: f32,
    pub font_weight: u16,
    pub word_wrap: bool,
    pub line_numbers: bool,
    pub line_number_highlight: LineNumberHighlight,
    pub highlight_current_line: bool,
    pub change_markers: bool,
    pub syntax_highlighting: bool,
    pub indent_guides: bool,
    /// An outline around the bracket at the cursor and its partner.
    pub match_brackets: bool,
    pub show_whitespace: bool,
    pub folding: bool,
    pub minimap: bool,
    pub minimap_only_with_scrollbar: bool,
    pub minimap_click: MinimapClick,
    /// Whether a newly opened document shows the live preview beside the editor (Markdown, CSV/TSV,
    /// JSON). Each tab then has its own switch (`TabSession::preview`).
    pub preview: bool,
    pub tab_size: u8,
    pub insert_spaces: bool,
    /// Work out tabs/spaces and the indent width from each file.
    pub detect_indentation: bool,
    pub auto_close_brackets: bool,
    pub smart_indent: bool,
    pub scroll_beyond_last_line: bool,
    /// Copy and Cut also put code on the clipboard as HTML with its colours (opt-in: a copy is plain
    /// text, as Notepad's). Markdown and CSV always come formatted too.
    pub copy_code_colors: bool,
    /// The result of a line that starts with `=` shows beside it, and Enter puts it in its place.
    pub evaluate_lines: bool,
    /// How powers are worked out in math expressions.
    pub power_rules: crate::calc::PowerRules,
    /// Underline misspelled words, with the system's dictionaries (off by default: opt-in).
    pub spell_check: bool,
    /// Fix common typos while typing, with the system's list of corrections (opt-in).
    pub auto_correct: bool,
    /// In code, also check the text of string literals (comments and documentation always are).
    /// Off by default: most strings in code are names, keys and formats.
    pub spell_check_strings: bool,
    /// The dictionary's language tag ("pl-PL"); empty: the UI language when the system has it.
    pub spell_language: String,
    /// Documents larger than this (MB) open without highlighting, minimap, markers and word count.
    pub large_file_mb: u32,
    /// Words in the status bar (the whole text and the selection), for plain text and Markdown
    /// only. Off by default: counting a large text costs time, even off the UI thread.
    pub word_count: bool,

    // ---------------------------------------------------------------- Expression evaluator
    /// A shortcut opens the expression evaluator over any app, while rustypad runs.
    pub evaluator: bool,
    /// Its keys ([`crate::keymap::global_keys`]).
    pub evaluator_shortcut: String,

    // ---------------------------------------------------------------- Files
    pub default_encoding: TextEncoding,
    pub default_eol: Eol,
    pub autosave: AutoSaveMode,
    pub autosave_delay_ms: u32,
    pub trim_trailing_whitespace: bool,
    pub insert_final_newline: bool,
    /// Reload a file that changed on disk when it has no unsaved changes here.
    pub reload_changed_files: bool,

    // ---------------------------------------------------------------- Advanced
    pub run_in_background: bool,
    pub start_with_windows: bool,
    pub auto_update: bool,
    pub beta_updates: bool,

    // ---------------------------------------------------------------- Actions
    /// Action name ("Save") → GPUI keystrokes ("ctrl-s"); "" unbinds the default.
    pub keybindings: BTreeMap<String, String>,

    // ---------------------------------------------------------------- remembered state
    pub window: Option<WindowGeom>,
    pub recent_files: Vec<String>,
    /// When each of the recent files was last opened or saved (ms since 1970). Beside the list, not in
    /// it, so that older versions go on reading that; they, and files from before December 2026, have none.
    pub recent_opened: BTreeMap<String, i64>,
    /// Zoom of the editor text in percent (Ctrl+Plus / Ctrl+Minus / Ctrl+0).
    pub zoom: u16,
    pub find_match_case: bool,
    pub find_whole_word: bool,
    pub find_regex: bool,
    /// The settings page that was open last.
    pub settings_page: String,
    /// The print dialog's choices, as they were at the last print.
    pub print: crate::print::PrintPrefs,
    /// The PDF export dialog's choices, as they were at its last OK.
    pub export_pdf: crate::print::PdfPrefs,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "system".into(),
            date_format: Default::default(),
            size_format: Default::default(),
            startup: StartupPref::Continue,
            recover_unsaved: true,
            open_files_in: OpenFilesIn::NewTab,
            web_search: WebSearch::Google,
            focus_new_tab: true,
            recent_files_max: 20,
            quick_setup: true,

            theme: ThemePref::System,
            backdrop: BackdropPref::Mica,
            menu_material: MenuMaterial::Automatic,
            accent_color: String::new(),
            tabs_fit_names: false,
            animations: AnimPref::System,
            compact_window: false,
            compact_menus: !cfg!(windows),
            large_context_menu_buttons: false,
            compact_context_menu: None,
            smooth_scroll: true,
            status_bar: true,
            menu_bar: false,
            toolbar_hidden: Vec::new(),

            font_family: DEFAULT_FONT.into(),
            font_size: 14.0,
            line_spacing: LINE_SPACING_DEFAULT,
            font_weight: 400,
            word_wrap: true,
            line_numbers: true,
            line_number_highlight: LineNumberHighlight::Bold,
            highlight_current_line: true,
            change_markers: true,
            syntax_highlighting: true,
            indent_guides: true,
            match_brackets: true,
            show_whitespace: false,
            folding: true,
            minimap: false,
            minimap_only_with_scrollbar: false,
            minimap_click: MinimapClick::Line,
            preview: false,
            tab_size: 4,
            insert_spaces: true,
            detect_indentation: true,
            auto_close_brackets: true,
            smart_indent: true,
            scroll_beyond_last_line: false,
            large_file_mb: 32,
            word_count: false,
            copy_code_colors: false,
            evaluate_lines: true,
            power_rules: crate::calc::PowerRules::Excel,
            spell_check: false,
            auto_correct: false,
            spell_check_strings: false,
            spell_language: String::new(),

            evaluator: true,
            evaluator_shortcut: EVALUATOR_SHORTCUT.into(),

            default_encoding: TextEncoding::Utf8,
            default_eol: Eol::platform(),
            autosave: AutoSaveMode::Off,
            autosave_delay_ms: 1000,
            trim_trailing_whitespace: false,
            insert_final_newline: false,
            reload_changed_files: true,

            run_in_background: false,
            start_with_windows: false,
            auto_update: true,
            beta_updates: false,

            keybindings: BTreeMap::new(),

            window: None,
            recent_files: Vec::new(),
            recent_opened: BTreeMap::new(),
            zoom: 100,
            find_match_case: false,
            find_whole_word: false,
            find_regex: false,
            settings_page: String::new(),
            print: crate::print::PrintPrefs::default(),
            export_pdf: crate::print::PdfPrefs::default(),
        }
    }
}

/// The default shortcut of the expression evaluator.
pub const EVALUATOR_SHORTCUT: &str = "ctrl-alt-=";

/// The default editor font: a font stack, as in CSS, of which the first installed font is used. It
/// is the common cross-system list (the system's UI monospace where there is one, then the fonts
/// macOS, Windows, Android, KDE, Ubuntu and others ship, then the system's monospace). The font
/// setting holds a single family or such a stack; a family that is not installed falls back to
/// this list.
pub const DEFAULT_FONT: &str = "ui-monospace, Menlo, Monaco, 'Cascadia Mono', 'Segoe UI Mono', 'Roboto Mono', 'Oxygen Mono', \
                                'Ubuntu Mono', 'Source Code Pro', 'Fira Mono', 'Droid Sans Mono', Consolas, 'Courier New', monospace";

/// The families of a font stack (`DEFAULT_FONT`, or the font setting), in order, without quotes.
/// A single family name is a stack of one.
pub fn font_stack(stack: &str) -> Vec<String> {
    stack
        .split(',')
        .map(|f| f.trim().trim_matches(|c| c == '\'' || c == '"').trim())
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .collect()
}

/// The menu bar's buttons, in their order (the edit buttons after the menus): Settings > Appearance > Toolbar buttons turns each on or off.
pub const TOOLBAR_BUTTONS: [&str; 5] = ["cut", "copy", "paste", "undo", "redo"];

/// rustypad's line spacing: gpui-component's code editor rows (its `EDITOR_LINE_HEIGHT`).
pub const LINE_SPACING_DEFAULT: f32 = 1.5;
/// Windows Notepad's line spacing.
pub const LINE_SPACING_NOTEPAD: f32 = 1.3;
pub const LINE_SPACING_MIN: f32 = 1.0;
pub const LINE_SPACING_MAX: f32 = 3.0;

pub const ZOOM_MIN: u16 = 10;
pub const ZOOM_MAX: u16 = 500;

impl Settings {
    /// Reads `settings.toml`; a missing or unreadable file gives the defaults.
    pub fn load() -> Self {
        crate::paths::settings_file().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Self::parse_lenient(&t)).unwrap_or_default()
    }

    /// Parses settings, dropping only the keys whose values no longer parse.
    pub fn parse_lenient(text: &str) -> Self {
        if let Ok(s) = toml::from_str::<Self>(text) {
            return s.sanitized();
        }
        let Ok(mut table) = text.parse::<toml::Table>() else {
            log::warn!("settings.toml is not valid TOML: using the defaults");
            return Self::default();
        };
        // try each key on its own against the defaults; keep the ones that still parse
        let keys: Vec<String> = table.keys().cloned().collect();
        let mut good = toml::Table::new();
        for k in keys {
            let Some(v) = table.remove(&k) else { continue };
            let mut probe = good.clone();
            probe.insert(k.clone(), v.clone());
            if toml::Value::Table(probe.clone()).try_into::<Self>().is_ok() {
                good = probe;
            } else {
                log::warn!("settings.toml: dropping unreadable value of {k:?}");
            }
        }
        toml::Value::Table(good).try_into::<Self>().unwrap_or_default().sanitized()
    }

    /// Clamps numbers to what the UI can show.
    pub fn sanitized(mut self) -> Self {
        self.font_size = self.font_size.clamp(6.0, 72.0);
        self.line_spacing =
            if self.line_spacing.is_finite() { self.line_spacing.clamp(LINE_SPACING_MIN, LINE_SPACING_MAX) } else { LINE_SPACING_DEFAULT };
        self.tab_size = self.tab_size.clamp(1, 16);
        self.zoom = self.zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        self.autosave_delay_ms = self.autosave_delay_ms.clamp(100, 600_000);
        self.recent_files_max = self.recent_files_max.min(100);
        self.large_file_mb = self.large_file_mb.clamp(1, 4096);
        for scale in [&mut self.print.scale, &mut self.export_pdf.scale] {
            *scale = (*scale).clamp(crate::print::SCALE_MIN, crate::print::SCALE_MAX);
        }
        if !crate::print::PAGES_PER_SHEET.contains(&self.print.per_sheet) {
            self.print.per_sheet = 1;
        }
        for margins in [&mut self.print.custom_margins_mm, &mut self.export_pdf.custom_margins_mm] {
            *margins = margins.map(|v| if v.is_finite() { v.clamp(0.0, 100.0) } else { 0.0 });
        }
        // up to 0.5 the default was Cascadia Mono alone, which the stack starts with on Windows 11
        if self.font_family.trim().is_empty() || self.font_family == "Cascadia Mono" {
            self.font_family = DEFAULT_FONT.into();
        }
        if crate::keymap::global_keys(&self.evaluator_shortcut).is_none() {
            self.evaluator_shortcut = EVALUATOR_SHORTCUT.into();
        }
        // the betas' compact toolbar switched off is the large buttons switched on
        if self.compact_context_menu.take() == Some(false) {
            self.large_context_menu_buttons = true;
        }
        self
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).unwrap_or_default()
    }

    /// `turn`: when the settings were read from the app's state (see `latest`).
    pub fn save(&self, turn: crate::latest::Turn) -> std::io::Result<()> {
        let Some(path) = crate::paths::settings_file() else {
            return Ok(());
        };
        crate::latest::in_turn(&path, turn, || crate::paths::write_atomic(&path, self.to_toml().as_bytes()))
    }

    /// The editor font size after zoom.
    pub fn zoomed_font_size(&self) -> f32 {
        (self.font_size * self.zoom as f32 / 100.0).clamp(2.0, 200.0)
    }

    /// Puts `path` first in the recent files list; `now`: ms since 1970.
    pub fn note_recent(&mut self, path: &str, now: i64) {
        self.recent_files.retain(|p| !p.eq_ignore_ascii_case(path));
        self.recent_files.insert(0, path.to_string());
        self.recent_files.truncate(self.recent_files_max as usize);
        self.recent_opened.insert(path.to_string(), now);
        self.forget_recent_times();
    }

    /// Takes files off the recent files list.
    pub fn remove_recent(&mut self, remove: impl Fn(&str) -> bool) {
        self.recent_files.retain(|p| !remove(p));
        self.forget_recent_times();
    }

    /// Drops the times of files that are no longer in the list.
    fn forget_recent_times(&mut self) {
        let files = &self.recent_files;
        self.recent_opened.retain(|p, _| files.contains(p));
    }

    /// Whether rustypad starts with the system and stays in the background, which Quick setup switches together.
    pub fn always_running(&self) -> bool {
        self.start_with_windows && self.run_in_background
    }

    pub fn set_always_running(&mut self, on: bool) {
        (self.start_with_windows, self.run_in_background) = (on, on);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shortcut_that_cannot_be_one_gives_the_default() {
        let read = |keys: &str| Settings::parse_lenient(&format!("evaluator_shortcut = {keys:?}")).evaluator_shortcut;
        assert_eq!(read("ctrl-alt-c"), "ctrl-alt-c");
        assert_eq!(read("a"), EVALUATOR_SHORTCUT);
        assert_eq!(read(""), EVALUATOR_SHORTCUT);
        assert!(crate::keymap::global_keys(EVALUATOR_SHORTCUT).is_some());
    }

    #[test]
    fn font_stacks() {
        let fonts = font_stack(DEFAULT_FONT);
        assert_eq!(fonts.len(), 14);
        assert_eq!(fonts[0], "ui-monospace");
        assert_eq!(fonts[3], "Cascadia Mono");
        assert_eq!(fonts[7], "Ubuntu Mono");
        assert_eq!(fonts[11], "Consolas");
        assert_eq!(fonts[13], "monospace");
        assert_eq!(font_stack("Cascadia Mono"), ["Cascadia Mono"]);
        assert_eq!(font_stack(" \"Fira Code\" ,, monospace "), ["Fira Code", "monospace"]);
        assert!(font_stack(" , ").is_empty());
        // the old default becomes the stack; another family stays
        assert_eq!(Settings::parse_lenient("font_family = \"Cascadia Mono\"\n").font_family, DEFAULT_FONT);
        assert_eq!(Settings::parse_lenient("font_family = \"Fira Code\"\n").font_family, "Fira Code");
    }

    #[test]
    fn pdf_export_choices_are_apart_from_the_print_dialogs() {
        let s = Settings::parse_lenient("[print]\nlandscape = true\nscale = 80\n");
        assert!(s.print.landscape);
        assert_eq!(s.export_pdf, crate::print::PdfPrefs::default());
        let s = Settings::parse_lenient("[export_pdf]\nlandscape = true\nscale = 9000\ncustom_margins_mm = [500.0, 1.0, 2.0, -3.0]\n");
        assert_eq!(s.print, crate::print::PrintPrefs::default());
        assert!(s.export_pdf.landscape);
        assert_eq!(s.export_pdf.scale, crate::print::SCALE_MAX);
        assert_eq!(s.export_pdf.custom_margins_mm, [100.0, 1.0, 2.0, 0.0]);
        // what the dialog does not ask for: in colour, one page to a sheet, on one side
        let job = crate::print::PrintPrefs::from(&s.export_pdf);
        assert!(job.landscape && job.color);
        assert_eq!((job.per_sheet, job.duplex), (1, crate::print::Duplex::Off));
        assert_eq!(crate::print::PdfPrefs::from(&job), s.export_pdf);
    }

    #[test]
    fn context_menu_buttons_from_the_betas() {
        // off by default; the betas' "compact toolbar" key carries over the other way round, and is not written back
        assert!(!Settings::default().large_context_menu_buttons);
        assert_eq!(Settings::default().compact_menus, !cfg!(windows));
        assert!(Settings::parse_lenient("compact_menus = true\n").compact_menus);
        assert!(!Settings::parse_lenient("compact_menus = false\n").compact_menus);
        let large = Settings::parse_lenient("compact_context_menu = false\n");
        assert!(large.large_context_menu_buttons);
        assert!(!large.to_toml().contains("compact_context_menu"));
        assert!(!Settings::parse_lenient("compact_context_menu = true\n").large_context_menu_buttons);
        assert!(Settings::parse_lenient("large_context_menu_buttons = true\n").large_context_menu_buttons);
    }

    #[test]
    fn menu_material_is_read_as_rustyfiles_writes_it() {
        assert_eq!(Settings::default().menu_material, MenuMaterial::Automatic);
        for (stored, expected) in [("auto", MenuMaterial::Automatic), ("micaalt", MenuMaterial::MicaAlt), ("solid", MenuMaterial::Solid)] {
            assert_eq!(Settings::parse_lenient(&format!("menu_material = \"{stored}\"\n")).menu_material, expected);
        }
    }

    #[test]
    fn web_search_addresses() {
        assert_eq!(WebSearch::Google.url(" rust gpui "), "https://www.google.com/search?q=rust+gpui");
        assert_eq!(WebSearch::DuckDuckGo.url("ç&="), "https://duckduckgo.com/?q=%C3%A7%26%3D");
        assert_eq!(WebSearch::Perplexity.url("a.b"), "https://www.perplexity.ai/search?q=a.b");
        // the default, and a value written by hand
        assert_eq!(Settings::default().web_search, WebSearch::Google);
        assert_eq!(Settings::parse_lenient("web_search = \"duckduckgo\"\n").web_search, WebSearch::DuckDuckGo);
    }

    #[test]
    fn removed_options_are_ignored() {
        // "Match rustyfiles" was removed in 0.2.x: settings files that still have it must load
        let s = Settings::parse_lenient("follow_rustyfiles = true\ntheme = \"dark\"\n");
        assert_eq!(s.theme, ThemePref::Dark);
    }

    #[test]
    fn defaults_round_trip() {
        let s = Settings::default();
        assert_eq!(Settings::parse_lenient(&s.to_toml()), s);
    }

    #[test]
    fn an_empty_file_is_the_defaults() {
        assert_eq!(Settings::parse_lenient(""), Settings::default());
    }

    #[test]
    fn a_bad_value_drops_only_that_key() {
        let s = Settings::parse_lenient("theme = \"purple\"\nword_wrap = false\nfont_size = 18.0\n");
        assert_eq!(s.theme, ThemePref::System);
        assert!(!s.word_wrap);
        assert_eq!(s.font_size, 18.0);
    }

    #[test]
    fn numbers_are_clamped() {
        let s = Settings::parse_lenient("font_size = 900.0\ntab_size = 0\nzoom = 3\n");
        assert_eq!((s.font_size, s.tab_size, s.zoom), (72.0, 1, ZOOM_MIN));
        assert_eq!(Settings::default().line_spacing, LINE_SPACING_DEFAULT);
        assert_eq!(Settings::parse_lenient("line_spacing = 0.2").line_spacing, LINE_SPACING_MIN);
        assert_eq!(Settings::parse_lenient("line_spacing = 9.0").line_spacing, LINE_SPACING_MAX);
        assert_eq!(Settings::parse_lenient("line_spacing = 1.3").line_spacing, LINE_SPACING_NOTEPAD);
    }

    #[test]
    fn recent_files_are_unique_and_bounded() {
        let mut s = Settings { recent_files_max: 2, ..Default::default() };
        s.note_recent("a", 1);
        s.note_recent("b", 2);
        s.note_recent("A", 3);
        assert_eq!(s.recent_files, ["A", "b"]);
        s.note_recent("c", 4);
        assert_eq!(s.recent_files, ["c", "A"]);
        // the times are those of the files in the list, and come back from the file
        assert_eq!(s.recent_opened, BTreeMap::from([("A".to_string(), 3), ("c".to_string(), 4)]));
        s.note_recent("C:\\Notes\\a \"b\".txt", 5);
        assert_eq!(Settings::parse_lenient(&s.to_toml()), s);
        s.remove_recent(|p| p == "c");
        s.remove_recent(|p| p.starts_with('C'));
        assert!(s.recent_files.is_empty() && s.recent_opened.is_empty());
    }

    #[test]
    fn spelling_is_opt_in() {
        let s = Settings::default();
        assert!(!s.spell_check && !s.auto_correct && !s.spell_check_strings && s.spell_language.is_empty());
    }

    #[test]
    fn the_default_font_is_the_universal_stack() {
        assert_eq!(Settings::default().font_family, DEFAULT_FONT);
    }
}
