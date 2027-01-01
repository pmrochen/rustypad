//! `rustypad --export pdf|html FILE...`: documents exported by a script, as File › Export does it.
//!
//! It runs in a process of its own that opens no window and needs no display: GPUI's app is not
//! started, only its text system is used, to measure the fonts. The rustypad that may be running is
//! not involved, and nothing is remembered. A PDF takes the options last chosen in the export's dialog
//! (Settings' `[export_pdf]`).
//!
//! Each file written is a line of the output, problems are told on the error output, and the exit code
//! is 0 when every file was exported, 1 when one was not, 2 when the options make no sense.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::*;
use rp_core::cli::{EXPORT_USAGE, Export, ExportFormat};
use rp_core::print::{self as layout, PrintPrefs, Source, rich};
use rp_core::settings::Settings;
use rp_win::print::{Job, SAVE_TO_PDF};

use crate::export::HtmlSource;
use crate::print_pages::{self, Names, Type};
use crate::print_preview::{Content, Measured};
use crate::t;

/// Exports what was asked for and returns the exit code.
pub fn run(asked: Result<Export, String>) -> i32 {
    rp_win::system::attach_console();
    let asked = asked.map(|mut e| {
        // (elsewhere the shell has done it, and `*` can be part of a name)
        if cfg!(windows) {
            e.files = rp_core::cli::expand_wildcards(e.files, &files_in);
        }
        e
    });
    let asked = asked.and_then(|e| Ok((e.outputs(&|p| p.is_dir())?, e)));
    let (outputs, export) = match asked {
        Ok(asked) => asked,
        Err(e) => {
            complain(&format!("{e}\n{EXPORT_USAGE}"));
            return 2;
        }
    };
    let settings = crate::settings::load().settings();
    crate::i18n::activate(&settings.language);
    let mut exporter = Exporter { settings, export, pages: None };
    let mut code = 0;
    for (file, to) in exporter.export.files.clone().iter().zip(outputs) {
        match exporter.export(Path::new(file), &to) {
            // (a script may have closed the output: the files matter)
            Ok(()) => _ = writeln!(std::io::stdout(), "{}", to.display()),
            Err(e) => {
                complain(&format!("{file}: {}", crate::formats::problem(&e)));
                code = 1;
            }
        }
    }
    code
}

/// The names of the files in a folder ("" is the working folder).
fn files_in(folder: &Path) -> Vec<String> {
    let folder = if folder.as_os_str().is_empty() { Path::new(".") } else { folder };
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries.filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().to_string()).collect()
}

fn complain(what: &str) {
    let _ = writeln!(std::io::stderr(), "rustypad: {what}");
}

struct Exporter {
    settings: Settings,
    export: Export,
    /// What PDF pages need, made for the first one.
    pages: Option<Pages>,
}

struct Pages {
    ts: Arc<TextSystem>,
    typ: Type,
    prefs: PrintPrefs,
    paper: layout::Paper,
    min_margins: Option<[f32; 4]>,
}

impl Exporter {
    fn export(&mut self, file: &Path, to: &Path) -> anyhow::Result<()> {
        // (a pattern that nothing fits, which Windows would call a wrong file name)
        if cfg!(windows) && name_of(file).contains(['*', '?']) {
            anyhow::bail!(t!("No matches"));
        }
        let bytes = std::fs::read(file)?;
        let forced = self.export.encoding;
        // (a folder's files given with a wildcard may have pictures among them)
        if forced.is_none() && rp_core::encoding::looks_binary(&bytes) {
            anyhow::bail!(t!("This is not a text file. Give its --encoding to export it anyway."));
        }
        if to.exists() {
            if same_file(file, to) {
                anyhow::bail!(t!("The export would replace the document itself. Give another file with --output."));
            }
            if !self.export.force {
                let name = to.display().to_string();
                anyhow::bail!(crate::i18n::tf("{file} already exists. Add --force to replace it.", &[("file", &name)]));
            }
        }
        let text = rp_core::encoding::decode(&bytes, forced).text;
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir)?;
        }
        match self.export.format {
            ExportFormat::Pdf => self.pdf(file, text, to),
            ExportFormat::Html => self.html(file, text, to),
        }
    }

    /// The document as a web page.
    fn html(&self, file: &Path, text: String, to: &Path) -> anyhow::Result<()> {
        let s = &self.settings;
        let (_, tab) = crate::document::indentation(&text, s);
        let source = HtmlSource {
            title: name_of(file),
            path: Some(file.to_path_buf()),
            language: language(file, &text),
            colours: text.len() <= s.large_file_mb as usize * 1024 * 1024,
            numbers: s.line_numbers,
            tab,
            toggled: Default::default(),
            assets: Arc::new(crate::assets::AppAssets),
            text,
        };
        Ok(rp_core::paths::write_atomic(to, source.page(&|| false).as_bytes())?)
    }

    /// The pages of the document's preview when it has one, else of its text, as a PDF file.
    fn pdf(&mut self, file: &Path, text: String, to: &Path) -> anyhow::Result<()> {
        let pages = self.pages.get_or_insert_with(|| Pages::new(&self.settings));
        let name = name_of(file);
        let kind = rp_core::language::preview_kind(&language(file, &text), Some(&name));
        let (_, tab_size) = crate::document::indentation(&text, &self.settings);
        let setup = pages.typ.setup(&pages.prefs, &pages.paper, pages.min_margins, tab_size as usize);
        let text: Arc<str> = text.into();
        let built = kind.map(|kind| {
            let accent = crate::theme::accent(false, &self.settings);
            Content::whole(kind, text.clone(), Some(file), accent, Arc::new(crate::assets::AppAssets)).build(0)
        });
        let faces = &pages.typ.faces;
        let mut measure = print_pages::measure(pages.ts.clone(), faces);
        let laid = match built {
            Some(Ok(built)) => rich::layout(&built.doc, 0, &setup, &mut Measured::new(pages.ts.clone(), faces)),
            other => {
                if let Some(Err(reason)) = other.filter(|_| !text.trim().is_empty()) {
                    complain(&format!("{}: {}", file.display(), crate::i18n::tf("Exported as text: {reason}", &[("reason", &reason)])));
                }
                layout::layout(Source { text: &text, first_line: 1, cursor: 0 }, &setup, &mut measure)
            }
        };
        let sheets = layout::sheets(&(0..laid.pages.len()).collect::<Vec<_>>(), setup.per_sheet);
        let path = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
        let names = Names::new(name, path.display().to_string());
        let sheets = print_pages::draw(&laid, &sheets, &setup, &names, &mut measure, &|| false);
        let job = Job {
            printer: SAVE_TO_PDF.into(),
            title: names.title,
            paper: pages.paper.id,
            landscape: pages.prefs.landscape,
            copies: 1,
            color: true,
            duplex: layout::Duplex::Off,
            fonts: faces.clone(),
            sheet_mm: setup.sheet_mm,
            devmode: None,
            output: Some(std::path::absolute(to)?.display().to_string()),
        };
        rp_win::print::print(&job, &sheets, &|_| {}, &|| false).map(|_| ())
    }
}

