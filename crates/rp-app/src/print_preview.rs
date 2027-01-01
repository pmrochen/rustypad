//! What a document's preview shows, made ready for printing (the Print dialog's "Print the
//! preview"): its Markdown, CSV or JSON as the blocks `rp_core::print::rich` lays out, its pictures
//! read, and its fonts measured through GPUI's text system.
//!
//! The Markdown is parsed by the parser of the preview itself (gpui-base's `parse_markdown`), code is
//! coloured by the same highlighter, and the JSON tree is open and closed as in the preview. All in
//! the light theme's colours, as the paper is white. [`build`] and the layout may take a while (a
//! large text, large pictures) and need no window, so the dialog runs them in the background.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::assets::IconName;
use gpui_kit::base::text::editor_host::{BlockNode, ColumnAlign, InlineNode, LinkMark, Paragraph, TextMark, TextScript, parse_markdown};
use gpui_kit::component::highlighter::{HighlightTheme, highlight_code};
use gpui_kit::*;
use rp_core::language::PreviewKind;
use rp_core::markdown::Prepared;
use rp_core::print::rich::{self, Align, Block, Kind, Length, ListItem, Look, Metrics, Script, Shaper, Span, Style, TreeRow};
use rp_core::print::{Color, Face, Link, Picture};

use crate::document::Document;
use crate::preview;
use crate::t;
use crate::theme::Palette;

/// A picture has at most this many pixels a side on paper: 300 dpi over the width of A3.
const MAX_SIDE: u32 = 3500;
/// How large an SVG's longer side is drawn (it has no pixels of its own).
const SVG_SIDE: f32 = 1800.;

/// What [`build`] works from: the document as it is now, and what it needs of the app.
pub struct Content {
    kind: PreviewKind,
    text: Arc<str>,
    dir: Option<PathBuf>,
    doc_id: u64,
    /// The nodes of a JSON tree opened or closed in the preview; `None` to show all of it (an export).
    toggled: Option<HashSet<(u64, String)>>,
    palette: Palette,
    svg: SvgRenderer,
    assets: Arc<dyn AssetSource>,
}

/// The preview's content, ready to be laid out.
#[derive(Default)]
pub struct Built {
    pub doc: rich::Doc,
    /// The cursor's place, as the blocks' `at`; `None` when it is not known (JSON), so there is no
    /// current page.
    pub cursor: Option<usize>,
    /// It has more rows than the preview shows, which are not in the document made here either.
    pub cut: bool,
}

impl Content {
    /// `whole`: for an export, which leaves nothing out that the preview hides or cuts.
    pub fn new(doc: &Document, kind: PreviewKind, text: Arc<str>, accent: Hsla, whole: bool, cx: &App) -> Self {
        Self {
            doc_id: doc.id,
            toggled: (!whole).then(|| if kind == PreviewKind::Json { preview::toggled(cx) } else { HashSet::new() }),
            svg: cx.svg_renderer(),
            ..Self::whole(kind, text, doc.path.as_deref(), accent, cx.asset_source().clone())
        }
    }

    /// The whole content of a text (from the file `path`), without a document or an app.
    pub fn whole(kind: PreviewKind, text: Arc<str>, path: Option<&Path>, accent: Hsla, assets: Arc<dyn AssetSource>) -> Self {
        Self {
            kind,
            text,
            dir: path.and_then(Path::parent).map(PathBuf::from),
            doc_id: 0,
            toggled: None,
            palette: Palette::light(accent),
            svg: SvgRenderer::new(assets.clone()),
            assets,
        }
    }

    /// Whether it is so large that its pages are laid out in the background.
    pub fn large(&self) -> bool {
        self.text.len() > preview::LIVE_BYTES
    }

    /// Whether [`build`](Self::build) may take a while: a large text, or pictures to read.
    pub fn slow(&self) -> bool {
        self.large() || (self.kind == PreviewKind::Markdown && (self.text.contains("![") || self.text.contains("<img")))
    }

    /// Whether it is worth looking at once if there is a preview at all (invalid JSON, an empty
    /// document), so that the switch says so before it is pressed. Not for Markdown, which always has one
    /// and takes longer.
    pub fn quick(&self) -> bool {
        !self.slow() && (self.kind != PreviewKind::Markdown || self.text.trim().is_empty())
    }

    /// Whether its blocks know their places in the document (a JSON tree's rows do not), so that
    /// there is a current page.
    pub fn has_places(&self) -> bool {
        self.kind != PreviewKind::Json
    }

