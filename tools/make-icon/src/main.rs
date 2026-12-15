//! `cargo run -p make-icon` — renders `crates/rp-app/assets/rustypad.svg` (and the simplified
//! `rustypad-small.svg` for 32 px and below) into:
//! * `rustypad.ico` (16–256 px, PNG frames), the exe's and installer's icon;
//! * `rustypad.png` (256 px), the logo alone;
//! * `rustypad-wordmark.svg` and `rustypad-wordmark-on-light.svg`, the wordmark: the logo beside
//!   the name, "rusty" in ink and "pad" in ember, as rustyfiles' (its `tools/make_wordmark.py`:
//!   the same font, colours, sizes and spacing). The letters are outlines from Bricolage Grotesque
//!   96pt SemiBold (`fonts/`, SIL OFL 1.1), so the files need no font to show. The first has the
//!   ink for dark backgrounds (`#f2f0ec`), the second for light ones (`#1b1a1f`, rustyfiles' About
//!   page on a light theme). The About page shows them;
//! * `splash.png`, the Velopack installer's splash: the logo and the name placed as on
//!   rustyfiles' splash (520 × 300, the name in one colour and in Bold), drawn still, on a dark
//!   background of rustypad's own Rust code in Cascadia Mono with letters sparkling. The logo is the 3-D render in `splash/` (made by tools/splash3d
//!   as rustyfiles' splash scene: depth, bevels, the `</>` glowing in its slots), or with
//!   `cargo run -p make-icon -- --splash-2d` (or while there is no render) the flat logo, its
//!   `</>` glowing as rustyfiles' bolt.
//!   With `--splash-falling` the lit letters are sparks that have just dropped onto the code, each
//!   with a tail dissolving upward, instead of twinkling. The flags can be combined.
//! * `rustypad-banner.png`, the README's banner: the splash made as wide as the page (1280 × 300,
//!   drawn at twice that), the logo and the name in the middle, the code in two panes behind them,
//!   with the same flags.

use std::fmt::Write as _;
use std::path::Path;

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::{ExtendedColorType, RgbaImage};
use rustybuzz::ttf_parser;

/// The name's ink on a dark background, and on a light one; "pad" is always ember.
const INK: &str = "#f2f0ec";
const INK_ON_LIGHT: &str = "#1b1a1f";
const EMBER: &str = "#ff6a1a";

/// The wordmark's measures, rustyfiles' own: the logo in a square this big, the name's size in the
/// same units, the gap between them and the letter spacing (in ems: set a little tight).
const LOGO_SIZE: f32 = 1000.0;
const TEXT_SIZE: f32 = 640.0;
const GAP: f32 = 120.0;
const TRACKING: f32 = -0.03;

/// Where the `</>` is in the logo's 1024 square: its middle is the name's x-height's middle.
const CODE_CENTRE_Y: f32 = 568.0 / 1024.0;

/// The sheets' left edge and width in the logo's 1024 square. rustyfiles' folder fills its square
/// from side to side; the sheets leave a margin on each side, which the wordmark leaves out so that
/// the name is as far from the logo as in rustyfiles'.
const SHEET_X: f32 = 100.0;
const SHEET_W: f32 = 800.0;

fn render(svg: &str, size: u32) -> RgbaImage {
    let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).expect("parse svg");
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size).expect("pixmap");
    let scale = size as f32 / tree.size().width().max(tree.size().height());
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    // tiny-skia keeps premultiplied alpha: undo it for the image
    let mut img = RgbaImage::new(size, size);
    for (i, px) in pixmap.pixels().iter().enumerate() {
        let c = px.demultiply();
        img.as_mut()[i * 4..i * 4 + 4].copy_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    img
}

/// A glyph's outline as SVG path commands, from font units (y up) to the picture's (y down).
struct PathPen {
    d: String,
    x: f32,
    baseline: f32,
    scale: f32,
}

impl PathPen {
    fn pt(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.scale, self.baseline - y * self.scale)
    }
}

impl ttf_parser::OutlineBuilder for PathPen {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.pt(x, y);
        let _ = write!(self.d, "M{x:.1} {y:.1}");
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.pt(x, y);
        let _ = write!(self.d, "L{x:.1} {y:.1}");
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let ((x1, y1), (x, y)) = (self.pt(x1, y1), self.pt(x, y));
        let _ = write!(self.d, "Q{x1:.1} {y1:.1} {x:.1} {y:.1}");
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let ((x1, y1), (x2, y2), (x, y)) = (self.pt(x1, y1), self.pt(x2, y2), self.pt(x, y));
        let _ = write!(self.d, "C{x1:.1} {y1:.1} {x2:.1} {y2:.1} {x:.1} {y:.1}");
    }
    fn close(&mut self) {
        self.d.push('Z');
    }
}

