//! Printing's layout, shared by the print preview and the printer: the text is wrapped and cut
//! into pages here, once, and both draw the same list of positioned lines ([`Text`]), so the
//! preview shows exactly what comes out of the printer. A document's preview (rendered Markdown, a
//! CSV table, a JSON tree) is laid out by [`rich`] into the same pages, with rectangles, lines and
//! pictures beside the text ([`Item`]).
//!
//! Everything is in millimetres on the sheet of paper. Character widths come from the caller
//! ([`Measure`], in ems of the font, read from the UI's text system), so this module knows no
//! fonts. Several pages on one sheet ("Pages per sheet") are laid out as full pages and scaled
//! down into the sheet's cells; the margins, header and footer belong to each page.

use std::borrow::Cow;
use std::cell::RefCell;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub mod rich;

/// A sheet of paper. `id` is the Windows `DMPAPER_*` number (0 for a size of the printer's own).
#[derive(Debug, Clone, PartialEq)]
pub struct Paper {
    pub id: u16,
    pub name: String,
    pub width_mm: f32,
    pub height_mm: f32,
}

/// The common sizes, for when no printer gives its own list.
pub fn standard_papers() -> Vec<Paper> {
    let p = |id, name: &str, w, h| Paper { id, name: name.into(), width_mm: w, height_mm: h };
    vec![
        p(9, "A4", 210.0, 297.0),
        p(8, "A3", 297.0, 420.0),
        p(11, "A5", 148.0, 210.0),
        p(12, "B4 (JIS)", 257.0, 364.0),
        p(13, "B5 (JIS)", 182.0, 257.0),
        p(1, "Letter", 215.9, 279.4),
        p(5, "Legal", 215.9, 355.6),
        p(3, "Tabloid", 279.4, 431.8),
        p(7, "Executive", 184.15, 266.7),
        p(6, "Statement", 139.7, 215.9),
    ]
}

/// The paper most people of a region use: Letter in the Americas that use it, A4 elsewhere.
pub fn regional_paper(locale: &str) -> u16 {
    let region = locale.rsplit(['-', '_']).next().unwrap_or("").to_ascii_uppercase();
    if matches!(region.as_str(), "US" | "CA" | "MX" | "CL" | "CO" | "VE" | "PH" | "PR" | "GT" | "CR" | "PA" | "DO" | "SV" | "NI") {
        1
    } else {
        9
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Margins {
    /// Notepad's: 1 inch above and below, ¾ inch at the sides.
    #[default]
    Default,
    None,
    /// As close to the edge as the printer can print.
    Minimum,
    Custom,
}

/// Notepad's margins (top, right, bottom, left).
pub const DEFAULT_MARGINS_MM: [f32; 4] = [25.4, 19.05, 25.4, 19.05];
/// The margins of "Minimum" when the printer does not say.
pub const MINIMUM_MARGINS_MM: [f32; 4] = [4.2, 4.2, 4.2, 4.2];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Duplex {
    #[default]
    Off,
    /// Flip on the long edge (books, portrait).
    Long,
    /// Flip on the short edge (calendars, landscape).
    Short,
}

/// Which pages are printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PageSet {
    #[default]
    All,
    Odd,
    Even,
    /// The page with the cursor.
    Current,
    /// "1-3, 5, 8-" typed by the user.
    Custom,
}

/// The choices of the print dialog that are remembered from one print to the next (Settings'
/// `[print]` table). The pages, copies and "selection only" are asked each time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrintPrefs {
    /// The printer last printed to ("" = the system's default printer).
    pub printer: String,
    /// `Paper::id` (0 = the printer's own default).
    pub paper: u16,
    pub landscape: bool,
    pub color: bool,
    pub margins: Margins,
    /// Top, right, bottom, left, for `Margins::Custom`.
    pub custom_margins_mm: [f32; 4],
    /// Shrink the text so that the longest line fits ("Fit to page width", as Firefox's default),
    /// else `scale`.
    pub fit_width: bool,
    /// Percent of the editor's font size.
    pub scale: u16,
    pub per_sheet: u8,
    pub duplex: Duplex,
    pub headers: bool,
    pub line_numbers: bool,
}

impl Default for PrintPrefs {
    fn default() -> Self {
        Self {
            printer: String::new(),
            paper: 0,
            landscape: false,
            color: true,
            margins: Margins::Default,
            custom_margins_mm: DEFAULT_MARGINS_MM,
            fit_width: true,
            scale: 100,
            per_sheet: 1,
            duplex: Duplex::Off,
            headers: true,
            line_numbers: false,
        }
    }
}

/// The choices of the PDF export's dialog, remembered apart from the print dialog's (Settings'
/// `[export_pdf]` table). The rest is not asked: every page, one to a sheet, in colour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PdfPrefs {
    /// `Paper::id` (0 = the usual one of the system's region).
    pub paper: u16,
    pub landscape: bool,
    pub margins: Margins,
    /// Top, right, bottom, left, for `Margins::Custom`.
    pub custom_margins_mm: [f32; 4],
    pub fit_width: bool,
    pub scale: u16,
    pub headers: bool,
    pub line_numbers: bool,
}

impl Default for PdfPrefs {
    fn default() -> Self {
        (&PrintPrefs::default()).into()
    }
}

