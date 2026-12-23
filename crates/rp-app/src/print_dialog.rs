//! The print dialog (File › Print…, Ctrl+P), laid out like Firefox's: the preview of the sheets on
//! the left with buttons to page through them, the choices on the right (printer, copies,
//! orientation, pages, colour; "More settings": paper, scale, pages per sheet, margins, two-sided
//! printing, header and footer, line numbers, the selection only), Windows' own print dialog a
//! link away (on Windows). It is drawn in the window over the dimmed editor, in rustyfiles' dialog
//! look (its veil, card, footer and buttons). On Linux the destinations are the CUPS printers and
//! "Save to PDF" (as Firefox's), which asks for the file with the app's own save prompt.
//!
//! A document that has a preview (Markdown, CSV, TSV, JSON) has a switch more, "Print the preview":
//! the pages then show what the preview shows (`print_preview`, `rp_core::print::rich`) instead of
//! the text. It starts as the tab's preview is, on or off, and is not remembered. A large document's
//! preview is made ready in the background, and Print waits for it.
//!
//! The pages come from `rp_core::print` (the same layout is drawn here and sent to the printer,
//! `rp_win::print`), measured with the editor font through GPUI's text system. Printers answer
//! slowly, so they are asked off the UI thread, and the job runs in the background after the
//! dialog has closed, with its pages counted in the status bar's ring (`tasks`). The choices are
//! remembered for the next time (Settings' `[print]`).
//!
//! File › Export › PDF Document (`export_pdf`) makes the same pages. It shows this dialog as a small
//! one: only the choices that a PDF needs, without the pages, and remembered apart from the
//! printer's (Settings' `[export_pdf]`). A document that has a preview is always exported as that.
//!
//! Screen readers: the focused layer is a dialog named Print; the fields are combo boxes (Expand
//! opens their lists), copies and scale spin buttons, orientation and scale radio buttons, the
//! options check boxes, and the page shown in the preview is a live region.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures::channel::oneshot;
use gpui_kit::assets::IconName as L;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::notification::NotificationType;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rp_core::print::{self as layout, Duplex, Margins, Measure, PageSet, Paper, PrintPrefs, Setup, Source};
use rp_win::print::{Capabilities, Job, Printer};

use crate::ctx_menu::{self, ContextMenu, Item};
use crate::document::Document;
use crate::print_preview::{self, Built, Content, Measured};
use crate::t;
use crate::tasks::{self, Progress};
use crate::theme::{self, Palette};
use crate::workspace::{OnPress as _, Workspace, a11y_listener, notice};

/// rustyfiles' dialog veil: how much the window under a dialog is dimmed.
const VEIL: f32 = 0.35;
const PANEL_W: f32 = 340.;
/// The export's dialog: as wide as the app's questions.
const EXPORT_W: f32 = 440.;
/// Room around the dialog inside the window.
const OUTER: f32 = 24.;
/// A live region's announcement when its words change (a screen reader says them).
const LIVE: gpui_kit::accesskit::Live = gpui_kit::accesskit::Live::Polite;
/// The page buttons' bar under the preview.
const NAV_H: f32 = 56.;

pub struct PrintDialog {
    ws: WeakEntity<Workspace>,
    focus: FocusHandle,
    /// It is the PDF export's dialog.
    export: bool,
    /// That dialog has closed: its pages are being made and written.
    exporting: bool,
    // the document as it was when the dialog opened
    text: Arc<str>,
    selection: Option<(std::ops::Range<usize>, usize)>,
    cursor: usize,
    title: String,
    path: String,
    date: String,
    /// The fonts of the pages, the editor's first (`rich::faces`).
    faces: Vec<layout::Face>,
    font_size_mm: f32,
    tab_size: usize,
    measure: Measure,
    line_height: f32,
    ascent: f32,

    prefs: PrintPrefs,
    printers: Option<Vec<Printer>>,
    caps: Option<Capabilities>,
    min_margins: Option<[f32; 4]>,
    /// The document's preview, when it has one…
    content: Option<Arc<Content>>,
    /// …made ready to be laid out, once it was asked for, or why it cannot be shown.
    built: Option<Result<Arc<Built>, String>>,
    /// "Print the preview".
    print_preview: bool,
    copies: u16,
    pages: PageSet,
    selection_only: bool,
    /// The custom pages' box takes the keyboard at the next render (Custom was just chosen).
    focus_pages: bool,
    more: bool,
    pages_input: Entity<InputState>,
    margin_inputs: [Entity<InputState>; 4],

    layout: layout::Layout,
    setup: Setup,
    selected: Result<Vec<usize>, String>,
    sheets: Vec<Vec<usize>>,
    sheet_ix: usize,
    scroll_acc: f32,
    /// The background task asking the printer what it can do (a newer one replaces it).
    caps_task: Option<Task<()>>,
    margins_task: Option<Task<()>>,
    /// The preview being made ready, and its pages being laid out (a newer one replaces it).
    build_task: Option<Task<()>>,
    pages_task: Option<Task<()>>,
    anchors: Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>,
    preview: Rc<std::cell::Cell<Bounds<Pixels>>>,
    pictures: print_preview::Shown,
    options_scroll: ScrollHandle,
    _subs: Vec<Subscription>,
}

/// Opens the dialog for the window's active document.
pub fn open(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(doc) = ws.active_doc().cloned() else { return };
    if ws.print_view.is_some() {
        return;
    }
    let me = cx.entity().downgrade();
    let view = cx.new(|cx| {
        let mut dialog = PrintDialog::new(me, &doc, false, window, cx);
        dialog.load_printers(cx);
        dialog
    });
    let focus = view.read(cx).focus.clone();
    focus.focus(window, cx);
    ws.print_view = Some(view);
    cx.notify();
}

/// File › Export › PDF Document (*.pdf): the window's active document as a PDF file, of its preview
/// when it has one, whether the tab shows it or not. Asks for the options first, then where to save it.
pub fn export_pdf(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(doc) = ws.active_doc().cloned() else { return };
    if ws.print_view.is_some() {
        return;
    }
    let me = cx.entity().downgrade();
    let view = cx.new(|cx| {
        let mut dialog = PrintDialog::new(me, &doc, true, window, cx);
        dialog.load_pdf_printer(window, cx);
        dialog
    });
    let focus = view.read(cx).focus.clone();
    focus.focus(window, cx);
    ws.print_view = Some(view);
    cx.notify();
}

/// Asks for the file and writes it, all in the background but for the question. `None` when that was
/// cancelled.
async fn export(view: &Entity<PrintDialog>, cx: &mut AsyncWindowContext) -> anyhow::Result<Option<std::path::PathBuf>> {
    let asked = view.update(cx, |this, cx| {
        this.export = false;
        this.exporting = true;
        // (the pages are made while the file is asked for)
        this.relayout(cx);
        this.ask_file("pdf", cx)
    });
    let Some(path) = asked.await?? else { return Ok(None) };
    let Some(path) = crate::export::with_extension(path, &["pdf"], cx).await? else { return Ok(None) };
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let progress = cx.update(|_, cx| begin(crate::i18n::tf("Exporting {file}", &[("file", &name)]), cx))?;
    // (the "Minimum" margins are the printer's; a large document or pictures take a while)
    while let Some(task) =
        view.update(cx, |this, _| this.margins_task.take().or_else(|| this.build_task.take()).or_else(|| this.pages_task.take()))
    {
        // (what is being laid out goes on for a moment, for nothing)
        if progress.unless_cancelled(task, cx).await.is_none() {
            return Ok(None);
        }
    }
    let output = path.display().to_string();
    let task = view.update(cx, |this, cx| this.start(Job { output: Some(output), ..this.job(None) }, progress, cx));
    Ok(task.await?.then_some(path))
}

/// The pages about to be written or printed, for the status bar.
fn begin(title: String, cx: &mut App) -> Progress {
    tasks::begin(title, t!("Preparing the pages…"), page_label, cx)
}

/// "Page 3 of 10" in the UI's language.
fn page_label(n: usize, count: usize) -> String {
    crate::i18n::tf("Page {page} of {count}", &[("page", &n.to_string()), ("count", &count.to_string())])
}

/// Measures the editor's font (the first of `faces`), on any thread.
fn measure(ts: Arc<TextSystem>, faces: &[layout::Face]) -> Measure {
    let mut groups = Measured::new(ts.clone(), &faces[..1]);
    let id = ts.resolve_font(&print_preview::gpui_font(&faces[0]));
    let ts = WindowTextSystem::new(ts);
    Measure::new(move |c| f32::from(ts.layout_width(id, px(100.), c)) / 100.)
        .with_groups(move |text| layout::rich::Shaper::advances(&mut groups, 0, text))
}

fn no_pages() -> layout::Layout {
    layout::Layout {
        page_mm: (210., 297.),
        cell_scale: 1.,
        font_mm: 1.,
        hf_font_mm: 1.,
        body_top: 0.,
        body_left: 0.,
        body_width: 1.,
        header_top: 0.,
        footer_top: 0.,
        gutter_em: 0.,
        pages: Vec::new(),
        cursor_page: 0,
    }
}