/// Bricolage Grotesque at its 96pt optical size: SemiBold (rustyfiles' wordmark) or Bold.
struct Font<'a> {
    face: rustybuzz::Face<'a>,
}

impl Font<'_> {
    /// The x-height for this font size.
    fn x_height(&self, size: f32) -> f32 {
        self.face.x_height().unwrap_or(500) as f32 * size / self.face.units_per_em() as f32
    }

    /// `text` shaped (with kerning) at `size`, starting at `x` on `baseline`, `tracking` ems apart:
    /// the path's commands and the pen's place after the last letter (tracking included).
    fn shape(&self, text: &str, size: f32, x: f32, baseline: f32, tracking: f32) -> (String, f32) {
        let mut buf = rustybuzz::UnicodeBuffer::new();
        buf.push_str(text);
        buf.guess_segment_properties();
        let shaped = rustybuzz::shape(&self.face, &[], buf);
        let scale = size / self.face.units_per_em() as f32;
        let mut pen = PathPen { d: String::new(), x, baseline, scale };
        let mut x = x;
        for (info, pos) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            pen.x = x + pos.x_offset as f32 * scale;
            pen.baseline = baseline - pos.y_offset as f32 * scale;
            self.face.outline_glyph(ttf_parser::GlyphId(info.glyph_id as u16), &mut pen);
            x += pos.x_advance as f32 * scale + tracking * size;
        }
        (pen.d, x)
    }

    /// The name, "rusty" in `ink` and "pad" in `pad` (ember in the wordmark), as two `<path>`s; and
    /// its right edge.
    fn name(&self, size: f32, x: f32, baseline: f32, tracking: f32, ink: &str, pad: &str) -> (String, f32) {
        let (rusty, x) = self.shape("rusty", size, x, baseline, tracking);
        let (pad_d, x) = self.shape("pad", size, x, baseline, tracking);
        (format!("<path fill=\"{ink}\" d=\"{rusty}\"/>\n<path fill=\"{pad}\" d=\"{pad_d}\"/>"), x - tracking * size)
    }
}

/// The logo's insides (from `<defs>` to the end) and its view box, to nest it in another picture.
fn logo_body(svg: &str) -> (&str, &str) {
    let open = svg.find("<svg").expect("<svg");
    let view = svg[open..].split_once("viewBox=\"").and_then(|(_, r)| r.split_once('"')).map(|(v, _)| v).expect("viewBox");
    let start = open + svg[open..].find('>').expect("<svg …>") + 1;
    let end = svg.rfind("</svg>").expect("</svg>");
    (svg[start..end].trim(), view)
}

/// The wordmark: the logo `LOGO_SIZE` tall (without its side margins), the name beside it.
fn wordmark(font: &Font, logo: &str, ink: &str) -> String {
    let (body, view) = logo_body(logo);
    assert_eq!(view, "0 0 1024 1024", "SHEET_X and SHEET_W are in this square");
    let logo_w = LOGO_SIZE * SHEET_W / 1024.0;
    // the name's x-height is centred on the `</>`, as rustyfiles' is on the folder's body
    let baseline = LOGO_SIZE * CODE_CENTRE_Y + font.x_height(TEXT_SIZE) / 2.0;
    let (name, right) = font.name(TEXT_SIZE, logo_w + GAP, baseline, TRACKING, ink, EMBER);
    format!(
        "<!-- rustypad wordmark: the logo and the name, letters as outlines (Bricolage Grotesque, SIL OFL 1.1, see \
         tools/make-icon/fonts/OFL.txt). Made by tools/make-icon. -->\n\
         <svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {right:.1} {LOGO_SIZE:.0}\">\n\
         <svg x=\"0\" y=\"0\" width=\"{logo_w:.1}\" height=\"{LOGO_SIZE:.0}\" viewBox=\"{SHEET_X} 0 {SHEET_W} 1024\">\n{body}\n</svg>\n{name}\n</svg>\n"
    )
}

/// The code behind the splash: rustypad's own (the start of `rp_core::text_ops`' line operations,
/// as they were when the splash was made), as the editor shows it.
const SPLASH_CODE: &str = r#"/// Byte range of the lines the selection touches, without the final line break.
pub fn line_span(text: &str, sel: &Range<usize>) -> Range<usize> {
    let start = text[..sel.start.min(text.len())].rfind('\n').map_or(0, |i| i + 1);
    let mut end_at = sel.end.min(text.len());
    if end_at > sel.start && end_at > 0 && text.as_bytes()[end_at - 1] == b'\n' {
        end_at -= 1;
    }
    let end = text[end_at..].find('\n').map_or(text.len(), |i| end_at + i);
    start..end.max(start)
}

