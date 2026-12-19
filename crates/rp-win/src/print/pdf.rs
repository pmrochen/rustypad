//! The printed sheets as a PDF, which is what CUPS prints (its filters turn it into what each
//! printer takes) and what "Save to PDF" writes.
//!
//! Each sheet is one page of the paper's size as it lies (a landscape sheet is a landscape page).
//! The text is in the editor's font, embedded as a subset; a character the font lacks comes from
//! the font fontconfig falls back to (Chinese, Arabic, Hebrew…), as on the screen. Runs are shaped
//! with rustybuzz (Arabic joins, ligatures, marks) after the bidirectional algorithm has put them in
//! their visual order, so right-to-left text reads as in the preview, starting at the run's left
//! edge. Glyphs keep the advances the font gives them, which is what the preview draws (the
//! layout's own widths are those of the same font). Every glyph is mapped back to its characters
//! (ToUnicode), so the text can be selected, searched and copied, and the document's name is the
//! PDF's title.
//!
//! A variable font (Ubuntu Mono and Ubuntu Sans Mono on Ubuntu, Cascadia Mono, Fedora's Noto Sans
//! CJK) is printed at the editor's weight, as CSS does: the weight axis is set to it, within the
//! axis' range, for shaping, for the glyphs' widths and for the embedded font, which `subsetter`
//! makes as an instance at that weight (a CFF2 font becomes TrueType outlines on the way; PDF has no
//! variable fonts). Only a font without a bold of its own gets a stroke to look bold.

use std::collections::{BTreeSet, HashMap};
use std::io::Write as _;
use std::ops::Range;

use pdf_writer::types::{CidFontType, FontFlags, SystemInfo, TextRenderingMode, UnicodeCmap};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use rp_core::print::{MM_PER_PT, Text};
use rustybuzz::ttf_parser;
use unicode_bidi::{BidiClass, ParagraphBidiInfo};

use super::fonts::FontRef;

/// What the PDF is of.
pub struct Doc<'a> {
    /// The PDF's title (the document's name).
    pub title: &'a str,
    /// The sheet as it lies, in mm.
    pub sheet_mm: (f32, f32),
    /// Line numbers, header and footer in grey; else everything black.
    pub color: bool,
    /// The editor's weight, for when the font found has no bold of its own.
    pub weight: u16,
}

/// Where fonts come from: the editor's font, then one for each character it lacks.
pub trait Fonts {
    fn primary(&mut self) -> Option<FontRef>;
    fn fallback(&mut self, c: char) -> Option<FontRef>;
}

/// The grey of line numbers, header and footer (Windows prints #606060).
const MUTED: f32 = 0.376;

/// A shaped glyph of a run, in ems from the run's start and baseline.
#[derive(Debug, Clone)]
struct Glyph {
    font: usize,
    gid: u16,
    x: f32,
    y: f32,
    /// The characters it stands for, on the first glyph of each cluster.
    text: Option<String>,
}

/// A loaded font.
struct Font {
    data: Vec<u8>,
    index: u32,
    /// The weight axis' value to print at (a variable font asked for a weight other than its default).
    wght: Option<f32>,
}

const WGHT: [u8; 4] = *b"wght";

/// What the document uses of a font.
#[derive(Default)]
struct Usage {
    remap: subsetter::GlyphRemapper,
    /// New glyph id → the characters it shows (the first ones it was used for).
    unicode: HashMap<u16, String>,
}

fn face(f: &Font) -> Option<rustybuzz::Face<'_>> {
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

fn load(r: &FontRef, weight: u16) -> Option<Font> {
    let data = std::fs::read(&r.path).ok()?;
    let face = ttf_parser::Face::parse(&data, r.index).ok()?;
    // the editor's weight within what the font's weight axis allows, as CSS does; at the axis'
    // default the font is used as it is (`None`), hinting and all
    let wght = face
        .variation_axes()
        .into_iter()
        .find(|a| a.tag == ttf_parser::Tag::from_bytes(&WGHT) && a.min_value <= a.max_value)
        .map(|a| ((weight as f32).clamp(a.min_value, a.max_value), a.def_value))
        .and_then(|(w, default)| (w != default).then_some(w));
    Some(Font { data, index: r.index, wght })
}