impl From<&PrintPrefs> for PdfPrefs {
    fn from(p: &PrintPrefs) -> Self {
        Self {
            paper: p.paper,
            landscape: p.landscape,
            margins: p.margins,
            custom_margins_mm: p.custom_margins_mm,
            fit_width: p.fit_width,
            scale: p.scale,
            headers: p.headers,
            line_numbers: p.line_numbers,
        }
    }
}

impl From<&PdfPrefs> for PrintPrefs {
    fn from(p: &PdfPrefs) -> Self {
        Self {
            paper: p.paper,
            landscape: p.landscape,
            margins: p.margins,
            custom_margins_mm: p.custom_margins_mm,
            fit_width: p.fit_width,
            scale: p.scale,
            headers: p.headers,
            line_numbers: p.line_numbers,
            printer: String::new(),
            color: true,
            per_sheet: 1,
            duplex: Duplex::Off,
        }
    }
}

/// The choices of "Pages per sheet".
pub const PAGES_PER_SHEET: [u8; 6] = [1, 2, 4, 6, 9, 16];
pub const SCALE_MIN: u16 = 10;
pub const SCALE_MAX: u16 = 200;
/// "Fit to page width" shrinks the text this far at most; longer lines still wrap.
pub const FIT_MIN: f32 = 0.5;
pub const MM_PER_PT: f32 = 25.4 / 72.0;

/// The columns and rows of pages on one sheet. A wide sheet gets more columns than rows.
pub fn grid(per_sheet: u8, landscape_sheet: bool) -> (usize, usize) {
    let (c, r) = match per_sheet {
        0 | 1 => (1, 1),
        2 => (1, 2),
        4 => (2, 2),
        6 => (2, 3),
        9 => (3, 3),
        _ => (4, 4),
    };
    if landscape_sheet { (r, c) } else { (c, r) }
}

/// Character widths in ems of the printing font, asked once per character. It can go to another
/// thread: long documents are laid out in the background.
pub struct Measure {
    f: Box<dyn FnMut(char) -> f32 + Send>,
    /// By the character's number, NaN for one that was not asked for yet. (A document of 10 MB asks ten million
    /// times: a `HashMap` took a third of the layout's time.)
    cache: Vec<f32>,
    /// The widths of letters that are drawn in groups (`rich::stretches`), asked for together.
    groups: Option<Box<Groups>>,
}

type Groups = dyn FnMut(&str) -> Vec<f32> + Send;

impl Measure {
    pub fn new(f: impl FnMut(char) -> f32 + Send + 'static) -> Self {
        Self { f: Box::new(f), cache: Vec::new(), groups: None }
    }

    /// With `f` giving each character's width in a text whose letters are drawn in groups.
    pub fn with_groups(mut self, f: impl FnMut(&str) -> Vec<f32> + Send + 'static) -> Self {
        self.groups = Some(Box::new(f));
        self
    }

    /// Every character `em` wide (tests, and a fallback without a text system).
    pub fn fixed(em: f32) -> Self {
        Self::new(move |_| em)
    }

    pub fn char(&mut self, c: char) -> f32 {
        let ix = c as usize;
        if let Some(w) = self.cache.get(ix).filter(|w| !w.is_nan()) {
            return *w;
        }
        let w = (self.f)(c).max(0.0);
        if ix >= self.cache.len() {
            self.cache.resize(ix + 1, f32::NAN);
        }
        self.cache[ix] = w;
        w
    }

    pub fn str(&mut self, s: &str) -> f32 {
        if s.is_ascii() {
            return s.bytes().map(|b| self.char(b as char)).sum();
        }
        self.advances(s).iter().sum()
    }

    /// Each character's width in `s`; one drawn with the character before it has none.
    pub fn advances(&mut self, s: &str) -> Vec<f32> {
        if s.is_ascii() {
            return s.chars().map(|c| self.char(c)).collect();
        }
        let mut out = Vec::with_capacity(s.len());
        for (range, grouped) in rich::stretches(s) {
            let part = &s[range];
            if grouped && let Some(f) = &mut self.groups {
                let mut widths = f(part);
                widths.resize(part.chars().count(), 0.0);
                out.extend(widths);
                continue;
            }
            let mut before = None;
            out.extend(part.chars().map(|c| if rich::joins(before.replace(c), c) { 0.0 } else { self.char(c) }));
        }
        out
    }
}

/// The font and the page as the dialog's choices make them.
#[derive(Debug, Clone)]
pub struct Setup {
    /// The sheet as it lies (width, height), after the orientation.
    pub sheet_mm: (f32, f32),
    /// Top, right, bottom, left of each page.
    pub margins_mm: [f32; 4],
    /// The editor font's size before scaling.
    pub font_size_mm: f32,
    /// A line's height and the baseline's distance from its top, in ems.
    pub line_height: f32,
    pub ascent: f32,
    pub fit_width: bool,
    /// Used without `fit_width`: 1.0 = the editor's size.
    pub scale: f32,
    pub per_sheet: u8,
    pub headers: bool,
    pub line_numbers: bool,
    pub tab_size: usize,
}

/// A colour on the paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color(pub u8, pub u8, pub u8);

