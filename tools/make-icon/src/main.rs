//! `cargo run -p make-icon` — renders `crates/rp-app/assets/rustypad.svg` (and the simplified
//! `rustypad-small.svg` for 32 px and below) into:
//! * `rustypad.ico` (16–256 px, PNG frames), the exe's and installer's icon;
//! * `rustypad.png` (256 px) for the README;
//! * `splash.png`, the Velopack installer's splash (the logo on a graphite card).

use std::path::Path;

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::{ExtendedColorType, RgbaImage};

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

    // the installer's splash: the logo on a rounded graphite card, rustyfiles' splash colours
    let (w, h) = (480u32, 300u32);
    let logo = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}">
  <defs><linearGradient id="bg" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2c2c31"/><stop offset="1" stop-color="#0d0d0f"/></linearGradient>
  <radialGradient id="glow" cx="240" cy="150" r="170" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="#ff6a1a" stop-opacity="0.22"/><stop offset="1" stop-color="#ff6a1a" stop-opacity="0"/></radialGradient></defs>
  <rect width="{w}" height="{h}" rx="18" fill="url(#bg)"/><rect width="{w}" height="{h}" rx="18" fill="url(#glow)"/>
  <g transform="translate(160 70) scale(0.15625)">{inner}</g>
</svg>"##,
        inner =
            big.split_once("<defs>").map(|(_, rest)| format!("<defs>{}", rest.trim_end().trim_end_matches("</svg>"))).unwrap_or_default()
    );
    let tree = resvg::usvg::Tree::from_str(&logo, &resvg::usvg::Options::default()).expect("splash svg");
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h).expect("pixmap");
    resvg::render(&tree, resvg::tiny_skia::Transform::identity(), &mut pixmap.as_mut());
    pixmap.save_png(dir.join("splash.png")).expect("splash");
    println!("wrote rustypad.ico, rustypad.png and splash.png in {}", dir.display());
}