pub fn duplicate_lines(text: &str, sel: Range<usize>) -> Edit {
    let span = line_span(text, &sel);
    let block = &text[span.clone()];
    let shift = block.len() + 1;
    Edit { range: span.end..span.end, replacement: format!("\n{block}"), selection: sel.start + shift..sel.end + shift }
}

pub fn delete_lines(text: &str, sel: Range<usize>) -> Edit {
    let span = line_span(text, &sel);
    // take the line break after the block, or the one before it on the last line
    let range = if span.end < text.len() {
        span.start..span.end + 1
    } else if span.start > 0 {
        span.start - 1..span.end
    } else {
        span.clone()
    };
    let caret = range.start.min(text.len() - (range.end - range.start));
    let after = &text[..range.start];"#;

/// The first line's number in the gutter (where it is in text_ops.rs).
const SPLASH_CODE_LINE: usize = 17;

/// The README banner's second pane: the code a little further down text_ops.rs.
const BANNER_CODE: &str = r##"/// Moves the selected lines one line up (`up`) or down; `None` at the top / bottom.
pub fn move_lines(text: &str, sel: Range<usize>, up: bool) -> Option<Edit> {
    let span = line_span(text, &sel);
    let block = &text[span.clone()];
    if up {
        if span.start == 0 {
            return None;
        }
        let prev_start = text[..span.start - 1].rfind('\n').map_or(0, |i| i + 1);
        let prev = &text[prev_start..span.start - 1];
        let shift = prev.len() + 1;
        Some(Edit { range: prev_start..span.end, replacement: format!("{block}\n{prev}"), selection: sel.start - shift..sel.end - shift })
    } else {
        if span.end >= text.len() {
            return None;
        }
        let next_end = text[span.end + 1..].find('\n').map_or(text.len(), |i| span.end + 1 + i);
        let next = &text[span.end + 1..next_end];
        let shift = next.len() + 1;
        Some(Edit { range: span.start..next_end, replacement: format!("{next}\n{block}"), selection: sel.start + shift..sel.end + shift })
    }
}

/// Comments the selected lines out with `prefix` ("//", "#"), or back in when all of them
/// already are. Blank lines are left alone. With no line comment the block delimiters wrap
/// the lines.
pub fn toggle_comment(text: &str, sel: Range<usize>, prefix: &str, block: (&str, &str)) -> Option<Edit> {
    let span = line_span(text, &sel);
    let lines: Vec<&str> = text[span.clone()].split('\n').collect();
    if prefix.is_empty() {"##;
const BANNER_CODE_LINE: usize = 51;

/// A column of code, as an editor pane: its left edge and width (the code is cut off at its right
/// edge), its lines and the first one's number.
struct Pane {
    x: f32,
    w: f32,
    code: &'static str,
    first_line: usize,
}

/// What a piece of code is, for its colour.
#[derive(Clone, Copy, PartialEq)]
enum Token {
    Plain,
    Punct,
    Comment,
    Keyword,
    Type,
    Number,
    Str,
    Call,
}

impl Token {
    /// The colour and opacity: dim, as behind glass, in the splash's palette (graphite for the text,
    /// ember for keywords, peach for types and numbers, the ink for calls).
    fn paint(self) -> (&'static str, f32) {
        match self {
            Token::Plain => ("#4a4a4f", 0.9),
            Token::Punct => ("#4a4a4f", 0.6),
            Token::Comment => ("#4a4a4f", 0.45),
            Token::Keyword => (EMBER, 0.5),
            Token::Type => ("#ffd2a6", 0.32),
            Token::Number => ("#ffd2a6", 0.45),
            Token::Str => ("#ffd2a6", 0.4),
            Token::Call => (INK, 0.28),
        }
    }
}

/// A line of Rust cut into coloured pieces: (first column, text, kind). Enough of Rust's syntax for
/// the lines above: comments, keywords, types, strings, characters, numbers and calls.
fn tokens(line: &str) -> Vec<(usize, String, Token)> {
    const KEYWORDS: [&str; 10] = ["pub", "fn", "if", "let", "return", "else", "mut", "match", "for", "in"];
    const TYPES: [&str; 4] = ["str", "usize", "u8", "isize"];
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let start = i;
        let kind = if c == '/' && chars.get(i + 1) == Some(&'/') {
            i = chars.len();
            Token::Comment
        } else if c == '"' || (c == '\'' && (chars.get(i + 2) == Some(&'\'') || chars.get(i + 1) == Some(&'\\'))) {
            // a string, or a character ('x' or '\n'): to the closing quote, past escapes
            i += 1;
            while i < chars.len() && chars[i] != c {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            i = (i + 1).min(chars.len());
            Token::Str
        } else if c.is_ascii_digit() {
            while i < chars.len() && chars[i].is_ascii_alphanumeric() {
                i += 1;
            }
            Token::Number
        } else if c.is_alphabetic() || c == '_' {
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            if KEYWORDS.contains(&word.as_str()) {
                Token::Keyword
            } else if c.is_uppercase() || TYPES.contains(&word.as_str()) {
                Token::Type
            } else if chars.get(i) == Some(&'(') {
                Token::Call
            } else {
                Token::Plain
            }
        } else {
            i += 1;
            if c.is_whitespace() {
                continue;
            }
            Token::Punct
        };
        out.push((start, chars[start..i].iter().collect(), kind));
    }
    out
}

/// The splash's background: the code in Cascadia Mono, dim, with letters here and there sparkling
/// (an ember glow around a letter lit near white, the brightest with a small four-pointed flare),
/// seeded, so the same every run.
struct CodeBack {
    /// the code and its line numbers, each piece in its colour
    text: String,
    /// soft ember light around the lit letters, drawn blurred
    glow: String,
    /// the lit letters
    lit: String,
    /// the brightest twinkling letters' stars, or the falling sparks' tails (under the letters)
    flares: String,
}

/// How the lit letters sparkle: twinkling where they are (a glow, the brightest with a star), or as
/// sparks that have just dropped onto the code, each with a tail above it that thins and breaks up
/// into specks as it goes up (`--splash-falling`).
#[derive(Clone, Copy, PartialEq)]
enum Sparks {
    Twinkle,
    Falling,
}

fn code_back(mono: &Font, sparks: Sparks, panes: &[Pane]) -> CodeBack {
    const SIZE: f32 = 9.0;
    const LINE: f32 = 14.0;
    const LEFT: f32 = 36.0;
    const TOP: f32 = 12.0;
    let advance = {
        let id = mono.face.glyph_index('0').expect("0");
        mono.face.glyph_hor_advance(id).unwrap_or(600) as f32 * SIZE / mono.face.units_per_em() as f32
    };
    let mut seed: u64 = 11;
    let mut rnd = || {
        seed = seed * 16807 % 2_147_483_647;
        seed as f32 / 2_147_483_647.0
    };
    // the specks of the falling sparks' tails come from their own sequence, so that both kinds of
    // sparks light the same letters
    let mut speck_seed: u64 = 5;
    let mut speck = || {
        speck_seed = speck_seed * 48271 % 2_147_483_647;
        speck_seed as f32 / 2_147_483_647.0
    };
    let (mut text, mut glow, mut lit, mut flares) = (String::new(), String::new(), String::new(), String::new());
    for (n, pane) in panes.iter().enumerate() {
        // each pane's code is cut off at its right edge (the last one's by the picture's); the next
        // pane has a thin line on its left
        let open = if n + 1 < panes.len() {
            let _ = write!(text, "<clipPath id=\"sp-pane{n}\"><rect x=\"{}\" width=\"{}\" height=\"10000\"/></clipPath>", pane.x, pane.w);
            format!("<g clip-path=\"url(#sp-pane{n})\">")
        } else {
            "<g>".to_string()
        };
        if n > 0 {
            let _ = write!(text, "<rect x=\"{:.1}\" width=\"1\" height=\"10000\" fill=\"#1c1c1f\"/>", pane.x - 0.5);
        }
        for part in [&mut text, &mut glow, &mut lit, &mut flares] {
            part.push_str(&open);
        }
        for (row, line) in pane.code.lines().enumerate() {
            let baseline = TOP + row as f32 * LINE;
            let number = (pane.first_line + row).to_string();
            let (d, _) = mono.shape(&number, SIZE, pane.x + LEFT - 10.0 - number.len() as f32 * advance, baseline, 0.0);
            let _ = write!(text, "<path fill=\"#2a2a2e\" d=\"{d}\"/>");
            for (col, piece, kind) in tokens(line) {
                let x = pane.x + LEFT + col as f32 * advance;
                let (d, _) = mono.shape(&piece, SIZE, x, baseline, 0.0);
                let (fill, opacity) = kind.paint();
                let _ = write!(text, "<path fill=\"{fill}\" fill-opacity=\"{opacity}\" d=\"{d}\"/>");
                // now and then a letter of it sparkles: mostly faintly, a few strongly
                for (k, c) in piece.chars().enumerate() {
                    if c.is_whitespace() || rnd() > 0.08 {
                        continue;
                    }
                    let strength = rnd().powf(1.6);
                    let cx = x + (k as f32 + 0.5) * advance;
                    let cy = baseline - SIZE * 0.36;
                    let (d, _) = mono.shape(&c.to_string(), SIZE, x + k as f32 * advance, baseline, 0.0);
                    let _ = write!(
                        glow,
                        "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{:.1}\" fill-opacity=\"{:.2}\"/>",
                        3.0 + 3.5 * strength,
                        0.2 + 0.6 * strength
                    );
                    let fill = if strength > 0.5 { "#fff0dc" } else { "#ffc58f" };
                    let _ = write!(lit, "<path fill=\"{fill}\" fill-opacity=\"{:.2}\" d=\"{d}\"/>", 0.4 + 0.6 * strength);
                    if sparks == Sparks::Falling {
                        // the tail: a soft ember streak and a thin bright one in it, both narrowing and
                        // fading to nothing upward, then specks scattered over its upper part and past
                        // its end, fainter higher up; and a hot point where the spark landed
                        let len = 6.0 + 40.0 * strength;
                        let top = cy - len;
                        let taper = |w: f32| format!("M{:.2} {cy:.1}L{:.2} {cy:.1}L{cx:.2} {top:.1}Z", cx - w / 2.0, cx + w / 2.0);
                        let _ = write!(
                            flares,
                            "<path d=\"{}\" fill=\"url(#sp-tail-glow)\" fill-opacity=\"{:.2}\" filter=\"url(#sp-tail-blur)\"/>\
                         <path d=\"{}\" fill=\"url(#sp-tail)\" fill-opacity=\"{:.2}\"/>\
                         <circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"{:.1}\" fill=\"#ffb070\" fill-opacity=\"{:.2}\" filter=\"url(#sp-tail-blur)\"/>",
                            taper(4.5 + 2.0 * strength),
                            0.35 + 0.65 * strength,
                            taper(1.4 + 1.2 * strength),
                            0.55 + 0.45 * strength,
                            2.0 + 2.0 * strength,
                            0.3 + 0.6 * strength
                        );
                        for _ in 0..(3.0 + 9.0 * strength) as usize {
                            let up = 0.45 + 0.85 * speck();
                            let (sx, sy) = (cx + (speck() - 0.5) * (1.0 + 4.0 * up), cy - len * up);
                            let _ = write!(
                                flares,
                                "<circle cx=\"{sx:.1}\" cy=\"{sy:.1}\" r=\"{:.2}\" fill=\"#ffc890\" fill-opacity=\"{:.2}\"/>",
                                0.4 + 0.35 * speck(),
                                (1.45 - up).clamp(0.1, 0.8) * (0.45 + 0.55 * strength)
                            );
                        }
                    } else if strength > 0.7 {
                        // a thin four-pointed star, its sides curving in to the letter's middle
                        let r = 4.0 + 8.0 * strength;
                        let (l, t, rt, b) = (cx - r, cy - r, cx + r, cy + r);
                        let q = format!("C{cx:.1} {cy:.1} {cx:.1} {cy:.1}");
                        let _ = write!(
                            flares,
                            "<path fill=\"#fff4e6\" fill-opacity=\"{:.2}\" filter=\"url(#sp-flare)\" d=\"M{l:.1} {cy:.1}{q} {cx:.1} {t:.1}{q} {rt:.1} {cy:.1}{q} {cx:.1} {b:.1}{q} {l:.1} {cy:.1}Z\"/>",
                            0.55 + 0.45 * strength
                        );
                    }
                }
            }
        }
        for part in [&mut text, &mut glow, &mut lit, &mut flares] {
            part.push_str("</g>");
        }
    }
    CodeBack { text, glow, lit, flares }
}

/// The `</>` group of the logo (its three strokes, in `url(#code)`).
fn code_group(body: &str) -> &str {
    let start = body.find("<g fill=\"none\" stroke=\"url(#code)\"").expect("the </> group");
    let end = start + body[start..].find("</g>").expect("</g>") + 4;
    &body[start..end]
}

/// The installer's splash, laid out as rustyfiles' (`tools/splash/scene.html`): 520 × 300, the logo
/// 172 px tall centred at (150, 146) and the name at x 268 in 50 px Bricolage Bold (its weight 700),
/// all of it in the ink as on rustyfiles' splash, on a dark halo that keeps the code behind it from
/// showing through. Behind them, instead of rustyfiles' dot grid and ember ribbon, dim Rust code with
/// sparkling letters ([`code_back`]).
///
/// The `</>` glows as rustyfiles' bolt does (an emissive shape under bloom): a hot core near white,
/// orange halos of growing width spilling past the strokes and over the sheet's edge, and the
/// sheet's face lit around them.
///
/// It comes in three layers, each a whole 520 × 300 picture: what is behind the logo, the logo
/// (drawn flat; the 3-D splash puts tools/splash3d's render in its place) and the name in front.
struct Splash {
    back: String,
    logo: String,
    front: String,
}

/// `flat`: the flat logo, which has an ember glow drawn behind it; the 3-D render brings its own
/// (its bloom), and with both the background around the logo was lit far more than rustyfiles'.
///
/// The README's banner is the same picture made wider: `w` wide, the logo and the name moved `dx`
/// to the right (to the middle), and the code in `panes` side by side.
#[allow(clippy::too_many_arguments)]
fn splash(font: &Font, bold: &Font, mono: &Font, logo: &str, flat: bool, sparks: Sparks, w: f32, dx: f32, panes: &[Pane]) -> Splash {
    const H: f32 = 300.0;
    const LOGO_X: f32 = 150.0;
    const LOGO_Y: f32 = 146.0;
    const LOGO_PX: f32 = 172.0;
    const NAME_X: f32 = 268.0;
    const NAME_PX: f32 = 50.0;
    let (body, view) = logo_body(logo);
    let (top, left) = (LOGO_Y - LOGO_PX / 2.0, LOGO_X - LOGO_PX / 2.0);
    // rustyfiles' splash sets the name 1 px tight; its baseline follows the wordmark's rule (the
    // x-height of the wordmark's font, so that the name sits where it did in SemiBold)
    let baseline = (top + LOGO_PX * CODE_CENTRE_Y + font.x_height(NAME_PX) / 2.0).round();
    let (name, _) = bold.name(NAME_PX, NAME_X, baseline, -1.0 / NAME_PX, INK, INK);
    let (halo, _) = bold.name(NAME_PX, NAME_X, baseline, -1.0 / NAME_PX, "#000", "#000");
    let code = code_back(mono, sparks, panes);

    // the glowing `</>`, in the logo's 1024 square: halos from the widest and faintest to the core
    let strokes = code_group(body);
    let layer = |stroke: &str, width: f32, opacity: f32, filter: &str| {
        let filter = if filter.is_empty() { String::new() } else { format!(" filter=\"url(#{filter})\"") };
        strokes.replacen(
            "stroke=\"url(#code)\" stroke-width=\"64\"",
            &format!("stroke=\"{stroke}\" stroke-width=\"{width}\" stroke-opacity=\"{opacity}\"{filter}"),
            1,
        )
    };
    let glow = [
        layer(EMBER, 170.0, 0.9, "sp-bloom-wide"),
        layer("#ff7a24", 110.0, 0.9, "sp-bloom-mid"),
        layer("#ffb070", 80.0, 0.95, "sp-bloom-near"),
        layer("url(#sp-hot)", 60.0, 1.0, ""),
    ]
    .concat();
    let lit = format!(
        r##"{body}
  <defs>
    <radialGradient id="sp-face" cx="468" cy="568" r="600" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="{EMBER}" stop-opacity="0.6"/><stop offset="0.45" stop-color="#e0501a" stop-opacity="0.32"/><stop offset="1" stop-color="#c8401a" stop-opacity="0.12"/></radialGradient>
    <linearGradient id="sp-hot" x1="0" y1="0" x2="0.35" y2="1"><stop offset="0" stop-color="#fff8ee"/><stop offset="0.55" stop-color="#ffe0bc"/><stop offset="1" stop-color="#ffa868"/></linearGradient>
    <filter id="sp-bloom-wide" x="-60%" y="-60%" width="220%" height="220%"><feGaussianBlur stdDeviation="72"/></filter>
    <filter id="sp-bloom-mid" x="-40%" y="-40%" width="180%" height="180%"><feGaussianBlur stdDeviation="30"/></filter>
    <filter id="sp-bloom-near" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur stdDeviation="12"/></filter>
  </defs>
  <rect x="104" y="64" width="728" height="896" fill="url(#sp-face)" clip-path="url(#sheet)"/>
  {glow}"##
    );
    let layer = |content: String| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {H}">
  <defs>
    <radialGradient id="sp-glow" cx="{}" cy="{LOGO_Y}" r="150" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="{EMBER}" stop-opacity="0.3"/><stop offset="1" stop-color="{EMBER}" stop-opacity="0"/></radialGradient>
    <filter id="sp-light" x="-10%" y="-10%" width="120%" height="120%"><feGaussianBlur stdDeviation="3"/></filter>
    <filter id="sp-flare" x="-10%" y="-10%" width="120%" height="120%"><feGaussianBlur stdDeviation="0.3"/></filter>
    <filter id="sp-tail-blur" x="-150%" y="-20%" width="400%" height="140%"><feGaussianBlur stdDeviation="1.1"/></filter>
    <linearGradient id="sp-tail" x1="0" y1="1" x2="0" y2="0"><stop offset="0" stop-color="#ffe6c4"/><stop offset="0.3" stop-color="#ffb070" stop-opacity="0.55"/><stop offset="1" stop-color="{EMBER}" stop-opacity="0"/></linearGradient>
    <linearGradient id="sp-tail-glow" x1="0" y1="1" x2="0" y2="0"><stop offset="0" stop-color="{EMBER}" stop-opacity="0.8"/><stop offset="0.5" stop-color="{EMBER}" stop-opacity="0.25"/><stop offset="1" stop-color="{EMBER}" stop-opacity="0"/></linearGradient>
    <filter id="sp-halo" x="-20%" y="-60%" width="140%" height="220%"><feGaussianBlur stdDeviation="8"/></filter>
  </defs>
  {content}
</svg>"##,
            LOGO_X + dx
        )
    };
    let glow_behind = if flat { format!("\n  <rect width=\"{w}\" height=\"{H}\" fill=\"url(#sp-glow)\"/>") } else { String::new() };
    Splash {
        back: layer(format!(
            r##"<rect width="{w}" height="{H}" fill="#000"/>
  {text}{glow_behind}
  <g fill="{EMBER}" filter="url(#sp-light)">{glow}</g>
  {flares}
  <g>{lit}</g>"##,
            text = code.text,
            glow = code.glow,
            lit = code.lit,
            flares = code.flares
        )),
        logo: layer(format!(
            r##"<svg x="{}" y="{top}" width="{LOGO_PX}" height="{LOGO_PX}" viewBox="{view}" overflow="visible">{lit}</svg>"##,
            left + dx
        )),
        front: layer(format!(
            r##"<g transform="translate({dx} 0)"><g filter="url(#sp-halo)" opacity="0.95">{halo}{halo}{halo}</g>
  {name}</g>"##
        )),
    }
}

/// Draws an SVG layer over the pixmap, `scale` pixels to a unit.
fn draw(svg: &str, pixmap: &mut resvg::tiny_skia::Pixmap, scale: f32) {
    let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).expect("splash svg");
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
}