fn close(ws: &WeakEntity<Workspace>, window: &mut Window, cx: &mut App) {
    let Some(ws) = ws.upgrade() else { return };
    // (deferred: this may run inside the dialog's own update, which the workspace's notify reaches)
    window.defer(cx, move |window, cx| {
        ws.update(cx, |ws, cx| {
            ws.print_view = None;
            ws.focus_active(window, cx);
            cx.notify();
        });
    });
}

impl PrintDialog {
    fn new(ws: WeakEntity<Workspace>, doc: &Entity<Document>, export: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let s = crate::settings::get(cx).clone();
        let prefs = if export { (&s.export_pdf).into() } else { s.print.clone() };
        let accent = Palette::for_window(window, cx).accent;
        let (text, sel, cursor, title, path, tab_size, content, print_preview) = {
            let d = doc.read(cx);
            let e = d.editor.read(cx);
            let text: Arc<str> = d.text(cx).into();
            let content = d.preview_kind().map(|kind| Arc::new(Content::new(d, kind, text.clone(), accent, export, cx)));
            let path = d.path.as_ref().map(|p| p.display().to_string());
            (text, e.selected_range(), e.cursor(), d.title(), path, d.indent_width, content, d.preview_on || export)
        };
        let selection = (!sel.is_empty() && sel.end <= text.len() && text.is_char_boundary(sel.start) && text.is_char_boundary(sel.end))
            .then(|| (sel.clone(), text[..sel.start].matches('\n').count() + 1));
        // the editor's font, measured by the same text system that draws the preview
        let font = theme::editor_font(window, &s.font_family);
        let ts = window.text_system().clone();
        let f = Font { family: font.clone().into(), weight: FontWeight(s.font_weight as f32), ..gpui_kit::font(font.clone()) };
        let id = ts.resolve_font(&f);
        let reference = px(100.);
        let ascent = f32::from(ts.ascent(id, reference)) / 100.;
        let descent = f32::from(ts.descent(id, reference)).abs() / 100.;
        let faces = layout::rich::faces(&font, s.font_weight, &print_preview::ui_family(cx));
        let measure = measure(cx.text_system().clone(), &faces);
        // the editor's line spacing (Settings › Editor, in ems of the font) unless the font's own lines
        // are taller; the extra room is shared above and below the text
        let line_height = (ascent + descent).max(s.line_spacing);
        // the editor's size in points (its pixels are 1/96 inch)
        let font_size_mm = s.font_size * 0.75 * layout::MM_PER_PT;

        let pages_input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("e.g. 2-4, 6-9")));
        let margin_inputs = prefs.custom_margins_mm.map(|v| cx.new(|cx| InputState::new(window, cx).default_value(fmt_mm(v))));
        let mut subs = vec![cx.subscribe_in(&pages_input, window, |this: &mut Self, _, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                this.select_pages(cx);
                cx.notify();
            }
        })];
        for (i, input) in margin_inputs.iter().enumerate() {
            subs.push(cx.subscribe_in(input, window, move |this: &mut Self, input, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change)
                    && let Ok(v) = input.read(cx).value().trim().replace(',', ".").parse::<f32>()
                    && v.is_finite()
                {
                    this.prefs.custom_margins_mm[i] = v.clamp(0., 100.);
                    this.relayout(cx);
                }
            }));
        }
        let date = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
        let mut this = Self {
            ws,
            focus: cx.focus_handle(),
            export,
            exporting: false,
            text,
            selection,
            cursor,
            title,
            path: path.unwrap_or_default(),
            date,
            faces,
            font_size_mm,
            tab_size: tab_size.max(1) as usize,
            measure,
            line_height,
            ascent: ascent + (line_height - (ascent + descent)) / 2.,
            prefs,
            printers: None,
            caps: None,
            min_margins: None,
            print_preview: print_preview && content.is_some(),
            content,
            built: None,
            copies: 1,
            pages: PageSet::All,
            selection_only: false,
            focus_pages: false,
            more: false,
            pages_input,
            margin_inputs,
            layout: no_pages(),
            setup: Setup {
                sheet_mm: (210., 297.),
                margins_mm: [0.; 4],
                font_size_mm: 1.,
                line_height: 1.,
                ascent: 1.,
                fit_width: true,
                scale: 1.,
                per_sheet: 1,
                headers: false,
                line_numbers: false,
                tab_size: 4,
            },
            selected: Ok(Vec::new()),
            sheets: Vec::new(),
            sheet_ix: 0,
            scroll_acc: 0.,
            caps_task: None,
            margins_task: None,
            build_task: None,
            pages_task: None,
            anchors: Default::default(),
            preview: Default::default(),
            pictures: Default::default(),
            options_scroll: ScrollHandle::new(),
            _subs: subs,
        };
        cx.on_release(|this, cx| this.pictures.clear(cx)).detach();
        if let Some(content) = this.content.clone().filter(|c| c.quick()) {
            this.set_built(content.build(this.cursor));
        }
        this.relayout(cx);
        this
    }

    // ------------------------------------------------------------ printers

    fn load_printers(&mut self, cx: &mut Context<Self>) {
        let wanted = self.prefs.printer.clone();
        self.caps_task = Some(cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    let list = rp_win::print::printers();
                    // the last printer used, else the system's default
                    let name = list.iter().find(|p| p.name == wanted).or_else(|| list.first()).map(|p| p.name.clone());
                    let caps = name.as_deref().and_then(rp_win::print::capabilities);
                    (list, name, caps)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let (list, name, caps) = found;
                this.printers = Some(list);
                this.prefs.printer = name.unwrap_or_default();
                this.set_caps(caps, cx);
            });
        }));
    }

    /// The printer that writes the PDF, and its papers. Without one there is nothing to choose.
    fn load_pdf_printer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.caps_task = Some(cx.spawn_in(window, async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    let name = rp_win::print::pdf_printer()?;
                    let caps = rp_win::print::capabilities(&name);
                    Some((name, caps))
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some((name, caps)) = found {
                    this.prefs.printer = name;
                    this.set_caps(caps, cx);
                    return;
                }
                let e = t!("The printer Microsoft Print to PDF is not installed. It is one of Windows' optional features.");
                notice(NotificationType::Error, crate::i18n::tf("Couldn't export: {error}", &[("error", e)]), window, cx);
                close(&this.ws, window, cx);
            });
        }));
    }

    fn set_printer(&mut self, name: String, cx: &mut Context<Self>) {
        if name == self.prefs.printer {
            return;
        }
        self.prefs.printer = name.clone();
        self.copies = self.copies.min(self.max_copies());
        self.caps_task = Some(cx.spawn(async move |this, cx| {
            let caps = cx.background_spawn(async move { rp_win::print::capabilities(&name) }).await;
            let _ = this.update(cx, |this, cx| this.set_caps(caps, cx));
        }));
        cx.notify();
    }

    fn set_caps(&mut self, caps: Option<Capabilities>, cx: &mut Context<Self>) {
        if let Some(c) = &caps {
            if !c.papers.iter().any(|p| p.id == self.prefs.paper) {
                self.prefs.paper = c.default_paper;
            }
            if !c.duplex {
                self.prefs.duplex = Duplex::Off;
            }
            if !c.color {
                self.prefs.color = false;
            }
            self.copies = self.copies.min(self.max_copies());
        }
        self.caps = caps;
        self.load_min_margins(cx);
        self.relayout(cx);
    }

    /// The printable area of the paper (for "Minimum" margins).
    fn load_min_margins(&mut self, cx: &mut Context<Self>) {
        let (printer, paper, landscape) = (self.prefs.printer.clone(), self.paper().id, self.prefs.landscape);
        if printer.is_empty() {
            self.min_margins = None;
            return;
        }
        self.margins_task = Some(cx.spawn(async move |this, cx| {
            let m = cx.background_spawn(async move { rp_win::print::min_margins(&printer, paper, landscape) }).await;
            let _ = this.update(cx, |this, cx| {
                this.min_margins = m;
                if this.prefs.margins == Margins::Minimum {
                    this.relayout(cx);
                }
            });
        }));
    }

    /// "Save to PDF" writes one file: copies of it would be the same file.
    fn max_copies(&self) -> u16 {
        if self.prefs.printer == rp_win::print::SAVE_TO_PDF { 1 } else { 999 }
    }

    /// A destination's name as shown ("Save to PDF" in the UI's language).
    fn printer_name(name: &str) -> String {
        if name == rp_win::print::SAVE_TO_PDF { t!("Save to PDF").to_string() } else { name.to_string() }
    }

    fn papers(&self) -> Vec<Paper> {
        match &self.caps {
            Some(c) if !c.papers.is_empty() => c.papers.clone(),
            _ => layout::standard_papers(),
        }
    }

    fn paper(&self) -> Paper {
        let papers = self.papers();
        let regional = layout::regional_paper(&crate::i18n::system_locale());
        papers
            .iter()
            .find(|p| p.id == self.prefs.paper)
            .or_else(|| papers.iter().find(|p| p.id == regional))
            .or_else(|| papers.first())
            .cloned()
            .unwrap_or_else(|| layout::standard_papers().remove(0))
    }

    // ------------------------------------------------------------ the pages

    /// What is printed: the part of the text, its first line's number, the cursor in it.
    fn source_range(&self) -> (std::ops::Range<usize>, usize, usize) {
        match &self.selection {
            Some((range, first)) if self.selection_only => (range.clone(), *first, 0),
            _ => (0..self.text.len(), 1, self.cursor),
        }
    }

    fn relayout(&mut self, cx: &mut Context<Self>) {
        // (the export's dialog shows no pages: they are made once its choices are final)
        if self.export {
            cx.notify();
            return;
        }
        let paper = self.paper();
        let sheet_mm = if self.prefs.landscape { (paper.height_mm, paper.width_mm) } else { (paper.width_mm, paper.height_mm) };
        let p = &self.prefs;
        self.setup = Setup {
            sheet_mm,
            margins_mm: match p.margins {
                Margins::Default => layout::DEFAULT_MARGINS_MM,
                Margins::None => [0.; 4],
                Margins::Minimum => self.min_margins.unwrap_or(layout::MINIMUM_MARGINS_MM),
                Margins::Custom => p.custom_margins_mm,
            },
            font_size_mm: self.font_size_mm,
            line_height: self.line_height,
            ascent: self.ascent,
            fit_width: p.fit_width,
            scale: p.scale as f32 / 100.,
            per_sheet: p.per_sheet,
            headers: p.headers,
            line_numbers: p.line_numbers,
            tab_size: self.tab_size,
        };
        self.pages_task = None;
        if self.shows_preview() {
            self.lay_out_preview(cx);
        }
        // (looked at again: there may turn out to be no preview to show)
        if !self.shows_preview() {
            let (range, first_line, cursor) = self.source_range();
            if self.exporting {
                // (nobody waits for these pages: the user types on)
                self.layout.pages.clear();
                let (text, setup, faces, ts) = (self.text.clone(), self.setup.clone(), self.faces.clone(), cx.text_system().clone());
                self.lay_out_later(
                    move || layout::layout(Source { text: &text[range], first_line, cursor }, &setup, &mut measure(ts, &faces)),
                    cx,
                );
            } else {
                let src = Source { text: &self.text[range], first_line, cursor };
                self.layout = layout::layout(src, &self.setup, &mut self.measure);
            }
        }
        self.select_pages(cx);
        cx.notify();
    }

    /// Whether the pages show the document's preview rather than its text.
    fn shows_preview(&self) -> bool {
        self.print_preview && self.content.is_some() && !matches!(self.built, Some(Err(_)))
    }

    /// Whether the pages are still being made ready.
    fn busy(&self) -> bool {
        self.build_task.is_some() && self.shows_preview() || self.pages_task.is_some()
    }

    /// The preview's pages: at once for a small document, else in the background. What the preview
    /// holds is read once (its text parsed, its pictures loaded), then only laid out again.
    fn lay_out_preview(&mut self, cx: &mut Context<Self>) {
        let Some(content) = self.content.clone() else { return };
        let Some(built) = self.built.clone() else {
            let cursor = self.cursor;
            if !content.slow() {
                self.set_built(content.build(cursor));
                return if self.shows_preview() {
                    self.lay_out_preview(cx)
                };
            }
            self.layout.pages.clear();
            if self.build_task.is_none() {
                self.build_task = Some(cx.spawn(async move |this, cx| {
                    let started = std::time::Instant::now();
                    let built = cx.background_spawn(async move { content.build(cursor) }).await;
                    log::info!("print: the preview made ready in {:?}", started.elapsed());
                    let _ = this.update(cx, |this, cx| {
                        this.build_task = None;
                        this.set_built(built);
                        // (switched off meanwhile: the text's pages stay)
                        if this.print_preview {
                            this.relayout(cx);
                        }
                        cx.notify();
                    });
                }));
            }
            return;
        };
        let Ok(built) = built else { return };
        let (setup, faces, ts) = (self.setup.clone(), self.faces.clone(), cx.text_system().clone());
        let work = move || layout::rich::layout(&built.doc, built.cursor.unwrap_or(0), &setup, &mut Measured::new(ts, &faces));
        if !content.large() {
            self.layout = work();
            return;
        }
        self.layout.pages.clear();
        self.lay_out_later(work, cx);
    }

    /// Lays the pages out in the background.
    fn lay_out_later(&mut self, work: impl FnOnce() -> layout::Layout + Send + 'static, cx: &mut Context<Self>) {
        self.pages_task = Some(cx.spawn(async move |this, cx| {
            let started = std::time::Instant::now();
            let laid = cx.background_spawn(async move { work() }).await;
            log::info!("print: {} pages laid out in {:?}", laid.pages.len(), started.elapsed());
            let _ = this.update(cx, |this, cx| {
                this.pages_task = None;
                this.layout = laid;
                this.select_pages(cx);
                cx.notify();
            });
        }));
    }

    fn set_built(&mut self, built: Result<Built, String>) {
        self.built = Some(built.map(Arc::new));
    }

    /// Whether "Current page" can be told.
    fn has_current_page(&self) -> bool {
        !self.shows_preview() || self.content.as_ref().is_some_and(|c| c.has_places())
    }

    fn set_print_preview(&mut self, on: bool, cx: &mut Context<Self>) {
        self.print_preview = on;
        if self.pages == PageSet::Current && !self.has_current_page() {
            self.pages = PageSet::All;
        }
        self.sheet_ix = 0;
        self.relayout(cx);
    }

    fn select_pages(&mut self, cx: &App) {
        let custom = self.pages_input.read(cx).value().to_string();
        self.selected = layout::select(self.pages, &custom, self.layout.pages.len(), self.layout.cursor_page);
        self.sheets = match &self.selected {
            Ok(pages) => layout::sheets(pages, self.setup.per_sheet),
            Err(_) => Vec::new(),
        };
        // (pages still being made ready are none yet: the place among them is kept)
        if !self.busy() {
            self.sheet_ix = self.sheet_ix.min(self.sheets.len().saturating_sub(1));
        }
    }

    /// What is drawn on a sheet.
    fn sheet_items(&mut self, ix: usize) -> Vec<layout::Item> {
        let Some(on) = self.sheets.get(ix).cloned() else { return Vec::new() };
        let f = layout::Furniture { title: &self.title, date: &self.date, path: &self.path, page_label: &page_label };
        layout::sheet(&self.layout, &self.setup, &on, &f, &mut self.measure)
    }

    /// How many sheets the job takes (both sides of a sheet are used when printing two-sided).
    fn paper_count(&self) -> usize {
        let n = self.sheets.len();
        let per_copy = if self.prefs.duplex == Duplex::Off { n } else { n.div_ceil(2) };
        per_copy * self.copies.max(1) as usize
    }

    fn update_prefs(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut PrintPrefs)) {
        let before = (self.prefs.paper, self.prefs.landscape);
        f(&mut self.prefs);
        if before != (self.prefs.paper, self.prefs.landscape) {
            self.load_min_margins(cx);
        }
        self.relayout(cx);
    }

    // ------------------------------------------------------------ printing

    fn job(&self, devmode: Option<Vec<u8>>) -> Job {
        Job {
            printer: self.prefs.printer.clone(),
            title: self.title.clone(),
            paper: self.paper().id,
            landscape: self.prefs.landscape,
            copies: self.copies.max(1),
            color: self.prefs.color,
            duplex: self.prefs.duplex,
            fonts: self.faces.clone(),
            sheet_mm: self.setup.sheet_mm,
            devmode,
            output: None,
        }
    }

    fn can_print(&self) -> bool {
        !self.prefs.printer.is_empty() && !self.sheets.is_empty() && !self.busy()
    }

    fn print(&mut self, devmode: Option<Vec<u8>>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_print() {
            return;
        }
        let job = self.job(devmode);
        let to_file = self.printers.as_ref().and_then(|l| l.iter().find(|p| p.name == job.printer)).is_some_and(|p| p.to_file);
        if !to_file {
            self.send(job, window, cx);
            return;
        }
        // a printer that writes a file: its name is asked here (the driver cannot ask from the print thread)
        let ext = if job.printer.to_lowercase().contains("xps") { "oxps" } else { "pdf" };
        let rx = self.ask_file(ext, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                let mut job = job;
                job.output = Some(path.display().to_string());
                this.send(job, window, cx);
            });
        })
        .detach();
    }

    /// OK of the export's dialog: remembers the choices, closes it and exports.
    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // (the printer is not known yet: a moment after the dialog opened)
        if self.prefs.printer.is_empty() {
            return;
        }
        let prefs = (&self.prefs).into();
        crate::settings::update_quiet(cx, |s| s.export_pdf = prefs);
        close(&self.ws, window, cx);
        // (the task keeps the dialog, now only its pages, until the file is written)
        let view = cx.entity();
        let ws = self.ws.clone();
        cx.spawn_in(window, async move |_, cx| {
            let result = export(&view, cx).await;
            let _ = ws.update_in(cx, |ws, window, cx| crate::export::tell(result, ws, window, cx));
        })
        .detach();
    }

    /// Asks for the file to write: named after the document, in its folder (else in Documents).
    fn ask_file(&self, ext: &str, cx: &mut Context<Self>) -> oneshot::Receiver<anyhow::Result<Option<std::path::PathBuf>>> {
        crate::export::ask_file(&self.title, Some(std::path::Path::new(&self.path)), ext, cx)
    }

    /// Prints the selected sheets in the background. It takes the pages: the dialog is closing.
    fn start(&mut self, job: Job, progress: Progress, cx: &mut Context<Self>) -> Task<anyhow::Result<bool>> {
        let (pages, sheets) = (std::mem::replace(&mut self.layout, no_pages()), std::mem::take(&mut self.sheets));
        let (setup, faces, ts) = (self.setup.clone(), self.faces.clone(), cx.text_system().clone());
        let (title, date, path) = (self.title.clone(), self.date.clone(), self.path.clone());
        cx.background_spawn(async move {
            let started = std::time::Instant::now();
            let f = layout::Furniture { title: &title, date: &date, path: &path, page_label: &page_label };
            let mut m = measure(ts, &faces);
            let sheets: Vec<Vec<layout::Item>> =
                sheets.iter().take_while(|_| !progress.cancelled()).map(|on| layout::sheet(&pages, &setup, on, &f, &mut m)).collect();
            if progress.cancelled() {
                return Ok(false);
            }
            log::info!("print: {} sheets placed in {:?}", sheets.len(), started.elapsed());
            // (counted from the first page on: before it, Windows' PDF printer only takes them in)
            let done = |done| {
                if done < sheets.len() {
                    progress.done(done, sheets.len());
                } else {
                    progress.stage(tasks::finishing());
                }
            };
            rp_win::print::print(&job, &sheets, &done, &|| progress.cancelled())
        })
    }

    /// Prints the selected sheets, remembers the choices and closes the dialog.
    fn send(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        let progress = begin(crate::i18n::tf("Printing {file}", &[("file", &self.title)]), cx);
        let printing = self.start(job, progress, cx);
        let prefs = self.prefs.clone();
        crate::settings::update_quiet(cx, |s| s.print = prefs);
        let handle = window.window_handle();
        // the job runs on after the dialog has gone (a long document, a slow printer)
        cx.spawn(async move |_, cx| {
            if let Err(e) = printing.await {
                let msg = crate::i18n::tf("Couldn't print: {error}", &[("error", &e.to_string())]);
                log::warn!("{msg}");
                let _ = handle.update(cx, |_, window, cx| {
                    notice(NotificationType::Error, msg, window, cx);
                });
            }
        })
        .detach();
        close(&self.ws, window, cx);
    }

    /// "Print using the system dialog…": Windows' own dialog, set up with these choices; what it
    /// returns is shown here and printed at once.
    fn system_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(owner) = hwnd(window) else { return };
        let job = self.job(None);
        let pages = self.layout.pages.len() as u32;
        cx.spawn_in(window, async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    let choice = rp_win::print::system_dialog(owner, &job, pages)?;
                    let caps = rp_win::print::capabilities(&choice.printer);
                    Some((choice, caps))
                })
                .await;
            let Some((choice, caps)) = found else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                this.prefs.printer = choice.printer.clone();
                this.caps = caps;
                this.prefs.paper = choice.paper;
                this.prefs.landscape = choice.landscape;
                this.prefs.color = choice.color;
                this.prefs.duplex = choice.duplex;
                this.copies = choice.copies;
                if let Some(ranges) = &choice.ranges {
                    let text =
                        ranges.iter().map(|(a, b)| if a == b { a.to_string() } else { format!("{a}-{b}") }).collect::<Vec<_>>().join(", ");
                    this.pages = PageSet::Custom;
                    this.pages_input.update(cx, |i, cx| i.set_value(text, window, cx));
                } else {
                    this.pages = PageSet::All;
                }
                this.relayout(cx);
                this.print(Some(choice.devmode.clone()), window, cx);
            });
        })
        .detach();
    }

    // ------------------------------------------------------------ the lists

    /// Opens a field's list under it (the app's menus' look).
    fn open_list(&self, field: &'static str, items: Vec<Item>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bounds) = self.anchors.borrow().get(field).copied() else { return };
        let ws = self.ws.clone();
        let restore = Some(self.focus.clone());
        window.defer(cx, move |window, cx| {
            let Some(entity) = ws.upgrade() else { return };
            let anchor = ctx_menu::Anchor { bounds, above: false, bar: None };
            let menu = cx.new(|cx| ContextMenu::new(Vec::new(), items, bounds.origin, Some(anchor), restore, window, cx));
            entity.update(cx, |w, cx| w.show_context_menu(menu, None, window, cx));
        });
    }

    /// A list's rows: each value's label, the current one ticked; choosing one runs `set`.
    fn choices<T: Clone + PartialEq + 'static>(
        &self,
        options: Vec<(T, String, bool)>,
        current: &T,
        set: impl Fn(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Vec<Item> {
        let me = cx.entity().downgrade();
        let set = Rc::new(set);
        options
            .into_iter()
            .map(|(v, label, enabled)| {
                let (me, set, checked) = (me.clone(), set.clone(), &v == current);
                Item::Action {
                    label: label.into(),
                    icon: None,
                    checked,
                    enabled,
                    hint: None,
                    note: None,
                    run: Rc::new(move |_, cx| {
                        let v = v.clone();
                        let _ = me.update(cx, |this, cx| set(this, v, cx));
                    }),
                }
            })
            .collect()
    }

    fn page_set_label(set: PageSet) -> &'static str {
        match set {
            PageSet::All => t!("All"),
            PageSet::Odd => t!("Odd pages only"),
            PageSet::Even => t!("Even pages only"),
            PageSet::Current => t!("Current page"),
            PageSet::Custom => t!("Custom"),
        }
    }

    fn margins_label(m: Margins) -> &'static str {
        match m {
            Margins::Default => t!("Default"),
            Margins::None => t!("None"),
            Margins::Minimum => t!("Minimum"),
            Margins::Custom => t!("Custom"),
        }
    }

    fn duplex_label(d: Duplex) -> &'static str {
        match d {
            Duplex::Off => t!("Off"),
            Duplex::Long => t!("Flip on long edge"),
            Duplex::Short => t!("Flip on short edge"),
        }
    }

    fn show_more(&mut self, more: bool, cx: &mut Context<Self>) {
        self.more = more;
        cx.notify();
    }

    fn step_sheet(&mut self, to: isize, cx: &mut Context<Self>) {
        let n = self.sheets.len() as isize;
        if n > 0 {
            self.sheet_ix = to.clamp(0, n - 1) as usize;
            cx.notify();
        }
    }
}

