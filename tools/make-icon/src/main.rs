//! `cargo run -p make-icon` — renders the logo, `crates/rp-app/assets/rustypad-graphite.svg` (and
//! the simplified `rustypad-graphite-small.svg` for 32 px and below), into:
//! * `rustypad.svg` and `rustypad-small.svg`, the logo in the app's colours (`ICON_COLOURS`): ember
//!   (the default since December 2026, the colours of rustyfiles lite's icon: an ember sheet with a
//!   cream `</>`) or graphite (the sources as they are). The app shows them (the small one in the
//!   window's corner and the tray, the big one as the Linux menu's icon);
//! * `rustypad.ico` (16–256 px, PNG frames), the exe's and installer's icon, in those colours;
//! * `rustypad.png` (256 px), the logo alone, in those colours;
//! * `rustypad-wordmark.svg` and `rustypad-wordmark-on-light.svg`, the wordmark: the logo beside
//!   the name, "rusty" in ink and "pad" in ember, as rustyfiles' (its `tools/make_wordmark.py`:
//!   the same font, colours, sizes and spacing). The letters are outlines from Bricolage Grotesque
//!   96pt SemiBold (`fonts/`, SIL OFL 1.1), so the files need no font to show. The first has the
//!   ink for dark backgrounds (`#f2f0ec`), the second for light ones (`#1b1a1f`, rustyfiles' About
//!   page on a light theme). The About page shows them. The logo in them has those colours;
//! * `splash.png`, the Velopack installer's splash: the logo and the name placed as on
//!   rustyfiles' splash (520 × 300, the name in one colour and in Bold), drawn still, on a dark
//!   background of rustypad's own Rust code in Cascadia Mono with letters sparkling. In the logo's
//!   place is the 3-D scene in `splash/` (made by tools/splash3d: the notepad as sheets of glass,
//!   the `</>` glowing on the first), or with
//!   `cargo run -p make-icon -- --splash-2d` (or while there is no render) the flat logo, its
//!   `</>` glowing as rustyfiles' bolt.
//!   With `--splash-falling` the lit letters are sparks that have just dropped onto the code, each
//!   with a tail dissolving upward, instead of twinkling. The flags can be combined.
//! * `rustypad-banner.png`, the README's banner: the splash made as wide as the page (1280 × 300,
//!   drawn at twice that), the logo 1.25 times and the name 1.9 times as big, with the same flags.
//!   Its 3-D scene is its own render, sharp at that size.
//!
//! The splash and the banner keep the graphite logo whatever `ICON_COLOURS` says (the 3-D scene
//! has its own colours; the flat one is drawn from the graphite source).

use std::fmt::Write as _;
use std::path::Path;

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::{ExtendedColorType, RgbaImage};
use rustybuzz::ttf_parser;

/// The colours of the app's icon and of the wordmark's logo. To go back to the original graphite
/// sheet with the ember `</>`, set `Colours::Graphite` and run `cargo run -p make-icon` again.
const ICON_COLOURS: Colours = Colours::Ember;

#[allow(dead_code)] // (one of the two is always unused)
#[derive(Clone, Copy, PartialEq)]
enum Colours {
    /// The sources as they are: a graphite sheet with an ember `</>`, in rustyfiles' colours.
    Graphite,
    /// rustyfiles lite's colours (its `tools/lite/make_assets.py`): the dark sheets become ember
    /// and the ember `</>` cream, so the icon stands out on the taskbar.
    Ember,
}

/// From graphite to ember: each source colour (with enough around it to be found once) and its
/// replacement. The sheets and the `</>` take rustyfiles lite's values; the folded corner, which
/// rustyfiles' folder has not, is a lighter ember as it is a lighter graphite in the source.
const EMBER_TINT: &[(&str, &str)] = &[
    // the sheet behind (rustyfiles lite's folder back)
    ("stop-color=\"#4a4a4f\"", "stop-color=\"#ffa060\""),
    ("stop-color=\"#1c1c1f\"", "stop-color=\"#c2410c\""),
    // the front sheet (its front)
    ("stop-color=\"#2c2c31\"", "stop-color=\"#ff7a2a\""),
    ("stop-color=\"#050506\"", "stop-color=\"#b8380a\""),
    // the folded corner
    ("stop-color=\"#6a6a71\"", "stop-color=\"#ffc08c\""),
    ("stop-color=\"#3a3a3f\"", "stop-color=\"#f07a32\""),
    // the `</>` (rustyfiles lite's bolt); the glow's #ff6a1a stays
    (
        "stop-color=\"#ffd2a6\"/><stop offset=\"1\" stop-color=\"#ff6a1a\"",
        "stop-color=\"#ffffff\"/><stop offset=\"1\" stop-color=\"#ffe7d1\"",
    ),
];

