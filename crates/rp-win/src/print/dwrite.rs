//! What GDI cannot do with text by itself when printing on Windows: the font for the letters the
//! chosen one does not have, and emoji in colour. It also finds the font files that a PDF embeds
//! ([`System`]).
//!
//! GDI takes missing letters from a fixed list of linked fonts, whichever has each letter first, so a
//! Chinese sentence came out in two fonts of different weight. DirectWrite chooses as it does for the
//! screen (GPUI asks it too), so the paper shows the dialog's fonts. GDI also draws only the outlines of
//! emoji: Direct2D draws them as a small picture instead.

use std::collections::HashMap;
use std::ops::Range;
use std::os::windows::ffi::OsStringExt as _;

use rp_core::print::{Color, Face, Picture};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::core::{BOOL, Interface as _, OutRef, PCWSTR, Result, implement};

use super::pdf::{self, EmojiPicture, FontRef, Place};

/// Where a stretch of a text takes its letters from.
pub enum Origin {
    /// The font asked for.
    Own,
    /// Another font of the system, as GDI names it (its height is not set).
    Other(LOGFONTW),
    /// The emoji font: drawn as a picture.
    Emoji,
}

pub struct Writer {
    factory: IDWriteFactory,
    fallback: IDWriteFontFallback,
    /// The installed fonts: without them `MapCharacters` does not find the font asked for.
    installed: IDWriteFontCollection,
    interop: IDWriteGdiInterop,
    d2d: ID2D1Factory,
    locale: Vec<u16>,
}

