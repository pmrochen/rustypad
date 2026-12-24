//! The printed sheets as a PDF: the file File › Export and "Save to PDF" write, on Windows and Linux,
//! and what CUPS prints (its filters turn it into what each printer takes).
//!
//! Each sheet is one page of the paper's size as it lies (a landscape sheet is a landscape page).
//! The text is in the editor's font, embedded as a subset; a character the font lacks comes from
//! the font the system falls back to (Chinese, Arabic, Hebrew…), as on the screen. Runs are shaped
//! with rustybuzz (Arabic joins, ligatures, marks) after the bidirectional algorithm has put them in
//! their visual order, so right-to-left text reads as in the preview, starting at the run's left
//! edge. Glyphs keep the advances the font gives them, which is what the preview draws (the
//! layout's own widths are those of the same font). Every glyph is mapped back to its characters
//! (ToUnicode), so the text can be selected, searched and copied; where that is not enough, because a
//! glyph stands for something else here than elsewhere or the glyphs are not in the letters' order
//! (Hindi, Thai's marks), the letters are written beside them (ActualText). The document's name is
//! the PDF's title.
//!
//! A variable font (Ubuntu Mono and Ubuntu Sans Mono on Ubuntu, Cascadia Mono, Fedora's Noto Sans
//! CJK) is printed at the editor's weight, as CSS does: the weight axis is set to it, within the
//! axis' range, for shaping, for the glyphs' widths and for the embedded font, which `subsetter`
//! makes as an instance at that weight (a CFF2 font becomes TrueType outlines on the way; PDF has no
//! variable fonts). Only a font without a bold of its own gets a stroke to look bold, and one
//! without an italic is slanted.
//!
//! A printed preview brings several fonts (the UI's for its text, bold, italic, the editor's for
//! code), colours, areas, lines and pictures. Emoji come from a font of pictures (Noto Color Emoji)
//! or of coloured layers (Segoe UI Emoji), which a PDF cannot embed: each is drawn as a picture that
//! names its character (ActualText).
//!
//! Its links can be clicked: an address opens, and a link inside the document goes to its place on a
//! page. The headings make the outline (bookmarks) that PDF viewers show beside the pages, as deep as
//! their levels.

use std::collections::{BTreeSet, HashMap};
use std::io::Write as _;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use pdf_writer::types::{CidFontType, FontFlags, LineCapStyle, LineJoinStyle, SystemInfo, TextRenderingMode, UnicodeCmap};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use rp_core::print::{Color, Face, Item, MM_PER_PT, Picture, Text};
use rustybuzz::ttf_parser;
use unicode_bidi::{BidiClass, ParagraphBidiInfo};

use super::nav::Nav;

/// A font file and the face in it (a collection, `.ttc`, holds several).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontRef {
    pub path: PathBuf,
    pub index: u32,
}

/// What the PDF is of.
pub struct Doc<'a> {
    /// The PDF's title (the document's name).
    pub title: &'a str,
    /// The sheet as it lies, in mm.
    pub sheet_mm: (f32, f32),
    /// In colour; else text is black and the rest grey.
    pub color: bool,
    /// The fonts `Text::font` counts in.
    pub faces: &'a [Face],
}

/// Where fonts come from: the file of one of the document's fonts, then one for each character it
/// lacks.
pub trait Fonts {
    fn primary(&mut self, face: &Face) -> Option<FontRef>;
    fn fallback(&mut self, face: &Face, c: char) -> Option<FontRef>;
    /// The font of coloured emoji, if there is one.
    fn emoji(&mut self) -> Option<FontRef> {
        None
    }
    /// The parts of a text written in `face` that the system shows as coloured emoji, where it can tell;
    /// else Unicode's rules decide (`emoji_ranges`).
    fn emoji_in(&mut self, _face: &Face, _text: &str) -> Option<Vec<Range<usize>>> {
        None
    }
    /// An emoji drawn by the system, where that font has coloured layers instead of pictures.
    fn emoji_picture(&mut self, _: &str) -> Option<EmojiPicture> {
        None
    }
}

/// An emoji's picture, its transparency (a byte a pixel), and its place.
pub struct EmojiPicture {
    pub picture: Picture,
    pub alpha: Vec<u8>,
    pub place: Place,
}

/// Where an emoji's picture goes: left, bottom, width and height in ems.
#[derive(Clone, Copy)]
pub struct Place(pub [f32; 4]);

/// Characters that are drawn as coloured pictures: other fonts have some of them as plain signs, but
/// not the ones made of several characters (skin tones, families, flags).
fn is_emoji(c: char) -> bool {
    matches!(c as u32, 0x1F1E6..=0x1F1FF | 0x1F300..=0x1F64F | 0x1F680..=0x1F6FF | 0x1F7E0..=0x1F7F0 | 0x1F900..=0x1F9FF | 0x1FA70..=0x1FAFF)
}

/// The older signs that Unicode shows in colour unless told otherwise (Emoji_Presentation).
fn is_emoji_sign(c: char) -> bool {
    matches!(c as u32,
        0x231A..=0x231B | 0x23E9..=0x23EC | 0x23F0 | 0x23F3 | 0x25FD..=0x25FE | 0x2614..=0x2615 | 0x2648..=0x2653 | 0x267F
        | 0x2693 | 0x26A1 | 0x26AA..=0x26AB | 0x26BD..=0x26BE | 0x26C4..=0x26C5 | 0x26CE | 0x26D4 | 0x26EA | 0x26F2..=0x26F3
        | 0x26F5 | 0x26FA | 0x26FD | 0x2705 | 0x270A..=0x270B | 0x2728 | 0x274C | 0x274E | 0x2753..=0x2755 | 0x2757
        | 0x2795..=0x2797 | 0x27B0 | 0x27BF | 0x2B1B..=0x2B1C | 0x2B50 | 0x2B55
        | 0x1F004 | 0x1F0CF | 0x1F18E | 0x1F191..=0x1F19A | 0x1F201 | 0x1F21A | 0x1F22F | 0x1F232..=0x1F236 | 0x1F238..=0x1F23A
        | 0x1F250..=0x1F251)
}

/// "Show the sign before in colour" and "as plain text".
const IN_COLOUR: char = '\u{FE0F}';
const AS_TEXT: char = '\u{FE0E}';

/// Whether a text may have an emoji in it: most have none, and need no closer look.
fn may_have_emoji(text: &str) -> bool {
    !text.is_ascii()
        && text
            .chars()
            .any(|c| c == IN_COLOUR || matches!(c as u32, 0x203C..=0x2BFF | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0x1F000..=0x1FAFF))
}

/// The parts of a text to show as coloured emoji, by Unicode's rules: an emoji with all that belongs to
/// it. `own` tells which characters the text's font has, `emoji` those of the emoji font.
fn emoji_ranges(text: &str, own: &dyn Fn(char) -> bool, emoji: &dyn Fn(char) -> bool) -> Vec<Range<usize>> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let at = |i: usize| chars.get(i).map(|c| c.1);
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut i = 0;
    while let Some(c) = at(i) {
        let shown = match at(i + 1) {
            Some(AS_TEXT) => false,
            // (a digit only in a keycap)
            Some(IN_COLOUR) => !c.is_ascii() || at(i + 2) == Some('\u{20E3}'),
            _ => is_emoji(c) || is_emoji_sign(c) && !own(c),
        };
        let start = i;
        i += 1;
        if !shown || !emoji(c) {
            continue;
        }
        loop {
            match at(i) {
                // a keycap, a skin tone, the letters in a flag of a part of a country
                Some(IN_COLOUR | '\u{20E3}' | '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0020}'..='\u{E007F}') => i += 1,
                // joined with the next one (a family)
                Some('\u{200D}') if at(i + 1).is_some_and(emoji) => i += 2,
                _ => break,
            }
        }
        let end = chars.get(i).map_or(text.len(), |c| c.0);
        match out.last_mut() {
            Some(r) if r.end == chars[start].0 => r.end = end,
            _ => out.push(chars[start].0..end),
        }
    }
    out
}

/// How far a font without an italic of its own is slanted.
const SLANT: f32 = 0.2;

/// A shaped glyph of a run, in ems from the run's start and baseline.
#[derive(Debug, Clone)]
struct Glyph {
    /// The byte in the run its cluster starts at.
    at: usize,
    font: usize,
    gid: u16,
    x: f32,
    y: f32,
    /// Its cluster's characters, on the first glyph of each cluster.
    text: Option<String>,
    /// The characters it stands for itself, where its cluster has several glyphs.
    own: Option<String>,
    rtl: bool,
}

/// A loaded font.
struct Font {
    data: Arc<Vec<u8>>,
    index: u32,
    /// The weight axis' value to print at (a variable font asked for a weight other than its default).
    wght: Option<f32>,
    emoji: Emoji,
}