    /// The content, or in the user's words why there is no preview of it (as the preview says it).
    pub fn build(&self, cursor: usize) -> Result<Built, String> {
        if self.text.len() > preview::MAX_BYTES {
            return Err(t!("The document is too large to preview.").into());
        }
        // the preview shows no more rows than this; an export then takes the text, which has them all
        let refused = |cut: bool| cut && self.toggled.is_none();
        let look = look(&self.palette);
        let block = |kind| rich::Doc { blocks: vec![Block { at: None, kind }], look };
        match self.kind {
            PreviewKind::Markdown => {
                let prepared = rp_core::markdown::prepare(&self.text);
                let extensions = if prepared.titles.is_empty() { preview::ALERTS.clone() } else { preview::extensions(&prepared.titles) };
                let nodes = parse_markdown(&prepared.text, Arc::new(extensions)).map_err(|e| e.to_string())?;
                let blocks = Markdown::new(self, &prepared, &nodes).blocks(&nodes);
                if blocks.is_empty() {
                    return Err(t!("Nothing to show.").into());
                }
                Ok(Built { doc: rich::Doc { blocks, look }, cursor: Some(prepared.place(cursor)), cut: false })
            }
            PreviewKind::Csv | PreviewKind::Tsv => {
                let (rows, cut) = preview::records(&self.text, preview::delimiter(self.kind, &self.text));
                let rows: Vec<(usize, Vec<String>)> =
                    rows.iter().map(|r| (r.position().map_or(0, |p| p.byte() as usize), r.iter().map(str::to_string).collect())).collect();
                if rows.is_empty() {
                    return Err(t!("Nothing to show.").into());
                }
                if refused(cut) {
                    return Err(t!("The document is too large to preview.").into());
                }
                Ok(Built { doc: block(Kind::Grid(rows)), cursor: Some(cursor), cut })
            }
            PreviewKind::Json => {
                let value: rp_core::json::Value =
                    self.text.parse().map_err(|e: String| crate::i18n::tf("Not valid JSON: {error}", &[("error", &e)]))?;
                let rows = preview::json_rows(self.doc_id, &value, self.toggled.as_ref());
                let cut = rows.len() >= preview::MAX_NODES;
                if refused(cut) {
                    return Err(t!("The document is too large to preview.").into());
                }
                let rows = rows
                    .into_iter()
                    .map(|r| TreeRow {
                        depth: r.depth,
                        label: r.label.to_string(),
                        text: r.text.to_string(),
                        color: on_paper(r.tone.color(&self.palette)),
                        open: r.open,
                    })
                    .collect();
                Ok(Built { doc: block(Kind::Tree(rows)), cursor: None, cut })
            }
        }
    }
}

/// The light theme's colours, the lines darker than on the screen, where 7 % black shows.
fn look(p: &Palette) -> Look {
    Look { link: on_paper(p.accent), muted: on_paper(p.text_secondary), ..Look::default() }
}

/// A colour of the screen over white.
fn on_paper(c: Hsla) -> Color {
    let c = Rgba::from(c);
    let m = |v: f32| ((v * c.a + 1. - c.a) * 255.).round() as u8;
    Color(m(c.r), m(c.g), m(c.b))
}

// --------------------------------------------------------------------------------- Markdown

struct Markdown<'a> {
    content: &'a Content,
    prepared: &'a Prepared,
    /// The pictures read so far, by address, and the alerts' icons: a document may show one many
    /// times, and each is large.
    pictures: RefCell<HashMap<String, Option<Shot>>>,
    icons: RefCell<HashMap<&'static str, Option<Arc<Picture>>>>,
    /// Where the texts, tables and code blocks that show something are, in order: a link inside the
    /// document goes to the start of one.
    places: Vec<Range<usize>>,
    /// The addresses given apart from their links (`[text][name]`, then `[name]: address`).
    definitions: HashMap<SharedString, SharedString>,
}

/// A picture and its size in the preview.
type Shot = (Arc<Picture>, (f32, f32));

impl<'a> Markdown<'a> {
    fn new(content: &'a Content, prepared: &'a Prepared, nodes: &[BlockNode]) -> Self {
        let mut this = Self {
            content,
            prepared,
            pictures: RefCell::default(),
            icons: RefCell::default(),
            places: Vec::new(),
            definitions: HashMap::new(),
        };
        this.look_for_places(nodes);
        this
    }

