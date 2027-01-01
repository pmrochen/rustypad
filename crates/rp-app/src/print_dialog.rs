//! The print dialog (File › Print…, Ctrl+P), laid out like Firefox's: the preview of the sheets on
//! the left with buttons to page through them, the choices on the right (printer, copies,
//! orientation, pages, colour; "More settings": paper, scale, pages per sheet, margins, two-sided
//! printing, header and footer, line numbers, the selection only), Windows' own print dialog a
//! link away (on Windows). It is drawn in the window over the dimmed editor (`controls::modal`). On Linux
//! the destinations are the CUPS printers and "Save to PDF" (as Firefox's), which asks for the file with the app's own save prompt.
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
use std::sync::atomic::{AtomicBool, Ordering};

use futures::channel::oneshot;
use gpui_kit::assets::IconName as L;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::notification::NotificationType;
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rp_core::print::{self as layout, Duplex, Margins, Measure, PageSet, Paper, PrintPrefs, Setup, Source};
use rp_win::print::{Capabilities, Job, Printer};

use crate::controls::{Act as _, Look as _, around, dialog_card, dialog_size, modal, switch_track, tick_box};
use crate::ctx_menu::{self, ContextMenu, Item};
use crate::document::Document;
use crate::i18n::{row, rtl};
use crate::print_pages::{self, Names, Type, measure, page_label};
use crate::print_preview::{self, Built, Content, Measured};
use crate::t;
use crate::tasks::{self, Progress};
use crate::theme::{self, Palette};
use crate::workspace::{OnPress as _, Workspace, a11y_listener, notice};

/// The choices beside the pages: as wide as this, narrower where the pages would get less than `PAGES_W`.
const PANEL_W: f32 = 340.;
const PANEL_MIN_W: f32 = 280.;
const PAGES_W: f32 = 300.;
/// The export's dialog: as wide as the app's questions.
const EXPORT_W: f32 = 440.;
/// The page buttons' bar under the preview.
const NAV_H: f32 = 56.;
/// A longer text is laid out in the background.
const LATER: usize = 256 * 1024;
/// The widest margin that can be typed, in mm.
const WIDEST_MARGIN: f32 = 100.;

/// Pages that somebody waits for: once it is dropped, the work on them stops.
struct Wanted(Arc<AtomicBool>);

impl Drop for Wanted {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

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
    names: Names,
    /// The fonts of the pages.
    typ: Type,
    tab_size: usize,
    measure: Measure,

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
    /// Which of their boxes have no margin in them.
    bad_margins: [bool; 4],
    /// The margins leave room for the text.
    room: bool,