/// Whether a font's letters are drawn as pictures.
#[derive(Clone, Copy, PartialEq)]
enum Emoji {
    No,
    /// It holds them (Noto Color Emoji).
    Held,
    /// The system draws them (`Fonts::emoji_picture`).
    Drawn,
}

const WGHT: [u8; 4] = *b"wght";

/// What the document uses of a font.
#[derive(Default)]
struct Usage {
    remap: subsetter::GlyphRemapper,
    /// New glyph id → the characters it shows (the first ones it was used for).
    unicode: HashMap<u16, String>,
}

impl Usage {
    /// Notes what a cluster's glyphs stand for. Whether their characters, read in order, are the
    /// cluster's: else these have to be written beside it.
    fn note(&mut self, cluster: &[Glyph]) -> bool {
        let text = cluster[0].text.as_deref().unwrap_or_default();
        // (a font often has one glyph for the space and the no-break space, which are alike to a reader)
        let plain = |t: &str| t.replace('\u{A0}', " ");
        let mut read = Vec::with_capacity(cluster.len());
        for g in cluster {
            let own = if cluster.len() == 1 { text } else { g.own.as_deref().unwrap_or_default() };
            let new = self.remap.remap(g.gid);
            // (a joiner's glyph is an empty one, often the space's)
            if !own.chars().all(|c| unicode_bidi::bidi_class(c) == BidiClass::BN) {
                self.unicode.entry(new).or_insert_with(|| plain(own));
            }
            read.push(new);
        }
        if cluster[0].rtl {
            read.reverse();
        }
        let mut read = read.iter().map(|g| self.unicode.get(g).map_or("", String::as_str));
        if let [_] = cluster {
            // (nearly all of them)
            let read = read.next_back().unwrap_or_default();
            return read == text || read == plain(text);
        }
        // (a glyph without characters is read in each viewer's own way)
        read.clone().all(|t| !t.is_empty()) && read.collect::<String>() == plain(text)
    }
}

fn shaping_face(f: &Font) -> Option<rustybuzz::Face<'_>> {
    let mut face = rustybuzz::Face::from_slice(&f.data, f.index)?;
    if let Some(w) = f.wght {
        face.set_variations(&[rustybuzz::Variation { tag: ttf_parser::Tag::from_bytes(&WGHT), value: w }]);
    }
    Some(face)
}

/// The font as ttf-parser reads it at the weight it is printed at (advances follow HVAR / gvar).
fn ttf(f: &Font) -> anyhow::Result<ttf_parser::Face<'_>> {
    let mut face = ttf_parser::Face::parse(&f.data, f.index)?;
    if let Some(w) = f.wght {
        face.set_variation(ttf_parser::Tag::from_bytes(&WGHT), w);
    }
    Ok(face)
}

fn covers(f: &Font, c: char) -> bool {
    ttf_parser::Face::parse(&f.data, f.index).ok().and_then(|face| face.glyph_index(c)).is_some_and(|g| g.0 != 0)
}

/// The files read so far: a bold and an italic often come from one file, and a Chinese font is large.
#[derive(Default)]
struct Files(HashMap<PathBuf, Arc<Vec<u8>>>);

fn load(files: &mut Files, r: &FontRef, weight: u16) -> Option<Font> {
    let data = match files.0.get(&r.path) {
        Some(d) => d.clone(),
        None => {
            let d = Arc::new(std::fs::read(&r.path).ok()?);
            files.0.insert(r.path.clone(), d.clone());
            d
        }
    };
    let face = ttf_parser::Face::parse(&data, r.index).ok()?;
    // the editor's weight within what the font's weight axis allows, as CSS does; at the axis'
    // default the font is used as it is (`None`), hinting and all
    let wght = face
        .variation_axes()
        .into_iter()
        .find(|a| a.tag == ttf_parser::Tag::from_bytes(&WGHT) && a.min_value <= a.max_value)
        .map(|a| ((weight as f32).clamp(a.min_value, a.max_value), a.def_value))
        .and_then(|(w, default)| (w != default).then_some(w));
    let t = face.tables();
    let emoji = if t.glyf.is_none() && t.cff.is_none() && t.cff2.is_none() { Emoji::Held } else { Emoji::No };
    Some(Font { data, index: r.index, wght, emoji })
}

/// Marks and joiners stay in the font of the character before them (when it has them), so a base
/// and its accents are shaped together.
fn clings(c: char) -> bool {
    matches!(unicode_bidi::bidi_class(c), BidiClass::NSM | BidiClass::BN) || ('\u{FE00}'..='\u{FE0F}').contains(&c)
}

/// The fonts of a document: for each character in each of its faces, the font that has it.
#[derive(Default)]
struct Chosen {
    fonts: Vec<Font>,
    of: HashMap<(usize, char), usize>,
    /// Each face's own font.
    primary: HashMap<usize, usize>,
    /// The emoji font, and what each text (in its face) takes from it.
    emoji: Option<usize>,
    pictured: HashMap<(usize, String), Vec<Range<usize>>>,
}

impl Chosen {
    fn font(&self, face: usize, c: char) -> usize {
        self.of.get(&(face, c)).or(self.primary.get(&face)).copied().unwrap_or(0)
    }

    fn pictured(&self, face: usize, text: &str) -> &[Range<usize>] {
        if self.pictured.is_empty() || text.is_ascii() {
            return &[];
        }
        self.pictured.get(&(face, text.to_string())).map_or(&[], Vec::as_slice)
    }
}

/// Chooses a font for every character of the sheets: the face's own when it has it, else a fallback.
fn assign(sheets: &[Vec<Item>], faces: &[Face], src: &mut dyn Fonts) -> anyhow::Result<Chosen> {
    // each face's texts, those that may have emoji only once
    let mut texts: std::collections::BTreeMap<usize, (BTreeSet<char>, BTreeSet<&str>)> = Default::default();
    for item in sheets.iter().flatten() {
        if let Item::Text(t) = item
            && !t.text.is_empty()
        {
            let (chars, special) = texts.entry(t.font).or_default();
            if may_have_emoji(&t.text) {
                special.insert(&t.text);
            } else {
                chars.extend(t.text.chars().filter(|c| !c.is_control()));
            }
        }
    }
    let mut out = Chosen::default();
    let mut refs: Vec<(FontRef, Option<u32>)> = Vec::new();
    let mut files = Files::default();
    let emoji = src.emoji();
    // (asked once with a letter it surely has)
    let drawn = emoji.is_some() && src.emoji_picture("\u{1F600}").is_some();
    // a font's place in the list; the same file at the same weight is one font
    let mut add = |fonts: &mut Vec<Font>, r: FontRef, weight: u16| -> Option<usize> {
        let mut f = load(&mut files, &r, weight)?;
        if drawn && emoji.as_ref() == Some(&r) && f.emoji == Emoji::No {
            (f.emoji, f.wght) = (Emoji::Drawn, None);
        }
        let key = (r, f.wght.map(f32::to_bits));
        if let Some(i) = refs.iter().position(|x| *x == key) {
            return Some(i);
        }
        fonts.push(f);
        refs.push(key);
        Some(fonts.len() - 1)
    };
    for (ix, (mut chars, special)) in texts {
        let face = faces.get(ix).ok_or_else(|| anyhow::anyhow!("a font is missing"))?;
        let r = src.primary(face).ok_or_else(|| anyhow::anyhow!("no font was found to print with"))?;
        let path = r.path.clone();
        let primary = add(&mut out.fonts, r, face.weight).ok_or_else(|| anyhow::anyhow!("couldn't read the font {}", path.display()))?;
        out.primary.insert(ix, primary);
        for text in special {
            let ranges = match &emoji {
                Some(r) => src.emoji_in(face, text).unwrap_or_else(|| {
                    // (a file read already, or one that is read only now that it is needed)
                    let i = add(&mut out.fonts, r.clone(), 400);
                    let has = |i: usize, c| covers(&out.fonts[i], c);
                    i.map_or(vec![], |i| emoji_ranges(text, &|c| has(primary, c), &|c| has(i, c)))
                }),
                None => vec![],
            };
            let ranges = match (ranges.is_empty(), &emoji) {
                (false, Some(r)) => {
                    out.emoji = add(&mut out.fonts, r.clone(), 400).filter(|&i| out.fonts[i].emoji != Emoji::No);
                    if out.emoji.is_some() { ranges } else { vec![] }
                }
                _ => vec![],
            };
            let rest = text.char_indices().filter(|(i, c)| !c.is_control() && !ranges.iter().any(|r| r.contains(i)));
            chars.extend(rest.map(|(_, c)| c));
            if !ranges.is_empty() {
                out.pictured.insert((ix, text.to_string()), ranges);
            }
        }
        // the fonts this face has used so far
        let mut mine = vec![primary];
        for c in chars {
            let mut found = mine.iter().copied().find(|&i| covers(&out.fonts[i], c));
            if found.is_none()
                && !clings(c)
                && let Some(i) = src.fallback(face, c).and_then(|r| add(&mut out.fonts, r, face.weight))
                && covers(&out.fonts[i], c)
            {
                if !mine.contains(&i) {
                    mine.push(i);
                }
                found = Some(i);
            }
            // (else the face's own empty box, as a missing character shows anywhere)
            out.of.insert((ix, c), found.unwrap_or(primary));
        }
    }
    Ok(out)
}