/// The same for the small logo, whose sheet and fold are a little lighter in graphite (so that
/// they show on a dark taskbar); in ember they take the big logo's values.
const EMBER_TINT_SMALL: &[(&str, &str)] = &[
    ("stop-color=\"#3a3a40\"", "stop-color=\"#ff7a2a\""),
    ("stop-color=\"#0c0c0e\"", "stop-color=\"#b8380a\""),
    ("stop-color=\"#77777e\"", "stop-color=\"#ffc08c\""),
    ("stop-color=\"#46464c\"", "stop-color=\"#f07a32\""),
    (
        "stop-color=\"#ffd2a6\"/><stop offset=\"1\" stop-color=\"#ff6a1a\"",
        "stop-color=\"#ffffff\"/><stop offset=\"1\" stop-color=\"#ffe7d1\"",
    ),
];

/// The logo in `ICON_COLOURS`, from its graphite source, its first comment saying where it comes
/// from. Each colour must be in the source exactly once, so a change there is not missed.
fn coloured(source: &str, file: &str, tint: &[(&str, &str)]) -> String {
    let mut svg = source.to_owned();
    let what = match ICON_COLOURS {
        Colours::Graphite => "graphite",
        Colours::Ember => {
            for (old, new) in tint {
                let n = svg.matches(old).count();
                assert!(n == 1, "{file}: {old} is in it {n} times, not once; update the tint in tools/make-icon");
                svg = svg.replacen(old, new, 1);
            }
            "ember (rustyfiles lite's colours)"
        }
    };
    let note = format!("<!-- Made by tools/make-icon from {file}, in {what}: edit that file, not this one. -->\n");
    svg.insert_str(0, &note);
    svg
}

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