/// Marks and joiners stay in the font of the character before them (when it has them), so a base
/// and its accents are shaped together.
fn clings(c: char) -> bool {
    matches!(unicode_bidi::bidi_class(c), BidiClass::NSM | BidiClass::BN) || ('\u{FE00}'..='\u{FE0F}').contains(&c)
}

/// Chooses a font for every character of the sheets: the editor's when it has it, else a fallback.
fn assign(sheets: &[Vec<Text>], weight: u16, src: &mut dyn Fonts) -> anyhow::Result<(Vec<Font>, HashMap<char, usize>)> {
    let chars: BTreeSet<char> = sheets.iter().flatten().flat_map(|t| t.text.chars()).collect();
    let mut fonts: Vec<Font> = Vec::new();
    let mut refs: Vec<FontRef> = Vec::new();
    let mut of = HashMap::new();
    if chars.is_empty() {
        return Ok((fonts, of));
    }
    let primary = src.primary().ok_or_else(|| anyhow::anyhow!("no font was found to print with"))?;
    fonts.push(load(&primary, weight).ok_or_else(|| anyhow::anyhow!("couldn't read the font {}", primary.path.display()))?);
    refs.push(primary);
    for c in chars {
        if c.is_control() {
            continue;
        }
        let mut found = (0..fonts.len()).find(|&i| covers(&fonts[i], c));
        if found.is_none()
            && !clings(c)
            && let Some(r) = src.fallback(c)
        {
            found = match refs.iter().position(|x| *x == r) {
                Some(i) => covers(&fonts[i], c).then_some(i),
                None => load(&r, weight).filter(|f| covers(f, c)).map(|f| {
                    fonts.push(f);
                    refs.push(r);
                    fonts.len() - 1
                }),
            };
        }
        // (else the editor font's empty box, as a missing character shows anywhere)
        of.insert(c, found.unwrap_or(0));
    }
    Ok((fonts, of))
}

/// The run's characters cut where the font changes (byte ranges of `text`, logical order).
fn font_segments(text: &str, range: Range<usize>, of: &HashMap<char, usize>, fonts: &[Font]) -> Vec<(Range<usize>, usize)> {
    let mut segs: Vec<(Range<usize>, usize)> = Vec::new();
    for (i, c) in text[range.clone()].char_indices() {
        let at = range.start + i;
        let mut font = of.get(&c).copied().unwrap_or(0);
        if clings(c)
            && let Some(last) = segs.last()
            && covers(&fonts[last.1], c)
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

/// The glyphs of one run, in visual order from its left edge.
fn shape(text: &str, of: &HashMap<char, usize>, fonts: &[Font], faces: &[rustybuzz::Face]) -> Vec<Glyph> {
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
        let mut segs = font_segments(text, range, of, fonts);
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
            let mut named = BTreeSet::new();
            for (info, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
                let start = info.cluster as usize;
                let text = named.insert(start).then(|| {
                    let end = starts.range(start + 1..).next().copied().unwrap_or(s.len());
                    s.get(start..end).unwrap_or_default().to_string()
                });
                out.push(Glyph {
                    font,
                    gid: info.glyph_id as u16,
                    x: pen + pos.x_offset as f32 / upem,
                    y: pos.y_offset as f32 / upem,
                    text,
                });
                pen += pos.x_advance as f32 / upem;
            }
        }
    }
    out
}

fn compress(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = e.write_all(data);
    e.finish().unwrap_or_default()
}