/// The run's characters cut where the font changes (byte ranges of `text`, logical order).
fn font_segments(text: &str, range: Range<usize>, face: usize, chosen: &Chosen) -> Vec<(Range<usize>, usize)> {
    let pictured = chosen.pictured(face, text);
    let mut segs: Vec<(Range<usize>, usize)> = Vec::new();
    for (i, c) in text[range.clone()].char_indices() {
        let at = range.start + i;
        let mut font = chosen.font(face, c);
        if let Some(emoji) = chosen.emoji
            && pictured.iter().any(|r| r.contains(&at))
        {
            font = emoji;
        } else if clings(c)
            && let Some(last) = segs.last()
            && covers(&chosen.fonts[last.1], c)
        {
            font = last.1;
        }
        match segs.last_mut() {
            Some((r, f)) if *f == font => r.end = at + c.len_utf8(),
            _ => segs.push((at..at + c.len_utf8(), font)),
        }
    }
    segs
}

/// The glyphs of one run, in visual order from its left edge, and its width.
fn shape(text: &str, face: usize, chosen: &Chosen, faces: &[rustybuzz::Face]) -> (Vec<Glyph>, f32) {
    // left to right only: one run (the bidirectional algorithm finds nothing to turn round)
    let runs: Vec<(Range<usize>, bool)> = if text.bytes().all(|b| b < 0x80) {
        vec![(0..text.len(), false)]
    } else {
        let info = ParagraphBidiInfo::new(text, None);
        let (levels, runs) = info.visual_runs(0..text.len());
        runs.into_iter().map(|r| (r.clone(), levels[r.start].is_rtl())).collect()
    };
    let mut out = Vec::new();
    let mut pen = 0.0f32;
    for (range, rtl) in runs {
        let mut segs = font_segments(text, range, face, chosen);
        if rtl {
            segs.reverse();
        }
        for (seg, font) in segs {
            let face = &faces[font];
            let upem = face.units_per_em() as f32;
            let s = &text[seg.clone()];
            let mut buf = rustybuzz::UnicodeBuffer::new();
            buf.push_str(s);
            buf.set_direction(if rtl { rustybuzz::Direction::RightToLeft } else { rustybuzz::Direction::LeftToRight });
            buf.guess_segment_properties();
            let shaped = rustybuzz::shape(face, &[], buf);
            // each cluster's characters: from its start to the next cluster's
            let starts: BTreeSet<usize> = shaped.glyph_infos().iter().map(|g| g.cluster as usize).collect();
            let (infos, positions) = (shaped.glyph_infos(), shaped.glyph_positions());
            let mut done = 0;
            for cluster in infos.chunk_by(|a, b| a.cluster == b.cluster) {
                let start = cluster[0].cluster as usize;
                let end = starts.range(start + 1..).next().copied().unwrap_or(s.len());
                let text = s.get(start..end).unwrap_or_default();
                let mut own = if cluster.len() > 1 { own_characters(face, text, cluster) } else { vec![] }.into_iter();
                // a joiner on its own has done its work and shows nothing; its empty glyph would only cut
                // the word in two for who reads the PDF
                let unseen = !text.is_empty() && text.chars().all(|c| unicode_bidi::bidi_class(c) == BidiClass::BN);
                for (i, (info, pos)) in cluster.iter().zip(&positions[done..]).enumerate() {
                    if unseen {
                        pen += pos.x_advance as f32 / upem;
                        continue;
                    }
                    out.push(Glyph {
                        at: seg.start + start,
                        font,
                        gid: info.glyph_id as u16,
                        x: pen + pos.x_offset as f32 / upem,
                        y: pos.y_offset as f32 / upem,
                        text: (i == 0).then(|| text.to_string()),
                        own: own.next(),
                        rtl,
                    });
                    pen += pos.x_advance as f32 / upem;
                }
                done += cluster.len();
            }
        }
    }
    (out, pen)
}

/// What each glyph of a cluster stands for: the character whose glyph it is, and the first of the
/// others for the characters that are left.
fn own_characters(face: &rustybuzz::Face, text: &str, cluster: &[rustybuzz::GlyphInfo]) -> Vec<String> {
    let mut left: Vec<(char, Option<u32>)> = text.chars().map(|c| (c, face.glyph_index(c).map(|g| g.0 as u32))).collect();
    let mut own: Vec<String> = cluster
        .iter()
        .map(|g| left.iter().position(|c| c.1 == Some(g.glyph_id)).map_or(String::new(), |i| left.remove(i).0.into()))
        .collect();
    if let Some(first) = own.iter_mut().find(|t| t.is_empty()) {
        *first = left.iter().map(|c| c.0).collect();
    }
    own
}

fn compress(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = e.write_all(data);
    e.finish().unwrap_or_default()
}

/// The document's pictures: each drawn as often as it comes, stored once.
#[derive(Default)]
struct Images {
    list: Vec<Image>,
    pictures: HashMap<*const Picture, usize>,
    /// Emoji, by font and glyph, or by their characters; `None` for one that could not be read.
    glyphs: HashMap<(usize, u16), Option<(usize, Place)>>,
    drawn: HashMap<String, Option<(usize, Place)>>,
}

/// A picture as the PDF stores it.
struct Image {
    id: Ref,
    width: u32,
    height: u32,
    /// Compressed; one byte a pixel when `grey`.
    data: Vec<u8>,
    grey: bool,
    alpha: Option<(Ref, Vec<u8>)>,
}

impl Images {
    fn add(&mut self, p: &Picture, alpha: Option<Vec<u8>>, color: bool, next: &mut impl FnMut() -> Ref) -> usize {
        let grey = !color || p.rgb.as_chunks::<3>().0.iter().all(|c| c[0] == c[1] && c[1] == c[2]);
        self.list.push(Image {
            id: next(),
            width: p.width,
            height: p.height,
            data: if grey { compress(&p.greys()) } else { compress(&p.rgb) },
            grey,
            alpha: alpha.map(|a| (next(), compress(&a))),
        });
        self.list.len() - 1
    }

    fn picture(&mut self, p: &Arc<Picture>, color: bool, next: &mut impl FnMut() -> Ref) -> usize {
        if let Some(&i) = self.pictures.get(&Arc::as_ptr(p)) {
            return i;
        }
        let i = self.add(p, None, color, next);
        self.pictures.insert(Arc::as_ptr(p), i);
        i
    }

    fn emoji(&mut self, g: &Glyph, f: &Font, src: &mut dyn Fonts, color: bool, next: &mut impl FnMut() -> Ref) -> Option<(usize, Place)> {
        // (what more glyphs an emoji's first one has are in the system's picture)
        let words = if f.emoji == Emoji::Drawn { Some(g.text.as_deref().filter(|t| !t.is_empty())?) } else { None };
        let known = match words {
            Some(words) => self.drawn.get(words),
            None => self.glyphs.get(&(g.font, g.gid)),
        };
        if let Some(e) = known {
            return *e;
        }
        let made = match words {
            Some(words) => src.emoji_picture(words),
            None => held_picture(f, g.gid),
        };
        let made = made.map(|e| (self.add(&e.picture, Some(e.alpha), color, next), e.place));
        match words {
            Some(words) => self.drawn.insert(words.to_string(), made),
            None => self.glyphs.insert((g.font, g.gid), made),
        };
        made
    }

    fn write(&self, pdf: &mut Pdf) {
        for i in &self.list {
            let mut x = pdf.image_xobject(i.id, &i.data);
            x.filter(Filter::FlateDecode);
            x.width(i.width as i32).height(i.height as i32).bits_per_component(8).interpolate(true);
            if i.grey {
                x.color_space().device_gray();
            } else {
                x.color_space().device_rgb();
            }
            if let Some((id, _)) = &i.alpha {
                x.s_mask(*id);
            }
            x.finish();
            if let Some((id, data)) = &i.alpha {
                let mut m = pdf.image_xobject(*id, data);
                m.filter(Filter::FlateDecode);
                m.width(i.width as i32).height(i.height as i32).bits_per_component(8);
                m.color_space().device_gray();
            }
        }
    }
}