fn code_back(mono: &Font, sparks: Sparks) -> CodeBack {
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
    for (row, line) in SPLASH_CODE.lines().enumerate() {
        let baseline = TOP + row as f32 * LINE;
        let number = (SPLASH_CODE_LINE + row).to_string();
        let (d, _) = mono.shape(&number, SIZE, LEFT - 10.0 - number.len() as f32 * advance, baseline, 0.0);
        let _ = write!(text, "<path fill=\"#2a2a2e\" d=\"{d}\"/>");
        for (col, piece, kind) in tokens(line) {
            let x = LEFT + col as f32 * advance;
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
/// It comes in three layers, each a whole picture (520 × 300 for the splash): what is behind the logo, the logo
/// (drawn flat; the 3-D splash has tools/splash3d's scene in its place) and the name in front.
struct Splash {
    back: String,
    logo: String,
    front: String,
}

/// Where things are on the picture, in its pixels (it is 300 tall): its width, the logo's middle
/// and size, the name's left edge and size.
#[derive(Clone, Copy)]
struct Layout {
    w: f32,
    logo_x: f32,
    logo_y: f32,
    logo_px: f32,
    name_x: f32,
    name_px: f32,
}

/// The splash: rustyfiles' places and sizes.
const SPLASH: Layout = Layout { w: 520.0, logo_x: 150.0, logo_y: 146.0, logo_px: 172.0, name_x: 268.0, name_px: 50.0 };

/// The README's banner: the splash made as wide as the page, the logo 1.25 times as big and the name
/// 1.9 times, the name as far from the logo as on the splash for the logo's size. The two together
/// are centred: from the 3-D scene's left edge (x 349) to the name's right edge (x 930), measured on
/// the picture; the code behind them stays where it is. tools/splash3d/render.py has the logo's
/// place and size too (its PICTURES).
const BANNER: Layout =
    Layout { w: 1280.0, logo_x: 413.0, logo_y: 146.0, logo_px: 172.0 * 1.25, name_x: 413.0 + (268.0 - 150.0) * 1.25, name_px: 50.0 * 1.9 };

/// `flat`: the flat logo, which has an ember glow drawn behind it; the 3-D scene brings its own
/// (its bloom), and with both the background around the logo was lit far more than rustyfiles'.
fn splash(font: &Font, bold: &Font, mono: &Font, logo: &str, flat: bool, sparks: Sparks, at: &Layout) -> Splash {
    const H: f32 = 300.0;
    let Layout { w, logo_x, logo_y, logo_px, name_x, name_px } = *at;
    let (body, view) = logo_body(logo);
    let (top, left) = (logo_y - logo_px / 2.0, logo_x - logo_px / 2.0);
    // rustyfiles' splash sets the name 1 px tight; its baseline follows the wordmark's rule (the
    // x-height of the wordmark's font, so that the name sits where it did in SemiBold)
    let baseline = (top + logo_px * CODE_CENTRE_Y + font.x_height(name_px) / 2.0).round();
    let (name, _) = bold.name(name_px, name_x, baseline, -1.0 / name_px, INK, INK);
    let (halo, _) = bold.name(name_px, name_x, baseline, -1.0 / name_px, "#000", "#000");
    let code = code_back(mono, sparks);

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
    <radialGradient id="sp-glow" cx="{logo_x}" cy="{logo_y}" r="{glow_r}" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="{EMBER}" stop-opacity="0.3"/><stop offset="1" stop-color="{EMBER}" stop-opacity="0"/></radialGradient>
    <filter id="sp-light" x="-10%" y="-10%" width="120%" height="120%"><feGaussianBlur stdDeviation="3"/></filter>
    <filter id="sp-flare" x="-10%" y="-10%" width="120%" height="120%"><feGaussianBlur stdDeviation="0.3"/></filter>
    <filter id="sp-tail-blur" x="-150%" y="-20%" width="400%" height="140%"><feGaussianBlur stdDeviation="1.1"/></filter>
    <linearGradient id="sp-tail" x1="0" y1="1" x2="0" y2="0"><stop offset="0" stop-color="#ffe6c4"/><stop offset="0.3" stop-color="#ffb070" stop-opacity="0.55"/><stop offset="1" stop-color="{EMBER}" stop-opacity="0"/></linearGradient>
    <linearGradient id="sp-tail-glow" x1="0" y1="1" x2="0" y2="0"><stop offset="0" stop-color="{EMBER}" stop-opacity="0.8"/><stop offset="0.5" stop-color="{EMBER}" stop-opacity="0.25"/><stop offset="1" stop-color="{EMBER}" stop-opacity="0"/></linearGradient>
    <filter id="sp-halo" x="-20%" y="-60%" width="140%" height="220%"><feGaussianBlur stdDeviation="{halo_blur}"/></filter>
  </defs>
  {content}
</svg>"##,
            glow_r = 150.0 * logo_px / 172.0,
            halo_blur = 8.0 * name_px / 50.0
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
            r##"<svg x="{left}" y="{top}" width="{logo_px}" height="{logo_px}" viewBox="{view}" overflow="visible">{lit}</svg>"##
        )),
        front: layer(format!(
            r##"<g filter="url(#sp-halo)" opacity="0.95">{halo}{halo}{halo}</g>
  {name}"##
        )),
    }
}

/// Draws an SVG layer over the pixmap, `scale` pixels to a unit.
fn draw(svg: &str, pixmap: &mut resvg::tiny_skia::Pixmap, scale: f32) {
    let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).expect("splash svg");
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
}

/// What white is in a scene's `-behind.png` (tools/splash3d/render.py's `BEHIND_MAX`).
const BEHIND_MAX: f32 = 2.0;

