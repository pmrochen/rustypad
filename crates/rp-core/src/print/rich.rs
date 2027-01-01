//! A document's preview laid out for printing: rendered Markdown, a CSV table or a JSON tree, given
//! as blocks ([`Doc`]), cut into pages of positioned text, rectangles, lines and pictures
//! ([`super::Item`]), which the print preview and the printer both draw.
//!
//! The sizes and gaps are those of the preview on the screen (gpui-base's text view for Markdown,
//! `preview.rs` for the rest), in its pixels, a pixel being 1/96 inch on paper; the paper is always
//! white, with the light theme's colours. What the screen scrolls, paper cannot: a table wider than
//! the page wraps in its cells (Markdown) or goes on on further pages (CSV), and a long line wraps.
//!
//! First every block becomes strips ([`Strip`]): a line of text, a table's row, a rule. A strip is
//! never cut; the pages are filled with them from the top. What runs along several strips (a
//! quote's bar, a code block's panel, a table's frame) is a [`Decor`], drawn once a page, as long as
//! the strips it belongs to. Headings stay with what follows them, the first and last lines of a
//! paragraph with their neighbours, and a table's head comes again on each page it goes on.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use unicode_bidi::{BidiClass, Level, ParagraphBidiInfo, bidi_class};

use super::{Color, FIT_MIN, Face, Item, Layout, Link, MM_PER_PT, Page, Picture, Rect, SCALE_MAX, SCALE_MIN, Setup, Text, geometry};

/// A pixel of the preview on paper: 1/96 inch.
pub const MM_PER_PX: f32 = 0.75 * MM_PER_PT;

// The preview's sizes, in pixels: its text, a line of it (GPUI's own line height), its rem.
const BODY: f32 = 14.0;
const LINE: f32 = std::f32::consts::GOLDEN_RATIO;
const PARAGRAPH_GAP: f32 = 12.0;
const RULE_GAP: f32 = BODY * 1.6;
const LIST_INDENT: f32 = BODY * 1.4;
const TABLE_TEXT: f32 = BODY * 14.0 / 15.0;
const CODE_TEXT: f32 = 13.0;
const CODE_LINE: f32 = 1.6;
/// The table's and the JSON tree's text.
const SMALL: f32 = 12.0;
const RADIUS: f32 = 6.0;
/// A CSV column is at most this wide (as in the preview); longer cells wrap.
const GRID_COLUMN_MAX: f32 = 300.0;
const GRID_COLUMN_MIN: f32 = 22.5;
/// The room kept in a code block's panel where a page ends or begins inside it.
const PANEL_PAD: f32 = 8.0;

const BULLETS: [&str; 5] = ["•", "◦", "▪", "‣", "⁃"];

/// The colours on paper.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub text: Color,
    /// Quotes, list markers, JSON keys.
    pub muted: Color,
    pub link: Color,
    pub border: Color,
    /// A code block's panel.
    pub code: Color,
    pub inline_code: Color,
    pub table_head: Color,
    pub table_head_text: Color,
}