/// An emoji's picture out of its font.
fn held_picture(f: &Font, gid: u16) -> Option<EmojiPicture> {
    let face = ttf_parser::Face::parse(&f.data, f.index).ok()?;
    let r = face.glyph_raster_image(ttf_parser::GlyphId(gid), 160)?;
    if r.format != ttf_parser::RasterImageFormat::PNG {
        return None;
    }
    let px = image::load_from_memory_with_format(r.data, image::ImageFormat::Png).ok()?.into_rgba8();
    let em = r.pixels_per_em.max(1) as f32;
    let place = Place([r.x as f32 / em, r.y as f32 / em, r.width as f32 / em, r.height as f32 / em]);
    let (width, height) = px.dimensions();
    let rgb = px.pixels().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let alpha = px.pixels().map(|p| p[3]).collect();
    Some(EmojiPicture { picture: Picture { width, height, rgb }, alpha, place })
}

/// A sheet's drawing instructions being written; lengths in points from the sheet's bottom left.
struct Canvas {
    c: Content,
    /// The sheet's height.
    sh: f32,
    color: bool,
    fill: Option<Color>,
    stroke: Option<Color>,
}

fn unit(c: u8) -> f32 {
    (c as f32 / 255. * 1000.).round() / 1000.
}

impl Canvas {
    fn fill(&mut self, k: Color) {
        if self.fill.replace(k) != Some(k) {
            if k.0 == k.1 && k.1 == k.2 {
                self.c.set_fill_gray(unit(k.0));
            } else {
                self.c.set_fill_rgb(unit(k.0), unit(k.1), unit(k.2));
            }
        }
    }

    fn stroke(&mut self, k: Color) {
        if self.stroke.replace(k) != Some(k) {
            if k.0 == k.1 && k.1 == k.2 {
                self.c.set_stroke_gray(unit(k.0));
            } else {
                self.c.set_stroke_rgb(unit(k.0), unit(k.1), unit(k.2));
            }
        }
    }

    /// A rectangle's outline (mm from the sheet's top left), its corners rounded.
    fn path(&mut self, r: &rp_core::print::Rect, radius: f32) {
        let (x, y, w, h) = (r.x / MM_PER_PT, self.sh - (r.y + r.h) / MM_PER_PT, r.w / MM_PER_PT, r.h / MM_PER_PT);
        let q = (radius / MM_PER_PT).min(w / 2.).min(h / 2.);
        if q <= 0.01 {
            self.c.rect(x, y, w, h);
            return;
        }
        // a quarter of a circle as a Bézier curve
        let k = q * 0.4477;
        self.c
            .move_to(x + q, y)
            .line_to(x + w - q, y)
            .cubic_to(x + w - k, y, x + w, y + k, x + w, y + q)
            .line_to(x + w, y + h - q)
            .cubic_to(x + w, y + h - k, x + w - k, y + h, x + w - q, y + h)
            .line_to(x + q, y + h)
            .cubic_to(x + k, y + h, x, y + h - k, x, y + h - q)
            .line_to(x, y + q)
            .cubic_to(x, y + k, x + k, y, x + q, y)
            .close_path();
    }

    fn image(&mut self, name: &str, [x, y, w, h]: [f32; 4]) {
        self.c.save_state();
        self.c.transform([w, 0., 0., h, x, y]);
        self.c.x_object(Name(name.as_bytes()));
        self.c.restore_state();
    }
}

fn image_name(i: usize) -> String {
    format!("I{i}")
}

/// The sheets as a PDF document. `done` is told how many of them are finished, after each; `None` when
/// `cancelled` said so before the end.
pub fn write(
    doc: &Doc,
    sheets: &[Vec<Item>],
    src: &mut dyn Fonts,
    done: &(dyn Fn(usize) + Sync),
    cancelled: &(dyn Fn() -> bool + Sync),
) -> anyhow::Result<Option<Vec<u8>>> {
    let chosen = assign(sheets, doc.faces, src)?;
    let fonts = &chosen.fonts;
    let mut usage: Vec<Usage> = fonts.iter().map(|_| Usage::default()).collect();
    // each font's glyph widths in thousandths of an em (the PDF's unit), its weight as drawn, and
    // whether it is an italic
    let (mut widths, mut drawn, mut names) = (Vec::new(), Vec::new(), Vec::new());
    let mut alloc = Ref::new(1);
    let mut next = || alloc.bump();
    let catalog_id = next();
    let pages_id = next();
    let info_id = next();
    for (i, f) in fonts.iter().enumerate() {
        let face = ttf(f)?;
        let upem = face.units_per_em() as f32;
        widths.push(
            (0..face.number_of_glyphs())
                .map(|g| face.glyph_hor_advance(ttf_parser::GlyphId(g)).unwrap_or(0) as f32 * 1000. / upem)
                .collect::<Vec<f32>>(),
        );
        drawn.push((f.wght.unwrap_or(face.weight().to_number() as f32), face.is_italic() || face.italic_angle() != 0.));
        names.push(format!("F{i}"));
    }
    let font_ids: Vec<Ref> = fonts.iter().map(|_| next()).collect();

    let (sw, sh) = (doc.sheet_mm.0 / MM_PER_PT, doc.sheet_mm.1 / MM_PER_PT);
    let mut pdf = Pdf::new();
    // (an empty document has a page too: a PDF needs one)
    let page_ids: Vec<Ref> = (0..sheets.len().max(1)).map(|_| next()).collect();
    let nav = Nav::new(sheets, sh);
    let mut images = Images::default();
    {
        let faces: Vec<rustybuzz::Face> = fonts
            .iter()
            .map(|f| shaping_face(f).ok_or_else(|| anyhow::anyhow!("a font couldn't be read")))
            .collect::<anyhow::Result<_>>()?;
        for (n, sheet) in sheets.iter().enumerate() {
            if cancelled() {
                return Ok(None);
            }
            let mut c = Canvas { c: Content::new(), sh, color: doc.color, fill: None, stroke: None };
            let mut on_page = BTreeSet::new();
            for item in sheet {
                match item {
                    Item::Text(t) => {
                        let (glyphs, width) = shape(&t.text, t.font, &chosen, &faces);
                        text(
                            &mut c,
                            t,
                            &glyphs,
                            width,
                            doc,
                            fonts,
                            (&names, &widths, &drawn),
                            &mut usage,
                            &mut images,
                            &mut on_page,
                            src,
                            &mut next,
                        );
                    }
                    Item::Fill { rect, color, radius } => {
                        c.fill(color.paint(doc.color));
                        c.path(rect, *radius);
                        c.c.fill_nonzero();
                    }
                    Item::Frame { rect, width, color, radius } => {
                        c.stroke(color.paint(doc.color));
                        c.c.set_line_width(width / MM_PER_PT);
                        // (the line inside the rectangle, as on the screen)
                        let w = *width;
                        let inner = rp_core::print::Rect { x: rect.x + w / 2., y: rect.y + w / 2., w: rect.w - w, h: rect.h - w };
                        c.path(&inner, (radius - w / 2.).max(0.));
                        c.c.stroke();
                    }
                    Item::Line { points, width, color } => {
                        c.stroke(color.paint(doc.color));
                        c.c.set_line_width(width / MM_PER_PT);
                        c.c.set_line_cap(LineCapStyle::RoundCap).set_line_join(LineJoinStyle::RoundJoin);
                        for (i, (x, y)) in points.iter().enumerate() {
                            let (x, y) = (x / MM_PER_PT, sh - y / MM_PER_PT);
                            if i == 0 {
                                c.c.move_to(x, y);
                            } else {
                                c.c.line_to(x, y);
                            }
                        }
                        c.c.stroke();
                        c.c.set_line_cap(LineCapStyle::ButtCap).set_line_join(LineJoinStyle::MiterJoin);
                    }
                    Item::Picture { rect, picture } => {
                        let i = images.picture(picture, doc.color, &mut next);
                        on_page.insert(i);
                        let (w, h) = (rect.w / MM_PER_PT, rect.h / MM_PER_PT);
                        c.image(&image_name(i), [rect.x / MM_PER_PT, sh - rect.y / MM_PER_PT - h, w, h]);
                    }
                    Item::Link { .. } | Item::Place { .. } | Item::Heading { .. } => {}
                }
            }
            let links = nav.links(&mut pdf, sheet, sh, &page_ids, &mut next);
            let content_id = next();
            let data = compress(&c.c.finish());
            pdf.stream(content_id, &data).filter(Filter::FlateDecode);
            let mut page = pdf.page(page_ids[n]);
            page.media_box(Rect::new(0., 0., sw, sh)).parent(pages_id).contents(content_id);
            if !links.is_empty() {
                page.annotations(links);
            }
            let mut res = page.resources();
            let mut fd = res.fonts();
            for (i, (name, fid)) in names.iter().zip(&font_ids).enumerate() {
                if fonts[i].emoji == Emoji::No {
                    fd.pair(Name(name.as_bytes()), *fid);
                }
            }
            fd.finish();
            if !on_page.is_empty() {
                let mut xs = res.x_objects();
                for i in on_page {
                    xs.pair(Name(image_name(i).as_bytes()), images.list[i].id);
                }
                xs.finish();
            }
            res.finish();
            page.finish();
            done(n + 1);
        }
    }
    if sheets.is_empty() {
        pdf.page(page_ids[0]).media_box(Rect::new(0., 0., sw, sh)).parent(pages_id);
    }
    pdf.pages(pages_id).kids(page_ids.iter().copied()).count(page_ids.len() as i32);
    let outline = nav.outline(&mut pdf, &page_ids, &mut next);
    let mut cat = pdf.catalog(catalog_id);
    cat.pages(pages_id);
    if let Some(id) = outline {
        cat.outlines(id);
    }
    cat.viewer_preferences().display_doc_title(true);
    cat.finish();
    pdf.document_info(info_id).title(TextStr(doc.title)).producer(TextStr("rustypad"));

    images.write(&mut pdf);
    for (i, f) in fonts.iter().enumerate() {
        if f.emoji == Emoji::No {
            write_font(&mut pdf, &mut next, font_ids[i], i, f, &usage[i], &widths[i])?;
        }
    }
    Ok(Some(pdf.finish()))
}