    fn look_for_places(&mut self, nodes: &[BlockNode]) {
        for n in nodes {
            match n {
                BlockNode::Root { children, .. }
                | BlockNode::Blockquote { children, .. }
                | BlockNode::Surface { children, .. }
                | BlockNode::List { children, .. }
                | BlockNode::ListItem { children, .. } => self.look_for_places(children),
                BlockNode::Paragraph(p) | BlockNode::Heading { children: p, .. } if !shows(p) => {}
                BlockNode::Paragraph(_)
                | BlockNode::Heading { .. }
                | BlockNode::CodeBlock(_)
                | BlockNode::Table(_)
                | BlockNode::HorizontalRule { .. } => self.places.extend(n.span().map(|s| s.start..s.end)),
                // (the first of a name counts)
                BlockNode::Definition { identifier, url, .. } => {
                    self.definitions.entry(identifier.clone()).or_insert_with(|| url.clone());
                }
                _ => {}
            }
        }
    }
}

/// Whether anything is drawn of a paragraph (nothing is of one with only an `<a name>` in it).
fn shows(p: &Paragraph) -> bool {
    p.children().iter().any(|n| n.as_image().is_some() || !n.text().trim().is_empty())
}

impl Markdown<'_> {
    fn blocks(&self, nodes: &[BlockNode]) -> Vec<Block> {
        self.blocks_after(nodes, None)
    }

    /// `after` is where the block before ended: HTML (a centred picture) does not know its own place.
    fn blocks_after(&self, nodes: &[BlockNode], mut after: Option<usize>) -> Vec<Block> {
        let mut out = Vec::new();
        for n in nodes {
            let at = n.span().map(|s| s.start).or(after);
            after = n.span().map(|s| s.end + 1).or(after);
            let kind = match n {
                BlockNode::Root { children, align, indent, .. } => {
                    let blocks = self.blocks_after(children, at);
                    let align = align.map(|a| match a {
                        TextAlign::Left => Align::Left,
                        TextAlign::Center => Align::Center,
                        TextAlign::Right => Align::Right,
                    });
                    if blocks.is_empty() || (align.is_none() && !indent) {
                        out.extend(blocks);
                        continue;
                    }
                    Kind::Group { align, indent: *indent, blocks }
                }
                BlockNode::Paragraph(p) => {
                    let spans = self.spans(p);
                    if spans.is_empty() {
                        continue;
                    }
                    Kind::Paragraph(spans)
                }
                BlockNode::Heading { level, children, .. } => Kind::Heading { level: *level, spans: self.spans(children) },
                BlockNode::Blockquote { children, .. } => Kind::Quote(self.blocks(children)),
                BlockNode::Surface { name, children, .. } => self.alert(name, children),
                BlockNode::List { children, ordered, start, .. } => Kind::List {
                    ordered: *ordered,
                    start: start.unwrap_or(1),
                    items: children
                        .iter()
                        .filter_map(|c| match c {
                            BlockNode::ListItem { children, checked, .. } => {
                                Some(ListItem { checked: *checked, blocks: self.blocks(children) })
                            }
                            _ => None,
                        })
                        .collect(),
                },
                BlockNode::CodeBlock(c) => {
                    let lang = c.lang().unwrap_or_default();
                    Kind::Code { spans: code(&lang, c.code().trim_end_matches('\n')), lang: lang.to_string() }
                }
                BlockNode::Table(t) => Kind::Table {
                    aligns: t
                        .column_aligns()
                        .iter()
                        .map(|a| match a {
                            ColumnAlign::None | ColumnAlign::Left => Align::Left,
                            ColumnAlign::Center => Align::Center,
                            ColumnAlign::Right => Align::Right,
                        })
                        .collect(),
                    rows: t.rows().map(|r| r.map(|c| self.spans(c)).collect()).collect(),
                },
                BlockNode::HorizontalRule { .. } => Kind::Rule,
                // (a link's address, an HTML line break between blocks: nothing is drawn)
                _ => continue,
            };
            out.push(Block { at, kind });
        }
        out
    }

    /// An alert: `name` is its kind, or its kind and the number of its own title (`tip-t0`).
    fn alert(&self, name: &str, children: &[BlockNode]) -> Kind {
        let (kind, own) = match name.rsplit_once("-t") {
            Some((kind, n)) => (kind, n.parse().ok().and_then(|n: usize| self.prepared.titles.get(n))),
            None => (name, None),
        };
        let &(marker, icon, light, _) = preview::ALERT_KINDS.iter().find(|k| k.0 == kind).unwrap_or(&preview::ALERT_KINDS[0]);
        Kind::Alert {
            color: Color((light >> 16) as u8, (light >> 8) as u8, light as u8),
            icon: self.icons.borrow_mut().entry(marker).or_insert_with(|| self.icon(icon, light)).clone(),
            title: own.and_then(|t| t.title.clone()).unwrap_or_else(|| preview::alert_title(marker).to_string()),
            // (an alert of a title only holds an invisible line)
            blocks: if own.is_some_and(|t| !t.body) { Vec::new() } else { self.blocks(children) },
        }
    }

    fn icon(&self, icon: IconName, color: u32) -> Option<Arc<Picture>> {
        let svg = self.content.assets.load(&icon.path()).ok().flatten()?;
        let svg = String::from_utf8_lossy(&svg).replace("currentColor", &format!("#{color:06x}"));
        Some(Arc::new(picture(&*self.content.svg.render_single_frame(svg.as_bytes(), 4.).ok()?)?))
    }

    fn spans(&self, p: &Paragraph) -> Vec<Span> {
        let mut out = Vec::new();
        for n in p.children() {
            if let Some(image) = n.as_image() {
                let url: &str = image.url.as_ref();
                let known = self.pictures.borrow().get(url).cloned();
                let picture = known.unwrap_or_else(|| {
                    let read = self.picture(url).map(|(p, size)| (Arc::new(p), size));
                    self.pictures.borrow_mut().insert(url.to_string(), read.clone());
                    read
                });
                let (picture, size) = picture.unzip();
                let length = |l: DefiniteLength| match l {
                    DefiniteLength::Absolute(AbsoluteLength::Pixels(p)) => Length::Px(p.into()),
                    DefiniteLength::Absolute(AbsoluteLength::Rems(r)) => Length::Px(r.0 * 16.),
                    DefiniteLength::Fraction(f) => Length::Part(f),
                };
                out.push(Span::Image(rich::Image {
                    picture,
                    alt: image.alt.as_ref().map(|a| a.to_string()).unwrap_or_default(),
                    size: size.unwrap_or_default(),
                    width: image.width.map(length),
                    height: image.height.map(length),
                    middle: image.vertical_align != Default::default(),
                    link: image.link.as_ref().map(|l| self.link(l)),
                }));
            } else {
                self.styled(n, &mut out);
            }
        }
        out
    }

    /// Where a link goes: `#id` to that heading or footnote (what is drawn from there on, as in the
    /// preview), anything else to its address.
    fn link(&self, link: &LinkMark) -> Link {
        let url: &str = link.identifier.as_ref().and_then(|name| self.definitions.get(name)).unwrap_or(&link.url);
        if let Some(fragment) = url.strip_prefix('#') {
            let at = self.prepared.anchor(fragment);
            let place = at.and_then(|at| self.places.get(self.places.partition_point(|p| p.end <= at)));
            return place.map_or(Link::Dead, |p| Link::Place(p.start));
        }
        rp_core::print::uri(url).map_or(Link::Dead, |u| Link::Uri(u.into()))
    }

    /// A run of text cut where its marks change.
    fn styled(&self, n: &InlineNode, out: &mut Vec<Span>) {
        let (text, marks) = (n.text(), n.mark_runs());
        let mut cuts: Vec<usize> = marks.iter().flat_map(|(r, _)| [r.start, r.end]).chain([0, text.len()]).collect();
        cuts.retain(|&c| text.is_char_boundary(c));
        cuts.sort_unstable();
        cuts.dedup();
        for w in cuts.windows(2) {
            let (from, to) = (w[0], w[1]);
            let mut style = Style::default();
            for (_, m) in marks.iter().filter(|(r, _)| r.start <= from && r.end >= to) {
                add_mark(&mut style, m);
                if let Some(link) = &m.link {
                    style.link = Some(self.link(link));
                }
            }
            out.push(Span::Text { text: text[from..to].to_string(), style });
        }
    }

    /// A picture of the document and its size in the preview.
    fn picture(&self, url: &str) -> Option<(Picture, (f32, f32))> {
        let bytes = if url.starts_with("data:") {
            preview::data_picture(url)?.bytes().to_vec()
        } else {
            let file = !preview::has_scheme(url) || url.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("file:"));
            let path = file.then(|| preview::local_path(url, self.content.dir.as_deref())).flatten()?;
            // (a pipe or a device never ends; GPUI has the same limit for a picture)
            if !path.metadata().is_ok_and(|m| m.is_file() && m.len() <= 256 * 1024 * 1024) {
                return None;
            }
            std::fs::read(path).ok()?
        };
        if let Some(format) = format_of(&bytes) {
            let image = Image::from_bytes(format, bytes).to_image_data(self.content.svg.clone()).ok()?;
            let size = image.size(0);
            let size = (i32::from(size.width) as f32, i32::from(size.height) as f32);
            return Some((shrunk(picture(&image)?), size));
        }
        // an SVG: drawn once for its size (GPUI draws it at twice that), then as large as paper needs
        let small = self.content.svg.render_single_frame(&bytes, 1.).ok()?.size(0);
        let size = (i32::from(small.width) as f32 / 2., i32::from(small.height) as f32 / 2.);
        let scale = (SVG_SIDE / 2. / size.0.max(size.1).max(1.)).clamp(0.25, 16.);
        Some((picture(&*self.content.svg.render_single_frame(&bytes, scale).ok()?)?, size))
    }
}