impl Writer {
    /// `None` where DirectWrite is missing something (GDI's own ways do then).
    pub fn new() -> Option<Self> {
        unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let fallback = factory.cast::<IDWriteFactory2>().ok()?.GetSystemFontFallback().ok()?;
            let mut installed = None;
            factory.GetSystemFontCollection(&mut installed, false).ok()?;
            let installed = installed?;
            let interop = factory.GetGdiInterop().ok()?;
            let d2d = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let mut locale = vec![0u16; 85];
            if windows::Win32::Globalization::GetUserDefaultLocaleName(&mut locale) == 0 {
                locale = crate::wide("en-US");
            }
            Some(Self { factory, fallback, installed, interop, d2d, locale })
        }
    }

    /// The fonts of `units` (UTF-16), stretch by stretch, when it is written in `face`.
    pub fn fonts(&self, units: &[u16], face: &Face) -> Vec<(Range<usize>, Origin)> {
        let source: IDWriteTextAnalysisSource = Source { text: units.to_vec(), locale: self.locale.clone() }.into();
        let mut out: Vec<(Range<usize>, Origin)> = Vec::new();
        let mut at = 0;
        while at < units.len() {
            let (len, font) = self.map(&source, at..units.len(), face).unwrap_or((units.len(), None));
            let end = (at + len).min(units.len());
            let from = font.and_then(|f| self.named(&f, face)).unwrap_or(Origin::Own);
            match (out.last_mut(), &from) {
                (Some((r, Origin::Own)), Origin::Own) | (Some((r, Origin::Emoji)), Origin::Emoji) => r.end = end,
                // (DirectWrite may name one font piece by piece)
                (Some((r, Origin::Other(a))), Origin::Other(b)) if same_font(a, b) => r.end = end,
                _ => out.push((at..end, from)),
            }
            at = end;
        }
        out
    }

    /// How many of the source's units from the start of `range` come from one font, and which it is.
    fn map(&self, source: &IDWriteTextAnalysisSource, range: Range<usize>, face: &Face) -> Option<(usize, Option<IDWriteFont>)> {
        let family = crate::wide(&face.family);
        let (mut len, mut font, mut scale) = (0u32, None, 1.0f32);
        unsafe {
            self.fallback.MapCharacters(
                source,
                range.start as u32,
                range.len() as u32,
                &self.installed,
                PCWSTR(family.as_ptr()),
                DWRITE_FONT_WEIGHT(face.weight as i32),
                style(face),
                DWRITE_FONT_STRETCH_NORMAL,
                &mut len,
                &mut font,
                &mut scale,
            )
        }
        .ok()?;
        (len > 0).then_some((len as usize, font))
    }

    /// The installed font of that name, at its weight.
    fn file(&self, face: &Face) -> Option<FontRef> {
        let family = crate::wide(&face.family);
        unsafe {
            let (mut index, mut there) = (0u32, BOOL(0));
            self.installed.FindFamilyName(PCWSTR(family.as_ptr()), &mut index, &mut there).ok()?;
            let family = there.as_bool().then(|| self.installed.GetFontFamily(index).ok())??;
            let font = family.GetFirstMatchingFont(DWRITE_FONT_WEIGHT(face.weight as i32), DWRITE_FONT_STRETCH_NORMAL, style(face)).ok()?;
            file_of(&font)
        }
    }

    fn named(&self, font: &IDWriteFont, face: &Face) -> Option<Origin> {
        unsafe {
            let names = font.GetFontFamily().ok()?.GetFamilyNames().ok()?;
            let mut own = false;
            for i in 0..names.GetCount() {
                let mut name = vec![0u16; names.GetStringLength(i).ok()? as usize + 1];
                names.GetString(i, &mut name).ok()?;
                let name = String::from_utf16_lossy(&name[..name.len() - 1]);
                if name == EMOJI {
                    return Some(Origin::Emoji);
                }
                own |= name.eq_ignore_ascii_case(&face.family);
            }
            if own {
                return Some(Origin::Own);
            }
            let (mut lf, mut system) = (LOGFONTW::default(), BOOL(0));
            self.interop.ConvertFontToLOGFONT(font, &mut lf, &mut system).ok()?;
            Some(Origin::Other(lf))
        }
    }

    /// `units` drawn by Direct2D, the colours of its emoji with it, on `back`: a picture `width` ×
    /// `height` pixels whose text has the size `size` and stands on the line `baseline`, from
    /// `left`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        units: &[u16],
        face: &Face,
        size: f32,
        (width, height): (i32, i32),
        baseline: f32,
        left: f32,
        color: Color,
        back: Color,
    ) -> Option<Picture> {
        let mut bits = Bits::new(width, height)?;
        self.draw_on(bits.dc, units, face, size, (width, height), baseline, left, color, back).ok()?;
        Some(Picture { width: width as u32, height: height as u32, rgb: bits.rgb() })
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_on(
        &self,
        dc: HDC,
        units: &[u16],
        face: &Face,
        size: f32,
        (width, height): (i32, i32),
        baseline: f32,
        left: f32,
        color: Color,
        back: Color,
    ) -> Result<()> {
        let family = crate::wide(&face.family);
        unsafe {
            let format = self.factory.CreateTextFormat(
                PCWSTR(family.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT(face.weight as i32),
                style(face),
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                PCWSTR(self.locale.as_ptr()),
            )?;
            format.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, height as f32, baseline)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            // (96 dots an inch: Direct2D's units are then pixels)
            let target = self.d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
            let all = windows::Win32::Foundation::RECT { left: 0, top: 0, right: width, bottom: height };
            target.BindDC(dc, &all)?;
            let brush = target.CreateSolidColorBrush(&d2d_color(color), None)?;
            target.BeginDraw();
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            target.Clear(Some(&d2d_color(back)));
            target.DrawText(
                units,
                &format,
                &D2D_RECT_F { left, top: 0.0, right: width as f32, bottom: height as f32 },
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                DWRITE_MEASURING_MODE_NATURAL,
            );
            target.EndDraw(None, None)
        }
    }
}

const EMOJI: &str = "Segoe UI Emoji";
/// How many pixels an em of an emoji has in a PDF.
const EMOJI_EM: f32 = 160.0;