/// The window's Win32 handle (Windows' own dialog needs an owner).
fn hwnd(window: &Window) -> Option<isize> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(handle) = HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(w) = handle.as_raw()
        {
            return Some(w.hwnd.get());
        }
        None
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        None
    }
}

fn fmt_mm(v: f32) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

// ---------------------------------------------------------------- controls (rustyfiles' look)

/// Remembers where an element is (a list drops from under its field).
fn anchor(anchors: &Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>, id: &'static str) -> impl IntoElement {
    let anchors = anchors.clone();
    canvas(move |b, _, _| anchors.borrow_mut().insert(id, b), |_, _, _, _| {}).absolute().size_full()
}

fn label(p: &Palette, text: &str) -> Div {
    div().text_sm().text_color(p.text).mb(px(6.)).child(text.to_string())
}

/// A field that opens a list: its value and a chevron, as the settings' fields.
fn select_field(p: &Palette, id: &'static str, icon: Option<L>, value: String, enabled: bool) -> Stateful<Div> {
    h_flex()
        .id(id)
        .relative()
        .w_full()
        .h(px(32.))
        .px_3()
        .gap_2()
        .items_center()
        .rounded(theme::RADIUS_SM)
        .bg(p.hover)
        .border_1()
        .border_color(p.border)
        .text_sm()
        .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(p.pressed)))
        .when(!enabled, |d| d.text_color(p.text_tertiary))
        .children(icon.map(|i| Icon::new(i).size(px(16.)).text_color(p.text_secondary)))
        .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(value))
        .child(Icon::new(L::ChevronDown).size(px(14.)).text_color(p.text_secondary))
}