/// A raster picture's format by its first bytes; `None` is taken for an SVG.
fn format_of(b: &[u8]) -> Option<ImageFormat> {
    Some(match b {
        [0x89, b'P', b'N', b'G', ..] => ImageFormat::Png,
        [0xFF, 0xD8, 0xFF, ..] => ImageFormat::Jpeg,
        [b'G', b'I', b'F', b'8', ..] => ImageFormat::Gif,
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => ImageFormat::Webp,
        [b'B', b'M', ..] => ImageFormat::Bmp,
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => ImageFormat::Tiff,
        [0, 0, 1, 0, ..] => ImageFormat::Ico,
        [b'P', b'1'..=b'7', b'\n' | b' ' | b'\r' | b'\t', ..] => ImageFormat::Pnm,
        _ => return None,
    })
}

/// GPUI's pixels (blue, green, red, alpha) on white paper.
fn picture(image: &RenderImage) -> Option<Picture> {
    let size = image.size(0);
    let bytes = image.as_bytes(0)?;
    let (width, height) = (u32::try_from(i32::from(size.width)).ok()?, u32::try_from(i32::from(size.height)).ok()?);
    let mut rgb = Vec::with_capacity(bytes.len() / 4 * 3);
    for &[b, g, r, a] in bytes.as_chunks::<4>().0 {
        let over = |c: u8| ((c as u32 * a as u32 + 255 * (255 - a as u32) + 127) / 255) as u8;
        rgb.extend([over(r), over(g), over(b)]);
    }
    (width > 0 && height > 0 && rgb.len() == width as usize * height as usize * 3).then_some(Picture { width, height, rgb })
}