impl Color {
    pub const BLACK: Self = Self(0, 0, 0);
    pub const WHITE: Self = Self(255, 255, 255);
    /// Line numbers, header and footer.
    pub const MUTED: Self = Self(0x60, 0x60, 0x60);

    /// The colour text is printed in: black unless printing in colour (grey letters are hard to
    /// read on paper).
    pub fn ink(self, color: bool) -> Self {
        if color { self } else { Self::BLACK }
    }

    /// The colour an area or a line is printed in: a grey as light as the colour unless printing in
    /// colour.
    pub fn paint(self, color: bool) -> Self {
        if color {
            return self;
        }
        let l = luminance(self.0, self.1, self.2);
        Self(l, l, l)
    }
}

fn luminance(r: u8, g: u8, b: u8) -> u8 {
    ((r as u32 * 299 + g as u32 * 587 + b as u32 * 114 + 500) / 1000) as u8
}

/// A font a job uses: [`Text::font`] is its place in the job's list.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Face {
    pub family: String,
    pub weight: u16,
    pub italic: bool,
}

/// A picture's pixels, already on the paper's white (printers know no transparency).
#[derive(PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Three bytes a pixel, row by row from the top.
    pub rgb: Vec<u8>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({} x {})", self.width, self.height)
    }
}

impl Picture {
    /// The picture in greys (printing in black and white).
    pub fn greys(&self) -> Vec<u8> {
        self.rgb.as_chunks::<3>().0.iter().map(|p| luminance(p[0], p[1], p[2])).collect()
    }
}

/// A rectangle on the sheet, in mm.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Something drawn on a sheet; later ones are drawn over earlier ones.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Text(Text),
    /// A filled rectangle, its corners rounded by `radius`.
    Fill {
        rect: Rect,
        color: Color,
        radius: f32,
    },
    /// A rectangle's outline, drawn inside its edges.
    Frame {
        rect: Rect,
        width: f32,
        color: Color,
        radius: f32,
    },
    /// A line through the points.
    Line {
        points: Vec<(f32, f32)>,
        width: f32,
        color: Color,
    },
    Picture {
        rect: Rect,
        picture: Arc<Picture>,
    },
    /// Not seen: the area of a link. Only a PDF has these and what follows.
    Link {
        rect: Rect,
        to: Link,
    },
    /// Not seen: what starts at `at` in the document stands here, for the links to it.
    Place {
        y: f32,
        at: usize,
    },
    /// Not seen: a heading that starts here, for the outline.
    Heading {
        y: f32,
        level: u8,
        title: Arc<str>,
    },
}

/// Where a link goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// An address, as it goes into a PDF ([`uri`]).
    Uri(Arc<str>),
    /// What starts at this place in the document ([`Item::Place`]).
    Place(usize),
    /// Nowhere: a heading that is not there, an address that a file must not open.
    Dead,
}

/// A link's address as a PDF's: only ASCII, with `/` between folders. A file next to the document stays
/// as it is written, so it is found from the PDF's folder. `None` for a script or data in place of an
/// address.
pub fn uri(url: &str) -> Option<String> {
    let url = url.trim();
    let scheme = url.split_once(':').map(|(s, _)| s).filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)));
    if url.is_empty() || scheme.is_some_and(|s| ["javascript", "vbscript", "data"].iter().any(|bad| s.eq_ignore_ascii_case(bad))) {
        return None;
    }
    // (one letter is a drive's)
    let drive = scheme.is_some_and(|s| s.len() == 1);
    let file = scheme.is_none() || drive;
    let mut out = String::from(if drive { "file:///" } else { "" });
    for c in url.chars() {
        match c {
            '\\' if file => out.push('/'),
            '!'..='~' if !matches!(c, '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}') => out.push(c),
            _ => c.encode_utf8(&mut [0; 4]).bytes().for_each(|b| out.push_str(&format!("%{b:02X}"))),
        }
    }
    Some(out)
}

impl Item {
    /// The item scaled by `k` and then moved by (`dx`, `dy`).
    pub fn placed(&self, k: f32, dx: f32, dy: f32) -> Item {
        let r = |r: &Rect| Rect { x: r.x * k + dx, y: r.y * k + dy, w: r.w * k, h: r.h * k };
        match self {
            Item::Text(t) => Item::Text(Text {
                x: t.x * k + dx,
                top: t.top * k + dy,
                baseline: t.baseline * k + dy,
                size: t.size * k,
                height: t.height * k,
                text: t.text.clone(),
                advances: t.advances.iter().map(|a| a * k).collect(),
                font: t.font,
                color: t.color,
            }),
            Item::Fill { rect, color, radius } => Item::Fill { rect: r(rect), color: *color, radius: radius * k },
            Item::Frame { rect, width, color, radius } => {
                Item::Frame { rect: r(rect), width: width * k, color: *color, radius: radius * k }
            }
            Item::Line { points, width, color } => {
                Item::Line { points: points.iter().map(|(x, y)| (x * k + dx, y * k + dy)).collect(), width: width * k, color: *color }
            }
            Item::Picture { rect, picture } => Item::Picture { rect: r(rect), picture: picture.clone() },
            Item::Link { rect, to } => Item::Link { rect: r(rect), to: to.clone() },
            Item::Place { y, at } => Item::Place { y: y * k + dy, at: *at },
            Item::Heading { y, level, title } => Item::Heading { y: y * k + dy, level: *level, title: title.clone() },
        }
    }
}