/// Letters of South-East Asia, written without spaces between the words.
fn unspaced(c: char) -> bool {
    matches!(c as u32, 0x0E00..=0x0FFF | 0x1000..=0x109F | 0x1780..=0x17FF)
}

/// Whether two clusters beside each other are of one word, whose text is given together where glyphs do
/// not tell it: PDF readers put the pieces of a text in order by their places, and Hindi's vowels overlap
/// the letters beside them. (Not from right to left: most readers turn the whole text round there.)
fn same_word(a: &Glyph, b: &Glyph, fonts: &[Font]) -> bool {
    let apart = |g: &Glyph| {
        let own = |t: &str| t.starts_with(|c: char| c.is_whitespace() || unspaced(c));
        g.rtl || fonts[g.font].emoji != Emoji::No || g.text.as_deref().is_some_and(own)
    };
    !apart(a) && !apart(b)
}

/// Whether a cluster has marks over or under its letter, which some readers take for a line of its own.
/// (They read Thai's right, and from right to left the text beside them would be turned round.)
fn marked(cluster: &[Glyph], widths: &[f32]) -> bool {
    let over = |a: &Glyph, b: &Glyph| b.y != a.y || b.x + 0.001 < a.x + widths.get(a.gid as usize).copied().unwrap_or(0.) / 1000.;
    !cluster[0].rtl
        && !cluster[0].text.as_deref().is_some_and(|t| t.starts_with(unspaced))
        && cluster.windows(2).any(|w| over(&w[0], &w[1]))
}

/// One run of text.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn text(
    c: &mut Canvas,
    t: &Text,
    glyphs: &[Glyph],
    width: f32,
    doc: &Doc,
    fonts: &[Font],
    (names, widths, drawn): (&[String], &[Vec<f32>], &[(f32, bool)]),
    usage: &mut [Usage],
    images: &mut Images,
    on_page: &mut BTreeSet<usize>,
    src: &mut dyn Fonts,
    next: &mut impl FnMut() -> Ref,
) {
    if glyphs.is_empty() {
        return;
    }
    let size = t.size / MM_PER_PT;
    let (x0, y0) = (t.x / MM_PER_PT, c.sh - t.baseline / MM_PER_PT);
    // The layout may have measured another font (for one a variable font's bold at its regular width,
    // which is all GPUI has, or another fallback): what is drawn is made as wide as its place, so that
    // it stays clear of what follows. Each font's part of a left-to-right run has its own place.
    let ltr = glyphs.windows(2).all(|w| w[0].at <= w[1].at);
    let laid: Vec<(usize, f32)> = t
        .text
        .char_indices()
        .zip(&t.advances)
        .scan(0., |x, ((i, _), a)| {
            let at = *x;
            *x += a / t.size;
            Some((i, at))
        })
        .collect();
    let laid_width = t.advances.iter().sum::<f32>() / t.size;
    let laid_at = |i: usize| laid.get(laid.partition_point(|l| l.0 < i)).map_or(laid_width, |l| l.1);
    let stretch = |own: f32, laid: f32| {
        if own > 0. && laid > 0. && (own - laid).abs() > laid * 0.005 { (laid / own).clamp(0.8, 1.25) } else { 1. }
    };
    // where each glyph goes: its left edge, and how much it is stretched. (A mark over a letter is moved
    // with the letter: it has no place of its own in the layout.)
    let mut places: Vec<(f32, f32)> = Vec::with_capacity(glyphs.len());
    if !ltr || glyphs.iter().all(|g| g.font == glyphs[0].font) {
        let k = stretch(width, laid_width);
        places.extend(glyphs.iter().map(|g| (g.x * k, k)));
    } else {
        for part in glyphs.chunk_by(|a, b| a.font == b.font && fonts[a.font].emoji == Emoji::No) {
            let end = glyphs.get(places.len() + part.len());
            let start = part[0].x;
            let own = end.map_or(width, |g| g.x) - start;
            let (from, to) = (laid_at(part[0].at), end.map_or(laid_width, |g| laid_at(g.at)));
            let k = stretch(own, to - from);
            places.extend(part.iter().map(|g| (from + (g.x - start) * k, k)));
        }
    }
    // the clusters in a row whose glyphs tell their characters, and the others with their text
    let mut parts: Vec<(usize, Option<String>)> = Vec::new();
    let mut at = 0;
    for word in glyphs.chunk_by(|a, b| b.text.is_none() || same_word(a, b, fonts)) {
        let clusters: Vec<&[Glyph]> = word.chunk_by(|_, b| b.text.is_none()).collect();
        // (an emoji names its characters itself)
        let known: Vec<bool> = clusters
            .iter()
            .map(|c| {
                let font = c[0].font;
                fonts[font].emoji != Emoji::No || (usage[font].note(c) & !marked(c, &widths[font]))
            })
            .collect();
        // from the first to the last that has to be told
        let from = known.iter().position(|k| !k).unwrap_or(known.len());
        let to = known.iter().rposition(|k| !k).map_or(from, |i| i + 1);
        let glyphs_of = |r: Range<usize>| clusters[r].iter().map(|c| c.len()).sum::<usize>();
        for (range, told) in [(0..from, false), (from..to, true), (to..known.len(), false)] {
            if range.is_empty() {
                continue;
            }
            at += glyphs_of(range.clone());
            match parts.last_mut() {
                Some((end, None)) if !told => *end = at,
                _ => parts.push((at, told.then(|| clusters[range].iter().filter_map(|c| c[0].text.as_deref()).collect()))),
            }
        }
    }
    let ink = t.color.ink(c.color);
    let face = &doc.faces[t.font];
    let mut i = 0;
    let mut part = 0;
    while i < glyphs.len() {
        let (part_end, beside) = (parts[part].0, &parts[part].1);
        if let Some(text) = beside
            && (i == 0 || part > 0 && i == parts[part - 1].0)
        {
            c.c.begin_marked_content_with_properties(Name(b"Span")).properties().actual_text(TextStr(text));
        }
        // a stretch in one font on one baseline
        let first = &glyphs[i];
        let font = first.font;
        if fonts[font].emoji != Emoji::No {
            if let Some((n, Place([x, y, w, h]))) = images.emoji(first, &fonts[font], src, c.color, next) {
                on_page.insert(n);
                let (left, k) = places[i];
                let place = [x0 + (left + x * k) * size, y0 + (first.y + y * k) * size, w * k * size, h * k * size];
                let mark = first.text.as_deref().filter(|t| !t.is_empty());
                if let Some(text) = mark {
                    c.c.begin_marked_content_with_properties(Name(b"Span")).properties().actual_text(TextStr(text));
                }
                c.image(&image_name(n), place);
                if mark.is_some() {
                    c.c.end_marked_content();
                }
            }
            i += 1;
            part += (i == part_end) as usize;
            continue;
        }
        let mut j = i + 1;
        while j < part_end && glyphs[j].font == font && glyphs[j].y == first.y {
            j += 1;
        }
        let (left, stretch) = places[i];
        // a font without a bold or an italic of its own
        let bold = face.weight >= 600 && drawn[font].0 < 600.;
        let slant = if face.italic && !drawn[font].1 { SLANT } else { 0. };
        c.fill(ink);
        if bold {
            c.stroke(ink);
            c.c.set_line_width(size * 0.035);
        }
        c.c.begin_text();
        if bold {
            c.c.set_text_rendering_mode(TextRenderingMode::FillStroke);
        }
        c.c.set_font(Name(names[font].as_bytes()), size);
        c.c.set_text_matrix([stretch, 0., slant, 1., x0 + left * size, y0 + first.y * size]);
        let mut shown = c.c.show_positioned();
        let mut items = shown.items();
        let mut run: Vec<u8> = Vec::new();
        let mut at = first.x;
        for gl in &glyphs[i..j] {
            // (TJ's numbers move back by thousandths of an em)
            let adjust = (at - gl.x) * 1000.;
            if adjust.abs() > 0.01 {
                if !run.is_empty() {
                    items.show(Str(&run));
                    run.clear();
                }
                items.adjust(adjust);
            }
            let new = usage[font].remap.remap(gl.gid);
            run.extend_from_slice(&new.to_be_bytes());
            at = gl.x + widths[font].get(gl.gid as usize).copied().unwrap_or(0.) / 1000.;
        }
        if !run.is_empty() {
            items.show(Str(&run));
        }
        drop(items);
        shown.finish();
        if bold {
            c.c.set_text_rendering_mode(TextRenderingMode::Fill);
        }
        c.c.end_text();
        i = j;
        if i == part_end {
            if beside.is_some() {
                c.c.end_marked_content();
            }
            part += 1;
        }
    }
}