/// A photo with more pixels than paper shows, averaged down (a print job would carry them all).
fn shrunk(p: Picture) -> Picture {
    let by = p.width.max(p.height).div_ceil(MAX_SIDE);
    if by < 2 { p } else { averaged(&p, by) }
}

/// The picture with each square of `by` pixels made one.
fn averaged(p: &Picture, by: u32) -> Picture {
    let (w, h) = (p.width.div_ceil(by), p.height.div_ceil(by));
    let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
    for y in 0..h {
        for x in 0..w {
            let (mut sum, mut n) = ([0u32; 3], 0);
            for sy in y * by..((y + 1) * by).min(p.height) {
                for sx in x * by..((x + 1) * by).min(p.width) {
                    let at = (sy as usize * p.width as usize + sx as usize) * 3;
                    for (s, c) in sum.iter_mut().zip(&p.rgb[at..at + 3]) {
                        *s += *c as u32;
                    }
                    n += 1;
                }
            }
            rgb.extend(sum.map(|s| (s / n) as u8));
        }
    }
    Picture { width: w, height: h, rgb }
}

/// Adds a mark to a style, its link apart (`Markdown::link`).
fn add_mark(s: &mut Style, m: &TextMark) {
    s.bold |= m.bold;
    s.italic |= m.italic;
    s.strike |= m.strikethrough;
    s.underline |= m.underline;
    s.code |= m.code;
    if let Some(c) = m.highlight {
        s.mark = Some(on_paper(c));
    }
    match m.script {
        Some(TextScript::Super) => s.script = Script::Super,
        Some(TextScript::Sub) => s.script = Script::Sub,
        None => {}
    }
}

/// A code block's text in the light theme's syntax colours.
fn code(lang: &str, text: &str) -> Vec<Span> {
    let plain = |r: std::ops::Range<usize>| Span::Text { text: text[r].to_string(), style: Style::default() };
    let theme = HighlightTheme::default_light();
    let mut out = Vec::new();
    let mut at = 0;
    for (r, s) in if lang.is_empty() { Vec::new() } else { highlight_code(lang, text, &*theme) } {
        if r.start < at || r.end > text.len() || !text.is_char_boundary(r.start) || !text.is_char_boundary(r.end) {
            continue;
        }
        if r.start > at {
            out.push(plain(at..r.start));
        }
        at = r.end;
        let style = Style {
            color: s.color.map(on_paper),
            bold: s.font_weight.is_some_and(|w| w.0 >= 600.),
            italic: s.font_style.is_some_and(|f| f != FontStyle::Normal),
            ..Style::default()
        };
        out.push(Span::Text { text: text[r].to_string(), style });
    }
    if at < text.len() {
        out.push(plain(at..text.len()));
    }
    out
}

// ------------------------------------------------------------------------------------ fonts