/// The document's fonts and their fallbacks for a PDF, as DirectWrite finds them, each asked once.
#[derive(Default)]
pub struct System {
    /// Made at the first question; `None` inside where the system has none.
    writer: Option<Option<Writer>>,
    found: HashMap<Face, Option<FontRef>>,
    asked: HashMap<(Face, char), Option<FontRef>>,
}

impl System {
    fn writer(&mut self) -> Option<&Writer> {
        self.writer.get_or_insert_with(Writer::new).as_ref()
    }
}

impl pdf::Fonts for System {
    fn primary(&mut self, face: &Face) -> Option<FontRef> {
        if let Some(r) = self.found.get(face) {
            return r.clone();
        }
        let usual = Face { family: "Segoe UI".into(), ..face.clone() };
        let r = self.writer().and_then(|w| w.file(face).or_else(|| w.file(&usual)));
        self.found.insert(face.clone(), r.clone());
        r
    }

    fn fallback(&mut self, face: &Face, c: char) -> Option<FontRef> {
        let key = (face.clone(), c);
        if let Some(r) = self.asked.get(&key) {
            return r.clone();
        }
        let r = self.writer().and_then(|w| {
            let units = c.encode_utf16(&mut [0; 2]).to_vec();
            let source: IDWriteTextAnalysisSource = Source { text: units.clone(), locale: w.locale.clone() }.into();
            w.map(&source, 0..units.len(), face).and_then(|(_, font)| file_of(&font?))
        });
        self.asked.insert(key, r.clone());
        r
    }

    fn emoji(&mut self) -> Option<FontRef> {
        // (another family's font in place of a missing one would be no emoji)
        self.writer()?.file(&Face { family: EMOJI.into(), weight: 400, italic: false })
    }

    fn emoji_in(&mut self, face: &Face, text: &str) -> Option<Vec<Range<usize>>> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let emoji: Vec<Range<usize>> =
            self.writer()?.fonts(&units, face).into_iter().filter_map(|(r, from)| matches!(from, Origin::Emoji).then_some(r)).collect();
        // (its places count UTF-16 units; a space between two emoji is a space)
        let mut out: Vec<Range<usize>> = Vec::new();
        let mut unit = 0;
        for (i, c) in text.char_indices() {
            if !c.is_whitespace() && emoji.iter().any(|r| r.contains(&unit)) {
                match out.last_mut() {
                    Some(r) if r.end == i => r.end += c.len_utf8(),
                    _ => out.push(i..i + c.len_utf8()),
                }
            }
            unit += c.len_utf16();
        }
        Some(out)
    }

    fn emoji_picture(&mut self, text: &str) -> Option<EmojiPicture> {
        let writer = self.writer()?;
        let units: Vec<u16> = text.encode_utf16().collect();
        let face = Face { family: EMOJI.into(), weight: 400, italic: false };
        // (some are several signs beside each other where the font has no picture of them all)
        let (w, h, left, baseline) = (EMOJI_EM * 5.0, EMOJI_EM * 2.0, EMOJI_EM * 0.5, EMOJI_EM * 1.4);
        let on = |back| writer.draw(&units, &face, EMOJI_EM, (w as i32, h as i32), baseline, left, Color::BLACK, back);
        // drawn on white and on black: how much of the background shows through is the transparency
        let (white, black) = (on(Color::WHITE)?, on(Color::BLACK)?);
        let (width, height) = (white.width as usize, white.height as usize);
        let pixels = white.rgb.as_chunks::<3>().0.iter().zip(black.rgb.as_chunks::<3>().0);
        let pixels: Vec<([u8; 3], u8)> = pixels
            .map(|(w, b)| {
                let through = (0..3).map(|i| w[i].saturating_sub(b[i]) as u32).sum::<u32>() / 3;
                let alpha = 255 - through;
                (b.map(|v| (v as u32 * 255).checked_div(alpha).unwrap_or(0).min(255) as u8), alpha as u8)
            })
            .collect();
        let seen = |x: usize, y: usize| pixels[y * width + x].1 > 0;
        let columns: Vec<usize> = (0..width).filter(|&x| (0..height).any(|y| seen(x, y))).collect();
        let rows: Vec<usize> = (0..height).filter(|&y| (0..width).any(|x| seen(x, y))).collect();
        let (x0, x1, y0, y1) = (*columns.first()?, *columns.last()? + 1, *rows.first()?, *rows.last()? + 1);
        let (mut rgb, mut alpha) = (Vec::new(), Vec::new());
        for row in pixels.chunks_exact(width).take(y1).skip(y0) {
            for (c, a) in &row[x0..x1] {
                rgb.extend(c);
                alpha.push(*a);
            }
        }
        let place = Place([
            (x0 as f32 - left) / EMOJI_EM,
            (baseline - y1 as f32) / EMOJI_EM,
            (x1 - x0) as f32 / EMOJI_EM,
            (y1 - y0) as f32 / EMOJI_EM,
        ]);
        Some(EmojiPicture { picture: Picture { width: (x1 - x0) as u32, height: (y1 - y0) as u32, rgb }, alpha, place })
    }
}