/// Puts tools/splash3d's render of the logo on the background: the render (the logo and its
/// bloom on black, which only adds light) plus the background where the mask says the logo is not.
/// Both pictures are the splash (520 × 300) at twice its size; they are scaled to `scale` and put
/// `dx` units from the left.
fn put_3d_logo(pixmap: &mut resvg::tiny_skia::Pixmap, dir: &Path, scale: f32, dx: f32) {
    let (w, h) = ((520.0 * scale) as u32, (300.0 * scale) as u32);
    let load = |name: &str| {
        let img = image::open(dir.join(name))
            .unwrap_or_else(|e| panic!("{name}: {e} (render it with tools/splash3d, or pass --splash-2d)"))
            .to_rgb8();
        if img.dimensions() == (w, h) { img } else { image::imageops::resize(&img, w, h, image::imageops::FilterType::Lanczos3) }
    };
    let (logo, mask) = (load("logo-3d.png"), load("logo-3d-mask.png"));
    let left = (dx * scale).round() as u32;
    let width = pixmap.width();
    // On a picture wider than the render, its bloom would end in a straight edge where the render
    // does (still faintly lit on its left side): it fades out over the render's outer 60 units
    // instead. The logo is well inside them.
    let fade = if width > w { 60.0 * scale } else { 0.0 };
    for (i, px) in pixmap.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i as u32 % width).wrapping_sub(left), i as u32 / width);
        if x < w && y < h {
            let (l, m) = (logo.get_pixel(x, y).0, mask.get_pixel(x, y).0[0] as f32 / 255.0);
            let t = if fade > 0.0 { ((x.min(w - 1 - x) as f32 + 0.5) / fade).min(1.0) } else { 1.0 };
            let light = t * t * (3.0 - 2.0 * t);
            for c in 0..3 {
                px[c] = (l[c] as f32 * light + px[c] as f32 * (1.0 - m)).round().min(255.0) as u8;
            }
        }
        px[3] = 255;
    }
}

