//! `cargo run -p make-icon` — renders `crates/rp-app/assets/rustypad.svg` (and the simplified
//! `rustypad-small.svg` for 32 px and below) into:
//! * `rustypad.ico` (16–256 px, PNG frames), the exe's and installer's icon;
//! * `rustypad.png` (256 px), the logo alone;
//! * `rustypad-wordmark.svg` and `rustypad-wordmark-on-light.svg`, the wordmark: the logo beside
//!   the name, "rusty" in ink and "pad" in ember, as rustyfiles' (its `tools/make_wordmark.py`:
//!   the same font, colours, sizes and spacing). The letters are outlines from Bricolage Grotesque
//!   96pt SemiBold (`fonts/`, SIL OFL 1.1), so the files need no font to show. The first has the
//!   ink for dark backgrounds (`#f2f0ec`), the second for light ones (`#1b1a1f`, rustyfiles' About
//!   page on a light theme). The About page and the README show them;
//! * `splash.png`, the Velopack installer's splash: the logo and the name placed as on
//!   rustyfiles' splash (520 × 300, its dot grid, ember glow and ribbon, the name in one colour
//!   and in Bold), drawn still. The logo is the 3-D render in `splash/` (made by tools/splash3d
//!   as rustyfiles' splash scene: depth, bevels, the `</>` glowing in its slots), or with
//!   `cargo run -p make-icon -- --splash-2d` (or while there is no render) the flat logo, its
//!   `</>` glowing as rustyfiles' bolt.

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

/// The ember line sweeping across the splash: its path, and its glowing points.
struct Ribbon {
    d: String,
    /// soft orange glows, drawn blurred under the line
    glow: String,
    /// the line made brighter there, drawn over it
    core: String,
}

/// rustyfiles' line is a 3-D tube under bloom: a thin, pale core with little halo of its own, which
/// swells into a soft glowing point here and there, where the bloom catches it. The line here is
/// three Bézier curves; the points sit at uneven places along them, each with its own size.
fn ribbon() -> Ribbon {
    // (start, first control, second control, end), the second and third smooth with the one before
    const CURVES: [[(f32, f32); 4]; 3] = [
        [(-10.0, 241.0), (60.0, 233.0), (120.0, 222.0), (170.0, 196.0)],
        [(170.0, 196.0), (220.0, 170.0), (260.0, 150.0), (320.0, 128.0)],
        [(320.0, 128.0), (380.0, 106.0), (440.0, 82.0), (530.0, 66.0)],
    ];
    // (where along the whole line, 0 to 1; size; strength)
    const POINTS: [(f32, f32, f32); 9] = [
        (0.05, 0.8, 0.7),
        (0.13, 1.1, 0.9),
        (0.21, 0.7, 0.6),
        (0.37, 0.9, 0.8),
        (0.5, 1.2, 1.0),
        (0.6, 0.8, 0.7),
        (0.71, 1.0, 0.85),
        (0.84, 0.75, 0.65),
        (0.93, 1.15, 0.95),
    ];
    let at = |u: f32| {
        let n = CURVES.len() as f32;
        let i = ((u * n) as usize).min(CURVES.len() - 1);
        let t = u * n - i as f32;
        let [p0, p1, p2, p3] = CURVES[i];
        let b = |a: f32, b: f32, c: f32, d: f32| {
            let s = 1.0 - t;
            s * s * s * a + 3.0 * s * s * t * b + 3.0 * s * t * t * c + t * t * t * d
        };
        (b(p0.0, p1.0, p2.0, p3.0), b(p0.1, p1.1, p2.1, p3.1))
    };
    let mut d = format!("M{} {}", CURVES[0][0].0, CURVES[0][0].1);
    for [_, c1, c2, p] in CURVES {
        let _ = write!(d, "C{} {} {} {} {} {}", c1.0, c1.1, c2.0, c2.1, p.0, p.1);
    }
    // each point is a short stretch of the line, brighter and with a halo, so that it swells along
    // the line as rustyfiles' do rather than making a round spark
    let (mut glow, mut core) = (String::new(), String::new());
    for (u, size, strength) in POINTS {
        let half = 0.018 * size;
        let stretch = (0..=8)
            .map(|k| at((u - half + 2.0 * half * k as f32 / 8.0).clamp(0.0, 1.0)))
            .map(|(x, y)| format!("{x:.1} {y:.1}"))
            .collect::<Vec<_>>()
            .join(" ");
        let _ = write!(
            glow,
            "<polyline points=\"{stretch}\" fill=\"none\" stroke=\"{EMBER}\" stroke-linecap=\"round\" stroke-width=\"{:.1}\" stroke-opacity=\"{:.2}\"/>",
            7.0 * size,
            0.6 * strength
        );
        let _ = write!(
            core,
            "<polyline points=\"{stretch}\" fill=\"none\" stroke=\"#ffdcaa\" stroke-linecap=\"round\" stroke-width=\"{:.1}\" stroke-opacity=\"{:.2}\"/>",
            1.8 * size,
            0.8 * strength
        );
    }
    Ribbon { d, glow, core }
}

/// The `</>` group of the logo (its three strokes, in `url(#code)`).
fn code_group(body: &str) -> &str {
    let start = body.find("<g fill=\"none\" stroke=\"url(#code)\"").expect("the </> group");
    let end = start + body[start..].find("</g>").expect("</g>") + 4;
    &body[start..end]
}