/// The family printed for the preview's text: the UI's, by the name the text system found it under
/// (on Linux ".SystemUIFont" stands for one). On Windows Segoe UI rather than its variable version,
/// which GDI cannot print at every weight.
pub fn ui_family(ts: &TextSystem) -> String {
    let name = crate::workspace::ui_font();
    if cfg!(windows) {
        return "Segoe UI".into();
    }
    let id = ts.resolve_font(&font(name));
    ts.get_font_for_id(id).map_or_else(|| "sans-serif".into(), |f| f.family.to_string())
}

/// A font of the job for GPUI.
pub fn gpui_font(f: &Face) -> Font {
    Font {
        family: f.family.clone().into(),
        weight: FontWeight(f.weight as f32),
        style: if f.italic { FontStyle::Italic } else { FontStyle::Normal },
        ..font("")
    }
}

/// The fonts measured by GPUI's text system, on any thread.
pub struct Measured {
    ts: WindowTextSystem,
    faces: Vec<(Font, FontId)>,
}

impl Measured {
    pub fn new(ts: Arc<TextSystem>, faces: &[Face]) -> Self {
        let ts = WindowTextSystem::new(ts);
        let faces = faces.iter().map(gpui_font).map(|f| (f.clone(), ts.resolve_font(&f))).collect();
        Self { ts, faces }
    }
}

impl Measured {
    const EM: f32 = 100.;

    fn line(&self, font: usize, text: &str) -> Arc<LineLayout> {
        let run = TextRun {
            len: text.len(),
            font: self.faces[font].0.clone(),
            color: gpui_kit::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        self.ts.layout_line(text, px(Self::EM), &[run], None)
    }

    /// Each character's width in `text`, all of it `grouped` letters or none (`rich::stretches`).
    fn stretch(&self, font: usize, text: &str, grouped: bool) -> Vec<f32> {
        let line = self.line(font, text);
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let joined = |i: usize| i > 0 && rich::joins(Some(chars[i - 1].1), chars[i].1);
        // the glyphs from left to right, with their characters. (An accent's glyph is left out: on
        // Windows its place has its own shift in it, which can put it after the next letter.)
        let mut glyphs: Vec<(f32, usize)> = line
            .runs
            .iter()
            .flat_map(|r| r.glyphs.iter())
            .map(|g| (f32::from(g.position.x), chars.partition_point(|c| c.0 <= g.index).saturating_sub(1)))
            .filter(|g| !joined(g.1))
            .collect();
        glyphs.sort_by(|a, b| a.0.total_cmp(&b.0));
        if let Some(first) = glyphs.first_mut() {
            first.0 = 0.;
        }
        // each glyph's width, up to the next one on its right
        let mut out = vec![0f32; chars.len()];
        let mut has = vec![false; chars.len()];
        for (i, &(x, c)) in glyphs.iter().enumerate() {
            let next = glyphs.get(i + 1).map_or(f32::from(line.width), |g| g.0);
            out[c] += (next - x).max(0.) / Self::EM;
            has[c] = true;
        }
        // letters drawn as one (a ligature, a syllable) share its width, and an accent leaves its own to
        // its letter
        let mut from = 0;
        while from < chars.len() {
            let mut to = from + 1;
            while to < chars.len() && (!has[to] || joined(to) || rich::ties(chars[to - 1].1)) {
                to += 1;
            }
            // (in these a letter's glyph can be shifted too: the group is measured by itself)
            let width: f32 = if grouped && (from, to) != (0, chars.len()) {
                let end = chars.get(to).map_or(text.len(), |c| c.0);
                f32::from(self.line(font, &text[chars[from].0..end]).width) / Self::EM
            } else {
                out[from..to].iter().sum()
            };
            let letters = (from..to).filter(|&i| i == from || !joined(i)).count() as f32;
            for (i, w) in (from..to).zip(&mut out[from..to]) {
                *w = if i == from || !joined(i) { width / letters } else { 0. };
            }
            from = to;
        }
        out
    }
}

impl Shaper for Measured {
    fn advances(&mut self, font: usize, word: &str) -> Vec<f32> {
        if word.is_ascii() {
            return self.stretch(font, word, false);
        }
        rich::stretches(word).into_iter().flat_map(|(range, grouped)| self.stretch(font, &word[range], grouped)).collect()
    }