/// What is printed.
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    pub text: &'a str,
    /// The number of the text's first line (a selection starts somewhere in the document).
    pub first_line: usize,
    /// Byte offset of the cursor in `text` (for "Current page").
    pub cursor: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The source line's number, on its first printed line only (wrapped parts have none).
    pub number: Option<usize>,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Page {
    pub lines: Vec<Line>,
    /// A preview's page ([`rich`]): what is drawn on it, in mm from the page's top left corner.
    pub items: Vec<Item>,
}

/// The text cut into pages.
#[derive(Debug, Clone)]
pub struct Layout {
    /// One page before it is scaled into its cell of the sheet.
    pub page_mm: (f32, f32),
    /// Page → sheet (1 with one page per sheet).
    pub cell_scale: f32,
    /// The text's size on the page.
    pub font_mm: f32,
    /// The header's and footer's size on the page.
    pub hf_font_mm: f32,
    /// Where the text starts on the page and how wide it may be.
    pub body_top: f32,
    pub body_left: f32,
    pub body_width: f32,
    /// The top of the header and of the footer on the page.
    pub header_top: f32,
    pub footer_top: f32,
    /// The line numbers' column (ems).
    pub gutter_em: f32,
    pub pages: Vec<Page>,
    /// The page that shows the cursor.
    pub cursor_page: usize,
}

/// A run of text placed on the sheet: `x` is its left edge, `baseline` its baseline, `size` the
/// font's em, `advances` each character's width (for printers, which must not lay it out again).
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    pub x: f32,
    pub top: f32,
    pub baseline: f32,
    pub size: f32,
    /// Line height (for drawing it as a box of that height).
    pub height: f32,
    pub text: String,
    pub advances: Vec<f32>,
    /// The job's font it is in (0: the editor's).
    pub font: usize,
    pub color: Color,
}

/// The header and footer of a page: name and date above, path and page number below.
pub struct Furniture<'a> {
    pub title: &'a str,
    pub date: &'a str,
    pub path: &'a str,
    /// "Page {n} of {count}" in the UI's language.
    pub page_label: &'a dyn Fn(usize, usize) -> String,
}

/// Header and footer size against the text's (before scaling).
const HF_RATIO: f32 = 0.85;
/// Space between the header (or footer) and the page's edge or the text, at the least.
const HF_GAP_MM: f32 = 2.5;

/// Tabs to spaces (to the next tab stop) and no control characters.
pub fn expand_tabs(line: &str, tab_size: usize) -> Cow<'_, str> {
    if !line.chars().any(char::is_control) {
        return line.into();
    }
    let tab = tab_size.max(1);
    let mut out = String::with_capacity(line.len());
    let mut col = 0;
    for c in line.chars() {
        match c {
            '\t' => {
                let n = tab - col % tab;
                out.extend(std::iter::repeat_n(' ', n));
                col += n;
            }
            '\r' => {}
            c if c.is_control() => {
                out.push(' ');
                col += 1;
            }
            c => {
                out.push(c);
                col += 1;
            }
        }
    }
    out.into()
}

/// Cuts a line into parts at most `width` ems wide: after the last space that fits, else
/// between characters. Always at least one part, and at least one character per part.
pub fn wrap(line: &str, width: f32, m: &mut Measure) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return vec![String::new()];
    }
    let widths = m.advances(line);
    let mut parts = Vec::new();
    let mut start = 0;
    let mut w = 0.0;
    // the index after the last space of the current part
    let mut brk = None;
    let mut i = 0;
    while i < chars.len() {
        let cw = widths[i];
        // (spaces may hang over the edge: they are not seen)
        if w + cw > width + 1e-4 && i > start && chars[i] != ' ' {
            let end = brk.filter(|&b| b > start).unwrap_or(i);
            parts.push(chars[start..end].iter().collect::<String>().trim_end().to_string());
            start = end;
            brk = None;
            w = widths[start..i].iter().sum();
            continue;
        }
        w += cw;
        if chars[i] == ' ' || chars[i] == '\u{3000}' || is_wide(chars[i]) {
            brk = Some(i + 1);
        }
        i += 1;
    }
    parts.push(chars[start..].iter().collect());
    parts
}

/// Characters after which a CJK line may break.
fn is_wide(c: char) -> bool {
    matches!(c as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF)
}

fn digits(n: usize) -> usize {
    n.max(1).to_string().len()
}

/// A page's shape and the room for the text on it, as the dialog's choices make them.
struct Geometry {
    page_mm: (f32, f32),
    cell_scale: f32,
    hf_font_mm: f32,
    header_top: f32,
    footer_top: f32,
    /// Where the text goes.
    body: Rect,
    has_room: bool,
}

/// The text gets this much room in both directions, whatever the margins.
const LEAST_MM: f32 = 10.0;

/// Whether the margins leave room for the text.
pub fn has_room(setup: &Setup) -> bool {
    geometry(setup).has_room
}