/// A Type 0 font of the subset of `f` the pages use (CIDs are the subset's glyph ids).
fn write_font(pdf: &mut Pdf, next: &mut impl FnMut() -> Ref, id: Ref, n: usize, f: &Font, u: &Usage, widths: &[f32]) -> anyhow::Result<()> {
    let face = ttf(f)?;
    // an instance at the printed weight; a CFF2 font becomes TrueType outlines on the way
    let coords: Vec<(subsetter::Tag, f32)> = f.wght.map(|w| (subsetter::Tag::new(&WGHT), w)).into_iter().collect();
    let subset = subsetter::subset_with_variations(&f.data, f.index, &coords, &u.remap)
        .map_err(|e| anyhow::anyhow!("couldn't embed a font: {e}"))?;
    let cff = ttf_parser::RawFace::parse(&subset, 0).ok().and_then(|r| r.table(ttf_parser::Tag::from_bytes(b"CFF "))).is_some();
    let file = if cff {
        // the bare CFF table (CIDFontType0C), which PDF 1.3 readers know
        ttf_parser::RawFace::parse(&subset, 0)
            .ok()
            .and_then(|r| r.table(ttf_parser::Tag::from_bytes(b"CFF ")))
            .map(<[u8]>::to_vec)
            .ok_or_else(|| anyhow::anyhow!("couldn't embed a font"))?
    } else {
        subset
    };

    // "ABCDEF+Name": a subset's tag, different for each font of the document
    let ps = face
        .names()
        .into_iter()
        .filter(|nm| nm.name_id == ttf_parser::name_id::POST_SCRIPT_NAME)
        // (ttf-parser decodes the Unicode records; a Macintosh one is ASCII)
        .find_map(|nm| {
            nm.to_string()
                .or_else(|| (nm.platform_id == ttf_parser::PlatformId::Macintosh).then(|| String::from_utf8_lossy(nm.name).into_owned()))
        })
        .unwrap_or_else(|| format!("Font{n}"));
    let ps: String = ps.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    let mut h: u32 = 2166136261 ^ n as u32;
    for g in u.remap.remapped_gids() {
        h = (h ^ g as u32).wrapping_mul(16777619);
    }
    // (an instance is another font: its weight is in the tag and the name, "CascadiaMono-Roman" being
    // the default instance's name)
    if let Some(w) = f.wght {
        h = (h ^ w.to_bits()).wrapping_mul(16777619);
    }
    let tag: String = (0..6).map(|k| (b'A' + ((h >> (k * 5)) % 26) as u8) as char).collect();
    let ps = match f.wght {
        Some(w) => format!("{}-wght{}", ps.split('-').next().unwrap_or(&ps), w.round() as i32),
        None => ps,
    };
    let base = format!("{tag}+{ps}");

    let (cid_id, desc_id, file_id, cmap_id) = (next(), next(), next(), next());
    let upem = face.units_per_em() as f32;
    let k = 1000. / upem;

    pdf.type0_font(id)
        .base_font(Name(base.as_bytes()))
        .encoding_predefined(Name(b"Identity-H"))
        .descendant_font(cid_id)
        .to_unicode(cmap_id);

    let mut cid = pdf.cid_font(cid_id);
    cid.subtype(if cff { CidFontType::Type0 } else { CidFontType::Type2 })
        .base_font(Name(base.as_bytes()))
        .system_info(SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"Identity"), supplement: 0 })
        .font_descriptor(desc_id)
        .default_width(0.);
    cid.widths().consecutive(0, u.remap.remapped_gids().map(|g| widths.get(g as usize).copied().unwrap_or(0.)));
    if !cff {
        cid.cid_to_gid_map_predefined(Name(b"Identity"));
    }
    cid.finish();

    let bbox = face.global_bounding_box();
    let mut flags = FontFlags::SYMBOLIC;
    if face.is_monospaced() {
        flags |= FontFlags::FIXED_PITCH;
    }
    if face.is_italic() {
        flags |= FontFlags::ITALIC;
    }
    let ascent = face.ascender() as f32 * k;
    let mut d = pdf.font_descriptor(desc_id);
    d.name(Name(base.as_bytes()))
        .flags(flags)
        .bbox(Rect::new(bbox.x_min as f32 * k, bbox.y_min as f32 * k, bbox.x_max as f32 * k, bbox.y_max as f32 * k))
        .italic_angle(face.italic_angle())
        .ascent(ascent)
        .descent(face.descender() as f32 * k)
        .cap_height(face.capital_height().map_or(ascent, |c| c as f32 * k))
        .stem_v(10. + 0.244 * (f.wght.unwrap_or(face.weight().to_number() as f32) - 50.));
    if cff {
        d.font_file3(file_id);
    } else {
        d.font_file2(file_id);
    }
    d.finish();

    let packed = compress(&file);
    let mut s = pdf.stream(file_id, &packed);
    s.filter(Filter::FlateDecode);
    if cff {
        s.pair(Name(b"Subtype"), Name(b"CIDFontType0C"));
    } else {
        s.pair(Name(b"Length1"), file.len() as i32);
    }
    s.finish();

    let mut cmap = UnicodeCmap::new(Name(b"Custom"), SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"UCS"), supplement: 0 });
    let mut pairs: Vec<(&u16, &String)> = u.unicode.iter().collect();
    pairs.sort();
    for (gid, text) in pairs {
        cmap.pair_with_multiple(*gid, text.chars());
    }
    let data = compress(&cmap.finish());
    pdf.stream(cmap_id, &data).filter(Filter::FlateDecode);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;

    use super::*;
    #[cfg(not(windows))]
    use crate::print::fonts;

    /// Windows' fonts by the names fontconfig has for them.
    #[cfg(windows)]
    mod fonts {
        use super::*;

        fn face(family: &str, weight: u16, italic: bool) -> Face {
            let family = if family == "emoji" { "Segoe UI Emoji" } else { "Consolas" };
            Face { family: family.into(), weight, italic }
        }

        pub fn find(family: &str, weight: u16, italic: bool) -> Option<FontRef> {
            crate::print::System::default().primary(&face(family, weight, italic))
        }

        pub fn fallback(family: &str, weight: u16, italic: bool, c: char) -> Option<FontRef> {
            crate::print::System::default().fallback(&face(family, weight, italic), c)
        }
    }

    /// The PDF's own instructions, as text (all but the streams).
    fn body(pdf: &[u8]) -> String {
        String::from_utf8_lossy(pdf).into_owned()
    }

    #[test]
    fn links_lead_to_addresses_and_pages() {
        use rp_core::print::Link;
        let rect = rp_core::print::Rect { x: 25.4, y: 25.4, w: 25.4, h: 5.0 };
        let link = |to| Item::Link { rect, to };
        let heading = |y, level, title: &str| Item::Heading { y, level, title: title.into() };
        let sheets = vec![
            vec![
                heading(20.0, 1, "Żółw"),
                link(Link::Uri("https://example.com/(a)".into())),
                link(Link::Place(40)),
                link(Link::Place(41)),
                link(Link::Dead),
            ],
            vec![heading(20.0, 2, "Part"), Item::Place { y: 127.0, at: 40 }, heading(130.0, 3, "Deep"), Item::Place { y: 9.0, at: 40 }],
        ];
        let s = body(&whole(&doc(&faces(400)), &sheets, &mut File("test-variable.ttf")));
        // (the place that is not there and the dead link have no area)
        assert_eq!(s.matches("/Subtype /Link").count(), 2);
        assert!(s.contains("/URI (https://example.com/\\(a\\))") || s.contains("/URI (https://example.com/(a))"), "{s}");
        assert!(s.contains("/Rect [72 "));
        // the second page, 5 in down and a little above it
        let second = s.split("/Kids [").nth(1).unwrap().split(']').next().unwrap().split(" 0 R").nth(1).unwrap().trim().to_string();
        assert!(s.contains(&format!("/D [{second} 0 R /XYZ 0 487.889")), "{s}");
        // the outline: a title in UTF-16, three levels, the third one closed
        assert_eq!(s.matches("/Title").count(), 4);
        assert!(s.contains("/Outlines") && s.contains("/Count -1") && s.contains("(Deep)"));
    }

    #[test]
    fn a_document_without_headings_has_no_outline() {
        assert!(!body(&print_l("test-variable.ttf", 400)).contains("/Outlines"));
    }

    /// The system's fonts, as when printing.
    struct System(&'static str);

    impl Fonts for System {
        fn primary(&mut self, face: &Face) -> Option<FontRef> {
            fonts::find(self.0, face.weight, face.italic)
        }
        fn fallback(&mut self, face: &Face, c: char) -> Option<FontRef> {
            fonts::fallback(self.0, face.weight, face.italic, c)
        }
        fn emoji(&mut self) -> Option<FontRef> {
            fonts::find("emoji", 400, false)
        }
        fn emoji_picture(&mut self, text: &str) -> Option<EmojiPicture> {
            crate::print::System::default().emoji_picture(text)
        }
    }

    fn run(text: &str, x: f32, baseline: f32, muted: bool) -> Item {
        let size = 4.0;
        Item::Text(Text {
            x,
            top: baseline - 3.0,
            baseline,
            size,
            height: 5.0,
            advances: text.chars().map(|_| size * 0.6).collect(),
            text: text.into(),
            font: 0,
            color: if muted { Color::MUTED } else { Color::BLACK },
        })
    }

    /// The PDF's streams, inflated, one after another (to look for text in them).
    fn inflated(pdf: &[u8]) -> String {
        let mut out = String::new();
        let mut rest = pdf;
        while let Some(at) = rest.windows(7).position(|w| w == b"stream\n") {
            let body = &rest[at + 7..];
            let end = body.windows(9).position(|w| w == b"endstream").unwrap_or(body.len());
            let mut d = flate2::read::ZlibDecoder::new(&body[..end]);
            let mut v = Vec::new();
            if d.read_to_end(&mut v).is_ok() {
                out.push_str(&String::from_utf8_lossy(&v));
                out.push('\n');
            }
            rest = body.get(end + 9..).unwrap_or_default();
        }
        out
    }

    /// Regular, bold, italic.
    fn faces(weight: u16) -> Vec<Face> {
        let face = |weight, italic| Face { family: "monospace".into(), weight, italic };
        vec![face(weight, false), face(700, false), face(400, true)]
    }

    fn doc(faces: &[Face]) -> Doc<'_> {
        Doc { title: "notes.txt", sheet_mm: (210.0, 297.0), color: true, faces }
    }

    #[test]
    fn an_empty_document_is_one_empty_page() {
        let pdf = whole(&doc(&faces(400)), &[], &mut System("monospace"));
        let s = String::from_utf8_lossy(&pdf);
        assert!(s.starts_with("%PDF-1.7"));
        assert!(s.contains("/Count 1"));
        assert!(!s.contains("/Type0"));
        assert!(s.contains("(notes.txt)"));
    }

    #[test]
    fn pages_fonts_and_text() {
        if fonts::find("monospace", 400, false).is_none() {
            eprintln!("no fonts here: skipped");
            return;
        }
        let sheets = vec![
            vec![run("Hello, world", 20.0, 30.0, false), run("Page 1 of 2", 20.0, 280.0, true)],
            vec![run("zażółć", 20.0, 30.0, false)],
        ];
        let pdf = whole(&Doc { sheet_mm: (297.0, 210.0), ..doc(&faces(400)) }, &sheets, &mut System("monospace"));
        let s = String::from_utf8_lossy(&pdf);
        assert!(s.contains("/Count 2"));
        // landscape A4 in points
        assert!(s.contains("/MediaBox [0 0 841.8898 595.2756]"), "{}", &s[..s.len().min(2000)]);
        assert!(s.contains("/Subtype /Type0") && s.contains("/Encoding /Identity-H") && s.contains("/ToUnicode"));
        // a subset's name: six capitals and a plus
        let base = s.split("/BaseFont /").nth(1).unwrap();
        assert!(base.as_bytes()[..6].iter().all(u8::is_ascii_uppercase) && base.as_bytes()[6] == b'+');
        let streams = inflated(&pdf);
        // every character can be found again: 'H', 'ż' and the muted grey
        assert!(streams.contains("<0048>") && streams.contains("<017C>"));
        assert!(streams.contains("0.376 g"));
    }

    #[test]
    fn missing_characters_come_from_fallback_fonts() {
        let Some(main) = fonts::find("monospace", 400, false) else { return };
        let sheets = vec![vec![run("abc 中文 שלום مرحبا", 20.0, 30.0, false)]];
        let chosen = assign(&sheets, &faces(400), &mut System("monospace")).unwrap();
        // the CJK characters have a font of their own when the editor's lacks them
        let main_font = load(&mut Files::default(), &main, 400).unwrap();
        if !covers(&main_font, '中') && fonts::fallback("monospace", 400, false, '中').is_some() {
            assert_ne!(chosen.font(0, '中'), 0);
        }
        assert_eq!(chosen.font(0, 'a'), 0);
    }

    #[test]
    fn right_to_left_runs_are_turned_round() {
        let Some(_) = fonts::find("monospace", 400, false) else { return };
        if fonts::fallback("monospace", 400, false, 'ש').is_none() {
            return;
        }
        let text = "ab שלום";
        let sheets = vec![vec![run(text, 0.0, 10.0, false)]];
        let chosen = assign(&sheets, &faces(400), &mut System("monospace")).unwrap();
        let faces: Vec<rustybuzz::Face> = chosen.fonts.iter().map(|f| shaping_face(f).unwrap()).collect();
        let (glyphs, _) = shape(text, 0, &chosen, &faces);
        let order: String = glyphs.iter().filter_map(|g| g.text.clone()).collect();
        // "ab " left to right, then the Hebrew word from its last letter to its first
        assert_eq!(order, "ab םולש");
        assert!(glyphs.windows(2).all(|w| w[0].x <= w[1].x));
    }

    /// One font file, and nothing to fall back to.
    struct File(&'static str);

    impl Fonts for File {
        fn primary(&mut self, _: &Face) -> Option<FontRef> {
            Some(FontRef { path: format!("{}/src/print/fixtures/{}", env!("CARGO_MANIFEST_DIR"), self.0).into(), index: 0 })
        }
        fn fallback(&mut self, _: &Face, _: char) -> Option<FontRef> {
            None
        }
    }

    /// The PDF's streams, inflated.
    fn streams(pdf: &[u8]) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let mut rest = pdf;
        while let Some(at) = rest.windows(7).position(|w| w == b"stream\n") {
            let body = &rest[at + 7..];
            let end = body.windows(9).position(|w| w == b"endstream").unwrap_or(body.len());
            let mut v = Vec::new();
            if flate2::read::ZlibDecoder::new(&body[..end]).read_to_end(&mut v).is_ok() {
                out.push(v);
            }
            rest = body.get(end + 9..).unwrap_or_default();
        }
        out
    }

    /// The width of the bar the test fonts draw for "l" (the subset's glyph 1), in the embedded font.
    fn embedded_stem(pdf: &[u8]) -> f32 {
        struct Xs(f32, f32);
        impl ttf_parser::OutlineBuilder for Xs {
            fn move_to(&mut self, x: f32, _: f32) {
                (self.0, self.1) = (self.0.min(x), self.1.max(x));
            }
            fn line_to(&mut self, x: f32, y: f32) {
                self.move_to(x, y)
            }
            fn quad_to(&mut self, _: f32, _: f32, x: f32, y: f32) {
                self.move_to(x, y)
            }
            fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, x: f32, y: f32) {
                self.move_to(x, y)
            }
            fn close(&mut self) {}
        }
        let font = streams(pdf).into_iter().find(|s| ttf_parser::Face::parse(s, 0).is_ok()).expect("an embedded TrueType font");
        let face = ttf_parser::Face::parse(&font, 0).unwrap();
        let mut xs = Xs(f32::MAX, f32::MIN);
        face.outline_glyph(ttf_parser::GlyphId(1), &mut xs).expect("the bar");
        xs.1 - xs.0
    }

    /// The document, which nobody cancels.
    fn whole(doc: &Doc, sheets: &[Vec<Item>], src: &mut dyn Fonts) -> Vec<u8> {
        write(doc, sheets, src, &|_| {}, &|| false).unwrap().unwrap()
    }

    fn print_l(font: &'static str, weight: u16) -> Vec<u8> {
        whole(&doc(&faces(weight)), &[vec![run("l l", 20.0, 30.0, false)]], &mut File(font))
    }

    #[test]
    fn a_cancelled_document_stops_between_pages() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let sheets = vec![vec![run("l l", 20.0, 30.0, false)]; 5];
        let finished = AtomicUsize::new(0);
        let done = |n| finished.store(n, Ordering::Relaxed);
        let pdf =
            write(&doc(&faces(400)), &sheets, &mut File("test-variable.ttf"), &done, &|| finished.load(Ordering::Relaxed) == 2).unwrap();
        assert!(pdf.is_none());
        assert_eq!(finished.load(Ordering::Relaxed), 2);
    }

    /// Whether a stroke is drawn around the text to make it look bold (text rendering mode 2).
    fn stroked(pdf: &[u8]) -> bool {
        streams(pdf).iter().any(|s| String::from_utf8_lossy(s).lines().any(|l| l.trim() == "2 Tr"))
    }

    #[test]
    fn variable_fonts_print_at_the_editors_weight() {
        // the bar is 40 units wide at 100, 100 at 400 and 260 at 900: in between, interpolated
        for (weight, stem) in [(100, 40.0), (300, 80.0), (400, 100.0), (700, 196.0), (900, 260.0), (1000, 260.0)] {
            let pdf = print_l("test-variable.ttf", weight);
            assert!((embedded_stem(&pdf) - stem).abs() < 1.0, "weight {weight}: {} instead of {stem}", embedded_stem(&pdf));
            // its own bold: no stroke drawn around it
            assert!(!stroked(&pdf), "weight {weight}");
        }
        // an instance is named after its weight; the default instance keeps the font's own name
        assert!(String::from_utf8_lossy(&print_l("test-variable.ttf", 700)).contains("+RustypadTestVariable-wght700"));
        assert!(String::from_utf8_lossy(&print_l("test-variable.ttf", 400)).contains("+RustypadTestVariable-W400"));
    }

    #[test]
    fn cff2_fonts_are_embedded_as_truetype() {
        // (subsetter cannot write CFF2, and PDF has no variable fonts)
        for (weight, stem) in [(400, 100.0), (700, 196.0)] {
            let pdf = print_l("test-variable-cff2.otf", weight);
            let s = String::from_utf8_lossy(&pdf);
            assert!(s.contains("/FontFile2") && s.contains("/CIDFontType2"), "weight {weight}");
            assert!((embedded_stem(&pdf) - stem).abs() < 1.0, "weight {weight}: {}", embedded_stem(&pdf));
        }
    }

    #[test]
    fn a_font_without_a_bold_gets_a_stroke() {
        // a static font of weight 400 asked for at 700 (fontconfig had no Bold to give)
        struct Regular(FontRef);
        impl Fonts for Regular {
            fn primary(&mut self, _: &Face) -> Option<FontRef> {
                Some(self.0.clone())
            }
            fn fallback(&mut self, _: &Face, _: char) -> Option<FontRef> {
                None
            }
        }
        let Some(r) = fonts::find("monospace", 400, false) else { return };
        let Ok(bytes) = std::fs::read(&r.path) else { return };
        let Ok(f) = ttf_parser::Face::parse(&bytes, r.index) else { return };
        if f.variation_axes().into_iter().next().is_some() || f.weight().to_number() >= 600 {
            eprintln!("no static Regular monospace font here: skipped");
            return;
        }
        let print = |weight| whole(&doc(&faces(weight)), &[vec![run("bold?", 20.0, 30.0, false)]], &mut Regular(r.clone()));
        assert!(stroked(&print(700)));
        assert!(!stroked(&print(400)));
    }

    #[test]
    fn a_printed_preview_has_colours_shapes_and_pictures() {
        if fonts::find("monospace", 400, false).is_none() {
            return;
        }
        let rect = rp_core::print::Rect { x: 20.0, y: 40.0, w: 50.0, h: 20.0 };
        let red = Color(255, 0, 0);
        let picture = Arc::new(Picture { width: 2, height: 1, rgb: vec![255, 0, 0, 0, 0, 255] });
        let styled = |font, color| {
            let Item::Text(t) = run("link", 20.0, 30.0, false) else { unreachable!() };
            Item::Text(Text { font, color, ..t })
        };
        let sheet = vec![
            Item::Fill { rect, color: red, radius: 2.0 },
            Item::Frame { rect, width: 0.3, color: red, radius: 0.0 },
            Item::Line { points: vec![(20.0, 70.0), (30.0, 80.0)], width: 0.5, color: red },
            Item::Picture { rect, picture: picture.clone() },
            Item::Picture { rect: rp_core::print::Rect { y: 100.0, ..rect }, picture },
            styled(1, red),
            styled(2, Color::BLACK),
        ];
        let print = |color| whole(&Doc { color, ..doc(&faces(400)) }, std::slice::from_ref(&sheet), &mut System("monospace"));
        let pdf = print(true);
        let s = String::from_utf8_lossy(&pdf);
        assert_eq!(s.matches("/Subtype /Image").count(), 1, "the picture is stored once");
        assert!(s.contains("/DeviceRGB"));
        let all = inflated(&pdf);
        assert!(all.contains("1 0 0 rg") && all.contains("1 0 0 RG"));
        assert_eq!(all.matches("/I0 Do").count(), 2);
        // in black and white: the text black, the rest grey
        let pdf = print(false);
        assert!(!String::from_utf8_lossy(&pdf).contains("/DeviceRGB"));
        let all = inflated(&pdf);
        assert!(!all.contains(" rg") && all.contains("0 g"));
    }

    #[test]
    fn emoji_follow_unicodes_rules() {
        // (the text's font has the letters, the digits and "⚡"; the emoji font also has the digits)
        let own = |c: char| c.is_alphanumeric() || c == '⚡';
        let emoji = |c: char| c.is_ascii_digit() || (c as u32 >= 0x2600 && !clings(c));
        let found = |text: &'static str| emoji_ranges(text, &own, &emoji).into_iter().map(|r| &text[r]).collect::<Vec<_>>();
        assert_eq!(found("⚠️ ✔ ❤️ a"), ["⚠️", "❤️"]);
        assert_eq!(found("✅ ⚡ ⚡️ ⭐"), ["✅", "⚡️", "⭐"]);
        assert_eq!(found("1 1️⃣ 12"), ["1️⃣"]);
        assert_eq!(found("👩‍❤️‍👩 👍🏽😀 ☀︎ 😀︎"), ["👩‍❤️‍👩", "👍🏽😀"]);
    }

    /// Glyph ids and what each stands for itself, as one cluster.
    fn cluster(text: &str, glyphs: &[(u16, &str)], rtl: bool) -> Vec<Glyph> {
        let glyph = |(i, &(gid, own)): (usize, &(u16, &str))| Glyph {
            at: 0,
            font: 0,
            gid,
            x: 0.0,
            y: 0.0,
            text: (i == 0).then(|| text.into()),
            own: (glyphs.len() > 1).then(|| own.into()),
            rtl,
        };
        glyphs.iter().enumerate().map(glyph).collect()
    }

    #[test]
    fn glyphs_that_do_not_tell_their_characters_get_them_beside() {
        let mut u = Usage::default();
        // a Thai letter with a mark, then without it
        assert!(u.note(&cluster("วั", &[(1, "ว"), (2, "ั")], false)));
        assert!(u.note(&cluster("ว", &[(1, "")], false)));
        // Hindi's "नि" shows its vowel first; the letter is itself all the same
        assert!(!u.note(&cluster("नि", &[(3, "ि"), (4, "न")], false)));
        assert!(u.note(&cluster("न", &[(4, "")], false)));
        // Hebrew's glyphs come from the left, so a mark is before its letter
        assert!(u.note(&cluster("בּ", &[(5, "ּ"), (6, "ב")], true)));
        // one glyph for two letters, elsewhere for another; a glyph that stands for nothing
        assert!(u.note(&cluster("fi", &[(7, "")], false)));
        assert!(!u.note(&cluster("ﬁ", &[(7, "")], false)));
        assert!(!u.note(&cluster("ab", &[(8, "ab"), (9, "")], false)));
        // a joiner drawn with the space's empty glyph, and the no-break space
        assert!(!u.note(&cluster("\u{200C}", &[(10, "")], false)));
        assert!(u.note(&cluster("\u{A0}", &[(10, "")], false)));
        assert!(u.note(&cluster(" ", &[(10, "")], false)));
    }

    #[test]
    fn emoji_are_pictures() {
        // (Noto Color Emoji has no outlines to embed: that must not stop the printing)
        let Some(f) = fonts::find("emoji", 400, false).and_then(|r| load(&mut Files::default(), &r, 400)) else { return };
        if !cfg!(windows) && f.emoji != Emoji::Held {
            eprintln!("no font of coloured emoji here: skipped");
            return;
        }
        // (a hand of a skin colour, two characters, is one picture)
        let pdf = whole(&doc(&faces(400)), &[vec![run("a 😀 b 👍🏽 ❤️", 20.0, 30.0, false)]], &mut System("monospace"));
        assert_eq!(String::from_utf8_lossy(&pdf).matches("/SMask").count(), 3);
        assert_eq!(inflated(&pdf).matches("/ActualText").count(), 3);
    }
}