/// The installer's splash, laid out as rustyfiles' (`tools/splash/scene.html`): 520 × 300 on black
/// with a faint dot grid, the logo 172 px tall centred at (150, 146) with an ember glow, an ember
/// ribbon sweeping behind it, and the name at x 268 in 50 px Bricolage Bold (its weight 700), all of
/// it in the ink as on rustyfiles' splash, on a dark halo where it crosses the ribbon.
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
fn splash(font: &Font, bold: &Font, logo: &str, flat: bool) -> Splash {
    const W: f32 = 520.0;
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
    let mut dots = String::new();
    for y in (0..).map(|i| 6.0 + i as f32 * 18.0).take_while(|y| *y < H) {
        for x in (0..).map(|i| 8.0 + i as f32 * 18.0).take_while(|x| *x < W) {
            let _ = write!(dots, "<circle cx=\"{x}\" cy=\"{y}\" r=\"0.8\"/>");
        }
    }
    let ribbon = ribbon();

    // the glowing `</>`, in the logo's 1024 square: halos from the widest and faintest to the core
    let code = code_group(body);
    let layer = |stroke: &str, width: f32, opacity: f32, filter: &str| {
        let filter = if filter.is_empty() { String::new() } else { format!(" filter=\"url(#{filter})\"") };
        code.replacen(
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
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}">
  <defs>
    <radialGradient id="sp-glow" cx="{LOGO_X}" cy="{LOGO_Y}" r="150" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="{EMBER}" stop-opacity="0.3"/><stop offset="1" stop-color="{EMBER}" stop-opacity="0"/></radialGradient>
    <filter id="sp-soft" x="-10%" y="-50%" width="120%" height="200%"><feGaussianBlur stdDeviation="3"/></filter>
    <filter id="sp-point" x="-20%" y="-50%" width="140%" height="200%"><feGaussianBlur stdDeviation="4.5"/></filter>
    <filter id="sp-spark" x="-10%" y="-50%" width="120%" height="200%"><feGaussianBlur stdDeviation="0.8"/></filter>
    <filter id="sp-halo" x="-20%" y="-60%" width="140%" height="220%"><feGaussianBlur stdDeviation="8"/></filter>
  </defs>
  {content}
</svg>"##
        )
    };
    let glow_behind = if flat { format!("\n  <rect width=\"{W}\" height=\"{H}\" fill=\"url(#sp-glow)\"/>") } else { String::new() };
    Splash {
        back: layer(format!(
            r##"<rect width="{W}" height="{H}" fill="#000"/>
  <g fill="#2a2a2e">{dots}</g>{glow_behind}
  <path d="{d}" fill="none" stroke="{EMBER}" stroke-width="4" stroke-opacity="0.2" filter="url(#sp-soft)"/>
  <g filter="url(#sp-point)">{points_glow}</g>
  <path d="{d}" fill="none" stroke="#ffca8e" stroke-width="1.1"/>
  <g filter="url(#sp-spark)">{points_core}</g>"##,
            d = ribbon.d,
            points_glow = ribbon.glow,
            points_core = ribbon.core
        )),
        logo: layer(format!(
            r##"<svg x="{left}" y="{top}" width="{LOGO_PX}" height="{LOGO_PX}" viewBox="{view}" overflow="visible">{lit}</svg>"##
        )),
        front: layer(format!(
            r##"<g filter="url(#sp-halo)" opacity="0.95">{halo}{halo}{halo}</g>
  {name}"##
        )),
    }
}

/// Draws an SVG layer over the pixmap.
fn draw(svg: &str, pixmap: &mut resvg::tiny_skia::Pixmap) {
    let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).expect("splash svg");
    resvg::render(&tree, resvg::tiny_skia::Transform::identity(), &mut pixmap.as_mut());
}

/// Puts tools/splash3d's render of the logo on the background: the render (the logo and its
/// bloom on black, which only adds light) plus the background where the mask says the logo is not.
/// Both pictures are the splash at twice its size.
fn put_3d_logo(pixmap: &mut resvg::tiny_skia::Pixmap, dir: &Path) {
    let load = |name: &str| {
        let img = image::open(dir.join(name))
            .unwrap_or_else(|e| panic!("{name}: {e} (render it with tools/splash3d, or pass --splash-2d)"))
            .to_rgb8();
        image::imageops::resize(&img, pixmap.width(), pixmap.height(), image::imageops::FilterType::Lanczos3)
    };
    let (logo, mask) = (load("logo-3d.png"), load("logo-3d-mask.png"));
    for (i, px) in pixmap.data_mut().chunks_exact_mut(4).enumerate() {
        let (x, y) = (i as u32 % logo.width(), i as u32 / logo.width());
        let (l, m) = (logo.get_pixel(x, y).0, mask.get_pixel(x, y).0[0] as f32 / 255.0);
        for c in 0..3 {
            px[c] = (l[c] as f32 + px[c] as f32 * (1.0 - m)).round().min(255.0) as u8;
        }
        px[3] = 255;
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
    let splash = splash(&font, &bold, &big, flat);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(520, 300).expect("pixmap");
    draw(&splash.back, &mut pixmap);
    if flat {
        draw(&splash.logo, &mut pixmap);
    } else {
        put_3d_logo(&mut pixmap, &renders);
    }
    draw(&splash.front, &mut pixmap);
    pixmap.save_png(dir.join("splash.png")).expect("splash");
    println!(
        "wrote rustypad.ico, rustypad.png, rustypad-wordmark(-on-light).svg and splash.png ({}) in {}",
        if flat { "2-D logo" } else { "3-D logo" },
        dir.display()
    );
}