/// Puts tools/splash3d's scene on the background: the background times `{name}-behind.png` (how much
/// of it shows: less behind the glass, more where the glow lights the code around it) plus
/// `{name}-light.png` (the scene and its glow on black), in linear light. The pictures are the splash
/// or the banner at twice its size.
fn put_scene(pixmap: &mut resvg::tiny_skia::Pixmap, dir: &Path, name: &str) {
    let to_linear = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let to_srgb = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        let v = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (v * 255.0).round() as u8
    };
    let (w, h) = (pixmap.width(), pixmap.height());
    let load = |file: String| {
        let img = image::open(dir.join(&file))
            .unwrap_or_else(|e| panic!("{file}: {e} (render it with tools/splash3d, or pass --splash-2d)"))
            .to_rgb8();
        if img.dimensions() == (w, h) { img } else { image::imageops::resize(&img, w, h, image::imageops::FilterType::Lanczos3) }
    };
    let (light, behind) = (load(format!("{name}-light.png")), load(format!("{name}-behind.png")));
    for (i, px) in pixmap.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        let (l, b) = (light.get_pixel(x, y).0, behind.get_pixel(x, y).0);
        for c in 0..3 {
            px[c] = to_srgb(to_linear(l[c]) + to_linear(px[c]) * to_linear(b[c]) * BEHIND_MAX);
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
    let graphite = std::fs::read_to_string(dir.join("rustypad-graphite.svg")).expect("rustypad-graphite.svg");
    let graphite_small = std::fs::read_to_string(dir.join("rustypad-graphite-small.svg")).expect("rustypad-graphite-small.svg");
    // the app's logo in its colours; the splash and the banner keep the graphite one
    let big = coloured(&graphite, "rustypad-graphite.svg", EMBER_TINT);
    let small = coloured(&graphite_small, "rustypad-graphite-small.svg", EMBER_TINT_SMALL);
    std::fs::write(dir.join("rustypad.svg"), &big).expect("rustypad.svg");
    std::fs::write(dir.join("rustypad-small.svg"), &small).expect("rustypad-small.svg");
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
    let mono_data = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts/CascadiaMono-Regular.otf")).expect("font");
    let mono = Font { face: rustybuzz::Face::from_slice(&mono_data, 0).expect("parse font") };
    let sparks = if std::env::args().any(|a| a == "--splash-falling") { Sparks::Falling } else { Sparks::Twinkle };
    let flat_asked = std::env::args().any(|a| a == "--splash-2d");
    // the logo: the 3-D scene (tools/splash3d), or flat with --splash-2d or while there is no
    // render of it yet; `scale` pixels to a unit, `name` the scene's pictures' name
    let renders = Path::new(env!("CARGO_MANIFEST_DIR")).join("splash");
    let picture = |at: &Layout, scale: f32, name: &str| {
        let rendered = ["light", "behind"].iter().all(|p| renders.join(format!("{name}-{p}.png")).exists());
        if !rendered && !flat_asked {
            eprintln!(
                "note: no {name}-light.png and {name}-behind.png in {} (tools/splash3d renders it): the flat logo instead",
                renders.display()
            );
        }
        let flat = flat_asked || !rendered;
        let layers = splash(&font, &bold, &mono, &graphite, flat, sparks, at);
        let mut pixmap = resvg::tiny_skia::Pixmap::new((at.w * scale) as u32, (300.0 * scale) as u32).expect("pixmap");
        draw(&layers.back, &mut pixmap, scale);
        if flat {
            draw(&layers.logo, &mut pixmap, scale);
        } else {
            put_scene(&mut pixmap, &renders, name);
        }
        draw(&layers.front, &mut pixmap, scale);
        (pixmap, flat)
    };
    let (splash, flat) = picture(&SPLASH, 1.0, "splash");
    splash.save_png(dir.join("splash.png")).expect("splash");

    // the README's banner, drawn at twice its size for sharp screens, the corners rounded as
    // GitHub's boxes are
    let (mut banner, _) = picture(&BANNER, 2.0, "banner");
    round_corners(&mut banner, 24.0);
    banner.save_png(dir.join("rustypad-banner.png")).expect("banner");
    println!(
        "wrote rustypad(-small).svg, rustypad.ico, rustypad.png, rustypad-wordmark(-on-light).svg ({}), splash.png and \
         rustypad-banner.png ({}) in {}",
        if ICON_COLOURS == Colours::Ember { "ember" } else { "graphite" },
        if flat { "2-D logo" } else { "3-D scene" },
        dir.display()
    );
}