/// The sheets as a PDF document.
pub fn write(doc: &Doc, sheets: &[Vec<Text>], src: &mut dyn Fonts) -> anyhow::Result<Vec<u8>> {
    let (fonts, of) = assign(sheets, doc.weight, src)?;
    let mut usage: Vec<Usage> = fonts.iter().map(|_| Usage::default()).collect();
    // each font's glyph widths in thousandths of an em (the PDF's unit), and whether it needs a
    // stroke to look bold
    let (mut widths, mut fake_bold, mut names) = (Vec::new(), Vec::new(), Vec::new());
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
        // a variable font printed at its weight is bold already
        let drawn = f.wght.unwrap_or(face.weight().to_number() as f32);
        fake_bold.push(doc.weight >= 600 && drawn < 600.);
        names.push(format!("F{i}"));
    }
    let font_ids: Vec<Ref> = fonts.iter().map(|_| next()).collect();

    let (sw, sh) = (doc.sheet_mm.0 / MM_PER_PT, doc.sheet_mm.1 / MM_PER_PT);
    let mut pdf = Pdf::new();
    let mut page_ids = Vec::new();
    {
        let faces: Vec<rustybuzz::Face> =
            fonts.iter().map(|f| face(f).ok_or_else(|| anyhow::anyhow!("a font couldn't be read"))).collect::<anyhow::Result<_>>()?;
        for sheet in sheets {
            let mut c = Content::new();
            let mut gray = -1.0f32;
            for t in sheet {
                let glyphs = shape(&t.text, &of, &fonts, &faces);
                if glyphs.is_empty() {
                    continue;
                }
                let size = t.size / MM_PER_PT;
                let (x0, y0) = (t.x / MM_PER_PT, sh - t.baseline / MM_PER_PT);
                let g = if t.muted && doc.color { MUTED } else { 0.0 };
                if g != gray {
                    c.set_fill_gray(g);
                    c.set_stroke_gray(g);
                    gray = g;
                }
                c.begin_text();
                let mut i = 0;
                let mut mode = TextRenderingMode::Fill;
                while i < glyphs.len() {
                    // a stretch in one font on one baseline
                    let first = &glyphs[i];
                    let font = first.font;
                    let mut j = i + 1;
                    while j < glyphs.len() && glyphs[j].font == font && glyphs[j].y == first.y {
                        j += 1;
                    }
                    let want = if fake_bold[font] { TextRenderingMode::FillStroke } else { TextRenderingMode::Fill };
                    if want != mode {
                        c.set_text_rendering_mode(want);
                        if want == TextRenderingMode::FillStroke {
                            c.set_line_width(size * 0.035);
                        }
                        mode = want;
                    }
                    c.set_font(Name(names[font].as_bytes()), size);
                    c.set_text_matrix([1., 0., 0., 1., x0 + first.x * size, y0 + first.y * size]);
                    let mut shown = c.show_positioned();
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
                        let u = &mut usage[font];
                        let new = u.remap.remap(gl.gid);
                        if let Some(text) = &gl.text
                            && !text.is_empty()
                        {
                            u.unicode.entry(new).or_insert_with(|| text.clone());
                        }
                        run.extend_from_slice(&new.to_be_bytes());
                        at = gl.x + widths[font].get(gl.gid as usize).copied().unwrap_or(0.) / 1000.;
                    }
                    if !run.is_empty() {
                        items.show(Str(&run));
                    }
                    drop(items);
                    shown.finish();
                    i = j;
                }
                c.end_text();
            }
            let id = next();
            let content_id = next();
            let data = compress(&c.finish());
            pdf.stream(content_id, &data).filter(Filter::FlateDecode);
            let mut page = pdf.page(id);
            page.media_box(Rect::new(0., 0., sw, sh)).parent(pages_id).contents(content_id);
            let mut res = page.resources();
            let mut fd = res.fonts();
            for (name, fid) in names.iter().zip(&font_ids) {
                fd.pair(Name(name.as_bytes()), *fid);
            }
            fd.finish();
            res.finish();
            page.finish();
            page_ids.push(id);
        }
    }
    if page_ids.is_empty() {
        // (a PDF needs a page: an empty document prints an empty sheet)
        let id = next();
        pdf.page(id).media_box(Rect::new(0., 0., sw, sh)).parent(pages_id);
        page_ids.push(id);
    }
    pdf.pages(pages_id).kids(page_ids.iter().copied()).count(page_ids.len() as i32);
    let mut cat = pdf.catalog(catalog_id);
    cat.pages(pages_id);
    cat.viewer_preferences().display_doc_title(true);
    cat.finish();
    pdf.document_info(info_id).title(TextStr(doc.title)).producer(TextStr("rustypad"));

    for (i, f) in fonts.iter().enumerate() {
        write_font(&mut pdf, &mut next, font_ids[i], i, f, &usage[i], &widths[i])?;
    }
    Ok(pdf.finish())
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
    use crate::print::fonts;

    /// The system's fonts through fontconfig, as when printing.
    struct System(&'static str);

    impl Fonts for System {
        fn primary(&mut self) -> Option<FontRef> {
            fonts::find(self.0, 400)
        }
        fn fallback(&mut self, c: char) -> Option<FontRef> {
            fonts::fallback(self.0, 400, c)
        }
    }

    fn run(text: &str, x: f32, baseline: f32, muted: bool) -> Text {
        let size = 4.0;
        Text {
            x,
            top: baseline - 3.0,
            baseline,
            size,
            height: 5.0,
            advances: text.chars().map(|_| size * 0.6).collect(),
            text: text.into(),
            muted,
        }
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

    fn doc() -> Doc<'static> {
        Doc { title: "notes.txt", sheet_mm: (210.0, 297.0), color: true, weight: 400 }
    }

    #[test]
    fn an_empty_document_is_one_empty_page() {
        let pdf = write(&doc(), &[], &mut System("monospace")).unwrap();
        let s = String::from_utf8_lossy(&pdf);
        assert!(s.starts_with("%PDF-1.7"));
        assert!(s.contains("/Count 1"));
        assert!(!s.contains("/Type0"));
        assert!(s.contains("(notes.txt)"));
    }

    #[test]
    fn pages_fonts_and_text() {
        if fonts::find("monospace", 400).is_none() {
            eprintln!("no fonts here: skipped");
            return;
        }
        let sheets = vec![
            vec![run("Hello, world", 20.0, 30.0, false), run("Page 1 of 2", 20.0, 280.0, true)],
            vec![run("zażółć", 20.0, 30.0, false)],
        ];
        let pdf = write(&Doc { sheet_mm: (297.0, 210.0), ..doc() }, &sheets, &mut System("monospace")).unwrap();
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
        let Some(main) = fonts::find("monospace", 400) else { return };
        let sheets = vec![vec![run("abc 中文 שלום مرحبا", 20.0, 30.0, false)]];
        let (fonts, of) = assign(&sheets, 400, &mut System("monospace")).unwrap();
        // the CJK characters have a font of their own when the editor's lacks them
        let main_font = load(&main, 400).unwrap();
        if !covers(&main_font, '中') && fonts::fallback("monospace", 400, '中').is_some() {
            assert_ne!(of[&'中'], 0);
        }
        assert_eq!(of[&'a'], 0);
        assert!(!fonts.is_empty());
    }

    #[test]
    fn right_to_left_runs_are_turned_round() {
        let Some(_) = fonts::find("monospace", 400) else { return };
        if fonts::fallback("monospace", 400, 'ש').is_none() {
            return;
        }
        let text = "ab שלום";
        let sheets = vec![vec![run(text, 0.0, 10.0, false)]];
        let (fonts, of) = assign(&sheets, 400, &mut System("monospace")).unwrap();
        let faces: Vec<rustybuzz::Face> = fonts.iter().map(|f| face(f).unwrap()).collect();
        let glyphs = shape(text, &of, &fonts, &faces);
        let order: String = glyphs.iter().filter_map(|g| g.text.clone()).collect();
        // "ab " left to right, then the Hebrew word from its last letter to its first
        assert_eq!(order, "ab םולש");
        assert!(glyphs.windows(2).all(|w| w[0].x <= w[1].x));
    }

    /// One font file, and nothing to fall back to.
    struct File(&'static str);

    impl Fonts for File {
        fn primary(&mut self) -> Option<FontRef> {
            Some(FontRef { path: format!("{}/src/print/fixtures/{}", env!("CARGO_MANIFEST_DIR"), self.0).into(), index: 0 })
        }
        fn fallback(&mut self, _: char) -> Option<FontRef> {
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

    fn print_l(font: &'static str, weight: u16) -> Vec<u8> {
        write(&Doc { weight, ..doc() }, &[vec![run("l l", 20.0, 30.0, false)]], &mut File(font)).unwrap()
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
            fn primary(&mut self) -> Option<FontRef> {
                Some(self.0.clone())
            }
            fn fallback(&mut self, _: char) -> Option<FontRef> {
                None
            }
        }
        let Some(r) = fonts::find("monospace", 400) else { return };
        let Ok(bytes) = std::fs::read(&r.path) else { return };
        let Ok(f) = ttf_parser::Face::parse(&bytes, r.index) else { return };
        if f.variation_axes().into_iter().next().is_some() || f.weight().to_number() >= 600 {
            eprintln!("no static Regular monospace font here: skipped");
            return;
        }
        let print = |weight| write(&Doc { weight, ..doc() }, &[vec![run("bold?", 20.0, 30.0, false)]], &mut Regular(r.clone())).unwrap();
        assert!(stroked(&print(700)));
        assert!(!stroked(&print(400)));
    }
}