impl Pages {
    fn new(settings: &Settings) -> Self {
        // (GPUI's headless platform measures nothing on Windows; the other one opens no window and
        // looks for no graphics card until the app runs)
        let platform = gpui_kit::platform::current_platform(!cfg!(windows));
        let ts = Arc::new(TextSystem::new(platform.text_system()));
        let prefs = PrintPrefs::from(&settings.export_pdf);
        // (as the dialog: the paper chosen there, else the usual one)
        let (papers, usual) = match rp_win::print::capabilities(SAVE_TO_PDF).filter(|c| !c.papers.is_empty()) {
            Some(c) => (c.papers, c.default_paper),
            None => (layout::standard_papers(), 0),
        };
        let chosen = if papers.iter().any(|p| p.id == prefs.paper) { prefs.paper } else { usual };
        let paper = print_pages::paper(&papers, chosen);
        let min_margins = rp_win::print::min_margins(SAVE_TO_PDF, paper.id, prefs.landscape);
        Self { typ: Type::new(settings, &ts), ts, prefs, paper, min_margins }
    }
}

fn name_of(file: &Path) -> String {
    file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// The language as an opened document gets it.
fn language(file: &Path, text: &str) -> String {
    let head = &text[..text.floor_char_boundary(512)];
    rp_core::language::detect(Some(&name_of(file)), head.lines().next().unwrap_or_default())
}

/// Whether two paths lead to one file (through a link, or in other letters on Windows).
fn same_file(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    real(a).is_some_and(|a: PathBuf| Some(a) == real(b))
}

#[cfg(test)]
mod tests {
    // (GPUI has a `test` of its own, which `super` brings along)
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn exports_without_a_window_and_keeps_what_is_there() {
        let dir = std::env::temp_dir().join(format!("rustypad-cli-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = |name: &str| dir.join(name);
        std::fs::write(at("notes.md"), "# Title\n\nZażółć **gęślą**\n").unwrap();
        std::fs::write(at("page.html"), "<p>mine</p>").unwrap();
        std::fs::write(at("picture.png"), b"\x89PNG\r\n\x1a\n\0\0").unwrap();
        let exporter = |format, force| Exporter {
            settings: Settings::default(),
            export: Export { format, files: Vec::new(), output: None, force, encoding: None },
            pages: None,
        };

        let mut html = exporter(ExportFormat::Html, false);
        // (in a folder that is not there yet)
        html.export(&at("notes.md"), &at("new/notes.html")).unwrap();
        assert!(std::fs::read_to_string(at("new/notes.html")).unwrap().contains("<strong>gęślą</strong>"));
        assert!(html.export(&at("picture.png"), &at("picture.html")).is_err());
        assert!(html.export(&at("notes.md"), &at("page.html")).is_err());
        let mut forced = exporter(ExportFormat::Html, true);
        // (never in the document's own place)
        assert!(forced.export(&at("page.html"), &at("new/../page.html")).is_err());
        assert_eq!(std::fs::read_to_string(at("page.html")).unwrap(), "<p>mine</p>");
        forced.export(&at("notes.md"), &at("page.html")).unwrap();
        assert!(std::fs::read_to_string(at("page.html")).unwrap().contains("Title"));

        exporter(ExportFormat::Pdf, false).export(&at("notes.md"), &at("notes.pdf")).unwrap();
        assert!(std::fs::read(at("notes.pdf")).unwrap().starts_with(b"%PDF"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