fn geometry(setup: &Setup) -> Geometry {
    let (sw, sh) = setup.sheet_mm;
    let (cols, rows) = grid(setup.per_sheet, sw > sh);
    let (cell_w, cell_h) = (sw / cols as f32, sh / rows as f32);
    // a page has the sheet's area and its cell's shape
    let n = (cols * rows) as f32;
    let cell_scale = 1.0 / n.sqrt();
    let page_mm = (cell_w / cell_scale, cell_h / cell_scale);
    let [mt, mr, mb, ml] = setup.margins_mm.map(|v| v.max(0.0));

    // header and footer: in the margin when it has room for them, else they take room from the text.
    // Their size follows the editor's font, not the scale, so they stay put when the text is
    // shrunk or enlarged.
    let hf_font_mm = setup.font_size_mm * HF_RATIO;
    let hf_h = hf_font_mm * setup.line_height;
    let (mut top, mut bottom) = (mt, mb);
    let (mut header_top, mut footer_top) = (0.0, 0.0);
    if setup.headers {
        top = top.max(hf_h + 2.0 * HF_GAP_MM);
        bottom = bottom.max(hf_h + 2.0 * HF_GAP_MM);
        // (centred in the margin, which is now at least the gaps' room around it)
        header_top = (top - hf_h) / 2.0;
        footer_top = page_mm.1 - bottom + (bottom - hf_h) / 2.0;
    }
    let (w, h) = (page_mm.0 - ml - mr, page_mm.1 - top - bottom);
    let body = Rect { x: ml, y: top, w: w.max(LEAST_MM), h: h.max(LEAST_MM) };
    Geometry { has_room: w >= LEAST_MM && h >= LEAST_MM, page_mm, cell_scale, hf_font_mm, header_top, footer_top, body }
}

/// Wraps the text and cuts it into pages.
pub fn layout(src: Source, setup: &Setup, m: &mut Measure) -> Layout {
    layout_until(src, setup, m, &|| false)
}

/// The same for a long text, whose pages may not be wanted any more before they are made: it ends early, with
/// only some of them, once `stop` says so.
pub fn layout_until(src: Source, setup: &Setup, m: &mut Measure, stop: &dyn Fn() -> bool) -> Layout {
    let g = geometry(setup);
    let body_width = g.body.w;

    let lines: Vec<&str> = {
        let mut v: Vec<&str> = src.text.split('\n').collect();
        // the newline at the end does not start another line on paper
        if v.len() > 1 && v.last() == Some(&"") {
            v.pop();
        }
        v
    };
    let go_on = |i: usize| !i.is_multiple_of(4096) || !stop();
    // (with the width of each: only the few lines that are too long need to be wrapped)
    let expanded: Vec<(Cow<str>, f32)> = lines
        .iter()
        .enumerate()
        .take_while(|(i, _)| go_on(*i))
        .map(|(_, l)| {
            let l = expand_tabs(l, setup.tab_size);
            let w = m.str(&l);
            (l, w)
        })
        .collect();
    let last_number = src.first_line + lines.len().saturating_sub(1);
    let gutter_em = if setup.line_numbers { (digits(last_number) as f32 + 1.5) * m.char('0') } else { 0.0 };

    let scale = if setup.fit_width {
        let longest = expanded.iter().map(|l| l.1).fold(0.0f32, f32::max) + gutter_em;
        if longest <= 0.0 { 1.0 } else { (body_width / (longest * setup.font_size_mm)).clamp(FIT_MIN, 1.0) }
    } else {
        setup.scale.clamp(SCALE_MIN as f32 / 100.0, SCALE_MAX as f32 / 100.0)
    };
    let font_mm = setup.font_size_mm * scale;

    let step = font_mm * setup.line_height;
    let per_page = ((g.body.h / step).floor() as usize).max(1);
    let text_em = (body_width / font_mm - gutter_em).max(1.0);

    // the line with the cursor
    let cursor_line = src.text[..src.cursor.min(src.text.len())].matches('\n').count();
    let mut cursor_row = 0;
    let mut pages = vec![Page::default()];
    let mut rows = 0;
    for (i, (l, w)) in expanded.into_iter().enumerate().take_while(|(i, _)| go_on(*i)) {
        if i == cursor_line {
            cursor_row = rows;
        }
        let parts = if w <= text_em { vec![l.into_owned()] } else { wrap(&l, text_em, m) };
        for (k, part) in parts.into_iter().enumerate() {
            if pages.last().is_none_or(|p| p.lines.len() == per_page) {
                pages.push(Page::default());
            }
            let line = Line { number: (k == 0).then_some(src.first_line + i), text: part };
            pages.last_mut().unwrap().lines.push(line);
            rows += 1;
        }
    }
    Layout {
        page_mm: g.page_mm,
        cell_scale: g.cell_scale,
        font_mm,
        hf_font_mm: g.hf_font_mm,
        body_top: g.body.y,
        body_left: g.body.x,
        body_width,
        header_top: g.header_top,
        footer_top: g.footer_top,
        gutter_em,
        cursor_page: (cursor_row / per_page).min(pages.len() - 1),
        pages,
    }
}