/// The font's file, when it is one on the disk.
fn file_of(font: &IDWriteFont) -> Option<FontRef> {
    unsafe {
        let face = font.CreateFontFace().ok()?;
        // (one file in every format that can be embedded)
        let (mut count, mut file) = (1u32, None);
        face.GetFiles(&mut count, Some(&mut file)).ok()?;
        let file: IDWriteFontFile = file?;
        let (mut key, mut size) = (std::ptr::null_mut(), 0u32);
        file.GetReferenceKey(&mut key, &mut size).ok()?;
        let loader = file.GetLoader().ok()?.cast::<IDWriteLocalFontFileLoader>().ok()?;
        let mut path = vec![0u16; loader.GetFilePathLengthFromKey(key, size).ok()? as usize + 1];
        loader.GetFilePathFromKey(key, size, &mut path).ok()?;
        path.pop();
        Some(FontRef { path: std::ffi::OsString::from_wide(&path).into(), index: face.GetIndex() })
    }
}

/// The paper of the region set in Windows.
pub fn regional_paper() -> u16 {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IPAPERSIZE};
    let mut text = [0u16; 8];
    // (without a name the user's; the answer is one of the numbers papers have here)
    let len = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_IPAPERSIZE, Some(&mut text)) };
    String::from_utf16_lossy(&text[..(len.max(1) as usize - 1).min(text.len())]).parse().unwrap_or(9)
}

/// Whether two names are of one font (whatever its height).
pub fn same_font(a: &LOGFONTW, b: &LOGFONTW) -> bool {
    a.lfFaceName == b.lfFaceName && a.lfWeight == b.lfWeight && a.lfItalic == b.lfItalic
}

fn style(face: &Face) -> DWRITE_FONT_STYLE {
    if face.italic { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL }
}

fn d2d_color(c: Color) -> D2D1_COLOR_F {
    let part = |v: u8| v as f32 / 255.0;
    D2D1_COLOR_F { r: part(c.0), g: part(c.1), b: part(c.2), a: 1.0 }
}

/// A picture in memory that GDI and Direct2D draw on, its rows from the top.
struct Bits {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    len: usize,
}

impl Bits {
    fn new(width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let mut bits = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            let old = SelectObject(dc, bitmap.into());
            Some(Self { dc, bitmap, old, bits: bits as *mut u8, len: width as usize * height as usize * 4 })
        }
    }

    fn rgb(&mut self) -> Vec<u8> {
        unsafe {
            let _ = GdiFlush();
            let bits = std::slice::from_raw_parts(self.bits, self.len);
            bits.as_chunks::<4>().0.iter().flat_map(|&[b, g, r, _]| [r, g, b]).collect()
        }
    }
}

