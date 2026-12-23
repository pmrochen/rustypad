//! The font files a printed document needs, found through fontconfig (the library GPUI already
//! uses on Linux): a family at its weight, upright or italic, and for each character that family lacks
//! (Chinese, Arabic, Hebrew in a Latin monospace font…) the font fontconfig would fall back to,
//! as the editor and the preview do.

use std::ffi::{CStr, CString};
use std::path::PathBuf;

use fontconfig_sys as fc;
use fontconfig_sys::constants::{FC_CHARSET, FC_FAMILY, FC_FILE, FC_INDEX, FC_SLANT, FC_WEIGHT};

/// A font file and the face in it (a collection, `.ttc`, holds several).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontRef {
    pub path: PathBuf,
    pub index: u32,
}

/// CSS's weight (100–900) on fontconfig's scale.
fn fc_weight(css: u16) -> i32 {
    match css {
        0..=149 => 0,
        150..=249 => 40,
        250..=349 => 50,
        350..=379 => 75,
        380..=449 => 80,
        450..=549 => 100,
        550..=649 => 180,
        650..=749 => 200,
        750..=849 => 205,
        _ => 210,
    }
}

/// A pattern for `family` at `weight`, optionally asking for a character, completed by the
/// configuration as fontconfig's own matching does. Freed by the caller.
unsafe fn pattern(family: &str, weight: u16, italic: bool, ch: Option<char>) -> Option<*mut fc::FcPattern> {
    unsafe {
        let pat = fc::FcPatternCreate();
        if pat.is_null() {
            return None;
        }
        let fam = CString::new(family).unwrap_or_default();
        fc::FcPatternAddString(pat, FC_FAMILY.as_ptr(), fam.as_ptr() as *const fc::FcChar8);
        fc::FcPatternAddInteger(pat, FC_WEIGHT.as_ptr(), fc_weight(weight));
        if italic {
            fc::FcPatternAddInteger(pat, FC_SLANT.as_ptr(), 100);
        }
        if let Some(c) = ch {
            let set = fc::FcCharSetCreate();
            fc::FcCharSetAddChar(set, c as u32);
            fc::FcPatternAddCharSet(pat, FC_CHARSET.as_ptr(), set);
            fc::FcCharSetDestroy(set);
        }
        fc::FcConfigSubstitute(std::ptr::null_mut(), pat, fc::FcMatchPattern);
        fc::FcDefaultSubstitute(pat);
        Some(pat)
    }
}

unsafe fn file_of(pat: *mut fc::FcPattern) -> Option<FontRef> {
    unsafe {
        let mut file: *mut fc::FcChar8 = std::ptr::null_mut();
        if fc::FcPatternGetString(pat, FC_FILE.as_ptr(), 0, &mut file) != fc::FcResultMatch || file.is_null() {
            return None;
        }
        let path = PathBuf::from(CStr::from_ptr(file as *const _).to_string_lossy().into_owned());
        let mut index = 0;
        fc::FcPatternGetInteger(pat, FC_INDEX.as_ptr(), 0, &mut index);
        // (the upper bits name a variable font's named instance; pdf.rs sets the weight axis to the
        // editor's weight itself, which also covers weights without an instance of their own)
        Some(FontRef { path, index: (index & 0xffff) as u32 })
    }
}

/// The file fontconfig gives for the family at that weight (another family when it is not
/// installed, as everywhere else on the desktop).
pub fn find(family: &str, weight: u16, italic: bool) -> Option<FontRef> {
    unsafe {
        let pat = pattern(family, weight, italic, None)?;
        let mut result = fc::FcResultMatch;
        let found = fc::FcFontMatch(std::ptr::null_mut(), pat, &mut result);
        fc::FcPatternDestroy(pat);
        if found.is_null() {
            return None;
        }
        let r = file_of(found);
        fc::FcPatternDestroy(found);
        r
    }
}

/// The first font in fontconfig's fallback order for the family that has `c`.
pub fn fallback(family: &str, weight: u16, italic: bool, c: char) -> Option<FontRef> {
    unsafe {
        let pat = pattern(family, weight, italic, Some(c))?;
        let mut result = fc::FcResultMatch;
        let set = fc::FcFontSort(std::ptr::null_mut(), pat, 1, std::ptr::null_mut(), &mut result);
        fc::FcPatternDestroy(pat);
        if set.is_null() {
            return None;
        }
        let fonts = std::slice::from_raw_parts((*set).fonts, (*set).nfont.max(0) as usize);
        let found = fonts.iter().find_map(|&f| {
            let mut cs: *mut fc::FcCharSet = std::ptr::null_mut();
            let has = fc::FcPatternGetCharSet(f, FC_CHARSET.as_ptr(), 0, &mut cs) == fc::FcResultMatch
                && !cs.is_null()
                && fc::FcCharSetHasChar(cs, c as u32) != 0;
            if has { file_of(f) } else { None }
        });
        fc::FcFontSetDestroy(set);
        found
    }
}