    fn metrics(&mut self, font: usize) -> Metrics {
        let id = self.faces[font].1;
        let em = |v: Pixels| f32::from(v).abs() / 100.;
        Metrics {
            ascent: em(self.ts.ascent(id, px(100.))),
            descent: em(self.ts.descent(id, px(100.))),
            cap: em(self.ts.cap_height(id, px(100.))),
        }
    }
}

// ------------------------------------------------------------------------- the dialog's pictures

/// The pages' pictures as the dialog shows them, made when first shown.
#[derive(Default)]
pub struct Shown(HashMap<(*const Picture, bool, u32), Arc<RenderImage>>);

impl Shown {
    /// Lets go of them, on the graphics card too (GPUI keeps a picture there until told).
    pub fn clear(&mut self, cx: &mut App) {
        for (_, image) in self.0.drain() {
            cx.drop_image(image, None);
        }
    }

    /// The picture in colour or grey, for a place `width` pixels wide: GPUI draws a large picture
    /// jagged when it is much smaller there, so it is averaged down to at most twice that.
    pub fn shown(&mut self, p: &Arc<Picture>, color: bool, width: f32) -> Arc<RenderImage> {
        let by = (p.width as f32 / (width.max(1.) * 2.)).floor().max(1.) as u32;
        let make = || {
            let small = (by > 1).then(|| averaged(p, by));
            let p = small.as_ref().unwrap_or(p);
            let bgra: Vec<u8> = p
                .rgb
                .as_chunks::<3>()
                .0
                .iter()
                .flat_map(|&[r, g, b]| {
                    let c = Color(r, g, b).paint(color);
                    [c.2, c.1, c.0, 255]
                })
                .collect();
            let pixels = image::RgbaImage::from_raw(p.width, p.height, bgra).unwrap_or_default();
            Arc::new(RenderImage::new([image::Frame::new(pixels)]))
        };
        self.0.entry((Arc::as_ptr(p), color, by)).or_insert_with(make).clone()
    }
}

#[cfg(test)]
mod tests {
    // (GPUI has a `test` of its own, which `super` brings along)
    use core::prelude::v1::test;

    use super::*;

    fn content(kind: PreviewKind, text: &str) -> Content {
        let assets: Arc<dyn AssetSource> = Arc::new(crate::assets::AppAssets);
        Content {
            kind,
            text: text.into(),
            dir: None,
            doc_id: 1,
            toggled: Some(HashSet::new()),
            palette: Palette::light(gpui_kit::blue()),
            svg: SvgRenderer::new(assets.clone()),
            assets,
        }
    }

    #[test]
    fn markdown_becomes_blocks() {
        let src =
            "# Title\n\nSome **bold `code`** text.\n\n> [!tip] Mine\n> body\n\n- [x] done\n\n```rust\nfn a() {}\n```\n\n![gone](x.png)\n";
        let built = content(PreviewKind::Markdown, src).build(src.find("body").unwrap()).unwrap();
        let kinds: Vec<&Kind> = built.doc.blocks.iter().map(|b| &b.kind).collect();
        assert!(matches!(kinds[0], Kind::Heading { level: 1, .. }));
        let Kind::Paragraph(spans) = kinds[1] else { panic!("{:?}", kinds[1]) };
        assert!(spans.iter().any(|s| matches!(s, Span::Text { text, style } if text == "code" && style.bold && style.code)));
        let Kind::Alert { title, icon, blocks, .. } = kinds[2] else { panic!("{:?}", kinds[2]) };
        assert_eq!((title.as_str(), icon.is_some(), blocks.len()), ("Mine", true, 1));
        assert!(matches!(kinds[3], Kind::List { items, .. } if items[0].checked == Some(true)));
        // (the code's colours come from the vendored highlighter)
        assert!(
            matches!(kinds[4], Kind::Code { spans, .. } if spans.iter().any(|s| matches!(s, Span::Text { style, .. } if style.color.is_some())))
        );
        assert!(matches!(kinds[5], Kind::Paragraph(s) if matches!(&s[0], Span::Image(i) if i.picture.is_none() && i.alt == "gone")));
        // the cursor is in the alert
        let cursor = built.cursor.unwrap();
        assert!(built.doc.blocks[2].at.unwrap() <= cursor && cursor < built.doc.blocks[3].at.unwrap());
    }

