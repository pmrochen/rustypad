//! What the Print dialog, the PDF export and the export from the command line share: the fonts the
//! pages are in, the page as the choices make it, and the laid out pages turned into what is drawn on
//! each sheet. Nothing here needs a window (or a running GPUI app, only its text system), so it works
//! on any thread, and in a process that shows none (`cli_export`).

use std::sync::Arc;

use gpui_kit::*;
use rp_core::print::{self as layout, Face, Margins, Measure, Paper, PrintPrefs, Setup};
use rp_core::settings::Settings;

use crate::print_preview::{self, Measured};

/// The pages' fonts, and the editor's size and line spacing.
pub struct Type {
    /// The editor's font first (`rich::faces`).
    pub faces: Vec<Face>,
    size_mm: f32,
    line_height: f32,
    ascent: f32,
}

impl Type {
    /// The editor's font as the settings have it, measured by the text system that draws the preview.
    pub fn new(s: &Settings, ts: &TextSystem) -> Self {
        let family = crate::theme::editor_font(ts, &s.font_family);
        let id = ts.resolve_font(&Font {
            family: family.clone().into(),
            weight: FontWeight(s.font_weight as f32),
            ..gpui_kit::font(family.clone())
        });
        let em = |v: Pixels| f32::from(v).abs() / 100.;
        let (ascent, descent) = (em(ts.ascent(id, px(100.))), em(ts.descent(id, px(100.))));
        // the editor's line spacing (Settings › Editor, in ems of the font) unless the font's own lines
        // are taller; the extra room is shared above and below the text
        let line_height = (ascent + descent).max(s.line_spacing);
        Self {
            faces: layout::rich::faces(&family, s.font_weight, &print_preview::ui_family(ts)),
            // the editor's size in points (its pixels are 1/96 inch)
            size_mm: s.font_size * 0.75 * layout::MM_PER_PT,
            line_height,
            ascent: ascent + (line_height - (ascent + descent)) / 2.,
        }
    }

    /// The page as the choices make it. `min_margins` are the printer's, where it gives them.
    pub fn setup(&self, p: &PrintPrefs, paper: &Paper, min_margins: Option<[f32; 4]>, tab_size: usize) -> Setup {
        Setup {
            sheet_mm: if p.landscape { (paper.height_mm, paper.width_mm) } else { (paper.width_mm, paper.height_mm) },
            margins_mm: match p.margins {
                Margins::Default => layout::DEFAULT_MARGINS_MM,
                Margins::None => [0.; 4],
                Margins::Minimum => min_margins.unwrap_or(layout::MINIMUM_MARGINS_MM),
                Margins::Custom => p.custom_margins_mm,
            },
            font_size_mm: self.size_mm,
            line_height: self.line_height,
            ascent: self.ascent,
            fit_width: p.fit_width,
            scale: p.scale as f32 / 100.,
            per_sheet: p.per_sheet,
            headers: p.headers,
            line_numbers: p.line_numbers,
            tab_size: tab_size.max(1),
        }
    }
}

/// The paper chosen, else the usual one of the system's region.
pub fn paper(papers: &[Paper], chosen: u16) -> Paper {
    let regional = layout::regional_paper(&crate::i18n::system_locale());
    papers
        .iter()
        .find(|p| p.id == chosen)
        .or_else(|| papers.iter().find(|p| p.id == regional))
        .or_else(|| papers.first())
        .cloned()
        .unwrap_or_else(|| layout::standard_papers().remove(0))
}

/// Measures the editor's font (the first of `faces`), on any thread.
pub fn measure(ts: Arc<TextSystem>, faces: &[Face]) -> Measure {
    let mut groups = Measured::new(ts.clone(), &faces[..1]);
    let id = ts.resolve_font(&print_preview::gpui_font(&faces[0]));
    let ts = WindowTextSystem::new(ts);
    Measure::new(move |c| f32::from(ts.layout_width(id, px(100.), c)) / 100.)
        .with_groups(move |text| layout::rich::Shaper::advances(&mut groups, 0, text))
}

/// "Page 3 of 10" in the UI's language.
pub fn page_label(n: usize, count: usize) -> String {
    crate::i18n::tf("Page {page} of {count}", &[("page", &n.to_string()), ("count", &count.to_string())])
}

/// What stands in the pages' headers and footers beside their numbers.
#[derive(Clone)]
pub struct Names {
    pub title: String,
    pub path: String,
    /// When it is printed.
    pub date: String,
}

impl Names {
    pub fn new(title: String, path: String) -> Self {
        Self { title, path, date: chrono::Local::now().format("%Y-%m-%d %H:%M").to_string() }
    }

    pub fn furniture(&self) -> layout::Furniture<'_> {
        layout::Furniture { title: &self.title, date: &self.date, path: &self.path, page_label: &page_label }
    }
}

/// What is drawn on each of `sheets` (the pages on them). It ends early once `cancelled` says so.
pub fn draw(
    pages: &layout::Layout,
    sheets: &[Vec<usize>],
    setup: &Setup,
    names: &Names,
    m: &mut Measure,
    cancelled: &dyn Fn() -> bool,
) -> Vec<Vec<layout::Item>> {
    sheets.iter().take_while(|_| !cancelled()).map(|on| layout::sheet(pages, setup, on, &names.furniture(), m)).collect()
}