/// Parses "1-3, 5, 8-" (1-based, `count` pages) into page indices, in order and without repeats.
/// `Err` holds the part that is wrong.
pub fn parse_ranges(s: &str, count: usize) -> Result<Vec<usize>, String> {
    let mut out = Vec::new();
    let mut taken = vec![false; count];
    let mut any = false;
    for part in s.split([',', ';']).map(str::trim).filter(|p| !p.is_empty()) {
        any = true;
        let bad = || part.to_string();
        let num = |t: &str| t.trim().parse::<usize>().ok().filter(|&n| n >= 1 && n <= count);
        let (a, b) = match part.split_once(['-', '–']) {
            Some((a, b)) => {
                let a = if a.trim().is_empty() { 1 } else { num(a).ok_or_else(bad)? };
                let b = if b.trim().is_empty() { count } else { num(b).ok_or_else(bad)? };
                (a, b)
            }
            None => {
                let n = num(part).ok_or_else(bad)?;
                (n, n)
            }
        };
        let range: Vec<usize> = if a <= b { (a..=b).collect() } else { (b..=a).rev().collect() };
        for p in range {
            if !std::mem::replace(&mut taken[p - 1], true) {
                out.push(p - 1);
            }
        }
    }
    if !any {
        return Err(String::new());
    }
    Ok(out)
}

/// The pages to print (indices into `Layout::pages`).
pub fn select(set: PageSet, custom: &str, count: usize, current: usize) -> Result<Vec<usize>, String> {
    Ok(match set {
        PageSet::All => (0..count).collect(),
        PageSet::Odd => (0..count).step_by(2).collect(),
        PageSet::Even => (1..count).step_by(2).collect(),
        PageSet::Current => vec![current.min(count.saturating_sub(1))],
        PageSet::Custom => parse_ranges(custom, count)?,
    })
}

/// The selected pages grouped into sheets.
pub fn sheets(pages: &[usize], per_sheet: u8) -> Vec<Vec<usize>> {
    pages.chunks(per_sheet.max(1) as usize).map(<[usize]>::to_vec).collect()
}

/// Shortens `s` with an ellipsis until it is at most `width` ems wide.
fn fit(s: &str, width: f32, m: &mut Measure) -> String {
    if m.str(s) <= width {
        return s.to_string();
    }
    let ell = m.char('…');
    let mut w = 0.0;
    let mut out = String::new();
    for (c, cw) in s.chars().zip(m.advances(s)) {
        if w + cw + ell > width {
            break;
        }
        w += cw;
        out.push(c);
    }
    out.push('…');
    out
}