    layout: layout::Layout,
    setup: Setup,
    selected: Result<Vec<usize>, String>,
    sheets: Vec<Vec<usize>>,
    sheet_ix: usize,
    scroll_acc: f32,
    /// The background task asking the printer what it can do (a newer one replaces it).
    caps_task: Option<Task<()>>,
    /// Another printer was chosen, and what it can do is not known yet: the choices may still be the one's before.
    asking_printer: bool,
    margins_task: Option<Task<()>>,
    /// The preview being made ready, and its pages being laid out (a newer one replaces it).
    build_task: Option<Task<()>>,
    pages_task: Option<Task<()>>,
    wanted: Option<Wanted>,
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
        // (the app's own writer: there is no printer to ask)
        dialog.prefs.printer = rp_win::print::SAVE_TO_PDF.into();
        dialog.set_caps(rp_win::print::capabilities(rp_win::print::SAVE_TO_PDF), cx);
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
        let typ = Type::new(&s, cx.text_system());
        let measure = measure(cx.text_system().clone(), &typ.faces);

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
                if !matches!(ev, InputEvent::Change) {
                    return;
                }
                let typed = input.read(cx).value().trim().replace(',', ".").parse::<f32>();
                let margin = typed.ok().filter(|v| (0. ..=WIDEST_MARGIN).contains(v));
                this.bad_margins[i] = margin.is_none();
                if let Some(v) = margin {
                    this.prefs.custom_margins_mm[i] = v;
                    this.relayout(cx);
                }
                cx.notify();
            }));
        }
        let mut this = Self {
            ws,
            focus: cx.focus_handle(),
            export,
            exporting: false,
            text,
            selection,
            cursor,
            names: Names::new(title, path.unwrap_or_default()),
            typ,
            tab_size: tab_size as usize,
            measure,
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
            bad_margins: [false; 4],
            room: true,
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
            asking_printer: false,
            margins_task: None,
            build_task: None,
            pages_task: None,
            wanted: None,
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

    fn set_printer(&mut self, name: String, cx: &mut Context<Self>) {
        if name == self.prefs.printer {
            return;
        }
        self.prefs.printer = name.clone();
        self.copies = self.copies.min(self.max_copies());
        self.asking_printer = true;
        self.caps_task = Some(cx.spawn(async move |this, cx| {
            let caps = cx.background_spawn(async move { rp_win::print::capabilities(&name) }).await;
            let _ = this.update(cx, |this, cx| this.set_caps(caps, cx));
        }));
        cx.notify();
    }

    fn set_caps(&mut self, caps: Option<Capabilities>, cx: &mut Context<Self>) {
        self.asking_printer = false;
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
        print_pages::paper(&self.papers(), self.prefs.paper)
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
        let paper = self.paper();
        self.setup = self.typ.setup(&self.prefs, &paper, self.min_margins, self.tab_size);
        self.room = layout::has_room(&self.setup);
        // (the export's dialog shows no pages: they are made once its choices are final)
        if self.export {
            cx.notify();
            return;
        }
        self.pages_task = None;
        self.wanted = None;
        if self.shows_preview() {
            self.lay_out_preview(cx);
        }
        // (looked at again: there may turn out to be no preview to show)
        if !self.shows_preview() {
            let (range, first_line, cursor) = self.source_range();
            // (for the export's pages nobody waits: the user types on)
            if self.exporting || range.len() > LATER {
                self.layout.pages.clear();
                let (text, setup, faces, ts) = (self.text.clone(), self.setup.clone(), self.typ.faces.clone(), cx.text_system().clone());
                self.lay_out_later(
                    move |stop| {
                        layout::layout_until(Source { text: &text[range], first_line, cursor }, &setup, &mut measure(ts, &faces), stop)
                    },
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
        let (setup, faces, ts) = (self.setup.clone(), self.typ.faces.clone(), cx.text_system().clone());
        let work =
            move |_: &dyn Fn() -> bool| layout::rich::layout(&built.doc, built.cursor.unwrap_or(0), &setup, &mut Measured::new(ts, &faces));
        if !content.large() {
            self.layout = work(&|| false);
            return;
        }
        self.layout.pages.clear();
        self.lay_out_later(work, cx);
    }

    /// Lays the pages out in the background, until other ones are wanted.
    fn lay_out_later(&mut self, work: impl FnOnce(&dyn Fn() -> bool) -> layout::Layout + Send + 'static, cx: &mut Context<Self>) {
        let stop = Arc::new(AtomicBool::new(false));
        self.wanted = Some(Wanted(stop.clone()));
        self.pages_task = Some(cx.spawn(async move |this, cx| {
            let started = std::time::Instant::now();
            let laid = cx.background_spawn(async move { work(&|| stop.load(Ordering::Relaxed)) }).await;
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
        layout::sheet(&self.layout, &self.setup, &on, &self.names.furniture(), &mut self.measure)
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
            title: self.names.title.clone(),
            paper: self.paper().id,
            landscape: self.prefs.landscape,
            copies: self.copies.max(1),
            color: self.prefs.color,
            duplex: self.prefs.duplex,
            fonts: self.typ.faces.clone(),
            sheet_mm: self.setup.sheet_mm,
            devmode,
            output: None,
        }
    }

    fn can_print(&self) -> bool {
        self.can_export() && !self.sheets.is_empty() && !self.busy() && !self.asking_printer
    }

    fn can_export(&self) -> bool {
        !self.prefs.printer.is_empty() && self.margins_problem().is_none()
    }

    /// What is wrong with the margins typed.
    fn margins_problem(&self) -> Option<&'static str> {
        if self.prefs.margins != Margins::Custom {
            None
        } else if self.bad_margins.contains(&true) {
            Some(t!("Margins must be between 0 and 100 mm."))
        } else {
            (!self.room).then(|| t!("The margins leave no room for the text."))
        }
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
        if !self.can_export() {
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
        crate::export::ask_file(&self.names.title, Some(std::path::Path::new(&self.names.path)), ext, cx)
    }

    /// Prints the selected sheets in the background. It takes the pages: the dialog is closing.
    fn start(&mut self, job: Job, progress: Progress, cx: &mut Context<Self>) -> Task<anyhow::Result<bool>> {
        let (pages, sheets) = (std::mem::replace(&mut self.layout, no_pages()), std::mem::take(&mut self.sheets));
        let (setup, faces, ts) = (self.setup.clone(), self.typ.faces.clone(), cx.text_system().clone());
        let names = self.names.clone();
        cx.background_spawn(async move {
            let started = std::time::Instant::now();
            let sheets = print_pages::draw(&pages, &sheets, &setup, &names, &mut measure(ts, &faces), &|| progress.cancelled());
            if progress.cancelled() {
                return Ok(false);
            }
            log::info!("print: {} sheets placed in {:?}", sheets.len(), started.elapsed());
            // (counted from the first page on: before it, Microsoft Print to PDF only takes them in)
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
        let progress = begin(crate::i18n::tf("Printing {file}", &[("file", &self.names.title)]), cx);
        let printing = self.start(job, progress, cx);
        let prefs = self.prefs.clone();
        crate::settings::update_quiet(cx, |s| s.print = prefs);
        let handle = window.window_handle();
        // the job runs on after the dialog has gone (a long document, a slow printer)
        cx.spawn(async move |_, cx| {
            if let Err(e) = printing.await {
                let msg = crate::i18n::tf("Couldn't print: {error}", &[("error", &crate::formats::problem(&e))]);
                log::warn!("{msg} ({e:#})");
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
        let Some(owner) = theme::native_hwnd(window) else { return };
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

    /// A field and its name. A press (or a screen reader's Expand) opens the list of what `offered` gives: each value
    /// with its label, and whether it can be chosen now. The one of `now` is ticked, and `set` gets the one chosen.
    fn choice<T: Clone + PartialEq + 'static>(
        &self,
        p: &Palette,
        field: ListField,
        now: fn(&Self) -> T,
        offered: impl Fn(&Self) -> Vec<(T, String, bool)> + 'static,
        set: fn(&mut Self, T, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> Div {
        let id = field.id;
        let open = Rc::new(move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let (me, now) = (cx.entity().downgrade(), now(this));
            let rows: Vec<_> = offered(this)
                .into_iter()
                .map(|(value, label, enabled)| {
                    let (checked, me) = (value == now, me.clone());
                    let choose = move |_: &mut Window, cx: &mut App| {
                        let _ = me.update(cx, |this, cx| set(this, value.clone(), cx));
                    };
                    Item::Action { label: label.into(), icon: None, checked, enabled, hint: None, note: None, run: Rc::new(choose) }
                })
                .collect();
            if !rows.is_empty() {
                this.open_list(id, rows, window, cx);
            }
        });
        let expand = open.clone();
        let el = field
            .draw(p)
            .on_a11y_action(AccessibleAction::Expand, a11y_listener(cx, move |this, window, cx| expand(this, window, cx)))
            .on_press(cx, move |this, window, cx| open(this, window, cx))
            .child(anchor(&self.anchors, id));
        v_flex().child(label(p, field.name)).child(el)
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

fn fmt_mm(v: f32) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

// ---------------------------------------------------------------- controls

/// Remembers where an element is (a list drops from under its field).
fn anchor(anchors: &Rc<RefCell<HashMap<&'static str, Bounds<Pixels>>>>, id: &'static str) -> impl IntoElement {
    let anchors = anchors.clone();
    canvas(move |b, _, _| anchors.borrow_mut().insert(id, b), |_, _, _, _| {}).absolute().size_full()
}

fn label(p: &Palette, text: &str) -> Div {
    words().text_color(p.text).text_sm().mb(px(6.)).child(text.to_string())
}

/// Text that starts at the side where the language does.
fn words() -> Div {
    if rtl() { div().text_right() } else { div() }
}

/// A field that opens a list, under its name.
struct ListField {
    id: &'static str,
    /// Before the value.
    icon: Option<L>,
    name: &'static str,
    /// The value chosen, as it is shown.
    shown: String,
    /// It has values to choose from; otherwise it is gray.
    enabled: bool,
}

impl ListField {
    fn new(id: &'static str, name: &'static str, shown: impl Into<String>) -> Self {
        Self { id, icon: None, name, shown: shown.into(), enabled: true }
    }

    /// The field as it is drawn, for screen readers a combo box.
    fn draw(&self, p: &Palette) -> Stateful<Div> {
        let sign = |icon: L, side: f32| Icon::new(icon).text_color(p.text_secondary).size(px(side));
        let el = row()
            .id(self.id)
            .role(Role::ComboBox)
            .aria_label(self.name)
            .aria_value(self.shown.clone())
            .aria_expanded(false)
            .grayed(!self.enabled)
            .framed(p)
            .relative()
            .items_center()
            .gap_2()
            .px_3()
            .h(px(32.))
            .w_full()
            .text_sm()
            .children(self.icon.map(|icon| sign(icon, 16.)))
            .child(words().flex_1().one_line().child(self.shown.clone()))
            .child(sign(L::ChevronDown, 14.));
        if self.enabled { el.cursor_pointer().hover(|look| look.bg(p.pressed)) } else { el.text_color(p.text_tertiary) }
    }
}

/// A number between a − and a + button. For screen readers it is one spin button, and the two signs are nothing.
struct Spin {
    id: &'static str,
    name: &'static str,
    value: u16,
    range: (u16, u16),
    step: u16,
    /// What follows the number.
    unit: &'static str,
    width: f32,
    /// The number means nothing now: it is gray, until it is changed.
    unused: bool,
}

impl Spin {
    fn draw(self, p: &Palette, cx: &mut Context<PrintDialog>, set: fn(&mut PrintDialog, u16, &mut Context<PrintDialog>)) -> Div {
        let (value, range) = (u32::from(self.value), (u32::from(self.range.0), u32::from(self.range.1)));
        let (down, up) = around(value, range, u32::from(self.step));
        let me = cx.entity().downgrade();
        let to = move |v: u32, _: &mut Window, cx: &mut App| {
            let _ = me.update(cx, |this, cx| set(this, v as u16, cx));
        };
        let sign = |slot: usize, icon: L, v: u32| {
            let el = div().id((self.id, slot)).centred().framed(p).size(px(32.)).child(Icon::new(icon).size(px(14.)));
            if v == value {
                return el.opacity(0.4);
            }
            let to = to.clone();
            el.cursor_pointer().hover(|look| look.bg(p.pressed)).on_click(move |_, window, cx| to(v, window, cx))
        };
        let words = format!("{value}{}", self.unit);
        let number = div()
            .id(self.id)
            .aria_label(self.name)
            .spins(value, range, u32::from(self.step), words.clone(), to.clone())
            .min_w(px(self.width))
            .text_center()
            .when(self.unused, |d| d.text_color(p.text_tertiary))
            .child(words);
        row().items_center().gap_2().text_sm().child(sign(1, L::Minus, down)).child(number).child(sign(2, L::Plus, up))
    }
}

/// A check box; one that means nothing now is dimmed and keeps its state.
fn check_box(p: &Palette, id: &'static str, on: bool, enabled: bool, text: &str) -> Stateful<Div> {
    let el = row().id(id).role(Role::CheckBox).aria_label(text.to_string()).switched(on).grayed(!enabled);
    let el = if enabled { el.cursor_pointer() } else { el.opacity(0.4) };
    el.items_center().gap_2().py(px(5.)).text_sm().child(tick_box(p, on, p.text_secondary)).child(text.to_string())
}

/// One of the choices that shut each other out, a ring that is filled for the chosen one.
fn radio(p: &Palette, id: &'static str, on: bool, text: &str) -> Stateful<Div> {
    let ring = div().id("ring").centred().flex_shrink_0().size(px(18.)).rounded_full().border_1();
    let ring = if on {
        ring.border_color(p.accent).bg(p.accent).child(div().size(px(8.)).rounded_full().bg(p.accent_text))
    } else {
        ring.border_color(p.text_secondary).hover(|look| look.bg(p.hover))
    };
    let el = row().id(id).role(Role::RadioButton).aria_label(text.to_string()).switched(on);
    el.items_center().gap_2().text_sm().cursor_pointer().child(ring).child(text.to_string())
}

/// A button at the dialog's foot, `main` the one in the accent colour.
fn button(p: &Palette, id: &'static str, text: &str, main: bool, enabled: bool) -> Stateful<Div> {
    let el = div().id(id).role(Role::Button).aria_label(text.to_string()).grayed(!enabled).centred();
    let el = if main { el.rounded(theme::RADIUS_SM).bg(p.accent).text_color(p.accent_text) } else { el.framed(p) };
    let el = el.h(px(32.)).min_w(px(96.)).px_4().text_sm().child(text.to_string());
    if !enabled {
        return el.opacity(0.5);
    }
    el.cursor_pointer().hover(|look| look.opacity(0.9)).active(|look| look.opacity(0.8))
}

/// What is wrong with a box, under it.
fn problem(p: &Palette, id: &'static str, text: impl Into<SharedString>) -> Stateful<Div> {
    let text = text.into();
    words().id(id).announced(text.clone()).text_color(p.danger).text_xs().mt_1().child(text)
}

/// A text box in a field's frame, red while what is in it is `bad`.
fn boxed(p: &Palette, input: &Entity<InputState>, name: SharedString, bad: bool) -> Div {
    let input = Input::new(input).appearance(false).aria_label(name).text_sm();
    let el = row().framed(p).bg(p.content_bg).items_center().px_2().h(px(32.)).child(input);
    if bad { el.border_color(p.danger) } else { el }
}

impl Focusable for PrintDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PrintDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_window(window, cx);
        let size = dialog_size(window);
        let export = self.export;
        let card = dialog_card("print-card", &p, p.card_bg).flex().flex_col();
        let card = if export {
            card.w(px(EXPORT_W)).max_w(relative(0.92)).max_h(size.height).child(self.render_export(&p, cx))
        } else {
            let (pages, options) = (self.render_preview(&p, cx), self.render_options(&p, window, cx));
            card.w(size.width).h(size.height).child(row().flex_1().min_h_0().child(pages).child(options))
        };
        let keys = cx.listener(Self::on_key);
        let name = if export { t!("Export as PDF") } else { t!("Print") };
        modal("print-layer", name, "PrintDialog", &self.focus, card, keys, cx)
    }
}

/// A colour of the paper.
fn ink(c: layout::Color) -> Rgba {
    rgb((c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32)
}

impl PrintDialog {
    /// Enter prints, or exports, and Escape closes. The keys of a list go through the pages shown, unless a text box
    /// has the keyboard.
    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let in_box = window.focused(cx).is_some_and(|focused| focused != self.focus);
        let here = self.sheet_ix as isize;
        // (as the arrows on the page buttons)
        let (back, on) = if rtl() { ("right", "left") } else { ("left", "right") };
        match ev.keystroke.key.as_str() {
            "enter" if !ev.is_held && self.export => self.confirm(window, cx),
            "enter" if !ev.is_held => self.print(None, window, cx),
            "escape" => close(&self.ws, window, cx),
            key if !in_box && (key == back || key == "pageup") => return self.step_sheet(here - 1, cx),
            key if !in_box && (key == on || key == "pagedown") => return self.step_sheet(here + 1, cx),
            "home" if !in_box => return self.step_sheet(0, cx),
            "end" if !in_box => return self.step_sheet(isize::MAX, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// One thing on the sheet, `scale` pixels to a millimetre. `None` for what is not seen (a link's area).
    fn draw(&mut self, item: layout::Item, scale: f32) -> Option<AnyElement> {
        let color = self.prefs.color;
        let at = |r: &layout::Rect| div().absolute().left(px(r.x * scale)).top(px(r.y * scale)).w(px(r.w * scale)).h(px(r.h * scale));
        Some(match item {
            layout::Item::Text(t) => {
                let face = &self.typ.faces[t.font];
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
            layout::Item::Link { .. } | layout::Item::Place { .. } | layout::Item::Heading { .. } => return None,
        })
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
            sheet = sheet.children(items.into_iter().filter_map(|i| self.draw(i, scale)));
        }
        let busy = self.busy();
        let error = self.selected.as_ref().err().filter(|_| !busy).cloned();
        let count = self.sheets.len();
        let ix = self.sheet_ix;
        let page_text: SharedString =
            crate::i18n::tf("{page} of {count}", &[("page", &(ix + 1).min(count).to_string()), ("count", &count.to_string())]).into();
        // in a small window there is no room for all the buttons
        let width = f32::from(area.size.width);
        let (wide, tight) = (width >= 288., width < 210.);
        let [first, previous, next, last] = if rtl() {
            [L::ChevronsRight, L::ChevronRight, L::ChevronLeft, L::ChevronsLeft]
        } else {
            [L::ChevronsLeft, L::ChevronLeft, L::ChevronRight, L::ChevronsRight]
        };
        // (numbers around a word of Arabic or Hebrew: without the marks they change places)
        let page_shown: SharedString = if rtl() { format!("\u{200f}{page_text}\u{200f}").into() } else { page_text.clone() };
        let turn = |id: &'static str, icon: L, name: &'static str, enabled: bool, to: isize, cx: &mut Context<Self>| {
            let el = div().id(id).role(Role::Button).aria_label(name).grayed(!enabled).centred();
            let el = el.w(px(if tight { 32. } else { 40. })).h_full().child(Icon::new(icon).size(px(16.)));
            if enabled {
                el.cursor_pointer().hover(|look| look.bg(p.hover)).on_press(cx, move |this, _, cx| this.step_sheet(to, cx))
            } else {
                el.text_color(p.text_tertiary)
            }
        };
        let nav = row()
            .framed(p)
            .bg(p.card_bg)
            .shadow_sm()
            .overflow_hidden()
            .h(px(36.))
            .text_sm()
            .when(wide, |d| d.child(turn("pv-first", first, t!("First page"), ix > 0, 0, cx)))
            .child(turn("pv-prev", previous, t!("Previous page"), ix > 0, ix as isize - 1, cx))
            .child(
                // (heard when it changes: paging with the keys or the buttons)
                div()
                    .id("pv-page")
                    .announced(page_text)
                    .centred()
                    .h_full()
                    .whitespace_nowrap()
                    .map(|d| if tight { d.px_1() } else { d.min_w(px(96.)).px_3() })
                    .border_color(p.border)
                    .border_l_1()
                    .border_r_1()
                    .child(page_shown),
            )
            .child(turn("pv-next", next, t!("Next page"), ix + 1 < count, ix as isize + 1, cx))
            .when(wide, |d| d.child(turn("pv-last", last, t!("Last page"), ix + 1 < count, isize::MAX, cx)));
        let bounds = self.preview.clone();
        // the preview's grey desk: a shade darker than the card, as Firefox's
        let desk = if p.dark { hsla(0., 0., 0.12, 1.) } else { hsla(0., 0., 0.86, 1.) };
        let (rtl, inner) = (rtl(), theme::RADIUS - px(1.));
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
                        div().id("pv-busy").announced(text).text_sm().text_color(p.text_secondary).child(text).into_any_element()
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
            .child(row().h(px(NAV_H)).flex_shrink_0().items_center().justify_center().when(count > 0, |d| d.child(nav)))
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
        let header = row()
            .gap_2()
            .px_5()
            .pt_5()
            .pb_3()
            .items_center()
            .child(words().flex_1().text_xl().font_weight(FontWeight::SEMIBOLD).child(t!("Print")))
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
        let printers = self.printers.as_deref();
        let field = ListField {
            icon: Some(L::Printer),
            enabled: printers.is_some_and(|all| !all.is_empty()),
            ..ListField::new(
                "pr-printer",
                t!("Destination"),
                match (printers, self.prefs.printer.as_str()) {
                    (None, _) => t!("Looking for printers…").to_string(),
                    (_, "") => t!("No printers").to_string(),
                    (_, chosen) => Self::printer_name(chosen),
                },
            )
        };
        let offered = |this: &Self| {
            let named = |printer: &rp_win::print::Printer| {
                let name = Self::printer_name(&printer.name);
                if printer.default { crate::i18n::tf("{name} (default)", &[("name", &name)]) } else { name }
            };
            this.printers.iter().flatten().map(|printer| (printer.name.clone(), named(printer), true)).collect()
        };
        body =
            body.child(self.choice(p, field, |this| this.prefs.printer.clone(), offered, |this, name, cx| this.set_printer(name, cx), cx));

        // Print the preview: only for a document that has one, off and grayed out when it cannot be shown
        if self.content.is_some() {
            let on = self.shows_preview();
            let problem = self.built.as_ref().and_then(|b| b.as_ref().err()).cloned();
            let (enabled, name) = (problem.is_none(), t!("Print the preview"));
            let cut = matches!(&self.built, Some(Ok(built)) if built.cut && on);
            let about = problem.unwrap_or_else(|| match cut {
                true => crate::preview::only_first(),
                false => t!("Print what the preview shows instead of the text.").to_string(),
            });
            let texts = v_flex().min_w_0().flex_1().text_sm().child(words().child(name)).child(words().quiet(p).child(about.clone()));
            let track = switch_track(p, on, true);
            let line = row()
                .id("pr-preview")
                .role(Role::Switch)
                .aria_label(name)
                .aria_description(about)
                .switched(on)
                .grayed(!enabled)
                .items_center()
                .gap_3()
                .child(texts)
                .child(if enabled { track } else { track.opacity(0.4) })
                .on_press(cx, move |this, _, cx| {
                    if enabled {
                        this.set_print_preview(!on, cx)
                    }
                });
            body = body.child(if enabled { line.cursor_pointer() } else { line });
        }

        // Copies
        let copies = Spin {
            id: "pr-copies",
            name: t!("Copies"),
            value: self.copies,
            range: (1, self.max_copies()),
            step: 1,
            unit: "",
            width: 48.,
            unused: false,
        };
        let copies = copies.draw(p, cx, |this, copies, cx| {
            this.copies = copies;
            cx.notify();
        });
        body = body.child(v_flex().child(label(p, t!("Copies"))).child(copies)).child(self.orientation(p, cx));

        // Pages
        let of_pages = |this: &Self| {
            let sets = [PageSet::All, PageSet::Odd, PageSet::Even, PageSet::Current, PageSet::Custom];
            let can = |set| set != PageSet::Current || this.has_current_page();
            sets.map(|set| (set, Self::page_set_label(set).to_string(), can(set))).into()
        };
        let choose = |this: &mut Self, set: PageSet, cx: &mut Context<Self>| {
            this.pages = set;
            // (the box for them gets the keyboard)
            this.focus_pages = set == PageSet::Custom;
            this.select_pages(cx);
            cx.notify();
        };
        let field = ListField::new("pr-pages", t!("Pages"), Self::page_set_label(self.pages));
        let mut pages = self.choice(p, field, |this| this.pages, of_pages, choose, cx);
        if self.pages == PageSet::Custom {
            if std::mem::take(&mut self.focus_pages) {
                self.pages_input.read(cx).focus_handle(cx).focus(window, cx);
            }
            // (an empty box is not wrong yet)
            let wrong = !self.busy() && self.selected.as_ref().is_err_and(|typed| !typed.is_empty());
            pages = pages.child(div().mt_2().child(boxed(p, &self.pages_input, t!("Pages").into(), wrong)));
            if wrong {
                let last = self.layout.pages.len().to_string();
                pages =
                    pages.child(problem(p, "pr-pages-error", crate::i18n::tf("Pages must be between 1 and {count}.", &[("count", &last)])));
            }
        }
        body = body.child(pages);

        // Colour
        let colors = |this: &Self| {
            let in_color = this.caps.as_ref().is_none_or(|printer| printer.color);
            vec![(true, t!("Color").to_string(), in_color), (false, t!("Black and white").to_string(), true)]
        };
        let field = ListField::new("pr-color", t!("Color mode"), if self.prefs.color { t!("Color") } else { t!("Black and white") });
        let set = |this: &mut Self, color, cx: &mut Context<Self>| this.update_prefs(cx, |p| p.color = color);
        body = body.child(self.choice(p, field, |this| this.prefs.color, colors, set, cx));

        // More settings / Fewer settings
        let more = self.more;
        let more_text = if more { t!("Fewer settings") } else { t!("More settings") };
        body = body.child(
            row()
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
                .child(words().flex_1().child(more_text))
                .child(Icon::new(if more { L::ChevronUp } else { L::ChevronDown }).size(px(16.)).text_color(p.text_secondary))
                .on_press(cx, |this, _, cx| this.show_more(!this.more, cx)),
        );

        if more {
            body = self.more_settings(body, p, cx);
        }

        // the link to Windows' own dialog
        if cfg!(windows) {
            body = body.child(
                row()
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
                    .child(words().flex_1().child(t!("Print using the system dialog…")))
                    .child(Icon::new(L::SquareArrowOutUpRight).size(px(14.)))
                    .on_press(cx, |this, window, cx| this.system_dialog(window, cx)),
            );
        }

        // the footer: the dialog's buttons, the main one first
        let can_print = self.can_print();
        let (rtl, inner) = (rtl(), theme::RADIUS - px(1.));
        let footer = row()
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
            .w((dialog_size(window).width - px(PAGES_W)).clamp(px(PANEL_MIN_W), px(PANEL_W)))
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
        let field = ListField::new("pr-per-sheet", t!("Pages per sheet"), self.prefs.per_sheet.to_string());
        let numbers = |_: &Self| layout::PAGES_PER_SHEET.iter().map(|&n| (n, n.to_string(), true)).collect();
        let set = |this: &mut Self, n, cx: &mut Context<Self>| {
            this.sheet_ix = 0;
            this.update_prefs(cx, |p| p.per_sheet = n);
        };
        body = body.child(self.choice(p, field, |this| this.prefs.per_sheet, numbers, set, cx));

        body = body.child(self.margins(p, cx));

        // Two-sided printing
        if self.caps.as_ref().is_some_and(|c| c.duplex) {
            let field = ListField::new("pr-duplex", t!("Two-sided printing"), Self::duplex_label(self.prefs.duplex));
            let ways =
                |_: &Self| [Duplex::Off, Duplex::Long, Duplex::Short].map(|way| (way, Self::duplex_label(way).to_string(), true)).into();
            let set = |this: &mut Self, way, cx: &mut Context<Self>| this.update_prefs(cx, |p| p.duplex = way);
            body = body.child(self.choice(p, field, |this| this.prefs.duplex, ways, set, cx));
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

    /// Portrait or landscape: two buttons in one frame, the chosen one raised.
    fn orientation(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let title = t!("Orientation");
        let ways =
            [("pr-portrait", L::RectangleVertical, t!("Portrait"), false), ("pr-landscape", L::RectangleHorizontal, t!("Landscape"), true)];
        let ways = ways.map(|(id, icon, name, landscape)| {
            let on = self.prefs.landscape == landscape;
            let el = div()
                .id(id)
                .role(Role::RadioButton)
                .aria_label(name)
                .switched(on)
                .on_press(cx, move |this, _, cx| this.update_prefs(cx, |p| p.landscape = landscape))
                .centred()
                .gap_2()
                .flex_1()
                .h(px(28.))
                .rounded(px(4.))
                .cursor_pointer()
                .text_sm()
                .child(Icon::new(icon).size(px(14.)))
                .child(name);
            if on {
                el.font_weight(FontWeight::MEDIUM).shadow_sm().bg(p.card_bg)
            } else {
                el.text_color(p.text_secondary).hover(|look| look.bg(p.hover))
            }
        });
        let both = row().id("pr-orientation").role(Role::RadioGroup).aria_label(title);
        let both = both.framed(p).bg(p.content_bg).gap(px(2.)).p(px(2.)).children(ways);
        v_flex().child(label(p, title)).child(both)
    }

    fn paper_size(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let field = ListField::new("pr-paper", t!("Paper size"), self.paper().name);
        let papers = |this: &Self| this.papers().into_iter().map(|paper| (paper.id, paper.name, true)).collect();
        let set = |this: &mut Self, id, cx: &mut Context<Self>| this.update_prefs(cx, |p| p.paper = id);
        self.choice(p, field, |this| this.paper().id, papers, set, cx)
    }

    /// The scale: worked out from the page's width, or the one written.
    fn scale(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let fit = self.prefs.fit_width;
        let to_fit = radio(p, "pr-fit", fit, t!("Fit to page width"));
        let own = radio(p, "pr-scale", !fit, t!("Scale"));
        let percent = Spin {
            id: "pr-scale-value",
            name: t!("Scale"),
            value: self.prefs.scale,
            range: (layout::SCALE_MIN, layout::SCALE_MAX),
            step: 10,
            unit: "%",
            width: 56.,
            unused: fit,
        };
        // (changing the number means it)
        let percent = percent.draw(p, cx, |this, scale, cx| {
            this.update_prefs(cx, |p| {
                p.scale = scale;
                p.fit_width = false;
            })
        });
        let own = own.on_press(cx, |this, _, cx| this.update_prefs(cx, |p| p.fit_width = false));
        v_flex()
            .gap_2()
            .child(label(p, t!("Scale")).mb_0())
            .child(to_fit.on_press(cx, |this, _, cx| this.update_prefs(cx, |p| p.fit_width = true)))
            .child(row().items_center().justify_between().gap_2().child(own).child(percent))
    }

    fn margins(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let margins = self.prefs.margins;
        let field = ListField::new("pr-margins", t!("Margins"), Self::margins_label(margins));
        let all = |_: &Self| {
            let all = [Margins::Default, Margins::None, Margins::Minimum, Margins::Custom];
            all.map(|margins| (margins, Self::margins_label(margins).to_string(), true)).into()
        };
        let set = |this: &mut Self, margins, cx: &mut Context<Self>| this.update_prefs(cx, |p| p.margins = margins);
        let mut margins_col = self.choice(p, field, |this| this.prefs.margins, all, set, cx);
        if margins == Margins::Custom {
            let wrong = self.margins_problem();
            let no_room = wrong.is_some() && !self.bad_margins.contains(&true);
            // top, right, bottom, left as the settings keep them; shown top/bottom, left/right
            let field = |i: usize, name: &str| {
                let name = format!("{name} (mm)");
                let bad = no_room || self.bad_margins[i];
                let title = words().text_xs().text_color(p.text_secondary).child(name.clone());
                v_flex().flex_1().gap_1().child(title).child(boxed(p, &self.margin_inputs[i], name.into(), bad))
            };
            margins_col = margins_col.child(
                v_flex()
                    .mt_2()
                    .gap_2()
                    .child(row().gap_2().child(field(0, t!("Top"))).child(field(2, t!("Bottom"))))
                    // (left is on the left in every language)
                    .child(div().flex().gap_2().child(field(3, t!("Left"))).child(field(1, t!("Right"))))
                    .children(wrong.map(|words| problem(p, "pr-margins-error", words))),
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
        let ready = self.can_export();
        v_flex()
            .min_h_0()
            .child(words().px_6().pt_6().pb_4().text_lg().font_weight(FontWeight::SEMIBOLD).child(t!("Export as PDF")))
            .child(div().id("ex-options").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.options_scroll).child(body))
            .child(
                row()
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