    #[test]
    fn links_know_where_they_go() {
        let src = "# Żółw & co\n\n[up](#żółw--co) [web](https://example.com) [ref][r] [file](a b.md) [no](#gone) [js](javascript:x)\n\n\
            - item\n\n  <a name=\"here\"></a>\n\n  under it\n\n[x](#here), a note[^1] [![badge](b.png)](https://example.com/b)\n\n\
            [r]: https://example.com/r\n[^1]: The note\n";
        // (a file's name with a space needs its brackets)
        let src = src.replace("(a b.md)", "(<a b.md>)");
        let built = content(PreviewKind::Markdown, &src).build(0).unwrap();
        fn links(blocks: &[Block], out: &mut Vec<(String, Link)>, places: &mut Vec<(usize, String)>) {
            for b in blocks {
                match &b.kind {
                    Kind::Paragraph(spans) | Kind::Heading { spans, .. } => {
                        let mut words = String::new();
                        for s in spans {
                            let (text, link) = match s {
                                Span::Text { text, style } => (text, &style.link),
                                Span::Image(i) => (&i.alt, &i.link),
                            };
                            words.push_str(text);
                            out.extend(link.clone().map(|l| (text.clone(), l)));
                        }
                        places.push((b.at.unwrap(), words));
                    }
                    Kind::List { items, .. } => items.iter().for_each(|i| links(&i.blocks, out, places)),
                    _ => {}
                }
            }
        }
        let (mut found, mut places) = (Vec::new(), Vec::new());
        links(&built.doc.blocks, &mut found, &mut places);
        let to = |text: &str| found.iter().find(|l| l.0 == text).unwrap_or_else(|| panic!("{text}: {found:?}")).1.clone();
        let uri = |s: &str| Link::Uri(s.into());
        let place = |start: &str| Link::Place(places.iter().find(|p| p.1.starts_with(start)).unwrap_or_else(|| panic!("{places:?}")).0);
        assert_eq!(to("up"), place("Żółw"));
        assert_eq!(to("web"), uri("https://example.com"));
        assert_eq!(to("ref"), uri("https://example.com/r"));
        assert_eq!(to("file"), uri("a%20b.md"));
        assert_eq!((to("no"), to("js")), (Link::Dead, Link::Dead));
        assert_eq!(to("x"), place("under it"));
        assert_eq!(to("badge"), uri("https://example.com/b"));
        assert_eq!(to("¹"), place("The note"));
        assert_eq!(found.last().unwrap().1, place("x, a note"));
    }

    #[test]
    fn data_becomes_a_table_or_a_tree() {
        let built = content(PreviewKind::Csv, "a,b\n1,\"x\ny\"\n").build(5).unwrap();
        assert!(matches!(&built.doc.blocks[0].kind, Kind::Grid(rows) if rows[1] == (4, vec!["1".into(), "x\ny".into()])));
        let built = content(PreviewKind::Json, r#"{"a": [1, {"b": 2}]}"#).build(0).unwrap();
        // (nodes more than two levels deep start closed, as in the preview)
        assert!(matches!(&built.doc.blocks[0].kind, Kind::Tree(rows) if rows.len() == 4 && rows[3].open == Some(false)));
        assert!(content(PreviewKind::Json, "{").build(0).is_err());
        // an export shows all of it, or none, so that the text is taken
        let whole = |kind, text: &str| Content { toggled: None, ..content(kind, text) }.build(0);
        let long = "x".repeat(600);
        let built = whole(PreviewKind::Json, &format!(r#"{{"a": [1, {{"b": "{long}"}}]}}"#)).unwrap();
        let Kind::Tree(rows) = &built.doc.blocks[0].kind else { panic!() };
        assert_eq!((rows.len(), rows[3].open, rows[4].text.len()), (5, Some(true), 602));
        assert!(whole(PreviewKind::Json, &format!("[{}0]", "0,".repeat(50_000))).is_err());
        assert!(whole(PreviewKind::Csv, &"a,b\n".repeat(50_001)).is_err());
        assert!(content(PreviewKind::Csv, "").build(0).is_err());
        assert!(content(PreviewKind::Markdown, "\n").build(0).is_err());
    }

    #[test]
    fn a_centred_picture_has_its_place() {
        let src = "Before.\n\n<p align=\"center\"><img src=\"gone.png\"></p>\n\nAfter.\n";
        let built = content(PreviewKind::Markdown, src).build(src.find("<img").unwrap()).unwrap();
        let at: Vec<usize> = built.doc.blocks.iter().map(|b| b.at.unwrap()).collect();
        let cursor = built.cursor.unwrap();
        assert!(at.len() == 3 && at[1] <= cursor && cursor < at[2], "{at:?} {cursor}");
        assert!(built.doc.blocks[0].at.unwrap() + "Before.".len() < at[1]);
    }

    #[test]
    fn large_pictures_are_averaged_down() {
        let p = Picture { width: 3, height: 2, rgb: [[0u8; 3], [100; 3], [7; 3], [100; 3], [200; 3], [9; 3]].concat() };
        assert_eq!(averaged(&p, 2), Picture { width: 2, height: 1, rgb: vec![100, 100, 100, 8, 8, 8] });
        assert_eq!(shrunk(p).width, 3);
        assert_eq!(format_of(b"<svg/>"), None);
        assert_eq!(format_of(b"GIF89a"), Some(ImageFormat::Gif));
    }
}