impl Drop for Bits {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// A text as DirectWrite asks for it.
#[implement(IDWriteTextAnalysisSource)]
struct Source {
    text: Vec<u16>,
    locale: Vec<u16>,
}

impl IDWriteTextAnalysisSource_Impl for Source_Impl {
    fn GetTextAtPosition(&self, position: u32, text: *mut *mut u16, len: *mut u32) -> Result<()> {
        let rest = self.text.get(position as usize..).unwrap_or_default();
        unsafe {
            *text = if rest.is_empty() { std::ptr::null_mut() } else { rest.as_ptr() as *mut u16 };
            *len = rest.len() as u32;
        }
        Ok(())
    }

    fn GetTextBeforePosition(&self, position: u32, text: *mut *mut u16, len: *mut u32) -> Result<()> {
        let before = self.text.get(..position as usize).unwrap_or_default();
        unsafe {
            *text = if before.is_empty() { std::ptr::null_mut() } else { before.as_ptr() as *mut u16 };
            *len = before.len() as u32;
        }
        Ok(())
    }

    fn GetParagraphReadingDirection(&self) -> DWRITE_READING_DIRECTION {
        DWRITE_READING_DIRECTION_LEFT_TO_RIGHT
    }

    fn GetLocaleName(&self, position: u32, len: *mut u32, name: *mut *mut u16) -> Result<()> {
        unsafe {
            *len = (self.text.len() as u32).saturating_sub(position);
            *name = self.locale.as_ptr() as *mut u16;
        }
        Ok(())
    }

    fn GetNumberSubstitution(&self, position: u32, len: *mut u32, substitution: OutRef<IDWriteNumberSubstitution>) -> Result<()> {
        unsafe { *len = (self.text.len() as u32).saturating_sub(position) };
        substitution.write(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face() -> Face {
        Face { family: "Segoe UI".into(), weight: 400, italic: false }
    }

    fn names(text: &str, face: &Face) -> Vec<(usize, String)> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let fonts = Writer::new().unwrap().fonts(&units, face);
        assert_eq!(fonts.last().unwrap().0.end, units.len());
        let name = |f: Origin| match f {
            Origin::Own => "own".into(),
            Origin::Emoji => "emoji".into(),
            Origin::Other(lf) => String::from_utf16_lossy(&lf.lfFaceName).trim_end_matches('\0').to_string(),
        };
        fonts.into_iter().map(|(r, f)| (r.start, name(f))).collect()
    }

    #[test]
    fn only_missing_letters_come_from_another_font() {
        assert_eq!(names("Zażółć 😀", &face()), [(0, "own".to_string()), (7, "emoji".to_string())]);
        // (which fonts have Chinese, and in how many pieces, depends on the system)
        assert!(names("检查汉字", &face()).iter().all(|n| n.1 != "own"));
        // a font with a pitch of its own stays where it has the letters
        for family in ["Consolas", "Courier New"] {
            let face = Face { family: family.into(), ..face() };
            let found = names("fn main() → … 检", &face);
            assert_eq!(found[0], (0, "own".to_string()), "{family}: {found:?}");
            assert!(found.len() > 1 && found[1].0 >= 10, "{family}: {found:?}");
        }
    }

    #[test]
    fn emoji_are_drawn_in_colour() {
        let w = Writer::new().unwrap();
        let units: Vec<u16> = "😀".encode_utf16().collect();
        let p = w.draw(&units, &face(), 40.0, (60, 60), 45.0, 5.0, Color::BLACK, Color::WHITE).unwrap();
        assert!(p.rgb.as_chunks::<3>().0.iter().any(|c| c[0] > 200 && c[2] < 120), "no yellow");
        assert_eq!(p.rgb[..3], [255; 3]);
    }

    #[test]
    fn older_signs_are_emoji_where_the_screen_shows_them_so() {
        use pdf::Fonts as _;
        let text = "a ⚠️ ❤️ 👍🏽";
        let found = System::default().emoji_in(&face(), text).unwrap();
        assert_eq!(found.into_iter().map(|r| &text[r]).collect::<Vec<_>>(), ["⚠️", "❤️", "👍🏽"]);
        assert!(System::default().emoji_in(&face(), "zażółć").unwrap().is_empty());
    }
}