impl Default for Look {
    /// The light theme's, its hairlines darker: 7 % black does not show on paper.
    fn default() -> Self {
        Self {
            text: Color::BLACK,
            muted: Color(0x61, 0x61, 0x61),
            link: Color(0x00, 0x5F, 0xB8),
            border: Color(0xCF, 0xCF, 0xCF),
            code: Color(0xF5, 0xF5, 0xF5),
            inline_code: Color(0xEE, 0xEE, 0xEE),
            table_head: Color(0xF5, 0xF5, 0xF5),
            table_head_text: Color(0x50, 0x50, 0x50),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Doc {
    pub blocks: Vec<Block>,
    pub look: Look,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// Where it starts in the document (for "Current page"), when that is known.
    pub at: Option<usize>,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Paragraph(Vec<Span>),
    Heading {
        level: u8,
        spans: Vec<Span>,
    },
    Quote(Vec<Block>),
    Alert {
        color: Color,
        icon: Option<Arc<Picture>>,
        title: String,
        blocks: Vec<Block>,
    },
    List {
        ordered: bool,
        start: u32,
        items: Vec<ListItem>,
    },
    /// The code, its colours in the spans' styles.
    Code {
        lang: String,
        spans: Vec<Span>,
    },
    Table {
        aligns: Vec<Align>,
        /// The first row is the head.
        rows: Vec<Vec<Vec<Span>>>,
    },
    Rule,
    /// Blocks lined up otherwise (`<p align="center">`) or indented (`<dd>`).
    Group {
        align: Option<Align>,
        indent: bool,
        blocks: Vec<Block>,
    },
    /// A CSV file's rows, the first one the head, each with its place in the document.
    Grid(Vec<(usize, Vec<String>)>),
    /// A JSON tree's rows.
    Tree(Vec<TreeRow>),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ListItem {
    pub checked: Option<bool>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TreeRow {
    pub depth: usize,
    pub label: String,
    pub text: String,
    pub color: Color,
    /// An object or an array: whether it is open.
    pub open: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// A stretch of a paragraph.
#[derive(Debug, Clone, PartialEq)]
pub enum Span {
    /// A `\n` in the text starts a new line.
    Text {
        text: String,
        style: Style,
    },
    Image(Image),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    pub code: bool,
    pub link: Option<Link>,
    /// `<mark>`'s background.
    pub mark: Option<Color>,
    /// The text's own colour (highlighted code).
    pub color: Option<Color>,
    pub script: Script,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Script {
    #[default]
    Normal,
    Super,
    Sub,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    /// `None`: it could not be had (a missing file, a web address); its description shows instead.
    pub picture: Option<Arc<Picture>>,
    pub alt: String,
    /// Its own size, in the preview's pixels (an SVG has more real ones).
    pub size: (f32, f32),
    pub width: Option<Length>,
    pub height: Option<Length>,
    /// In the middle of the line rather than standing on it.
    pub middle: bool,
    pub link: Option<Link>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Length {
    Px(f32),
    /// Of the line's width.
    Part(f32),
}

// ------------------------------------------------------------------------------------ fonts

const WEIGHTS: [u16; 3] = [400, 600, 700];

/// The fonts a printed preview uses, as the job's list: the editor's first (header and footer), then
/// the preview's own and the code's, each regular, semibold and bold, upright and italic.
pub fn faces(editor: &str, editor_weight: u16, ui: &str) -> Vec<Face> {
    let mut out = vec![Face { family: editor.into(), weight: editor_weight, italic: false }];
    for family in [ui, editor] {
        for weight in WEIGHTS {
            for italic in [false, true] {
                out.push(Face { family: family.into(), weight, italic });
            }
        }
    }
    out
}

/// A font's place in [`faces`].
fn face(mono: bool, weight: u16, italic: bool) -> usize {
    let w = WEIGHTS.iter().position(|&w| w >= weight).unwrap_or(2);
    1 + usize::from(mono) * 6 + w * 2 + usize::from(italic)
}

/// A font's height above and below the baseline and its capitals' height, in ems.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub ascent: f32,
    pub descent: f32,
    pub cap: f32,
}

/// The fonts, measured by the text system that draws the print preview.
pub trait Shaper {
    /// Each character's advance in ems, `word` shaped as a whole (kerning, joined letters).
    fn advances(&mut self, font: usize, word: &str) -> Vec<f32>;
    fn metrics(&mut self, font: usize) -> Metrics;
}

/// The measured words, each asked for once: a text repeats most of its words.
struct Type<'a> {
    shaper: &'a mut dyn Shaper,
    words: Vec<HashMap<String, Rc<[f32]>>>,
    metrics: HashMap<usize, Metrics>,
}

impl<'a> Type<'a> {
    fn new(shaper: &'a mut dyn Shaper) -> Self {
        Self { shaper, words: vec![HashMap::new(); 1 + 2 * WEIGHTS.len() * 2], metrics: HashMap::new() }
    }

    fn word(&mut self, font: usize, word: &str) -> Rc<[f32]> {
        if let Some(w) = self.words[font].get(word) {
            return w.clone();
        }
        let mut adv = self.shaper.advances(font, word);
        adv.resize(word.chars().count(), 0.0);
        let adv: Rc<[f32]> = adv.into();
        self.words[font].insert(word.to_string(), adv.clone());
        adv
    }

    fn metrics(&mut self, font: usize) -> Metrics {
        let shaper = &mut self.shaper;
        *self.metrics.entry(font).or_insert_with(|| shaper.metrics(font))
    }
}

// ------------------------------------------------------------------------------ lines of text

/// How the text around is set: size, line height, weight, colour.
#[derive(Debug, Clone, Copy)]
struct Prose {
    size: f32,
    line: f32,
    weight: u16,
    mono: bool,
    color: Color,
}

/// A style worked out against the text around it.
#[derive(Debug, Clone, PartialEq)]
struct Run {
    font: usize,
    size: f32,
    color: Color,
    /// How far the baseline is raised.
    raise: f32,
    /// The background's colour, and whether it is inline code's (a box around the letters).
    back: Option<Color>,
    code: bool,
    underline: Option<Color>,
    strike: bool,
    link: Option<Link>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum What {
    Char(char),
    Picture(usize),
    /// The place of a picture that could not be had.
    Missing,
    Break,
}

/// One character or picture of a paragraph.
#[derive(Debug, Clone, Copy)]
struct Cell {
    what: What,
    run: usize,
    adv: f32,
    /// Room before and after it (inline code's box).
    pre: f32,
    post: f32,
}

impl Cell {
    fn width(&self) -> f32 {
        self.pre + self.adv + self.post
    }

    fn is_space(&self) -> bool {
        self.what == What::Char(' ')
    }
}

/// A picture in a line, its size worked out.
struct Placed {
    picture: Arc<Picture>,
    w: f32,
    h: f32,
    middle: bool,
}

/// A paragraph's characters, ready to be cut into lines.
#[derive(Default)]
struct Cells {
    cells: Vec<Cell>,
    runs: Vec<Run>,
    pictures: Vec<Placed>,
}

impl Cells {
    /// The width of its widest line when nothing wraps.
    fn width(&self) -> f32 {
        self.cells.split(|c| c.what == What::Break).map(|l| l.iter().map(Cell::width).sum()).fold(0.0, f32::max)
    }
}

/// A line of text: its items from its top left corner.
struct LineBox {
    height: f32,
    width: f32,
    items: Vec<Item>,
    rtl: bool,
}

const TAB: usize = 4;
/// The most characters measured at once.
const WORD_MAX: usize = 200;

/// Inline code's room beside its letters.
const CODE_PAD: f32 = 4.0;

fn blend(over: Color, part: f32) -> Color {
    let m = |c: u8| (c as f32 * part + 255.0 * (1.0 - part)).round() as u8;
    Color(m(over.0), m(over.1), m(over.2))
}

fn run_of(style: &Style, prose: &Prose, look: &Look, in_code_block: bool) -> Run {
    let weight = if style.bold { 700 } else { prose.weight };
    let inline_code = style.code && !in_code_block;
    let scale = if inline_code { 0.875 } else { 1.0 } * if style.script == Script::Normal { 1.0 } else { 0.75 };
    let size = prose.size * scale;
    let color = style.color.unwrap_or(if style.link.is_some() { look.link } else { prose.color });
    Run {
        font: face(prose.mono || style.code, weight, style.italic),
        size,
        color: if style.mark.is_some() { look.text } else { color },
        raise: match style.script {
            Script::Normal => 0.0,
            Script::Super => size * 0.5,
            Script::Sub => -size * 0.25,
        },
        back: style.mark.or(inline_code.then_some(look.inline_code)),
        code: inline_code,
        underline: if style.link.is_some() { Some(blend(look.link, 0.4)) } else { style.underline.then_some(color) },
        strike: style.strike,
        link: style.link.clone(),
    }
}

/// The spans as characters with their widths. `width` and `height` are the room pictures have.
fn cells(spans: &[Span], prose: &Prose, look: &Look, code_block: bool, (width, height): (f32, f32), ty: &mut Type) -> Cells {
    let mut out = Cells::default();
    // the column in the line, for tab stops in code
    let mut col = 0;
    for span in spans {
        match span {
            Span::Text { text, style } => {
                let run = run_of(style, prose, look, code_block);
                push_text(&mut out, text, run, code_block, &mut col, ty);
            }
            Span::Image(image) => {
                let run = run_of(&Style { link: image.link.clone(), ..Style::default() }, prose, look, false);
                let Some(picture) = &image.picture else {
                    // the crossed-out frame and the description, as the preview shows it
                    let ix = add_run(&mut out, run.clone());
                    out.cells.push(Cell { what: What::Missing, run: ix, adv: prose.size, pre: 0.0, post: prose.size * 0.25 });
                    push_text(&mut out, &image.alt, run, false, &mut col, ty);
                    continue;
                };
                let (w, h) = image_size(image, width, height);
                let run = add_run(&mut out, run);
                out.cells.push(Cell { what: What::Picture(out.pictures.len()), run, adv: w, pre: 0.0, post: 0.0 });
                out.pictures.push(Placed { picture: picture.clone(), w, h, middle: image.middle });
            }
        }
    }
    out
}

fn add_run(out: &mut Cells, run: Run) -> usize {
    if out.runs.last() != Some(&run) {
        out.runs.push(run);
    }
    out.runs.len() - 1
}

fn push_text(out: &mut Cells, text: &str, run: Run, code_block: bool, col: &mut usize, ty: &mut Type) {
    let (font, size, code) = (run.font, run.size, run.code);
    let ix = add_run(out, run);
    let first = out.cells.len();
    let push = |out: &mut Cells, c: char, adv: f32| {
        out.cells.push(Cell { what: What::Char(c), run: ix, adv: adv * size, pre: 0.0, post: 0.0 });
    };
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if c == '\n' {
            out.cells.push(Cell { what: What::Break, run: ix, adv: 0.0, pre: 0.0, post: 0.0 });
            *col = 0;
            rest = &rest[1..];
        } else if c == '\r' {
            rest = &rest[1..];
        } else if c == ' ' || c.is_control() {
            let n = if c == '\t' && code_block { TAB - *col % TAB } else { 1 };
            let w = ty.word(font, " ")[0];
            for _ in 0..n {
                push(out, ' ', w);
            }
            *col += n;
            rest = &rest[c.len_utf8()..];
        } else {
            // (a "word" of a whole file, some encoded data, is measured in pieces)
            let long = rest.char_indices().nth(WORD_MAX).map_or(rest.len(), |(i, _)| i);
            let end = rest[..long].find(|c: char| c == ' ' || c.is_control()).unwrap_or(long);
            let word = &rest[..end];
            let adv = ty.word(font, word);
            for (c, a) in word.chars().zip(adv.iter()) {
                push(out, c, *a);
                *col += 1;
            }
            rest = &rest[end..];
        }
    }
    if code && out.cells.len() > first {
        out.cells[first].pre = CODE_PAD;
        if let Some(last) = out.cells.last_mut() {
            last.post = CODE_PAD;
        }
    }
}

/// A picture's size: what the document asks for, else its own, narrowed to the line and the page.
fn image_size(image: &Image, width: f32, height: f32) -> (f32, f32) {
    let (iw, ih) = (image.size.0.max(1.0), image.size.1.max(1.0));
    let px = |l: Length, whole: f32| match l {
        Length::Px(v) => v,
        Length::Part(p) => p * whole,
    };
    let (w, h) = match (image.width.map(|l| px(l, width)), image.height.map(|l| px(l, height))) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w * ih / iw),
        (None, Some(h)) => (h * iw / ih, h),
        (None, None) => (iw, ih),
    };
    let (w, h) = (w.max(1.0), h.max(1.0));
    let k = (width / w).min(height / h).min(1.0);
    (w * k, h * k)
}

/// Characters of scripts written without spaces: a line may break beside them.
fn is_wide(c: char) -> bool {
    super::is_wide(c) || matches!(c as u32, 0x3000..=0x303F | 0x20000..=0x3FFFD)
}

/// Whether a line may break between the two cells.
fn breaks_between(prev: Option<What>, a: What, b: What) -> bool {
    match (a, b) {
        (What::Char(' ' | '\u{200B}'), _) => true,
        (What::Picture(_), _) | (_, What::Picture(_)) => true,
        (What::Char(a), What::Char(b)) => {
            // (closing marks stay with what is before them, opening ones with what follows)
            let closes = "、。，．：；！？）」』】》〉”’,.!?:;)]}…ー".contains(b);
            let opens = "（「『【《〈“‘([{".contains(a);
            ((is_wide(a) || is_wide(b)) && !closes && !opens)
                || (matches!(a, '-' | '–' | '—') && b.is_alphabetic() && matches!(prev, Some(What::Char(p)) if p.is_alphanumeric()))
        }
        _ => false,
    }
}

/// Cuts a paragraph into lines at most `width` wide: at the last place that fits, else in the word.
/// Spaces at a line's end hang over the edge, as they are not seen.
fn break_lines(cells: &[Cell], width: f32) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let (mut start, mut w) = (0, 0.0f32);
    let mut brk: Option<usize> = None;
    let mut i = 0;
    while i < cells.len() {
        let c = &cells[i];
        if c.what == What::Break {
            out.push(start..i);
            start = i + 1;
            (w, brk) = (0.0, None);
            i += 1;
            continue;
        }
        if i > start && breaks_between((i >= 2).then(|| cells[i - 2].what), cells[i - 1].what, c.what) {
            brk = Some(i);
        }
        if w + c.width() > width + 0.01 && i > start && !c.is_space() {
            let end = brk.filter(|&b| b > start).unwrap_or(i);
            out.push(start..end);
            start = end;
            brk = None;
            w = cells[start..i].iter().map(Cell::width).sum();
            // (the part carried over may be too long itself: the character is looked at again)
            continue;
        }
        w += c.width();
        i += 1;
    }
    if start < cells.len() || out.is_empty() {
        out.push(start..cells.len());
    }
    out
}

fn is_rtl(c: char) -> bool {
    c >= '\u{0590}' && matches!(bidi_class(c), BidiClass::R | BidiClass::AL)
}

/// Whether `c` is drawn with the character before it and takes no room of its own: an accent, a vowel
/// over or under its letter (Thai, Hindi), a joiner, an emoji's skin tone, the next one of a family.
pub fn joins(before: Option<char>, c: char) -> bool {
    // (a joiner among letters leaves them their width)
    before == Some('\u{200D}') && c >= '\u{2190}'
        || matches!(c, '\u{200B}'..='\u{200F}' | '\u{1F3FB}'..='\u{1F3FF}')
        || !stands_alone(c) && bidi_class(c) == BidiClass::NSM
}

/// Letters among which there is no sign drawn with another one: Latin, Greek, Cyrillic, Chinese, Japanese and
/// Korean ones. Asking `bidi_class` for each letter took most of the time of a long document's layout.
fn stands_alone(c: char) -> bool {
    matches!(c as u32, 0..=0x02FF | 0x0370..=0x0482 | 0x048A..=0x058F | 0x30A0..=0xA66E | 0xAC00..=0xD7FF)
}

/// Whether letters like `c` are drawn in groups whose width is not the sum of their characters' (the
/// scripts of India and South-East Asia, emoji).
fn grouped(c: char) -> bool {
    matches!(c as u32, 0x0900..=0x109F | 0x1780..=0x17FF | 0x1950..=0x1CFF | 0xA8E0..=0xA8FF | 0xA980..=0xAADF | 0x2600..=0x27BF | 0x1F000..)
        && !matches!(c as u32, 0x20000..=0x3FFFF)
}

/// The sign of Indian scripts, Burmese and Khmer that ties its letter to the next one (a virama): the
/// two are drawn as one or change their shape.
pub fn ties(c: char) -> bool {
    matches!(c as u32, 0x0900..=0x0D7F if c as u32 & 0x7F == 0x4D) || matches!(c, '\u{0DCA}' | '\u{1039}' | '\u{17D2}')
}

/// `text` cut into stretches (byte ranges) of such letters (true) and of others.
pub fn stretches(text: &str) -> Vec<(Range<usize>, bool)> {
    let mut out: Vec<(Range<usize>, bool)> = Vec::new();
    let mut before = None;
    for (i, c) in text.char_indices() {
        let with_last = joins(before.replace(c), c) || matches!(c, '\u{FE00}'..='\u{FE0F}');
        let end = i + c.len_utf8();
        match out.last_mut() {
            Some((r, g)) if with_last || *g == grouped(c) => r.end = end,
            _ => out.push((i..end, grouped(c))),
        }
    }
    out
}

/// Signs of right-to-left text without its letters, as they stand from left to right: in the other
/// order, brackets turned round (among letters the text system does it itself).
fn mirrored(chars: &[char], advances: &[f32]) -> (String, Vec<f32>) {
    let pairs = ["()", "[]", "{}", "<>", "«»", "‹›"];
    let turned = |c: char| {
        let of = |p: &&str| {
            let (a, b) = (p.chars().next(), p.chars().nth(1));
            if a == Some(c) {
                b
            } else if b == Some(c) {
                a
            } else {
                None
            }
        };
        pairs.iter().find_map(of).unwrap_or(c)
    };
    // an emoji of several characters (a skin tone, a family, a flag) stays as it is
    let flag = |c: char| ('\u{1F1E6}'..='\u{1F1FF}').contains(&c);
    let mut groups: Vec<Range<usize>> = Vec::new();
    for (i, &c) in chars.iter().enumerate() {
        let joins = |g: &Range<usize>| joins(Some(chars[i - 1]), c) || flag(c) && g.len() == 1 && flag(chars[g.start]);
        match groups.last_mut() {
            Some(g) if joins(g) => g.end = i + 1,
            _ => groups.push(i..i + 1),
        }
    }
    let order = || groups.iter().rev().cloned().flatten();
    (order().map(|i| turned(chars[i])).collect(), order().map(|i| advances[i]).collect())
}

/// The cut lines, drawn: each stretch of one style in its place, right-to-left text in its order.
fn lines(p: &Cells, width: f32, prose: &Prose, ty: &mut Type) -> Vec<LineBox> {
    let base = ty.metrics(face(prose.mono, prose.weight, false));
    let (above, below) = {
        let (a, d) = (base.ascent * prose.size, base.descent * prose.size);
        let above = (prose.line - a - d) / 2.0 + a;
        (above, prose.line - above)
    };
    let char_of = |c: &Cell| match c.what {
        What::Char(c) => c,
        _ => '\u{FFFC}',
    };
    // the paragraph's direction: that of its first letter
    let rtl = p
        .cells
        .iter()
        .map(char_of)
        .map(bidi_class)
        .find(|c| matches!(c, BidiClass::L | BidiClass::R | BidiClass::AL))
        .is_some_and(|c| c != BidiClass::L);
    let any_rtl = rtl || p.cells.iter().any(|c| is_rtl(char_of(c)));
    let mut out = Vec::new();
    for range in break_lines(&p.cells, width) {
        let mut line = &p.cells[range];
        while line.last().is_some_and(Cell::is_space) {
            line = &line[..line.len() - 1];
        }
        // the line's height: taller where a picture or a raised letter needs it
        let (mut up, mut down) = (above, below);
        for c in line {
            if let What::Picture(i) = c.what {
                let pic = &p.pictures[i];
                let (u, d) = if pic.middle { (pic.h / 2.0 + prose.size * 0.25, pic.h / 2.0 - prose.size * 0.25) } else { (pic.h, 0.0) };
                (up, down) = (up.max(u), down.max(d));
            }
        }
        let mut b = LineBox { height: up + down, width: line.iter().map(Cell::width).sum(), items: Vec::new(), rtl };
        let mut backs = Vec::new();
        let mut x = 0.0;
        for (seg, turned) in segments(line, any_rtl.then_some(rtl), char_of) {
            let cells = &line[seg];
            let w: f32 = cells.iter().map(Cell::width).sum();
            draw_segment(cells, turned, p, (x, up), &mut b.items, &mut backs, ty);
            x += w;
        }
        // (the backgrounds under all of the line's text)
        backs.append(&mut b.items);
        b.items = backs;
        out.push(b);
    }
    out
}

/// A line's stretches of one style and one direction, from left to right, and whether each runs right
/// to left. `rtl` is the paragraph's direction, `None` when all of it runs left to right.
fn segments(line: &[Cell], rtl: Option<bool>, char_of: impl Fn(&Cell) -> char) -> Vec<(Range<usize>, bool)> {
    let by_style = |range: Range<usize>| {
        let mut out: Vec<Range<usize>> = Vec::new();
        for i in range {
            let text = |c: &Cell| matches!(c.what, What::Char(_));
            match out.last_mut() {
                Some(r) if line[r.start].run == line[i].run && text(&line[r.start]) && text(&line[i]) => r.end = i + 1,
                _ => out.push(i..i + 1),
            }
        }
        out
    };
    let Some(rtl) = rtl else {
        return by_style(0..line.len()).into_iter().map(|r| (r, false)).collect();
    };
    let text: String = line.iter().map(&char_of).collect();
    // each byte's cell
    let mut at = Vec::with_capacity(text.len());
    for (i, c) in text.chars().enumerate() {
        at.extend(std::iter::repeat_n(i, c.len_utf8()));
    }
    let info = ParagraphBidiInfo::new(&text, Some(if rtl { Level::rtl() } else { Level::ltr() }));
    let (levels, runs) = info.visual_runs(0..text.len());
    let mut out = Vec::new();
    for r in runs {
        let turned = levels[r.start].is_rtl();
        let mut segs = by_style(at[r.start]..at[r.end - 1] + 1);
        if turned {
            segs.reverse();
        }
        out.extend(segs.into_iter().map(|s| (s, turned)));
    }
    out
}

fn draw_segment(
    cells: &[Cell],
    turned: bool,
    p: &Cells,
    (x, baseline): (f32, f32),
    items: &mut Vec<Item>,
    backs: &mut Vec<Item>,
    ty: &mut Type,
) {
    let (Some(first), Some(last)) = (cells.first(), cells.last()) else { return };
    let run = &p.runs[first.run];
    if let Some(to @ (Link::Uri(_) | Link::Place(_))) = &run.link {
        let w = cells.iter().map(Cell::width).sum();
        let (y, h) = match first.what {
            What::Picture(i) => {
                let pic = &p.pictures[i];
                (if pic.middle { baseline - pic.h / 2.0 - run.size * 0.25 } else { baseline - pic.h }, pic.h)
            }
            _ => {
                let m = ty.metrics(run.font);
                (baseline - run.raise - m.ascent * run.size, (m.ascent + m.descent) * run.size)
            }
        };
        add_link(items, Rect { x, y, w, h }, to);
    }
    match first.what {
        What::Picture(i) => {
            let pic = &p.pictures[i];
            let y = if pic.middle { baseline - pic.h / 2.0 - run.size * 0.25 } else { baseline - pic.h };
            items.push(Item::Picture { rect: Rect { x, y, w: pic.w, h: pic.h }, picture: pic.picture.clone() });
        }
        What::Missing => missing_picture(x, baseline - run.size * 0.85, run.size, items),
        What::Break => {}
        What::Char(_) => {
            let text: String = cells
                .iter()
                .filter_map(|c| match c.what {
                    What::Char(c) if c != '\u{200B}' => Some(c),
                    _ => None,
                })
                .collect();
            let advances: Vec<f32> = cells.iter().filter(|c| c.what != What::Char('\u{200B}')).map(|c| c.adv).collect();
            let m = ty.metrics(run.font);
            let baseline = baseline - run.raise;
            let w: f32 = cells.iter().map(Cell::width).sum();
            let inner_x = x + if turned { last.post } else { first.pre };
            let inner_w = w - first.pre - last.post;
            if let Some(color) = run.back {
                // (inline code's box reaches a little over the capitals and as far under the line)
                let (top, bottom, radius) = if run.code {
                    let pad = run.size * 0.125 + m.descent * run.size / 2.0;
                    (m.cap * run.size + pad, pad, 3.0)
                } else {
                    (m.ascent * run.size, m.descent * run.size, 0.0)
                };
                backs.push(Item::Fill { rect: Rect { x, y: baseline - top, w, h: top + bottom }, color, radius });
            }
            let mut rule = |y: f32, color: Color| {
                let h = (run.size / 16.0).max(0.75);
                backs.push(Item::Fill { rect: Rect { x: inner_x, y, w: inner_w, h }, color, radius: 0.0 });
            };
            if let Some(color) = run.underline {
                rule(baseline + run.size * 0.12, color);
            }
            if run.strike {
                rule(baseline - run.size * 0.3, run.color);
            }
            if text.is_empty() {
                return;
            }
            let mut put = |x: f32, text: String, advances: &[f32]| {
                items.push(Item::Text(Text {
                    x,
                    top: baseline - m.ascent * run.size,
                    baseline,
                    size: run.size,
                    height: (m.ascent + m.descent) * run.size,
                    text,
                    advances: advances.to_vec(),
                    font: run.font,
                    color: run.color,
                }));
            };
            if !turned {
                return put(inner_x, text, &advances);
            }
            // what stands before the first letter and after the last one goes on its own: Windows would
            // put a space or a full stop there on the wrong side, as in left-to-right text
            let chars: Vec<char> = text.chars().collect();
            let from = chars.iter().position(|&c| is_rtl(c)).unwrap_or(chars.len());
            let mut to = chars.iter().rposition(|&c| is_rtl(c)).map_or(from, |i| i + 1);
            while to < chars.len() && bidi_class(chars[to]) == BidiClass::NSM {
                to += 1;
            }
            let mut x = inner_x;
            for part in [to..chars.len(), from..to, 0..from] {
                if part.is_empty() {
                    continue;
                }
                let (chars, advances) = (&chars[part.clone()], &advances[part.clone()]);
                if part == (from..to) {
                    put(x, chars.iter().collect(), advances);
                } else {
                    let (text, advances) = mirrored(chars, advances);
                    put(x, text, &advances);
                }
                x += advances.iter().sum::<f32>();
            }
        }
    }
}

/// A link's area in a line, one with the piece before it when that is of the same link (bold words in
/// it, say).
fn add_link(items: &mut Vec<Item>, r: Rect, to: &Link) {
    let last = items.iter_mut().rev().find_map(|i| match i {
        Item::Link { rect, to } => Some((rect, &*to)),
        _ => None,
    });
    match last {
        Some((l, link)) if link == to && (l.x + l.w - r.x).abs() < 0.1 => {
            let bottom = (l.y + l.h).max(r.y + r.h);
            l.y = l.y.min(r.y);
            (l.w, l.h) = (r.x + r.w - l.x, bottom - l.y);
        }
        _ => items.push(Item::Link { rect: r, to: to.clone() }),
    }
}

/// A heading's words for the outline.
fn plain(spans: &[Span]) -> String {
    let text: String = spans
        .iter()
        .map(|s| match s {
            Span::Text { text, .. } => text.as_str(),
            Span::Image(i) => i.alt.as_str(),
        })
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A picture frame crossed out, as the preview draws a picture it cannot show.
fn missing_picture(x: f32, y: f32, side: f32, items: &mut Vec<Item>) {
    let (inset, inner) = (side * 0.125, side * 0.75);
    let at = |px: f32, py: f32| (x + inset + inner * px, y + inset + inner * py);
    let (width, color) = ((side / 12.0).max(0.75), Color(0x60, 0x60, 0x60));
    for points in [
        vec![at(0.0, 0.0), at(1.0, 0.0), at(1.0, 1.0), at(0.0, 1.0), at(0.0, 0.0)],
        vec![at(0.0, 0.8), at(0.35, 0.45), at(0.6, 0.7), at(1.0, 0.4)],
        vec![at(-0.1, -0.1), at(1.1, 1.1)],
    ] {
        items.push(Item::Line { points, width, color });
    }
}

// ----------------------------------------------------------------------------------- strips

/// A piece of the document that is not cut: a line, a table's row.
struct Strip {
    height: f32,
    /// Room above it, dropped at a page's top.
    gap: f32,
    /// `x` in the text's width, `y` from the strip's top.
    items: Vec<Item>,
    /// It stays on the page of the strip after it.
    keep: bool,
    /// It starts a page.
    new_page: bool,
    decor: Rc<[usize]>,
    /// The table whose head comes again above it at a page's top.
    table: Option<usize>,
    at: Option<usize>,
}

/// What runs along several strips.
enum Decor {
    /// A quote's line at the left.
    Bar { x: f32, w: f32, color: Color },
    /// A code block's background and border.
    Panel { x: f32, w: f32, fill: Color, border: Color },
    /// A table's frame and the lines between its columns.
    Frame { x: f32, w: f32, columns: Vec<f32>, border: Color, radius: f32 },
}

impl Decor {
    /// The room it keeps where a page ends or begins inside it.
    fn pad(&self) -> f32 {
        if matches!(self, Decor::Panel { .. }) { PANEL_PAD } else { 0.0 }
    }
}

/// Where blocks are laid out: their left edge and width, and what they inherit.
#[derive(Clone)]
struct Place {
    x: f32,
    w: f32,
    color: Color,
    align: Option<Align>,
    /// How deep in lists.
    depth: usize,
    decor: Rc<[usize]>,
}

impl Place {
    fn inside(&self, left: f32, decor: usize) -> Place {
        let mut d = self.decor.to_vec();
        d.push(decor);
        Place { x: self.x + left, w: (self.w - left).max(20.0), decor: d.into(), ..self.clone() }
    }
}

struct Flow<'a, 'b> {
    ty: &'a mut Type<'b>,
    look: Look,
    /// The page's height: a picture is not taller, and a row taller than most of it is cut.
    page_h: f32,
    strips: Vec<Strip>,
    decors: Vec<Decor>,
    /// Each table's head: the strips that come again on its later pages.
    heads: Vec<Range<usize>>,
    gap: f32,
    at: Option<usize>,
    new_page: bool,
}

/// A heading's size, line height and the gap above it, against the text's size and its own.
fn heading_metrics(level: u8) -> (f32, f32, f32) {
    match level {
        1 => (1.8, 1.25, 1.1),
        2 => (4.0 / 3.0, 1.35, 1.6),
        3 => (17.0 / 15.0, 1.35, 1.4),
        4 => (1.0, 1.35, 1.4),
        5 => (14.0 / 15.0, 1.35, 1.4),
        _ => (13.0 / 15.0, 1.35, 1.4),
    }
}

/// The gaps a block wants above and below it (two that meet are not added: the larger counts).
fn margins(kind: &Kind, depth: usize) -> (f32, f32) {
    match kind {
        Kind::Heading { level, .. } => {
            let (size, _, gap) = heading_metrics(*level);
            (if depth > 0 { 0.0 } else { BODY * size * gap }, BODY * size * 0.35)
        }
        Kind::Rule => (if depth > 0 { 0.0 } else { RULE_GAP }, RULE_GAP),
        Kind::Group { blocks, .. } => {
            let first = blocks.first().map_or(0.0, |b| margins(&b.kind, depth).0);
            (first, blocks.last().map_or(0.0, |b| margins(&b.kind, depth).1))
        }
        _ => (0.0, PARAGRAPH_GAP),
    }
}

impl Flow<'_, '_> {
    fn body_prose(&self, p: &Place) -> Prose {
        Prose { size: BODY, line: BODY * LINE, weight: 400, mono: false, color: p.color }
    }

    fn strip(&mut self, p: &Place, height: f32, items: Vec<Item>) -> &mut Strip {
        let strip = Strip {
            height,
            gap: std::mem::take(&mut self.gap),
            items,
            keep: false,
            new_page: std::mem::take(&mut self.new_page),
            decor: p.decor.clone(),
            table: None,
            at: self.at.take(),
        };
        self.strips.push(strip);
        self.strips.last_mut().expect("just pushed")
    }

    /// Lines of text as strips, lined up in the place's width.
    fn text(&mut self, p: &Place, lines: Vec<LineBox>, keep: bool) {
        let n = lines.len();
        for (i, l) in lines.into_iter().enumerate() {
            let dx = p.x + shift(p.align, l.rtl, p.w - l.width);
            let items = l.items.iter().map(|it| it.placed(1.0, dx, 0.0)).collect();
            // (no line of a paragraph alone at a page's end or start)
            self.strip(p, l.height, items).keep = keep || (n > 1 && (i == 0 || i + 2 == n));
        }
    }

    fn paragraph(&mut self, p: &Place, spans: &[Span], prose: &Prose, keep: bool) {
        let c = cells(spans, prose, &self.look, false, (p.w, self.page_h - prose.line), self.ty);
        let lines = lines(&c, p.w, prose, self.ty);
        self.text(p, lines, keep);
    }

    /// Blocks one under the other. The first one takes the gap that is already open above them.
    fn blocks(&mut self, p: &Place, blocks: &[Block]) {
        let mut prev: Option<&Kind> = None;
        for b in blocks {
            let (top, _) = margins(&b.kind, p.depth);
            if let Some(prev) = prev {
                let below = margins(prev, p.depth).1;
                let gap = match (prev, &b.kind) {
                    // (a heading under another belongs to it)
                    (Kind::Heading { .. }, Kind::Heading { level, .. }) => below + BODY * heading_metrics(*level).0 * 0.25,
                    _ => below.max(top),
                };
                self.gap = if p.depth > 0 { 0.0 } else { gap };
            }
            if b.at.is_some() {
                self.at = b.at;
            }
            let before = self.strips.len();
            self.block(p, &b.kind);
            if self.strips.len() > before {
                prev = Some(&b.kind);
            }
        }
        self.gap = 0.0;
    }

    fn block(&mut self, p: &Place, kind: &Kind) {
        match kind {
            Kind::Paragraph(spans) => {
                if !spans.is_empty() {
                    self.paragraph(p, spans, &self.body_prose(p), false);
                }
            }
            Kind::Heading { level, spans } => {
                let (size, line, _) = heading_metrics(*level);
                let size = BODY * size;
                let color = if *level >= 6 { self.look.muted } else { p.color };
                let from = self.strips.len();
                self.paragraph(p, spans, &Prose { size, line: size * line, weight: 600, mono: false, color }, true);
                let title = plain(spans);
                if let Some(first) = self.strips.get_mut(from).filter(|_| !title.is_empty()) {
                    first.items.push(Item::Heading { y: 0.0, level: *level, title: title.into() });
                }
            }
            Kind::Quote(blocks) => {
                self.decors.push(Decor::Bar { x: p.x, w: 2.0, color: self.look.border });
                let mut inner = p.inside(2.0 + BODY * 0.9, self.decors.len() - 1);
                inner.color = self.look.muted;
                self.blocks(&inner, blocks);
            }
            Kind::Alert { color, icon, title, blocks } => self.alert(p, *color, icon.as_ref(), title, blocks),
            Kind::List { ordered, start, items } => self.list(p, *ordered, *start, items),
            Kind::Code { lang, spans } => self.code(p, lang, spans),
            Kind::Table { aligns, rows } => self.table(p, aligns, rows),
            Kind::Rule => {
                let rect = Rect { x: p.x, y: 0.0, w: p.w, h: 1.0 };
                let color = self.look.border;
                self.strip(p, 1.0, vec![Item::Fill { rect, color, radius: 0.0 }]);
            }
            Kind::Group { align, indent, blocks } => {
                let left = if *indent { LIST_INDENT } else { 0.0 };
                let inner = Place { x: p.x + left, w: p.w - left, align: align.or(p.align), ..p.clone() };
                self.blocks(&inner, blocks);
            }
            Kind::Grid(rows) => self.grid(p, rows),
            Kind::Tree(rows) => self.tree(p, rows),
        }
    }

    fn alert(&mut self, p: &Place, color: Color, icon: Option<&Arc<Picture>>, title: &str, blocks: &[Block]) {
        self.decors.push(Decor::Bar { x: p.x, w: 2.0, color });
        let inner = p.inside(2.0 + 12.0, self.decors.len() - 1);
        self.strip(&inner, 4.0, Vec::new()).keep = true;
        let prose = Prose { weight: 600, color, ..self.body_prose(p) };
        let side = 16.0;
        let left = if icon.is_some() { side + 8.0 } else { 0.0 };
        let spans = [Span::Text { text: title.into(), style: Style::default() }];
        let head = Place { x: inner.x + left, w: inner.w - left, align: None, ..inner.clone() };
        let from = self.strips.len();
        self.paragraph(&head, &spans, &prose, true);
        if let Some(icon) = icon {
            let rect = Rect { x: inner.x, y: (prose.line - side) / 2.0, w: side, h: side };
            self.strips[from].items.push(Item::Picture { rect, picture: icon.clone() });
        }
        if !blocks.is_empty() {
            self.gap = 8.0;
            self.blocks(&inner, blocks);
        }
        if let Some(last) = self.strips.last_mut() {
            last.keep = true;
        }
        self.strip(&inner, 4.0, Vec::new());
    }

    fn list(&mut self, p: &Place, ordered: bool, start: u32, items: &[ListItem]) {
        for (ix, item) in items.iter().enumerate() {
            if ix > 0 {
                self.gap = BODY * 0.25;
            }
            let prose = self.body_prose(p);
            let mut marker = Vec::new();
            let left = if let Some(checked) = item.checked {
                self.check_box(p.x, prose.line, checked, &mut marker);
                15.0 + 8.0
            } else {
                let text = if ordered { ordinal(start + ix as u32, p.depth, start) } else { BULLETS[p.depth.min(4)].to_string() };
                let spans = [Span::Text { text, style: Style { color: Some(self.look.muted), ..Style::default() } }];
                let c = cells(&spans, &prose, &self.look, false, (p.w, self.page_h), self.ty);
                let pad = LIST_INDENT * 0.3;
                let left = LIST_INDENT.max(c.width() + pad);
                for l in lines(&c, f32::MAX, &prose, self.ty) {
                    marker.extend(l.items.iter().map(|i| i.placed(1.0, p.x + left - pad - l.width, 0.0)));
                }
                left
            };
            let color = if item.checked == Some(true) { self.look.muted } else { p.color };
            let inner = Place { x: p.x + left, w: (p.w - left).max(20.0), color, depth: p.depth + 1, ..p.clone() };
            let from = self.strips.len();
            self.blocks(&inner, &item.blocks);
            if self.strips.len() == from {
                self.strip(p, prose.line, Vec::new());
            }
            self.strips[from].items.append(&mut marker);
        }
    }

    /// A task's box, ticked when done.
    fn check_box(&self, x: f32, line: f32, checked: bool, items: &mut Vec<Item>) {
        let side = 15.0;
        let y = (line - side) / 2.0;
        let rect = Rect { x, y, w: side, h: side };
        if !checked {
            items.push(Item::Frame { rect, width: 1.25, color: self.look.muted, radius: 4.0 });
            return;
        }
        items.push(Item::Fill { rect, color: self.look.link, radius: 4.0 });
        // (gpui-base's tick, in a box of 12 px in the middle)
        let at = |px: f32, py: f32| (x + 1.5 + px * 0.75, y + 1.5 + py * 0.75);
        items.push(Item::Line { points: vec![at(3.25, 8.25), at(6.25, 11.25), at(12.75, 4.25)], width: 1.35, color: Color::WHITE });
    }

    fn code(&mut self, p: &Place, lang: &str, spans: &[Span]) {
        self.decors.push(Decor::Panel { x: p.x, w: p.w, fill: self.look.code, border: self.look.border });
        let mut inner = p.inside(17.0, self.decors.len() - 1);
        inner.w = (inner.w - 17.0).max(20.0);
        inner.align = Some(Align::Left);
        let mut label = Vec::new();
        if !lang.is_empty() {
            let prose = Prose { size: SMALL, line: 16.0, weight: 400, mono: false, color: self.look.muted };
            let spans = [Span::Text { text: lang.into(), style: Style::default() }];
            let c = cells(&spans, &prose, &self.look, false, (inner.w, self.page_h), self.ty);
            if let Some(l) = lines(&c, f32::MAX, &prose, self.ty).first() {
                label.extend(l.items.iter().map(|i| i.placed(1.0, p.x + p.w - 13.0 - l.width, 7.0)));
            }
        }
        self.strip(&inner, if lang.is_empty() { 14.0 } else { 28.0 }, label).keep = true;
        let prose = Prose { size: CODE_TEXT, line: CODE_TEXT * CODE_LINE, weight: 400, mono: true, color: self.look.text };
        let c = cells(spans, &prose, &self.look, true, (inner.w, self.page_h), self.ty);
        let lines = lines(&c, inner.w, &prose, self.ty);
        self.text(&inner, lines, false);
        if let Some(last) = self.strips.last_mut() {
            last.keep = true;
        }
        self.strip(&inner, 14.0, Vec::new());
    }

    // --------------------------------------------------------------------------- tables

    /// A Markdown table: the columns as wide as their text, sharing what is left of the page's width;
    /// when they do not fit, the widest ones wrap.
    fn table(&mut self, p: &Place, aligns: &[Align], rows: &[Vec<Vec<Span>>]) {
        const PAD_X: f32 = 12.0;
        const PAD_Y: f32 = 7.0;
        let count = rows.iter().map(Vec::len).max().unwrap_or(0);
        if count == 0 {
            return;
        }
        let look = self.look;
        let prose = |head: bool| Prose {
            size: TABLE_TEXT,
            line: TABLE_TEXT * LINE,
            weight: 400,
            mono: false,
            color: if head { look.table_head_text } else { p.color },
        };
        let room = (p.w, self.page_h * 0.5);
        let rows: Vec<Vec<Cells>> = rows
            .iter()
            .enumerate()
            .map(|(r, row)| row.iter().map(|c| cells(c, &prose(r == 0), &look, false, room, self.ty)).collect())
            .collect();
        let mut natural = vec![48.0f32; count];
        for row in &rows {
            for (w, c) in natural.iter_mut().zip(row) {
                *w = w.max(c.width() + 2.0 * PAD_X + 1.0);
            }
        }
        let widths = column_widths(&natural, p.w);
        let body = rows
            .iter()
            .enumerate()
            .map(|(r, row)| {
                row.iter().zip(&widths).map(|(c, w)| lines(c, (w - 2.0 * PAD_X).max(1.0) + 0.05, &prose(r == 0), self.ty)).collect()
            })
            .collect();
        self.rows(p, &widths, body, aligns, (PAD_X, PAD_Y), RADIUS, look.table_head, None);
    }

    /// A CSV file: columns as wide as their text up to the preview's limit, longer cells wrapped.
    /// Columns that do not fit beside each other go on on further pages, after all rows of the first
    /// ones, as a spreadsheet prints.
    fn grid(&mut self, p: &Place, rows: &[(usize, Vec<String>)]) {
        const PAD: (f32, f32) = (8.0, 4.0);
        let look = self.look;
        let mut natural = grid_widths(rows, GRID_COLUMN_MAX, self.ty);
        // long texts wrap in columns of the preview's greatest width, or wider when the page has room
        let room = p.w - natural.iter().sum::<f32>();
        if room > 0.0 {
            let full = grid_widths(rows, p.w, self.ty);
            let missing: Vec<f32> = full.iter().zip(&natural).map(|(f, n)| (f - n).max(0.0)).collect();
            let share = (room / missing.iter().sum::<f32>().max(1.0)).min(1.0);
            for (w, m) in natural.iter_mut().zip(missing) {
                *w += m * share;
            }
        }
        let mut from = 0;
        while from < natural.len() {
            // the columns that fit, at least one
            let (mut to, mut w) = (from, 0.0);
            while to < natural.len() && (to == from || w + natural[to] <= p.w + 0.01) {
                w += natural[to];
                to += 1;
            }
            let widths: Vec<f32> = natural[from..to].iter().map(|w| w.min(p.w)).collect();
            let place = Place { w: widths.iter().sum(), ..p.clone() };
            let mut body = Vec::with_capacity(rows.len());
            for (r, (_, row)) in rows.iter().enumerate() {
                let prose = grid_prose(r == 0, look.text);
                let mut out = Vec::with_capacity(to - from);
                for (w, text) in widths.iter().zip(row.iter().skip(from)) {
                    let spans = [Span::Text { text: text.clone(), style: Style::default() }];
                    let c = cells(&spans, &prose, &look, false, (*w, self.page_h), self.ty);
                    out.push(lines(&c, w - 2.0 * PAD.0 + 0.05, &prose, self.ty));
                }
                body.push(out);
            }
            self.new_page = from > 0;
            let ats = (from == 0).then_some(rows);
            self.rows(&place, &widths, body, &[], PAD, 0.0, look.table_head, ats);
            from = to;
        }
    }

    /// A table's rows as strips, with its frame, the lines between the cells and the head's
    /// background.
    #[allow(clippy::too_many_arguments)]
    fn rows(
        &mut self,
        p: &Place,
        widths: &[f32],
        rows: Vec<Vec<Vec<LineBox>>>,
        aligns: &[Align],
        (pad_x, pad_y): (f32, f32),
        radius: f32,
        head: Color,
        ats: Option<&[(usize, Vec<String>)]>,
    ) {
        let look = self.look;
        let lefts: Vec<f32> = widths
            .iter()
            .scan(p.x, |x, w| {
                let left = *x;
                *x += w;
                Some(left)
            })
            .collect();
        self.decors.push(Decor::Frame { x: p.x, w: p.w, columns: lefts[1..].to_vec(), border: look.border, radius });
        let inner = p.inside(0.0, self.decors.len() - 1);
        let table = self.heads.len();
        let first = self.strips.len();
        self.heads.push(first..first);
        let count = rows.len();
        for (r, row) in rows.into_iter().enumerate() {
            if let Some(ats) = ats {
                self.at = Some(ats[r].0);
            }
            let heights: Vec<f32> = row.iter().map(|c| c.iter().map(|l| l.height).sum()).collect();
            let height = heights.iter().copied().fold(0.0, f32::max).max(1.0) + 2.0 * pad_y;
            let place = |l: &LineBox, col: usize, y: f32| {
                let slack = widths[col] - 2.0 * pad_x - l.width;
                let dx = lefts[col] + pad_x + shift(aligns.get(col).copied(), l.rtl, slack);
                l.items.iter().map(|i| i.placed(1.0, dx, y)).collect::<Vec<_>>()
            };
            let rule = Item::Fill { rect: Rect { x: p.x, y: 0.0, w: p.w, h: 1.0 }, color: look.border, radius: 0.0 };
            if height <= self.page_h * 0.6 || r == 0 {
                let mut items = Vec::new();
                if r == 0 {
                    // (square at the bottom: the rows go on under it)
                    let rect = Rect { x: p.x, y: 0.0, w: p.w, h: height };
                    items.push(Item::Fill { rect, color: head, radius });
                    if radius > 0.0 && count > 1 {
                        let rect = Rect { y: height / 2.0, h: height / 2.0, ..rect };
                        items.push(Item::Fill { rect, color: head, radius: 0.0 });
                    }
                } else {
                    items.push(rule);
                }
                for (col, cell) in row.iter().enumerate() {
                    // a cell's text is in the middle of its row
                    let mut y = (height - heights[col]) / 2.0;
                    for l in cell {
                        items.extend(place(l, col, y));
                        y += l.height;
                    }
                }
                let strip = self.strip(&inner, height, items);
                strip.table = (r > 0).then_some(table);
                strip.keep = r == 0 && count > 1;
                if r == 0 {
                    self.heads[table] = first..first + 1;
                }
                continue;
            }
            // a row taller than most of a page: line by line, so that it can go on on the next one
            let n = row.iter().map(Vec::len).max().unwrap_or(0);
            for k in 0..n {
                let h = row.iter().filter_map(|c| c.get(k)).map(|l| l.height).fold(0.0, f32::max);
                let (above, below) = (if k == 0 { pad_y } else { 0.0 }, if k + 1 == n { pad_y } else { 0.0 });
                let mut items = if k == 0 { vec![rule.clone()] } else { Vec::new() };
                for (col, cell) in row.iter().enumerate() {
                    if let Some(l) = cell.get(k) {
                        items.extend(place(l, col, above));
                    }
                }
                self.strip(&inner, above + h + below, items).table = Some(table);
            }
        }
    }

    // --------------------------------------------------------------------------- JSON

    fn tree(&mut self, p: &Place, rows: &[TreeRow]) {
        const ROW: f32 = 22.0;
        let look = self.look;
        let prose = Prose { size: SMALL, line: SMALL * LINE, weight: 400, mono: false, color: look.text };
        let one_line = |s: &str| s.replace(['\n', '\r', '\t'], " ");
        for row in rows {
            // (a deep node keeps room for its text)
            let x = p.x + (row.depth as f32 * 16.0).min(p.w * 0.6);
            let left = 14.0 + 4.0;
            let color = |c| Style { color: Some(c), ..Style::default() };
            let mut spans = Vec::new();
            if !row.label.is_empty() {
                spans.push(Span::Text { text: one_line(&row.label), style: color(look.muted) });
            }
            spans.push(Span::Text { text: one_line(&row.text), style: color(row.color) });
            let place = Place { x: x + left, w: p.x + p.w - x - left, align: Some(Align::Left), ..p.clone() };
            let c = cells(&spans, &prose, &look, false, (place.w, self.page_h), self.ty);
            let from = self.strips.len();
            let lines = lines(&c, place.w, &prose, self.ty);
            let pad = (ROW - prose.line) / 2.0;
            let n = lines.len();
            self.text(&place, lines, false);
            // (a row is 22 px tall; a wrapped one has that room above its first and below its last line)
            for i in &mut self.strips[from].items {
                *i = i.placed(1.0, 0.0, pad);
            }
            self.strips[from].height += pad;
            self.strips[from + n - 1].height += pad;
            if let Some(open) = row.open {
                let (cx, cy, r) = (x + 7.0, ROW / 2.0, 3.0);
                let points = if open {
                    vec![(cx - r, cy - r / 2.0), (cx, cy + r / 2.0), (cx + r, cy - r / 2.0)]
                } else {
                    vec![(cx - r / 2.0, cy - r), (cx + r / 2.0, cy), (cx - r / 2.0, cy + r)]
                };
                self.strips[from].items.push(Item::Line { points, width: 1.1, color: look.muted });
            }
        }
    }
}

fn grid_prose(head: bool, color: Color) -> Prose {
    Prose { size: SMALL, line: SMALL * LINE, weight: if head { 600 } else { 400 }, mono: false, color }
}

/// The CSV table's columns as wide as their widest cell, within the preview's limits.
fn grid_widths(rows: &[(usize, Vec<String>)], max: f32, ty: &mut Type) -> Vec<f32> {
    let count = rows.iter().map(|r| r.1.len()).max().unwrap_or(0);
    let mut widths = vec![GRID_COLUMN_MIN; count];
    for (r, (_, row)) in rows.iter().enumerate() {
        let prose = grid_prose(r == 0, Color::BLACK);
        for (w, text) in widths.iter_mut().zip(row) {
            if *w < max {
                let spans = [Span::Text { text: text.clone(), style: Style::default() }];
                let c = cells(&spans, &prose, &Look::default(), false, (1.0, 1.0), ty);
                *w = w.max(c.width()).min(max);
            }
        }
    }
    widths.iter().map(|w| w.ceil() + 16.0 + 1.0).collect()
}

/// A table's columns in `room`: their own widths and a share of what is left, or, when they do not
/// fit, all down to one common width, the narrower ones keeping theirs.
fn column_widths(natural: &[f32], room: f32) -> Vec<f32> {
    let total: f32 = natural.iter().sum();
    if total <= room {
        return natural.iter().map(|w| w * room / total).collect();
    }
    let mut sorted = natural.to_vec();
    sorted.sort_by(f32::total_cmp);
    // the narrowest keep their width as long as an equal share of the rest is wider
    let (mut left, mut n) = (room, sorted.len());
    let mut cap = left / n as f32;
    for w in sorted {
        cap = left / n as f32;
        if w > cap {
            break;
        }
        left -= w;
        n -= 1;
    }
    natural.iter().map(|w| w.min(cap)).collect()
}

/// How far a line is moved right in the room it leaves: by its alignment, else by the direction its
/// text runs in.
fn shift(align: Option<Align>, rtl: bool, slack: f32) -> f32 {
    let slack = slack.max(0.0);
    match align {
        Some(Align::Left) => 0.0,
        Some(Align::Center) => slack / 2.0,
        Some(Align::Right) => slack,
        None if rtl => slack,
        None => 0.0,
    }
}

/// An ordered item's marker: numbers, letters in the lists inside (as the preview has them).
fn ordinal(n: u32, depth: usize, start: u32) -> String {
    if depth == 0 || start == 0 {
        return format!("{n}.");
    }
    let first = if depth == 1 { b'A' } else { b'a' };
    let mut letters = Vec::new();
    let mut n = n;
    while n > 0 {
        n -= 1;
        letters.push((first + (n % 26) as u8) as char);
        n /= 26;
    }
    letters.iter().rev().collect::<String>() + "."
}

// ------------------------------------------------------------------------------------ pages

/// Lays the preview out on pages. `cursor` is a place in the document, as the blocks' `at`.
pub fn layout(doc: &Doc, cursor: usize, setup: &Setup, shaper: &mut dyn Shaper) -> Layout {
    let g = geometry(setup);
    let mut ty = Type::new(shaper);
    let scale = if !setup.fit_width {
        setup.scale.clamp(SCALE_MIN as f32 / 100.0, SCALE_MAX as f32 / 100.0)
    } else if let [Block { kind: Kind::Grid(rows), .. }] = doc.blocks.as_slice() {
        // (only a CSV table can be wider than the page: everything else wraps)
        let total: f32 = grid_widths(rows, GRID_COLUMN_MAX, &mut ty).iter().sum();
        (g.body.w / (total.max(1.0) * MM_PER_PX)).clamp(FIT_MIN, 1.0)
    } else {
        1.0
    };
    // from here on in the preview's pixels
    let px = MM_PER_PX * scale;
    let (w, h) = (g.body.w / px, g.body.h / px);
    let mut flow = Flow {
        ty: &mut ty,
        look: doc.look,
        page_h: h,
        strips: Vec::new(),
        decors: Vec::new(),
        heads: Vec::new(),
        gap: 0.0,
        at: None,
        new_page: false,
    };
    let place = Place { x: 0.0, w, color: doc.look.text, align: None, depth: 0, decor: Rc::new([]) };
    flow.blocks(&place, &doc.blocks);
    let (pages, cursor_page) = compose(&flow.strips, &flow.decors, &flow.heads, h, cursor);
    let pages = pages
        .into_iter()
        .map(|items| Page { lines: Vec::new(), items: items.iter().map(|i| i.placed(px, g.body.x, g.body.y)).collect() })
        .collect();
    Layout {
        page_mm: g.page_mm,
        cell_scale: g.cell_scale,
        font_mm: BODY * px,
        hf_font_mm: g.hf_font_mm,
        body_top: g.body.y,
        body_left: g.body.x,
        body_width: g.body.w,
        header_top: g.header_top,
        footer_top: g.footer_top,
        gutter_em: 0.0,
        pages,
        cursor_page,
    }
}

/// A page being filled.
#[derive(Default)]
struct Sheet {
    items: Vec<Item>,
    /// Each decor on it, from where to where.
    spans: Vec<(usize, f32, f32)>,
    y: f32,
    /// Nothing is on it but repeated heads.
    empty: bool,
}

impl Sheet {
    fn put(&mut self, s: &Strip, top: f32) {
        for &d in s.decor.iter() {
            match self.spans.iter_mut().find(|e| e.0 == d) {
                Some(e) => e.2 = top + s.height,
                None => self.spans.push((d, top, top + s.height)),
            }
        }
        self.items.extend(s.items.iter().map(|i| i.placed(1.0, 0.0, top)));
        self.y = top + s.height;
    }

    /// The finished page: what is behind the strips, the strips, the frames over them.
    fn finish(mut self, decors: &[Decor]) -> Vec<Item> {
        let mut out = Vec::new();
        let mut over = Vec::new();
        self.spans.sort_by_key(|s| s.0);
        for (d, y0, y1) in self.spans {
            let rect = |x: f32, w: f32| Rect { x, y: y0, w, h: y1 - y0 };
            match &decors[d] {
                Decor::Bar { x, w, color } => out.push(Item::Fill { rect: rect(*x, *w), color: *color, radius: 0.0 }),
                Decor::Panel { x, w, fill, border } => {
                    out.push(Item::Fill { rect: rect(*x, *w), color: *fill, radius: RADIUS });
                    out.push(Item::Frame { rect: rect(*x, *w), width: 1.0, color: *border, radius: RADIUS });
                }
                Decor::Frame { x, w, columns, border, radius } => {
                    for c in columns {
                        over.push(Item::Fill { rect: rect(c - 0.5, 1.0), color: *border, radius: 0.0 });
                    }
                    over.push(Item::Frame { rect: rect(*x, *w), width: 1.0, color: *border, radius: *radius });
                }
            }
        }
        out.append(&mut self.items);
        out.append(&mut over);
        out
    }
}

/// Fills pages `h` tall with the strips; also the page with the cursor.
fn compose(strips: &[Strip], decors: &[Decor], heads: &[Range<usize>], h: f32, cursor: usize) -> (Vec<Vec<Item>>, usize) {
    let mut pages: Vec<Vec<Item>> = Vec::new();
    let mut page = Sheet { empty: true, ..Sheet::default() };
    // the last block that starts at or before the cursor
    let mut cursor_at: Option<(usize, usize)> = None;
    let pad = |s: &Strip| s.decor.iter().map(|&d| decors[d].pad()).sum::<f32>();
    for (i, s) in strips.iter().enumerate() {
        // what must be on one page with it: the strips it is kept with and the first after them
        let mut need = s.gap + s.height;
        let mut last = i;
        while strips[last].keep && last + 1 < strips.len() && need <= h {
            last += 1;
            need += strips[last].gap + strips[last].height;
        }
        // (a group taller than a page is cut like anything else)
        let need = if need > h { s.gap + s.height } else { need };
        // (room for the panel's edge, unless the panel ends there)
        let ends = |d: &usize| strips.get(last + 1).is_none_or(|n| !n.decor.contains(d));
        let edge: f32 = strips[last].decor.iter().filter(|d| !ends(d)).map(|&d| decors[d].pad()).sum();
        if !page.empty && (s.new_page || page.y + need + edge > h + 0.01) {
            // a panel that goes on keeps some room under its last line
            let before = &strips[i - 1];
            for e in page.spans.iter_mut().filter(|e| before.decor.contains(&e.0) && s.decor.contains(&e.0)) {
                e.2 += decors[e.0].pad();
            }
            pages.push(std::mem::take(&mut page).finish(decors));
            page.empty = true;
        }
        let mut top = page.y + s.gap;
        if page.empty {
            top = 0.0;
            // the table's head again, unless it would fill the page
            let head = s.table.map(|t| &strips[heads[t].clone()]).unwrap_or_default();
            if head.iter().map(|s| s.height).sum::<f32>() + s.height <= h {
                for r in head {
                    page.put(r, top);
                    top = page.y;
                }
            }
            let inside = i > 0 && strips[i - 1].decor.iter().any(|d| s.decor.contains(d));
            if inside && pad(s) > 0.0 {
                let edge = pad(s);
                page.put(
                    &Strip {
                        height: edge,
                        items: Vec::new(),
                        gap: 0.0,
                        keep: true,
                        new_page: false,
                        decor: s.decor.clone(),
                        table: None,
                        at: None,
                    },
                    top,
                );
                top = page.y;
            }
        }
        page.put(s, top);
        page.empty = false;
        // (nothing links to a table's row)
        if let Some(at) = s.at.filter(|_| s.table.is_none()) {
            page.items.push(Item::Place { y: top, at });
        }
        if let Some(at) = s.at
            && at <= cursor
            && cursor_at.is_none_or(|(best, _)| at > best)
        {
            cursor_at = Some((at, pages.len()));
        }
    }
    pages.push(page.finish(decors));
    (pages, cursor_at.map_or(0, |c| c.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character half its size wide, 0.8 above and 0.2 below the baseline.
    #[test]
    fn letters_that_stand_alone() {
        let all = (0..=0x10FFFFu32).filter_map(char::from_u32);
        assert_eq!(all.filter(|&c| stands_alone(c) && bidi_class(c) == BidiClass::NSM).collect::<Vec<_>>(), []);
        assert_eq!(('\0'..'\u{0590}').find(|&c| matches!(bidi_class(c), BidiClass::R | BidiClass::AL)), None);
    }

    struct Half;

    impl Shaper for Half {
        fn advances(&mut self, _: usize, word: &str) -> Vec<f32> {
            word.chars().map(|_| 0.5).collect()
        }

        fn metrics(&mut self, _: usize) -> Metrics {
            Metrics { ascent: 0.8, descent: 0.2, cap: 0.7 }
        }
    }

    /// An A4 sheet with margins of 20 mm, fitted to its width.
    fn a4() -> Setup {
        Setup {
            sheet_mm: (210.0, 297.0),
            margins_mm: [20.0; 4],
            font_size_mm: 4.0,
            line_height: 1.5,
            ascent: 1.0,
            fit_width: true,
            scale: 1.0,
            per_sheet: 1,
            headers: false,
            line_numbers: false,
            tab_size: 4,
        }
    }

    fn text(s: &str) -> Span {
        Span::Text { text: s.into(), style: Style::default() }
    }

    fn styled(s: &str, style: Style) -> Span {
        Span::Text { text: s.into(), style }
    }

    fn block(kind: Kind) -> Block {
        Block { at: None, kind }
    }

    fn para(s: &str) -> Block {
        block(Kind::Paragraph(vec![text(s)]))
    }

    fn lay(blocks: Vec<Block>, setup: &Setup) -> Layout {
        layout(&Doc { blocks, look: Look::default() }, 0, setup, &mut Half)
    }

    /// A page's texts with their places, from the top.
    fn texts(l: &Layout, page: usize) -> Vec<(f32, f32, String)> {
        l.pages[page]
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Text(t) => Some((t.x, t.baseline, t.text.clone())),
                _ => None,
            })
            .collect()
    }

    fn words(l: &Layout, page: usize) -> Vec<String> {
        texts(l, page).into_iter().map(|t| t.2).collect()
    }

    fn inside(l: &Layout, setup: &Setup) {
        let g = geometry(setup);
        for page in &l.pages {
            for i in &page.items {
                let (x0, x1, y0, y1) = match i {
                    Item::Text(t) => {
                        let w: f32 = t.advances.iter().sum();
                        (t.x, t.x + w, t.top, t.top + t.height)
                    }
                    Item::Fill { rect: r, .. }
                    | Item::Frame { rect: r, .. }
                    | Item::Picture { rect: r, .. }
                    | Item::Link { rect: r, .. } => (r.x, r.x + r.w, r.y, r.y + r.h),
                    Item::Line { .. } | Item::Place { .. } | Item::Heading { .. } => continue,
                };
                assert!(x0 >= g.body.x - 0.2 && x1 <= g.body.x + g.body.w + 0.2, "{i:?}");
                assert!(y0 >= g.body.y - 0.2 && y1 <= g.body.y + g.body.h + 0.2, "{i:?}");
            }
        }
    }

    #[test]
    fn a_paragraph_wraps_at_its_words() {
        let setup = a4();
        let l = lay(vec![para(&"word ".repeat(200))], &setup);
        assert_eq!(l.pages.len(), 1);
        let lines = words(&l, 0);
        assert!(lines.len() > 5);
        assert!(lines.iter().all(|t| t.starts_with("word") && t.ends_with("word")));
        assert_eq!(lines.iter().map(|t| t.split(' ').count()).sum::<usize>(), 200);
        inside(&l, &setup);
    }

    #[test]
    fn a_word_longer_than_the_line_is_cut_in_it() {
        let setup = a4();
        let l = lay(vec![para(&format!("a {}", "x".repeat(900)))], &setup);
        assert_eq!(words(&l, 0).concat().replace(' ', "").len(), 901);
        inside(&l, &setup);
    }

    #[test]
    fn styles_keep_their_order_in_a_line() {
        let bold = Style { bold: true, ..Style::default() };
        let code = Style { code: true, ..Style::default() };
        let l = lay(vec![block(Kind::Paragraph(vec![text("one "), styled("two", bold), text(" "), styled("three", code)]))], &a4());
        let t = texts(&l, 0);
        assert_eq!(words(&l, 0), ["one ", "two", " ", "three"]);
        assert!(t.windows(2).all(|w| w[0].0 < w[1].0 && (w[0].1 - w[1].1).abs() < 0.01));
        // inline code has a background under it
        assert!(matches!(l.pages[0].items[0], Item::Fill { color, .. } if color == Look::default().inline_code));
        let fonts: Vec<usize> = l.pages[0].items.iter().filter_map(|i| if let Item::Text(t) = i { Some(t.font) } else { None }).collect();
        assert_eq!(fonts, [face(false, 400, false), face(false, 700, false), face(false, 400, false), face(true, 400, false)]);
        assert!(fonts.iter().all(|&f| f < faces("a", 400, "b").len()));
        assert_eq!(faces("a", 400, "b")[face(true, 700, true)], Face { family: "a".into(), weight: 700, italic: true });
    }

    fn links(l: &Layout, page: usize) -> Vec<(Rect, Link)> {
        let link = |i: &Item| if let Item::Link { rect, to } = i { Some((*rect, to.clone())) } else { None };
        l.pages[page].items.iter().filter_map(link).collect()
    }

    #[test]
    fn a_link_has_an_area_on_each_of_its_lines() {
        let setup = a4();
        let to = Link::Uri("https://example.com".into());
        let link = Style { link: Some(to.clone()), ..Style::default() };
        let bold = Style { bold: true, ..link.clone() };
        let l = lay(vec![block(Kind::Paragraph(vec![text("see "), styled("one ", link.clone()), styled("two", bold), text(".")]))], &setup);
        // (its bold word is in the same area)
        let found = links(&l, 0);
        assert_eq!(found.len(), 1);
        let (r, t) = (&found[0].0, texts(&l, 0));
        let (one, dot) = (&t[1], t.last().unwrap());
        assert!((r.x - one.0).abs() < 0.01 && (r.x + r.w - dot.0).abs() < 0.01, "{r:?} {t:?}");
        assert!(r.y < one.1 && r.y + r.h > one.1);
        let l = lay(vec![block(Kind::Paragraph(vec![styled(&"word ".repeat(60), link)]))], &setup);
        assert_eq!(links(&l, 0).len(), words(&l, 0).len());
        inside(&l, &setup);
        let dead = Style { link: Some(Link::Dead), ..Style::default() };
        assert!(links(&lay(vec![block(Kind::Paragraph(vec![styled("gone", dead)]))], &setup), 0).is_empty());
    }

    #[test]
    fn a_picture_can_be_a_link() {
        let picture = Arc::new(Picture { width: 1, height: 1, rgb: vec![0; 3] });
        let image = Image {
            picture: Some(picture),
            alt: "badge".into(),
            size: (90.0, 20.0),
            width: None,
            height: None,
            middle: false,
            link: Some(Link::Place(7)),
        };
        let l = lay(vec![block(Kind::Paragraph(vec![Span::Image(image)]))], &a4());
        let drawn = l.pages[0].items.iter().find_map(|i| if let Item::Picture { rect, .. } = i { Some(*rect) } else { None });
        assert_eq!(links(&l, 0), [(drawn.unwrap(), Link::Place(7))]);
    }

    #[test]
    fn headings_and_places_are_marked_where_they_stand() {
        let heading = |at, s: &str| Block {
            at: Some(at),
            kind: Kind::Heading { level: 2, spans: vec![text(s), styled(" b\n c", Style::default())] },
        };
        let rest = |at| Block { at: Some(at), ..para(&"word ".repeat(1500)) };
        let l = lay(vec![heading(0, "First"), rest(10), heading(9000, "Second")], &a4());
        let marks = |page: usize| -> Vec<(f32, String)> {
            let mark = |i: &Item| match i {
                Item::Place { y, at } => Some((*y, at.to_string())),
                Item::Heading { y, title, level: 2 } => Some((*y, title.to_string())),
                _ => None,
            };
            l.pages[page].items.iter().filter_map(mark).collect()
        };
        let names = |page| marks(page).into_iter().map(|m| m.1).collect::<Vec<_>>();
        assert_eq!(names(0), ["First b c", "0", "10"]);
        assert!((marks(0)[0].0 - 20.0).abs() < 0.01);
        let last = l.pages.len() - 1;
        assert!(last > 0);
        assert_eq!(names(last), ["Second b c", "9000"]);
    }

    #[test]
    fn right_to_left_text_runs_from_the_right() {
        let l = lay(
            vec![block(Kind::Paragraph(vec![text("שלום "), styled("עולם", Style { bold: true, ..Style::default() }), text(" (abc)")]))],
            &a4(),
        );
        let t = texts(&l, 0);
        let x = |s: &str| t.iter().find(|t| t.2.contains(s)).expect("drawn").0;
        assert!(x("שלום") > x("עולם") && x("עולם") > x("abc"));
        // the brackets alone are turned round: the one on the left opens
        let order: String = {
            let mut t = t.clone();
            t.sort_by(|a, b| a.0.total_cmp(&b.0));
            t.into_iter().map(|t| t.2).collect()
        };
        assert!(order.starts_with("(abc)"), "{order}");
    }

    #[test]
    fn signs_at_the_ends_of_right_to_left_text_stand_alone() {
        let l = lay(vec![block(Kind::Paragraph(vec![text("abc שלום (עולם) 42.")]))], &a4());
        let texts: Vec<(f32, String)> = texts(&l, 0).into_iter().map(|t| (t.0, t.2)).collect();
        // left to right: a run of letters holds none of the signs around it
        let names: Vec<&str> = texts.iter().map(|t| t.1.as_str()).collect();
        assert_eq!(names, ["abc ", "42", " (", "שלום (עולם", "."], "{texts:?}");
        assert!(texts.windows(2).all(|w| w[0].0 < w[1].0), "{texts:?}");
    }

    #[test]
    fn what_joins_has_no_width_of_its_own() {
        let joined = |s: &str| {
            let chars: Vec<char> = s.chars().collect();
            (1..chars.len()).filter(|&i| joins(Some(chars[i - 1]), chars[i])).count()
        };
        assert_eq!(joined("👍🏽a"), 1);
        assert_eq!(joined("👨\u{200D}👩\u{200D}👧b"), 4);
        assert_eq!(joined("ที่นี่"), 4);
        assert_eq!(joined("ه\u{200D}ه"), 1);
        assert_eq!(joined("abc 检"), 0);
    }

    #[test]
    fn signs_are_turned_round_but_not_emoji() {
        let turned = |s: &str| {
            let chars: Vec<char> = s.chars().collect();
            mirrored(&chars, &vec![1.0; chars.len()]).0
        };
        assert_eq!(turned(" (!"), "!) ");
        assert_eq!(turned("👍🏽 👨\u{200D}👩. 🇵🇱"), "🇵🇱 .👨\u{200D}👩 👍🏽");
    }

    #[test]
    fn a_csv_table_uses_the_page_s_free_room() {
        let long = "word ".repeat(60);
        let l = lay(vec![block(Kind::Grid(vec![(0, vec!["a".into(), long])]))], &a4());
        let right = l.pages[0].items.iter().filter_map(|i| if let Item::Frame { rect, .. } = i { Some(rect.x + rect.w) } else { None });
        let right = right.fold(0.0, f32::max);
        assert!((right - l.body_left - l.body_width).abs() < 0.1, "{right}");
    }

    #[test]
    fn long_documents_fill_pages() {
        let setup = a4();
        let blocks: Vec<Block> =
            (0..200).map(|i| Block { at: Some(i * 10), kind: Kind::Paragraph(vec![text(&format!("paragraph {i}"))]) }).collect();
        let doc = Doc { blocks, look: Look::default() };
        let l = layout(&doc, 1995, &setup, &mut Half);
        assert!(l.pages.len() > 3);
        assert_eq!((0..l.pages.len()).map(|p| words(&l, p).len()).sum::<usize>(), 200);
        assert_eq!(l.cursor_page, l.pages.len() - 1);
        // (every page starts at its top, without the gap between paragraphs)
        let first: Vec<f32> = (0..l.pages.len()).map(|p| texts(&l, p)[0].1).collect();
        assert!(first.iter().all(|y| (y - first[0]).abs() < 0.01));
        inside(&l, &setup);
    }

    #[test]
    fn a_heading_stays_with_its_text() {
        let setup = a4();
        // whatever comes before it, a heading is never the last thing on a page
        for n in 20..60 {
            let mut blocks: Vec<Block> = (0..n).map(|_| para("x")).collect();
            blocks.push(block(Kind::Heading { level: 2, spans: vec![text("Heading")] }));
            blocks.push(para("after"));
            let l = lay(blocks, &setup);
            for p in 0..l.pages.len() {
                assert_ne!(words(&l, p).last().map(String::as_str), Some("Heading"), "{n}");
            }
        }
    }

    #[test]
    fn a_table_s_head_comes_again_on_each_page() {
        let setup = a4();
        let rows: Vec<Vec<Vec<Span>>> = (0..120)
            .map(|i| if i == 0 { vec![vec![text("Head")], vec![]] } else { vec![vec![text(&format!("row{i}"))], vec![text("b")]] })
            .collect();
        let l = lay(vec![block(Kind::Table { aligns: vec![Align::Left, Align::Right], rows })], &setup);
        assert!(l.pages.len() > 1);
        for p in 0..l.pages.len() {
            assert_eq!(words(&l, p)[0], "Head");
            assert!(words(&l, p).len() > 1);
        }
        assert_eq!((0..l.pages.len()).flat_map(|p| words(&l, p)).filter(|t| t.starts_with("row")).count(), 119);
        inside(&l, &setup);
    }

    #[test]
    fn a_wide_table_wraps_and_a_tall_row_is_cut() {
        let setup = a4();
        let long = "word ".repeat(3000);
        let rows = vec![vec![vec![text("a")], vec![text("b")]], vec![vec![text("short")], vec![text(&long)]]];
        let l = lay(vec![block(Kind::Table { aligns: vec![], rows })], &setup);
        assert!(l.pages.len() > 1);
        let n: usize = (0..l.pages.len()).flat_map(|p| words(&l, p)).map(|t| t.matches("word").count()).sum();
        assert_eq!(n, 3000);
        inside(&l, &setup);
    }

    #[test]
    fn columns_share_the_room() {
        assert_eq!(column_widths(&[100.0, 300.0], 800.0), [200.0, 600.0]);
        assert_eq!(column_widths(&[50.0, 400.0, 900.0], 450.0), [50.0, 200.0, 200.0]);
        assert_eq!(column_widths(&[900.0, 900.0], 100.0), [50.0, 50.0]);
    }

    #[test]
    fn a_csv_table_shrinks_then_goes_on_beside() {
        let grid = |cols: usize| {
            let row = |r: usize| (r * 7, (0..cols).map(|c| format!("cell {r} {c} with some words")).collect::<Vec<_>>());
            vec![block(Kind::Grid((0..5).map(row).collect()))]
        };
        let fit = a4();
        let l = lay(grid(6), &fit);
        assert_eq!(l.pages.len(), 1);
        assert!(l.font_mm < BODY * MM_PER_PX);
        inside(&l, &fit);
        // too many columns even at the smallest scale: the rest on further pages
        let l = lay(grid(20), &fit);
        assert!(l.pages.len() > 1);
        assert_eq!((0..l.pages.len()).map(|p| words(&l, p).len()).sum::<usize>(), 100);
        assert!(words(&l, 1).iter().all(|t| !t.starts_with("cell 0 0 ")));
        inside(&l, &fit);
        // at a scale of its own it is not shrunk
        let l = lay(grid(6), &Setup { fit_width: false, scale: 1.0, ..a4() });
        assert!((l.font_mm - BODY * MM_PER_PX).abs() < 1e-4 && l.pages.len() > 1);
    }

    #[test]
    fn code_keeps_its_spaces_and_its_panel() {
        let setup = a4();
        let code: String = (0..150).map(|i| format!("    line {i}\n")).collect();
        let l = lay(vec![block(Kind::Code { lang: "rust".into(), spans: vec![text(code.trim_end())] })], &setup);
        assert!(l.pages.len() > 1);
        assert!(words(&l, 0).iter().any(|t| t == "    line 0"));
        for p in &l.pages {
            assert_eq!(p.items.iter().filter(|i| matches!(i, Item::Frame { .. })).count(), 1);
        }
        inside(&l, &setup);
    }

    #[test]
    fn lists_have_their_markers() {
        let item = |s: &str, checked| ListItem { checked, blocks: vec![para(s)] };
        let inner = block(Kind::List { ordered: true, start: 1, items: vec![item("in", None)] });
        let mut first = item("one", None);
        first.blocks.push(inner);
        let l = lay(
            vec![
                block(Kind::List { ordered: true, start: 3, items: vec![first, item("two", None)] }),
                block(Kind::List { ordered: false, start: 1, items: vec![item("done", Some(true)), item("todo", Some(false))] }),
            ],
            &a4(),
        );
        assert_eq!(words(&l, 0), ["one", "3.", "in", "A.", "two", "4.", "done", "todo"]);
        let ticks = l.pages[0].items.iter().filter(|i| matches!(i, Item::Line { .. })).count();
        assert_eq!(ticks, 1);
        assert_eq!((ordinal(27, 2, 1), ordinal(2, 1, 1), ordinal(12, 0, 1)), ("aa.".into(), "B.".into(), "12.".into()));
    }

    #[test]
    fn pictures_fit_the_page() {
        let setup = a4();
        let picture = Some(Arc::new(Picture { width: 1, height: 1, rgb: vec![0; 3] }));
        let image = |w: f32, h: f32| {
            Span::Image(Image {
                picture: picture.clone(),
                alt: String::new(),
                size: (w, h),
                width: None,
                height: None,
                middle: false,
                link: None,
            })
        };
        let l = lay(vec![block(Kind::Paragraph(vec![image(4000.0, 1000.0)])), block(Kind::Paragraph(vec![image(100.0, 9000.0)]))], &setup);
        assert_eq!(l.pages.len(), 2);
        inside(&l, &setup);
        // one that is missing shows its description
        let gone = Image { picture: None, alt: "A cat".into(), size: (0.0, 0.0), width: None, height: None, middle: false, link: None };
        assert_eq!(words(&lay(vec![block(Kind::Paragraph(vec![Span::Image(gone)]))], &setup), 0), ["A cat"]);
    }

    #[test]
    fn quotes_and_alerts_have_one_bar_a_page() {
        let blocks: Vec<Block> = (0..80).map(|i| para(&format!("p{i}"))).collect();
        let alert = Kind::Alert { color: Color(200, 0, 0), icon: None, title: "Note".into(), blocks: blocks.clone() };
        for kind in [Kind::Quote(blocks), alert] {
            let l = lay(vec![block(kind)], &a4());
            assert!(l.pages.len() > 1);
            for p in &l.pages {
                assert_eq!(p.items.iter().filter(|i| matches!(i, Item::Fill { .. })).count(), 1);
            }
        }
    }

    #[test]
    fn a_json_tree_indents_its_rows() {
        let row =
            |depth, label: &str, text: &str, open| TreeRow { depth, label: label.into(), text: text.into(), color: Color::BLACK, open };
        let l = lay(vec![block(Kind::Tree(vec![row(0, "", "{1}", Some(true)), row(1, "a: ", &"long ".repeat(100), None)]))], &a4());
        let t = texts(&l, 0);
        assert_eq!(t[1].2, "a: ");
        assert!(t[1].0 > t[0].0);
        assert!(t.len() > 4);
        inside(&l, &a4());
    }

    #[test]
    fn an_empty_document_is_one_page() {
        let l = lay(vec![], &a4());
        assert_eq!(l.pages.len(), 1);
        assert!(l.pages[0].items.is_empty());
    }
}