/// A field's list for screen readers: a combo box named by its label, with the value shown, whose
/// Expand (or a press) runs `open`.
fn combo(
    field: Stateful<Div>,
    name: &str,
    value: &str,
    enabled: bool,
    cx: &mut Context<PrintDialog>,
    open: impl Fn(&mut PrintDialog, &mut Window, &mut Context<PrintDialog>) + 'static,
) -> Stateful<Div> {
    let open = Rc::new(open);
    let expand = open.clone();
    field
        .role(Role::ComboBox)
        .aria_label(name.to_string())
        .aria_value(value.to_string())
        .aria_expanded(false)
        .when(!enabled, |d| d.a11y_synthetic_children(|b| b.parent_node().set_disabled()))
        .on_a11y_action(AccessibleAction::Expand, a11y_listener(cx, move |this, window, cx| expand(this, window, cx)))
        .on_press(cx, move |this, window, cx| open(this, window, cx))
}

/// A number with − and + buttons, for screen readers a spin button (the buttons are not nodes:
/// Increment and Decrement do their work, and the value can be set).
fn spin(
    id: &'static str,
    name: &str,
    (value, min, max, step): (u16, u16, u16, u16),
    text: String,
    cx: &mut Context<PrintDialog>,
    set: impl Fn(&mut PrintDialog, u16, &mut Context<PrintDialog>) + 'static,
) -> Stateful<Div> {
    let set = Rc::new(set);
    let (up, to) = (set.clone(), set.clone());
    let me = cx.entity().downgrade();
    div()
        .id(id)
        .role(Role::SpinButton)
        .aria_label(name.to_string())
        .aria_numeric_value(f64::from(value))
        .aria_min_numeric_value(f64::from(min))
        .aria_max_numeric_value(f64::from(max))
        .aria_numeric_value_step(f64::from(step))
        .aria_value(text.clone())
        .on_a11y_action(
            AccessibleAction::Decrement,
            a11y_listener(cx, move |this, _, cx| set(this, value.saturating_sub(step).max(min), cx)),
        )
        .on_a11y_action(AccessibleAction::Increment, a11y_listener(cx, move |this, _, cx| up(this, (value + step).min(max), cx)))
        .on_a11y_action(AccessibleAction::SetValue, move |data, _, cx| {
            if let Some(v) = crate::workspace::a11y_number(data, f64::from(min), f64::from(max)) {
                let _ = me.update(cx, |this, cx| to(this, v as u16, cx));
            }
        })
        .text_center()
        .child(text)
}