/// Rounds the picture's corners (`r` pixels), leaving them transparent, for the README.
fn round_corners(pixmap: &mut resvg::tiny_skia::Pixmap, r: f32) {
    let (w, h) = (pixmap.width() as f32, pixmap.height() as f32);
    let width = pixmap.width();
    for (i, px) in pixmap.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i as u32 % width) as f32 + 0.5, (i as u32 / width) as f32 + 0.5);
        // the distance into the corner's quarter circle, if the pixel is in a corner square
        let (cx, cy) = (x.clamp(r, w - r), y.clamp(r, h - r));
        let cover = (r + 0.5 - ((x - cx).powi(2) + (y - cy).powi(2)).sqrt()).clamp(0.0, 1.0);
        if cover < 1.0 {
            // premultiplied: every channel goes down with the alpha
            for c in px.iter_mut() {
                *c = (*c as f32 * cover).round() as u8;
            }
        }
    }
}

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/rp-app/assets");
    let big = std::fs::read_to_string(dir.join("rustypad.svg")).expect("rustypad.svg");
    let small = std::fs::read_to_string(dir.join("rustypad-small.svg")).expect("rustypad-small.svg");
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 96, 128, 256];
    let frames: Vec<IcoFrame> = sizes
        .iter()
        .map(|&s| {
            let img = render(if s <= 32 { &small } else { &big }, s);
            IcoFrame::as_png(img.as_raw(), s, s, ExtendedColorType::Rgba8).expect("frame")
        })
        .collect();
    let ico = std::fs::File::create(dir.join("rustypad.ico")).expect("create ico");
    IcoEncoder::new(ico).encode_images(&frames).expect("write ico");
    render(&big, 256).save(dir.join("rustypad.png")).expect("png");

    let font_data = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts/BricolageGrotesque96pt-SemiBold.otf")).expect("font");
    let font = Font { face: rustybuzz::Face::from_slice(&font_data, 0).expect("parse font") };
    std::fs::write(dir.join("rustypad-wordmark.svg"), wordmark(&font, &big, INK)).expect("wordmark");
    std::fs::write(dir.join("rustypad-wordmark-on-light.svg"), wordmark(&font, &big, INK_ON_LIGHT)).expect("wordmark");

    let bold_data = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts/BricolageGrotesque96pt-Bold.otf")).expect("font");
    let bold = Font { face: rustybuzz::Face::from_slice(&bold_data, 0).expect("parse font") };
    // the logo on the splash: the 3-D render (tools/splash3d), or flat with --splash-2d or while
    // there is no render yet
    let renders = Path::new(env!("CARGO_MANIFEST_DIR")).join("splash");
    let rendered = renders.join("logo-3d.png").exists() && renders.join("logo-3d-mask.png").exists();
    if !rendered {
        eprintln!("note: no 3-D logo in {} (tools/splash3d renders it): the splash gets the flat one", renders.display());
    }
    let flat = !rendered || std::env::args().any(|a| a == "--splash-2d");
    let mono_data = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts/CascadiaMono-Regular.otf")).expect("font");
    let mono = Font { face: rustybuzz::Face::from_slice(&mono_data, 0).expect("parse font") };
    let sparks = if std::env::args().any(|a| a == "--splash-falling") { Sparks::Falling } else { Sparks::Twinkle };
    let splash_pane = [Pane { x: 0.0, w: 520.0, code: SPLASH_CODE, first_line: SPLASH_CODE_LINE }];
    let picture = |w: f32, dx: f32, panes: &[Pane], scale: f32| {
        let layers = splash(&font, &bold, &mono, &big, flat, sparks, w, dx, panes);
        let mut pixmap = resvg::tiny_skia::Pixmap::new((w * scale) as u32, (300.0 * scale) as u32).expect("pixmap");
        draw(&layers.back, &mut pixmap, scale);
        if flat {
            draw(&layers.logo, &mut pixmap, scale);
        } else {
            put_3d_logo(&mut pixmap, &renders, scale, dx);
        }
        draw(&layers.front, &mut pixmap, scale);
        pixmap
    };
    picture(520.0, 0.0, &splash_pane, 1.0).save_png(dir.join("splash.png")).expect("splash");

    // the README's banner: the splash made wide, the logo and the name in the middle, two panes of
    // code behind them; drawn at twice its size for sharp screens, the corners rounded as GitHub's
    // boxes are
    const BANNER_W: f32 = 1280.0;
    // the second pane starts right of the name, so that the line between them stays clear of it
    const SPLIT: f32 = 896.0;
    let banner_panes = [
        Pane { x: 0.0, w: SPLIT, code: SPLASH_CODE, first_line: SPLASH_CODE_LINE },
        Pane { x: SPLIT, w: BANNER_W - SPLIT, code: BANNER_CODE, first_line: BANNER_CODE_LINE },
    ];
    // the splash's logo and name span x 64 to about 473: their middle goes to the banner's
    let mut banner = picture(BANNER_W, (BANNER_W / 2.0 - 268.0).round(), &banner_panes, 2.0);
    round_corners(&mut banner, 24.0);
    banner.save_png(dir.join("rustypad-banner.png")).expect("banner");
    println!(
        "wrote rustypad.ico, rustypad.png, rustypad-wordmark(-on-light).svg, splash.png and rustypad-banner.png ({}) in {}",
        if flat { "2-D logo" } else { "3-D logo" },
        dir.display()
    );
}
