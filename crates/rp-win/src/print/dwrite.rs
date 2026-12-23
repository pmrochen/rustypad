//! What GDI cannot do with text by itself when printing on Windows: the font for the letters the
//! chosen one does not have, and emoji in colour.
//!
//! GDI takes missing letters from a fixed list of linked fonts, whichever has each letter first, so a
//! Chinese sentence came out in two fonts of different weight. DirectWrite chooses as it does for the
//! screen (GPUI asks it too), so the paper shows the dialog's fonts. GDI also draws only the outlines of
//! emoji: Direct2D draws them as a small picture instead.

use std::ops::Range;

use rp_core::print::{Color, Face, Picture};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::core::{BOOL, Interface as _, OutRef, PCWSTR, Result, implement};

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
        let family = crate::wide(&face.family);
        let source: IDWriteTextAnalysisSource = Source { text: units.to_vec(), locale: self.locale.clone() }.into();
        let mut out: Vec<(Range<usize>, Origin)> = Vec::new();
        let mut at = 0;
        while at < units.len() {
            let (mut len, mut font, mut scale) = (0u32, None, 1.0f32);
            let mapped = unsafe {
                self.fallback.MapCharacters(
                    &source,
                    at as u32,
                    (units.len() - at) as u32,
                    &self.installed,
                    PCWSTR(family.as_ptr()),
                    DWRITE_FONT_WEIGHT(face.weight as i32),
                    style(face),
                    DWRITE_FONT_STRETCH_NORMAL,
                    &mut len,
                    &mut font,
                    &mut scale,
                )
            };
            let end = if mapped.is_ok() && len > 0 { (at + len as usize).min(units.len()) } else { units.len() };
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

    fn named(&self, font: &IDWriteFont, face: &Face) -> Option<Origin> {
        unsafe {
            let names = font.GetFontFamily().ok()?.GetFamilyNames().ok()?;
            let mut own = false;
            for i in 0..names.GetCount() {
                let mut name = vec![0u16; names.GetStringLength(i).ok()? as usize + 1];
                names.GetString(i, &mut name).ok()?;
                let name = String::from_utf16_lossy(&name[..name.len() - 1]);
                if name == "Segoe UI Emoji" {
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
}