fn small_button(p: &Palette, id: impl Into<ElementId>, icon: L, enabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::RADIUS_SM)
        .bg(p.hover)
        .border_1()
        .border_color(p.border)
        .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(p.pressed)))
        .when(!enabled, |d| d.opacity(0.4))
        .child(Icon::new(icon).size(px(14.)))
}

/// A check box; one that means nothing now is dimmed and keeps its state.
fn check_box(p: &Palette, id: &'static str, on: bool, enabled: bool, text: &str) -> Stateful<Div> {
    h_flex()
        .id(id)
        .role(Role::CheckBox)
        .aria_label(text.to_string())
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .gap_2()
        .py(px(5.))
        .items_center()
        .when(enabled, |d| d.cursor_pointer())
        .when(!enabled, |d| d.opacity(0.4).a11y_synthetic_children(|b| b.parent_node().set_disabled()))
        .text_sm()
        .child(
            div().size(px(16.)).flex_shrink_0().rounded(px(4.)).border_1().border_color(if on { p.accent } else { p.text_secondary }).when(
                on,
                |d| {
                    d.bg(p.accent).flex().items_center().justify_center().child(Icon::new(L::Check).size(px(12.)).text_color(p.accent_text))
                },
            ),
        )
        .child(text.to_string())
}

fn radio(p: &Palette, id: &'static str, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(18.))
        .flex_shrink_0()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .border_1()
        .when(on, |d| d.bg(p.accent).border_color(p.accent).child(div().size(px(8.)).rounded_full().bg(p.accent_text)))
        .when(!on, |d| d.border_color(p.text_secondary).hover(|s| s.bg(p.hover)))
}

/// A dialog's button (rustyfiles' look), the main one in the accent colour.
fn button(p: &Palette, id: &'static str, text: &str, primary: bool, enabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(text.to_string())
        .when(!enabled, |d| d.a11y_synthetic_children(|b| b.parent_node().set_disabled()))
        .min_w(px(96.))
        .h(px(32.))
        .px_4()
        .flex()
        .items_center()
        .justify_center()
        .rounded(theme::RADIUS_SM)
        .text_sm()
        .when(primary, |d| d.bg(p.accent).text_color(p.accent_text))
        .when(!primary, |d| d.bg(p.hover).border_1().border_color(p.border))
        .when(enabled, |d| d.cursor_pointer().hover(|s| s.opacity(0.9)).active(|s| s.opacity(0.8)))
        .when(!enabled, |d| d.opacity(0.5))
        .child(text.to_string())
}

/// A text box in the fields' frame.
fn boxed(p: &Palette, input: &Entity<InputState>, name: SharedString, bad: bool) -> Div {
    h_flex()
        .h(px(32.))
        .px_2()
        .items_center()
        .rounded(theme::RADIUS_SM)
        .bg(p.content_bg)
        .border_1()
        .border_color(if bad { p.danger } else { p.border })
        .child(Input::new(input).aria_label(name).appearance(false).text_sm())
}

impl Render for PrintDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window, cx);
        let viewport = window.viewport_size();
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        let w = (vw - 2. * OUTER).clamp(320., 1240.);
        let h = (vh - 2. * OUTER).max(300.);
        let animate = theme::animate(cx);
        let export = self.export;
        let card = v_flex()
            .id("print-card")
            .map(|d| if export { d.w(px(EXPORT_W)).max_w(relative(0.92)).max_h(px(h)) } else { d.w(px(w)).h(px(h)) })
            .rounded(theme::RADIUS)
            .bg(p.card_bg)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .overflow_hidden()
            .text_color(p.text)
            .occlude()
            .map(|d| {
                if export {
                    return d.child(self.render_export(&p, cx));
                }
                d.child(crate::i18n::row().flex_1().min_h_0().child(self.render_preview(&p, cx)).child(self.render_options(&p, window, cx)))
            });
        div()
            .id("print-layer")
            .role(Role::Dialog)
            .aria_label(if export { t!("Export as PDF") } else { t!("Print") })
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(hsla(0., 0., 0., VEIL))
            .occlude()
            .track_focus(&self.focus)
            .key_context("PrintDialog")
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let in_box = window.focused(cx).is_some_and(|f| f != this.focus);
                match ev.keystroke.key.as_str() {
                    "escape" => {
                        cx.stop_propagation();
                        close(&this.ws, window, cx);
                    }
                    "enter" if !ev.is_held => {
                        cx.stop_propagation();
                        if this.export { this.confirm(window, cx) } else { this.print(None, window, cx) }
                    }
                    "pageup" | "left" if !in_box => this.step_sheet(this.sheet_ix as isize - 1, cx),
                    "pagedown" | "right" if !in_box => this.step_sheet(this.sheet_ix as isize + 1, cx),
                    "home" if !in_box => this.step_sheet(0, cx),
                    "end" if !in_box => this.step_sheet(isize::MAX, cx),
                    _ => {}
                }
            }))
            .child(if animate {
                card.with_animation("print-in", Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()), |el, t| {
                    el.opacity(t).mt(px(10. * (1. - t)))
                })
                .into_any_element()
            } else {
                card.into_any_element()
            })
    }
}