/// Everything drawn on one sheet: its pages (indices into `layout.pages`) in their cells.
pub fn sheet(layout: &Layout, setup: &Setup, on_sheet: &[usize], furniture: &Furniture, m: &mut Measure) -> Vec<Item> {
    let (sw, sh) = setup.sheet_mm;
    let (cols, _) = grid(setup.per_sheet, sw > sh);
    let k = layout.cell_scale;
    let (cell_w, cell_h) = (layout.page_mm.0 * k, layout.page_mm.1 * k);
    let total = layout.pages.len();
    let mut out = Vec::new();
    for (slot, &pi) in on_sheet.iter().enumerate() {
        let Some(page) = layout.pages.get(pi) else { continue };
        let (ox, oy) = ((slot % cols) as f32 * cell_w, (slot / cols) as f32 * cell_h);
        out.extend(page.items.iter().map(|i| i.placed(k, ox, oy)));
        // a run at (x, top) of the page, `size` em, into the sheet
        let mut put = |x: f32, top: f32, size: f32, text: String, muted: bool, m: &mut Measure| {
            if text.is_empty() {
                return;
            }
            let s = size * k;
            let advances: Vec<f32> = m.advances(&text).iter().map(|w| w * s).collect();
            out.push(Item::Text(Text {
                x: ox + x * k,
                top: oy + top * k,
                baseline: oy + top * k + setup.ascent * s,
                size: s,
                height: setup.line_height * s,
                text,
                advances,
                font: 0,
                color: if muted { Color::MUTED } else { Color::BLACK },
            }));
        };
        let f = layout.font_mm;
        let step = f * setup.line_height;
        let digits_w = m.char('0');
        for (row, line) in page.lines.iter().enumerate() {
            let top = layout.body_top + row as f32 * step;
            if setup.line_numbers
                && let Some(n) = line.number
            {
                let s = n.to_string();
                // right-aligned, a digit's width before the text
                let w = s.chars().count() as f32 * digits_w;
                let x = layout.body_left + (layout.gutter_em - 1.0 * digits_w - w) * f;
                put(x, top, f, s, true, m);
            }
            put(layout.body_left + layout.gutter_em * f, top, f, line.text.clone(), false, m);
        }
        if setup.headers {
            let hf = layout.hf_font_mm;
            let width = layout.body_width / hf;
            let gap = 2.0;
            let mut pair = |top: f32, left: &str, right: &str, m: &mut Measure| {
                let rw = m.str(right);
                let left = fit(left, (width - rw - gap).max(0.0), m);
                put(layout.body_left, top, hf, left, true, m);
                put(layout.body_left + (width - rw) * hf, top, hf, right.to_string(), true, m);
            };
            pair(layout.header_top, furniture.title, furniture.date, m);
            let label = (furniture.page_label)(pi + 1, total);
            // (shortened in its middle: the file's name is at its end)
            let room = (width - m.str(&label) - gap).max(0.0);
            let path = {
                let m = RefCell::new(&mut *m);
                crate::paths::shorten_path(furniture.path, |s| m.borrow_mut().str(s) <= room)
            };
            pair(layout.footer_top, &path, &label, m);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> Setup {
        Setup {
            sheet_mm: (210.0, 297.0),
            margins_mm: [20.0, 20.0, 20.0, 20.0],
            font_size_mm: 10.0,
            line_height: 1.0,
            ascent: 0.8,
            fit_width: false,
            scale: 1.0,
            per_sheet: 1,
            headers: false,
            line_numbers: false,
            tab_size: 4,
        }
    }

    fn texts(items: &[Item]) -> Vec<&Text> {
        items.iter().map(|i| if let Item::Text(t) = i { t } else { panic!("{i:?}") }).collect()
    }

    fn src(text: &str) -> Source<'_> {
        Source { text, first_line: 1, cursor: 0 }
    }

    #[test]
    fn addresses_for_a_pdf() {
        for (url, made) in [
            ("https://example.com/a?b=(1)#c", "https://example.com/a?b=(1)#c"),
            ("https://pl.wikipedia.org/wiki/Żółw", "https://pl.wikipedia.org/wiki/%C5%BB%C3%B3%C5%82w"),
            ("https://example.com/a%20b", "https://example.com/a%20b"),
            ("mailto:a@example.com", "mailto:a@example.com"),
            ("docs/my file.md#part", "docs/my%20file.md#part"),
            ("..\\notes.md", "../notes.md"),
            ("C:\\notes\\a.md", "file:///C:/notes/a.md"),
        ] {
            assert_eq!(uri(url).as_deref(), Some(made));
        }
        for bad in ["", " ", "javascript:alert(1)", "JavaScript:x", "vbscript:x", "data:text/html,x"] {
            assert_eq!(uri(bad), None, "{bad}");
        }
    }

    #[test]
    fn tabs_expand_to_stops() {
        assert_eq!(expand_tabs("a\tb", 4), "a   b");
        assert_eq!(expand_tabs("\tx\r", 2), "  x");
    }

    #[test]
    fn wraps_after_spaces_else_anywhere() {
        let mut m = Measure::fixed(1.0);
        assert_eq!(wrap("aaa bbb ccc", 7.0, &mut m), vec!["aaa bbb", "ccc"]);
        assert_eq!(wrap("abcdefgh", 3.0, &mut m), vec!["abc", "def", "gh"]);
        assert_eq!(wrap("", 3.0, &mut m), vec![""]);
        assert_eq!(wrap("ab", 0.1, &mut m), vec!["a", "b"]);
    }

    #[test]
    fn letters_drawn_in_groups_are_measured_together() {
        // a syllable of three characters, 0.9 em wide, among letters of 0.5
        let mut m = Measure::new(|_| 0.5).with_groups(|s| {
            assert_eq!(s, "क्षे");
            vec![0.9, 0.0, 0.0, 0.0]
        });
        assert_eq!(m.advances("aक्षेb"), vec![0.5, 0.9, 0.0, 0.0, 0.0, 0.5]);
        assert!((m.str("aक्षेb") - 1.9).abs() < 1e-6);
        // an accent takes no room, a family of emoji is one stretch
        assert_eq!(m.advances("e\u{301}x"), vec![0.5, 0.0, 0.5]);
        let family = "i\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}j";
        let grouped: Vec<_> = rich::stretches(family).into_iter().map(|(r, g)| (r.len(), g)).collect();
        assert_eq!(grouped, vec![(1, false), (18, true), (1, false)]);
    }

    #[test]
    fn pages_hold_what_fits() {
        // 257 mm of body / 10 mm lines = 25 lines a page
        let text = (1..=60).map(|n| n.to_string()).collect::<Vec<_>>().join("\n") + "\n";
        let l = layout(src(&text), &setup(), &mut Measure::fixed(0.5));
        assert_eq!(l.pages.len(), 3);
        assert_eq!(l.pages[0].lines.len(), 25);
        assert_eq!(l.pages[2].lines.len(), 10);
        assert_eq!(l.pages[1].lines[0], Line { number: Some(26), text: "26".into() });
    }

    #[test]
    fn empty_text_is_one_page() {
        let l = layout(src(""), &setup(), &mut Measure::fixed(0.5));
        assert_eq!(l.pages.len(), 1);
    }

    #[test]
    fn fit_width_shrinks_long_lines() {
        let mut s = setup();
        s.fit_width = true;
        // 170 mm of body; a 34 em line at 10 mm is 340 mm: half the size fits it
        let l = layout(src(&"x".repeat(34)), &s, &mut Measure::fixed(1.0));
        assert!((l.font_mm - 5.0).abs() < 1e-3);
        assert_eq!(l.pages[0].lines.len(), 1);
        // never smaller than FIT_MIN: then it wraps
        let l = layout(src(&"x".repeat(100)), &s, &mut Measure::fixed(1.0));
        assert!((l.font_mm - 5.0).abs() < 1e-3);
        assert_eq!(l.pages[0].lines.len(), 3);
    }

    #[test]
    fn header_size_ignores_the_scale() {
        let mut s = setup();
        s.headers = true;
        let small = layout(src(&"x".repeat(34)), &Setup { fit_width: true, ..s.clone() }, &mut Measure::fixed(1.0));
        let full = layout(src("x"), &Setup { fit_width: false, scale: 1.5, ..s }, &mut Measure::fixed(1.0));
        assert!(small.font_mm < full.font_mm);
        assert_eq!(small.hf_font_mm, full.hf_font_mm);
        assert_eq!((small.header_top, small.body_top), (full.header_top, full.body_top));
    }

    #[test]
    fn cursor_page() {
        let text = "a\n".repeat(60);
        let l = layout(Source { text: &text, first_line: 1, cursor: 2 * 30 }, &setup(), &mut Measure::fixed(0.5));
        assert_eq!(l.cursor_page, 1);
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_ranges("1-3, 5", 9), Ok(vec![0, 1, 2, 4]));
        assert_eq!(parse_ranges("8-", 9), Ok(vec![7, 8]));
        assert_eq!(parse_ranges("3-1", 9), Ok(vec![2, 1, 0]));
        assert_eq!(parse_ranges("2, 2", 9), Ok(vec![1]));
        assert_eq!(parse_ranges("10", 9), Err("10".into()));
        assert_eq!(parse_ranges("x", 9), Err("x".into()));
        assert!(parse_ranges(" ", 9).is_err());
        assert_eq!(select(PageSet::Even, "", 5, 0), Ok(vec![1, 3]));
        assert_eq!(select(PageSet::Odd, "", 5, 0), Ok(vec![0, 2, 4]));
        assert_eq!(sheets(&[0, 1, 2, 3, 4], 2), vec![vec![0, 1], vec![2, 3], vec![4]]);
    }

    #[test]
    fn several_pages_share_a_sheet() {
        let mut s = setup();
        s.per_sheet = 4;
        let text = "a\n".repeat(200);
        let l = layout(src(&text), &s, &mut Measure::fixed(0.5));
        assert!((l.cell_scale - 0.5).abs() < 1e-6);
        assert_eq!(l.page_mm, (210.0, 297.0));
        let label = |n: usize, c: usize| format!("{n}/{c}");
        let f = Furniture { title: "t", date: "d", path: "p", page_label: &label };
        let items = sheet(&l, &s, &[0, 1, 2, 3], &f, &mut Measure::fixed(0.5));
        // the fourth page is in the bottom right quarter
        let last = *texts(&items).last().unwrap();
        assert!(last.x >= 105.0 && last.top >= 148.5);
        assert!((last.size - 5.0).abs() < 1e-3);
    }

    #[test]
    fn headers_and_numbers() {
        let mut s = setup();
        s.headers = true;
        s.line_numbers = true;
        s.margins_mm = [0.0; 4];
        let l = layout(src("one\ntwo"), &s, &mut Measure::fixed(0.5));
        // no margin: the header still has its room
        assert!(l.body_top > 8.5);
        let label = |n: usize, c: usize| format!("Page {n} of {c}");
        let f = Furniture { title: "notes.txt", date: "today", path: "C:\\notes.txt", page_label: &label };
        let items = sheet(&l, &s, &[0], &f, &mut Measure::fixed(0.5));
        let items = texts(&items);
        assert_eq!(
            items.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(),
            ["1", "one", "2", "two", "notes.txt", "today", "C:\\notes.txt", "Page 1 of 1"]
        );
        // the number ends before the text begins
        assert!(items[0].x + items[0].advances.iter().sum::<f32>() < items[1].x);
    }

    #[test]
    fn a_long_path_keeps_its_end() {
        let path = r"C:\Users\Somebody\Documents\a folder with a long name\another one that is long\and a third\notes.txt";
        let furniture = Furniture { title: "notes.txt", date: "today", path, page_label: &|n, all| format!("{n}/{all}") };
        let mut m = Measure::fixed(0.5);
        let set = Setup { headers: true, ..setup() };
        let laid = layout(src("x"), &set, &mut m);
        let items = sheet(&laid, &set, &[0], &furniture, &mut m);
        let footer = texts(&items).into_iter().find(|t| t.text.contains('…')).expect("the path is too long");
        assert!(footer.text.starts_with("C:") && footer.text.ends_with("notes.txt"), "{}", footer.text);
    }

    #[test]
    fn margins_that_leave_no_room() {
        let wide = |margins_mm| Setup { margins_mm, ..setup() };
        assert!(has_room(&wide([5.0; 4])));
        assert!(!has_room(&wide([0.0, 100.0, 0.0, 110.0])));
        assert!(!has_room(&wide([300.0, 0.0, 0.0, 0.0])));
    }

    #[test]
    fn pages_not_wanted_any_more() {
        let text = "x\n".repeat(20_000);
        let mut m = Measure::fixed(0.5);
        let asked = std::cell::Cell::new(0);
        let stop = || asked.replace(asked.get() + 1) >= 2;
        let some = layout_until(src(&text), &setup(), &mut m, &stop);
        assert!(some.pages.len() < layout(src(&text), &setup(), &mut m).pages.len());
    }

    #[test]
    fn regional_paper_sizes() {
        assert_eq!(regional_paper("en-US"), 1);
        assert_eq!(regional_paper("pl-PL"), 9);
        assert_eq!(regional_paper("en"), 9);
    }
}