/// A colour of the paper.
fn ink(c: layout::Color) -> Rgba {
    rgb((c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32)
}

impl PrintDialog {
    /// One thing on the sheet, `scale` pixels to a millimetre.
    fn draw(&mut self, item: layout::Item, scale: f32) -> AnyElement {
        let color = self.prefs.color;
        let at = |r: &layout::Rect| div().absolute().left(px(r.x * scale)).top(px(r.y * scale)).w(px(r.w * scale)).h(px(r.h * scale));
        match item {
            layout::Item::Text(t) => {
                let face = &self.faces[t.font];
                div()
                    .absolute()
                    .left(px(t.x * scale))
                    .top(px(t.top * scale))
                    .font(print_preview::gpui_font(face))
                    .text_size(px(t.size * scale))
                    .line_height(px(t.height * scale))
                    .whitespace_nowrap()
                    .text_color(ink(t.color.ink(color)))
                    .child(t.text)
                    .into_any_element()
            }
            layout::Item::Fill { rect, color: c, radius } => {
                // (a hairline is at least a pixel, else it comes and goes with its place)
                let thin = layout::Rect { w: rect.w.max(1. / scale), h: rect.h.max(1. / scale), ..rect };
                at(&thin).rounded(px(radius * scale)).bg(ink(c.paint(color))).into_any_element()
            }
            layout::Item::Frame { rect, width, color: c, radius } => at(&rect)
                .rounded(px(radius * scale))
                .border(px((width * scale).max(1.)))
                .border_color(ink(c.paint(color)))
                .into_any_element(),
            layout::Item::Line { points, width, color: c } => {
                let c = ink(c.paint(color));
                canvas(
                    |_, _, _| {},
                    move |b, _, window, _| {
                        let to = |p: &(f32, f32)| b.origin + point(px(p.0 * scale), px(p.1 * scale));
                        let mut path = PathBuilder::stroke(px((width * scale).max(1.)));
                        for (i, p) in points.iter().enumerate() {
                            if i == 0 {
                                path.move_to(to(p));
                            } else {
                                path.line_to(to(p));
                            }
                        }
                        if let Ok(path) = path.build() {
                            window.paint_path(path, c);
                        }
                    },
                )
                .absolute()
                .size_full()
                .into_any_element()
            }
            layout::Item::Picture { rect, picture } => {
                let image = self.pictures.shown(&picture, color, rect.w * scale);
                at(&rect).child(img(image).size_full().object_fit(ObjectFit::Fill)).into_any_element()
            }
        }
    }

    fn render_preview(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let area = self.preview.get();
        let (aw, ah) = (f32::from(area.size.width) - 48., f32::from(area.size.height) - NAV_H - 32.);
        let (sw, sh) = self.setup.sheet_mm;
        let scale = if aw > 0. && ah > 0. { (aw / sw).min(ah / sh) } else { 0. };
        let mut sheet =
            div().relative().flex_shrink_0().w(px(sw * scale)).h(px(sh * scale)).bg(gpui_kit::white()).shadow_md().overflow_hidden();
        if scale > 0. {
            let items = self.sheet_items(self.sheet_ix);
            sheet = sheet.children(items.into_iter().map(|i| self.draw(i, scale)));
        }
        let busy = self.busy();
        let error = self.selected.as_ref().err().filter(|_| !busy).cloned();
        let count = self.sheets.len();
        let ix = self.sheet_ix;
        let page_text: SharedString =
            crate::i18n::tf("{page} of {count}", &[("page", &(ix + 1).min(count).to_string()), ("count", &count.to_string())]).into();
        let nav_btn = |id: &'static str, icon: L, name: &str, enabled: bool, to: isize, cx: &mut Context<Self>| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(name.to_string())
                .when(!enabled, |d| d.a11y_synthetic_children(|b| b.parent_node().set_disabled()))
                .h_full()
                .w(px(40.))
                .flex()
                .items_center()
                .justify_center()
                .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(p.hover)))
                .when(!enabled, |d| d.text_color(p.text_tertiary))
                .child(Icon::new(icon).size(px(16.)))
                .on_press(cx, move |this, _, cx| {
                    if enabled {
                        this.step_sheet(to, cx)
                    }
                })
        };
        let nav = h_flex()
            .h(px(36.))
            .rounded(theme::RADIUS_SM)
            .bg(p.card_bg)
            .border_1()
            .border_color(p.border)
            .shadow_sm()
            .overflow_hidden()
            .text_sm()
            .child(nav_btn("pv-first", L::ChevronsLeft, t!("First page"), ix > 0, 0, cx))
            .child(nav_btn("pv-prev", L::ChevronLeft, t!("Previous page"), ix > 0, ix as isize - 1, cx))
            .child(
                div()
                    .id("pv-page")
                    // (heard when it changes: paging with the keys or the buttons)
                    .role(Role::Label)
                    .aria_value(page_text.clone())
                    .a11y_synthetic_children(|b| b.parent_node().set_live(LIVE))
                    .h_full()
                    .min_w(px(96.))
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_l_1()
                    .border_r_1()
                    .border_color(p.border)
                    .child(page_text),
            )
            .child(nav_btn("pv-next", L::ChevronRight, t!("Next page"), ix + 1 < count, ix as isize + 1, cx))
            .child(nav_btn("pv-last", L::ChevronsRight, t!("Last page"), ix + 1 < count, isize::MAX, cx));
        let bounds = self.preview.clone();
        // the preview's grey desk: a shade darker than the card, as Firefox's
        let desk = if p.dark { hsla(0., 0., 0.12, 1.) } else { hsla(0., 0., 0.86, 1.) };
        let (rtl, inner) = (crate::i18n::rtl(), theme::RADIUS - px(1.));
        v_flex()
            .id("print-preview")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(desk)
            // the card's rounded corners on its side (the card does not clip its children's corners)
            .map(|d| if rtl { d.rounded_tr(inner).rounded_br(inner) } else { d.rounded_tl(inner).rounded_bl(inner) })
            .child(
                canvas(
                    move |b, window, _| {
                        if bounds.get() != b {
                            bounds.set(b);
                            window.refresh();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, window, cx| {
                let dy = f32::from(ev.delta.pixel_delta(window.line_height()).y);
                this.scroll_acc += dy;
                if this.scroll_acc.abs() >= 60. {
                    let dir = if this.scroll_acc < 0. { 1 } else { -1 };
                    this.scroll_acc = 0.;
                    this.step_sheet(this.sheet_ix as isize + dir, cx);
                }
            }))
            .child(
                div().flex_1().min_h_0().flex().items_center().justify_center().pt_4().child(match error {
                    _ if busy => {
                        let text = t!("Preparing the pages…");
                        div()
                            .id("pv-busy")
                            .role(Role::Label)
                            .aria_value(text)
                            .a11y_synthetic_children(|b| b.parent_node().set_live(LIVE))
                            .text_sm()
                            .text_color(p.text_secondary)
                            .child(text)
                            .into_any_element()
                    }
                    Some(bad) => div()
                        .max_w(px(360.))
                        .text_center()
                        .text_sm()
                        .text_color(p.text_secondary)
                        .child(if bad.is_empty() {
                            t!("Type the pages to print.").to_string()
                        } else {
                            crate::i18n::tf("Pages must be between 1 and {count}.", &[("count", &self.layout.pages.len().to_string())])
                        })
                        .into_any_element(),
                    None => sheet.into_any_element(),
                }),
            )
            .child(h_flex().h(px(NAV_H)).flex_shrink_0().items_center().justify_center().when(count > 0, |d| d.child(nav)))
            .into_any_element()
    }

    fn render_options(&mut self, p: &Palette, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let sheets = self.paper_count();
        let count_text = if self.busy() {
            // (not known yet)
            String::new()
        } else if sheets == 1 {
            t!("1 sheet of paper").to_string()
        } else {
            crate::i18n::tf("{count} sheets of paper", &[("count", &sheets.to_string())])
        };
        let header = h_flex()
            .px_5()
            .pt_5()
            .pb_3()
            .items_center()
            .child(div().flex_1().text_xl().font_weight(FontWeight::SEMIBOLD).child(t!("Print")))
            .child(
                div()
                    .id("pr-sheets")
                    .role(Role::Label)
                    .aria_value(count_text.clone())
                    .text_sm()
                    .text_color(p.text_secondary)
                    .child(count_text),
            );

        let mut body = v_flex().gap_4().px_5().pb_5();

        // Destination
        let loading = self.printers.is_none();
        let printer_label = if loading {
            t!("Looking for printers…").to_string()
        } else if self.prefs.printer.is_empty() {
            t!("No printers").to_string()
        } else {
            Self::printer_name(&self.prefs.printer)
        };
        let has_printers = self.printers.as_ref().is_some_and(|l| !l.is_empty());
        let field = select_field(p, "pr-printer", Some(L::Printer), printer_label.clone(), has_printers);
        body = body.child(
            v_flex().child(label(p, t!("Destination"))).child(
                combo(field, t!("Destination"), &printer_label, has_printers, cx, move |this, window, cx| {
                    let list = this.printers.clone().unwrap_or_default();
                    if list.is_empty() {
                        return;
                    }
                    let opts = list
                        .into_iter()
                        .map(|pr| {
                            let shown = Self::printer_name(&pr.name);
                            let label = if pr.default { crate::i18n::tf("{name} (default)", &[("name", &shown)]) } else { shown };
                            (pr.name, label, true)
                        })
                        .collect();
                    let cur = this.prefs.printer.clone();
                    let items = this.choices(opts, &cur, |this, v, cx| this.set_printer(v, cx), cx);
                    this.open_list("printer", items, window, cx);
                })
                .child(anchor(&self.anchors, "printer")),
            ),
        );

        // Print the preview: only for a document that has one, off and grayed out when it cannot be shown
        if self.content.is_some() {
            let on = self.shows_preview();
            let problem = self.built.as_ref().and_then(|b| b.as_ref().err()).cloned();
            let (enabled, name) = (problem.is_none(), t!("Print the preview"));
            let about = problem.unwrap_or_else(|| t!("Print what the preview shows instead of the text.").to_string());
            body = body.child(
                h_flex()
                    .id("pr-preview")
                    .role(Role::Switch)
                    .aria_label(name)
                    .aria_description(about.clone())
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .when(!enabled, |d| d.a11y_synthetic_children(|b| b.parent_node().set_disabled()))
                    .gap_3()
                    .items_center()
                    .when(enabled, |d| d.cursor_pointer())
                    .child(
                        v_flex().flex_1().min_w_0().text_sm().child(name).child(div().text_xs().text_color(p.text_secondary).child(about)),
                    )
                    .child(crate::settings_view::switch_track(p, on).when(!enabled, |d| d.opacity(0.4)))
                    .on_press(cx, move |this, _, cx| {
                        if enabled {
                            this.set_print_preview(!on, cx)
                        }
                    }),
            );
        }

        // Copies
        let copies = self.copies;
        let max_copies = self.max_copies();
        body = body.child(
            v_flex().child(label(p, t!("Copies"))).child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(small_button(p, "pr-copies-minus", L::Minus, copies > 1).on_click(cx.listener(|this, _, _, cx| {
                        this.copies = this.copies.saturating_sub(1).max(1);
                        cx.notify();
                    })))
                    .child(
                        spin("pr-copies", t!("Copies"), (copies, 1, max_copies, 1), copies.to_string(), cx, |this, v, cx| {
                            this.copies = v;
                            cx.notify();
                        })
                        .min_w(px(48.))
                        .text_sm(),
                    )
                    .child(small_button(p, "pr-copies-plus", L::Plus, copies < max_copies).on_click(cx.listener(move |this, _, _, cx| {
                        this.copies = (this.copies + 1).min(max_copies);
                        cx.notify();
                    }))),
            ),
        );

        body = body.child(self.orientation(p, cx));

        // Pages
        let pages = self.pages;
        let field = select_field(p, "pr-pages", None, Self::page_set_label(pages).to_string(), true);
        let mut pages_col = v_flex().child(label(p, t!("Pages"))).child(
            combo(field, t!("Pages"), Self::page_set_label(pages), true, cx, move |this, window, cx| {
                let opts = [PageSet::All, PageSet::Odd, PageSet::Even, PageSet::Current, PageSet::Custom]
                    .into_iter()
                    .map(|s| (s, Self::page_set_label(s).to_string(), s != PageSet::Current || this.has_current_page()))
                    .collect();
                let items = this.choices(
                    opts,
                    &pages,
                    |this, v, cx| {
                        this.pages = v;
                        this.focus_pages = v == PageSet::Custom;
                        this.select_pages(cx);
                        cx.notify();
                    },
                    cx,
                );
                this.open_list("pages", items, window, cx);
            })
            .child(anchor(&self.anchors, "pages")),
        );
        if pages == PageSet::Custom {
            if std::mem::take(&mut self.focus_pages) {
                let f = self.pages_input.read(cx).focus_handle(cx);
                window.focus(&f, cx);
            }
            // (an empty box is not wrong yet)
            let bad = self.selected.as_ref().is_err_and(|e| !e.is_empty());
            pages_col = pages_col.child(div().mt_2().child(boxed(p, &self.pages_input, t!("Pages").into(), bad)));
            if let Err(e) = &self.selected
                && !e.is_empty()
            {
                let warning = crate::i18n::tf("Pages must be between 1 and {count}.", &[("count", &self.layout.pages.len().to_string())]);
                pages_col = pages_col.child(
                    div()
                        .id("pr-pages-error")
                        .role(Role::Label)
                        .aria_value(warning.clone())
                        .a11y_synthetic_children(|b| b.parent_node().set_live(LIVE))
                        .mt_1()
                        .text_xs()
                        .text_color(p.danger)
                        .child(warning),
                );
            }
        }
        body = body.child(pages_col);

        // Colour
        let color_ok = self.caps.as_ref().is_none_or(|c| c.color);
        let color = self.prefs.color;
        let color_text = if color { t!("Color") } else { t!("Black and white") };
        body = body.child(
            v_flex().child(label(p, t!("Color mode"))).child(
                combo(
                    select_field(p, "pr-color", None, color_text.to_string(), true),
                    t!("Color mode"),
                    color_text,
                    true,
                    cx,
                    move |this, window, cx| {
                        let opts = vec![(true, t!("Color").to_string(), color_ok), (false, t!("Black and white").to_string(), true)];
                        let items = this.choices(opts, &color, |this, v, cx| this.update_prefs(cx, |p| p.color = v), cx);
                        this.open_list("color", items, window, cx);
                    },
                )
                .child(anchor(&self.anchors, "color")),
            ),
        );

        // More settings / Fewer settings
        let more = self.more;
        let more_text = if more { t!("Fewer settings") } else { t!("More settings") };
        body = body.child(
            h_flex()
                .id("pr-more")
                .role(Role::Button)
                .aria_label(more_text)
                .aria_expanded(more)
                .on_a11y_action(AccessibleAction::Expand, a11y_listener(cx, |this, _, cx| this.show_more(true, cx)))
                .on_a11y_action(AccessibleAction::Collapse, a11y_listener(cx, |this, _, cx| this.show_more(false, cx)))
                .mt_1()
                .pt_3()
                .border_t_1()
                .border_color(p.divider)
                .items_center()
                .cursor_pointer()
                .text_sm()
                .child(div().flex_1().child(more_text))
                .child(Icon::new(if more { L::ChevronUp } else { L::ChevronDown }).size(px(16.)).text_color(p.text_secondary))
                .on_press(cx, |this, _, cx| this.show_more(!this.more, cx)),
        );

        if more {
            body = self.more_settings(body, p, cx);
        }

        // the link to Windows' own dialog
        if cfg!(windows) {
            body = body.child(
                h_flex()
                    .id("pr-system")
                    .role(Role::Link)
                    .aria_label(t!("Print using the system dialog…"))
                    .pt_3()
                    .border_t_1()
                    .border_color(p.divider)
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .text_color(p.accent)
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .child(div().flex_1().child(t!("Print using the system dialog…")))
                    .child(Icon::new(L::SquareArrowOutUpRight).size(px(14.)))
                    .on_press(cx, |this, window, cx| this.system_dialog(window, cx)),
            );
        }

        // the footer: rustyfiles' dialog buttons, the main one first
        let can_print = self.can_print();
        let (rtl, inner) = (crate::i18n::rtl(), theme::RADIUS - px(1.));
        let footer = h_flex()
            .px_5()
            .py_4()
            .gap_2()
            .justify_end()
            .bg(p.hover)
            .map(|d| if rtl { d.rounded_bl(inner) } else { d.rounded_br(inner) })
            .border_t_1()
            .border_color(p.divider)
            .child(button(p, "pr-print", t!("Print"), true, can_print).on_press(cx, |this, window, cx| this.print(None, window, cx)))
            .child(button(p, "pr-cancel", t!("Cancel"), false, true).on_press(cx, |this, window, cx| close(&this.ws, window, cx)));

        v_flex()
            .w(px(PANEL_W))
            .flex_shrink_0()
            .h_full()
            .map(|d| if rtl { d.border_r_1() } else { d.border_l_1() })
            .border_color(p.divider)
            .child(header)
            .child(div().id("pr-options").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.options_scroll).child(body))
            .child(footer)
            .into_any_element()
    }

    fn more_settings(&mut self, mut body: Div, p: &Palette, cx: &mut Context<Self>) -> Div {
        body = body.child(self.paper_size(p, cx)).child(self.scale(p, cx));

        // Pages per sheet
        let per = self.prefs.per_sheet;
        body = body.child(
            v_flex().child(label(p, t!("Pages per sheet"))).child(
                combo(
                    select_field(p, "pr-per-sheet", None, per.to_string(), true),
                    t!("Pages per sheet"),
                    &per.to_string(),
                    true,
                    cx,
                    move |this, window, cx| {
                        let opts = layout::PAGES_PER_SHEET.iter().map(|&n| (n, n.to_string(), true)).collect();
                        let items = this.choices(
                            opts,
                            &per,
                            |this, v, cx| {
                                this.sheet_ix = 0;
                                this.update_prefs(cx, |p| p.per_sheet = v)
                            },
                            cx,
                        );
                        this.open_list("per-sheet", items, window, cx);
                    },
                )
                .child(anchor(&self.anchors, "per-sheet")),
            ),
        );

        body = body.child(self.margins(p, cx));

        // Two-sided printing
        if self.caps.as_ref().is_some_and(|c| c.duplex) {
            let duplex = self.prefs.duplex;
            body = body.child(
                v_flex().child(label(p, t!("Two-sided printing"))).child(
                    combo(
                        select_field(p, "pr-duplex", None, Self::duplex_label(duplex).to_string(), true),
                        t!("Two-sided printing"),
                        Self::duplex_label(duplex),
                        true,
                        cx,
                        move |this, window, cx| {
                            let opts = [Duplex::Off, Duplex::Long, Duplex::Short]
                                .into_iter()
                                .map(|d| (d, Self::duplex_label(d).to_string(), true))
                                .collect();
                            let items = this.choices(opts, &duplex, |this, v, cx| this.update_prefs(cx, |p| p.duplex = v), cx);
                            this.open_list("duplex", items, window, cx);
                        },
                    )
                    .child(anchor(&self.anchors, "duplex")),
                ),
            );
        }

        // Options (line numbers and the selection belong to the text)
        let (headers, numbers, sel_only) = (self.prefs.headers, self.prefs.line_numbers, self.selection_only);
        let of_text = !self.shows_preview();
        let mut options = v_flex()
            .child(label(p, t!("Options")).mb_1())
            .child(
                check_box(p, "pr-headers", headers, true, t!("Print headers and footers"))
                    .on_press(cx, |this, _, cx| this.update_prefs(cx, |p| p.headers = !p.headers)),
            )
            .child(check_box(p, "pr-numbers", numbers, of_text, t!("Print line numbers")).on_press(cx, move |this, _, cx| {
                if of_text {
                    this.update_prefs(cx, |p| p.line_numbers = !p.line_numbers)
                }
            }));
        if self.selection.is_some() {
            options = options.child(check_box(p, "pr-selection", sel_only, of_text, t!("Print selection only")).on_press(
                cx,
                move |this, _, cx| {
                    if of_text {
                        this.selection_only = !this.selection_only;
                        this.sheet_ix = 0;
                        this.relayout(cx);
                    }
                },
            ));
        }
        body.child(options)
    }
    // the choices that printing and the export share

    fn orientation(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        // rustyfiles' segmented choice
        let landscape = self.prefs.landscape;
        let seg = |id: &'static str, icon: L, text: &str, on: bool, value: bool, cx: &mut Context<Self>| {
            h_flex()
                .id(id)
                .flex_1()
                .h(px(28.))
                .gap_2()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .text_sm()
                .cursor_pointer()
                .when(on, |d| d.bg(p.card_bg).shadow_sm().font_weight(FontWeight::MEDIUM))
                .when(!on, |d| d.text_color(p.text_secondary).hover(|s| s.bg(p.hover)))
                .role(Role::RadioButton)
                .aria_label(text.to_string())
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .child(Icon::new(icon).size(px(14.)))
                .child(text.to_string())
                .on_press(cx, move |this, _, cx| this.update_prefs(cx, |p| p.landscape = value))
        };
        v_flex().child(label(p, t!("Orientation"))).child(
            h_flex()
                .id("pr-orientation")
                .role(Role::RadioGroup)
                .aria_label(t!("Orientation"))
                .p(px(2.))
                .gap(px(2.))
                .rounded(theme::RADIUS_SM)
                .bg(p.content_bg)
                .border_1()
                .border_color(p.border)
                .child(seg("pr-portrait", L::RectangleVertical, t!("Portrait"), !landscape, false, cx))
                .child(seg("pr-landscape", L::RectangleHorizontal, t!("Landscape"), landscape, true, cx)),
        )
    }

    fn paper_size(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let paper = self.paper();
        let field = select_field(p, "pr-paper", None, paper.name.clone(), true);
        let name = paper.name.clone();
        v_flex().child(label(p, t!("Paper size"))).child(
            combo(field, t!("Paper size"), &name, true, cx, move |this, window, cx| {
                let opts = this.papers().into_iter().map(|pp| (pp.id, pp.name, true)).collect();
                let items = this.choices(opts, &paper.id, |this, v, cx| this.update_prefs(cx, |p| p.paper = v), cx);
                this.open_list("paper", items, window, cx);
            })
            .child(anchor(&self.anchors, "paper")),
        )
    }

    fn scale(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let (fit, scale) = (self.prefs.fit_width, self.prefs.scale);
        let step = 10;
        v_flex()
            .gap_2()
            .child(label(p, t!("Scale")).mb_0())
            .child(
                h_flex()
                    .id("pr-fit")
                    .role(Role::RadioButton)
                    .aria_label(t!("Fit to page width"))
                    .aria_toggled(if fit { Toggled::True } else { Toggled::False })
                    .gap_2()
                    .items_center()
                    .text_sm()
                    .cursor_pointer()
                    .child(radio(p, "pr-fit-radio", fit))
                    .child(t!("Fit to page width"))
                    .on_press(cx, |this, _, cx| this.update_prefs(cx, |p| p.fit_width = true)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .text_sm()
                    .child(
                        h_flex()
                            .id("pr-scale")
                            .role(Role::RadioButton)
                            .aria_label(t!("Scale"))
                            .aria_toggled(if fit { Toggled::False } else { Toggled::True })
                            .gap_2()
                            .items_center()
                            .cursor_pointer()
                            .child(radio(p, "pr-scale-radio", !fit))
                            .child(t!("Scale"))
                            .on_press(cx, |this, _, cx| this.update_prefs(cx, |p| p.fit_width = false)),
                    )
                    .child(div().flex_1())
                    .child(small_button(p, "pr-scale-minus", L::Minus, scale > layout::SCALE_MIN).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.update_prefs(cx, |p| {
                                p.fit_width = false;
                                p.scale = p.scale.saturating_sub(step).max(layout::SCALE_MIN);
                            })
                        },
                    )))
                    .child(
                        spin(
                            "pr-scale-value",
                            t!("Scale"),
                            (scale, layout::SCALE_MIN, layout::SCALE_MAX, step),
                            format!("{scale}%"),
                            cx,
                            |this, v, cx| {
                                this.update_prefs(cx, |p| {
                                    p.fit_width = false;
                                    p.scale = v;
                                })
                            },
                        )
                        .min_w(px(56.))
                        .when(fit, |d| d.text_color(p.text_tertiary)),
                    )
                    .child(small_button(p, "pr-scale-plus", L::Plus, scale < layout::SCALE_MAX).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.update_prefs(cx, |p| {
                                p.fit_width = false;
                                p.scale = (p.scale + step).min(layout::SCALE_MAX);
                            })
                        },
                    ))),
            )
    }

    fn margins(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let margins = self.prefs.margins;
        let field = select_field(p, "pr-margins", None, Self::margins_label(margins).to_string(), true);
        let mut margins_col = v_flex().child(label(p, t!("Margins"))).child(
            combo(field, t!("Margins"), Self::margins_label(margins), true, cx, move |this, window, cx| {
                let opts = [Margins::Default, Margins::None, Margins::Minimum, Margins::Custom]
                    .into_iter()
                    .map(|m| (m, Self::margins_label(m).to_string(), true))
                    .collect();
                let items = this.choices(opts, &margins, |this, v, cx| this.update_prefs(cx, |p| p.margins = v), cx);
                this.open_list("margins", items, window, cx);
            })
            .child(anchor(&self.anchors, "margins")),
        );
        if margins == Margins::Custom {
            // top, right, bottom, left as the settings keep them; shown top/bottom, left/right
            let field = |i: usize, name: &str| {
                let name = format!("{name} (mm)");
                v_flex().flex_1().gap_1().child(div().text_xs().text_color(p.text_secondary).child(name.clone())).child(boxed(
                    p,
                    &self.margin_inputs[i],
                    name.into(),
                    false,
                ))
            };
            margins_col = margins_col.child(
                v_flex()
                    .mt_2()
                    .gap_2()
                    .child(h_flex().gap_2().child(field(0, t!("Top"))).child(field(2, t!("Bottom"))))
                    .child(h_flex().gap_2().child(field(3, t!("Left"))).child(field(1, t!("Right")))),
            );
        }
        margins_col
    }

    // ------------------------------------------------------------ the export's dialog

    fn render_export(&mut self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let (headers, numbers, of_text) = (self.prefs.headers, self.prefs.line_numbers, !self.shows_preview());
        let options = v_flex()
            .child(label(p, t!("Options")).mb_1())
            .child(
                check_box(p, "ex-headers", headers, true, t!("Headers and footers"))
                    .on_press(cx, |this, _, cx| this.update_prefs(cx, |p| p.headers = !p.headers)),
            )
            // (they belong to the text)
            .child(check_box(p, "ex-numbers", numbers, of_text, t!("Line numbers")).on_press(cx, move |this, _, cx| {
                if of_text {
                    this.update_prefs(cx, |p| p.line_numbers = !p.line_numbers)
                }
            }));
        let body = v_flex()
            .gap_4()
            .px_6()
            .pb_5()
            .child(self.paper_size(p, cx))
            .child(self.orientation(p, cx))
            .child(self.margins(p, cx))
            .child(self.scale(p, cx))
            .child(options);
        let ready = !self.prefs.printer.is_empty();
        v_flex()
            .min_h_0()
            .child(div().px_6().pt_6().pb_4().text_lg().font_weight(FontWeight::SEMIBOLD).child(t!("Export as PDF")))
            .child(div().id("ex-options").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.options_scroll).child(body))
            .child(
                h_flex()
                    .px_6()
                    .py_4()
                    .gap_2()
                    .justify_end()
                    .bg(p.hover)
                    .border_t_1()
                    .border_color(p.divider)
                    .child(button(p, "ex-ok", t!("OK"), true, ready).on_press(cx, |this, window, cx| this.confirm(window, cx)))
                    .child(button(p, "ex-cancel", t!("Cancel"), false, true).on_press(cx, |this, window, cx| close(&this.ws, window, cx))),
            )
            .into_any_element()
    }
}
