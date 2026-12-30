//! Reading and writing text files: encodings (with and without BOM), line endings, binary
//! detection.
//!
//! The editor always holds text with `\n` line breaks; the document remembers the file's own
//! line ending ([`Eol`]) and encoding ([`TextEncoding`]) and they are put back on save, as
//! Notepad does. Detection: a BOM decides; otherwise valid UTF-8 is UTF-8; otherwise UTF-16
//! without a BOM is recognised by its zero bytes; otherwise `chardetng` guesses the legacy code
//! page (Windows-1250 for Polish text, Shift_JIS, …).

use std::borrow::Cow;
use std::fmt;

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextEncoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// Any other encoding `encoding_rs` knows (Windows-1250, ISO-8859-2, Shift_JIS, GBK, …).
    Legacy(&'static Encoding),
}

impl TextEncoding {
    /// The name stored in settings and sessions ("utf-8", "utf-8-bom", "utf-16le", "windows-1250").
    pub fn label(self) -> &'static str {
        match self {
            TextEncoding::Utf8 => "utf-8",
            TextEncoding::Utf8Bom => "utf-8-bom",
            TextEncoding::Utf16Le => "utf-16le",
            TextEncoding::Utf16Be => "utf-16be",
            TextEncoding::Legacy(e) => e.name(),
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        Some(match label.trim().to_ascii_lowercase().as_str() {
            "utf-8" | "utf8" => TextEncoding::Utf8,
            "utf-8-bom" | "utf8bom" | "utf-8 with bom" => TextEncoding::Utf8Bom,
            "utf-16le" | "utf-16" | "unicode" => TextEncoding::Utf16Le,
            "utf-16be" => TextEncoding::Utf16Be,
            other => {
                let e = Encoding::for_label(other.as_bytes())?;
                return Some(Self::from_encoding(e, false));
            }
        })
    }

    fn from_encoding(e: &'static Encoding, bom: bool) -> Self {
        if e == UTF_8 {
            if bom { TextEncoding::Utf8Bom } else { TextEncoding::Utf8 }
        } else if e == UTF_16LE {
            TextEncoding::Utf16Le
        } else if e == UTF_16BE {
            TextEncoding::Utf16Be
        } else {
            TextEncoding::Legacy(e)
        }
    }

    /// What the status bar shows ("UTF-8", "UTF-8 with BOM", "UTF-16 LE", "windows-1250").
    pub fn display_name(self) -> String {
        match self {
            TextEncoding::Utf8 => "UTF-8".into(),
            TextEncoding::Utf8Bom => "UTF-8 with BOM".into(),
            TextEncoding::Utf16Le => "UTF-16 LE".into(),
            TextEncoding::Utf16Be => "UTF-16 BE".into(),
            TextEncoding::Legacy(e) => e.name().into(),
        }
    }

    pub fn is_unicode(self) -> bool {
        !matches!(self, TextEncoding::Legacy(_))
    }

    /// The encodings offered in "Save with encoding" / "Reopen with encoding".
    pub fn choices() -> Vec<TextEncoding> {
        let mut v = vec![TextEncoding::Utf8, TextEncoding::Utf8Bom, TextEncoding::Utf16Le, TextEncoding::Utf16Be];
        for e in [
            encoding_rs::WINDOWS_1250,
            encoding_rs::WINDOWS_1251,
            encoding_rs::WINDOWS_1252,
            encoding_rs::WINDOWS_1253,
            encoding_rs::WINDOWS_1254,
            encoding_rs::WINDOWS_1255,
            encoding_rs::WINDOWS_1256,
            encoding_rs::WINDOWS_1257,
            encoding_rs::WINDOWS_1258,
            encoding_rs::WINDOWS_874,
            encoding_rs::ISO_8859_2,
            encoding_rs::ISO_8859_5,
            encoding_rs::ISO_8859_15,
            encoding_rs::KOI8_R,
            encoding_rs::KOI8_U,
            encoding_rs::IBM866,
            encoding_rs::SHIFT_JIS,
            encoding_rs::EUC_JP,
            encoding_rs::ISO_2022_JP,
            encoding_rs::GBK,
            encoding_rs::GB18030,
            encoding_rs::BIG5,
            encoding_rs::EUC_KR,
        ] {
            v.push(TextEncoding::Legacy(e));
        }
        v
    }
}

/// The sections of the encoding lists, in the order they are shown, each under a heading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Unicode,
    European,
    Cyrillic,
    MiddleEastern,
    EastAsian,
    SoutheastAsian,
}

/// The script or language an encoding is for, shown beside its name where the section's heading
/// does not say it ("windows-1253  Greek").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    WesternEuropean,
    CentralEuropean,
    Baltic,
    Greek,
    Turkish,
    Russian,
    Ukrainian,
    Dos,
    Hebrew,
    Arabic,
    Japanese,
    SimplifiedChinese,
    TraditionalChinese,
    Korean,
    Thai,
    Vietnamese,
}

/// A section of the encoding lists: its encodings, each with the script it is for.
pub type Section = (Region, Vec<(TextEncoding, Option<Script>)>);

/// The encodings of [`TextEncoding::choices`] in their sections.
pub fn sections() -> Vec<Section> {
    use Script::*;
    let legacy = |list: &[(&'static Encoding, Option<Script>)]| list.iter().map(|&(e, s)| (TextEncoding::Legacy(e), s)).collect();
    vec![
        (
            Region::Unicode,
            vec![(TextEncoding::Utf8, None), (TextEncoding::Utf8Bom, None), (TextEncoding::Utf16Le, None), (TextEncoding::Utf16Be, None)],
        ),
        (
            Region::European,
            legacy(&[
                (encoding_rs::WINDOWS_1252, Some(WesternEuropean)),
                (encoding_rs::ISO_8859_15, Some(WesternEuropean)),
                (encoding_rs::WINDOWS_1250, Some(CentralEuropean)),
                (encoding_rs::ISO_8859_2, Some(CentralEuropean)),
                (encoding_rs::WINDOWS_1257, Some(Baltic)),
                (encoding_rs::WINDOWS_1253, Some(Greek)),
                (encoding_rs::WINDOWS_1254, Some(Turkish)),
            ]),
        ),
        (
            Region::Cyrillic,
            legacy(&[
                (encoding_rs::WINDOWS_1251, None),
                (encoding_rs::ISO_8859_5, None),
                (encoding_rs::KOI8_R, Some(Russian)),
                (encoding_rs::KOI8_U, Some(Ukrainian)),
                (encoding_rs::IBM866, Some(Dos)),
            ]),
        ),
        (Region::MiddleEastern, legacy(&[(encoding_rs::WINDOWS_1255, Some(Hebrew)), (encoding_rs::WINDOWS_1256, Some(Arabic))])),
        (
            Region::EastAsian,
            legacy(&[
                (encoding_rs::SHIFT_JIS, Some(Japanese)),
                (encoding_rs::EUC_JP, Some(Japanese)),
                (encoding_rs::ISO_2022_JP, Some(Japanese)),
                (encoding_rs::GBK, Some(SimplifiedChinese)),
                (encoding_rs::GB18030, Some(SimplifiedChinese)),
                (encoding_rs::BIG5, Some(TraditionalChinese)),
                (encoding_rs::EUC_KR, Some(Korean)),
            ]),
        ),
        (Region::SoutheastAsian, legacy(&[(encoding_rs::WINDOWS_874, Some(Thai)), (encoding_rs::WINDOWS_1258, Some(Vietnamese))])),
    ]
}

impl fmt::Display for TextEncoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.display_name())
    }
}

impl Serialize for TextEncoding {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.label())
    }
}

impl<'de> Deserialize<'de> for TextEncoding {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        TextEncoding::from_label(&s).ok_or_else(|| serde::de::Error::custom(format!("unknown encoding {s:?}")))
    }
}

/// Line ending.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Eol {
    #[default]
    Crlf,
    Lf,
    Cr,
}

impl Eol {
    pub fn platform() -> Self {
        if cfg!(windows) { Eol::Crlf } else { Eol::Lf }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Eol::Crlf => "\r\n",
            Eol::Lf => "\n",
            Eol::Cr => "\r",
        }
    }

    /// Notepad's status bar names.
    pub fn display_name(self) -> &'static str {
        match self {
            Eol::Crlf => "Windows (CRLF)",
            Eol::Lf => "Unix (LF)",
            Eol::Cr => "Macintosh (CR)",
        }
    }

    pub const ALL: [Eol; 3] = [Eol::Crlf, Eol::Lf, Eol::Cr];
}

/// A file read into editor text.
#[derive(Debug, Clone, PartialEq)]
pub struct Decoded {
    /// With `\n` line breaks only.
    pub text: String,
    pub encoding: TextEncoding,
    pub eol: Eol,
    /// Some bytes did not decode (replaced by U+FFFD).
    pub lossy: bool,
    /// Line endings were not all the same.
    pub mixed_eol: bool,
}

/// Whether the bytes look like a binary file (zero bytes outside of a UTF-16 text).
pub fn looks_binary(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(8192)];
    if head.starts_with(&[0xFF, 0xFE]) || head.starts_with(&[0xFE, 0xFF]) || utf16_without_bom(head).is_some() {
        return false;
    }
    head.contains(&0)
}

/// UTF-16 without a BOM: in ASCII-heavy text every other byte is zero.
fn utf16_without_bom(bytes: &[u8]) -> Option<TextEncoding> {
    let head = &bytes[..bytes.len().min(4096) & !1];
    if head.len() < 4 {
        return None;
    }
    let pairs = head.len() / 2;
    let (mut even0, mut odd0) = (0usize, 0usize);
    for c in head.as_chunks::<2>().0 {
        even0 += (c[0] == 0) as usize;
        odd0 += (c[1] == 0) as usize;
    }
    // a strong majority of zeros on one side and almost none on the other
    if odd0 * 10 >= pairs * 6 && even0 * 20 <= pairs {
        Some(TextEncoding::Utf16Le)
    } else if even0 * 10 >= pairs * 6 && odd0 * 20 <= pairs {
        Some(TextEncoding::Utf16Be)
    } else {
        None
    }
}

/// Detects the encoding of `bytes`.
pub fn detect(bytes: &[u8]) -> TextEncoding {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return TextEncoding::Utf8Bom;
    }
    if bytes.starts_with(&[0xFF, 0xFE]) {
        return TextEncoding::Utf16Le;
    }
    if bytes.starts_with(&[0xFE, 0xFF]) {
        return TextEncoding::Utf16Be;
    }
    // (before the UTF-8 test: ASCII in UTF-16 is valid UTF-8 too, zero bytes and all)
    if let Some(e) = utf16_without_bom(bytes) {
        return e;
    }
    if std::str::from_utf8(bytes).is_ok() {
        return TextEncoding::Utf8;
    }
    // UTF-8 with a truncated last character (a file cut off mid-write) is still UTF-8
    if let Err(e) = std::str::from_utf8(bytes)
        && e.error_len().is_none()
        && e.valid_up_to() + 4 > bytes.len()
    {
        return TextEncoding::Utf8;
    }
    let mut det = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
    det.feed(bytes, true);
    TextEncoding::from_encoding(det.guess(None, chardetng::Utf8Detection::Deny), false)
}

/// Decodes `bytes`, detecting the encoding unless `forced` is given ("Reopen with encoding").
pub fn decode(bytes: &[u8], forced: Option<TextEncoding>) -> Decoded {
    let encoding = forced.unwrap_or_else(|| detect(bytes));
    let (text, lossy): (Cow<str>, bool) = match encoding {
        TextEncoding::Utf8 | TextEncoding::Utf8Bom => {
            let (t, had_errors) = UTF_8.decode_with_bom_removal(bytes);
            (t, had_errors)
        }
        TextEncoding::Utf16Le => {
            let (t, _, had_errors) = UTF_16LE.decode(bytes);
            (t, had_errors)
        }
        TextEncoding::Utf16Be => {
            let (t, _, had_errors) = UTF_16BE.decode(bytes);
            (t, had_errors)
        }
        TextEncoding::Legacy(e) => {
            let (t, _, had_errors) = e.decode(bytes);
            (t, had_errors)
        }
    };
    let (eol, mixed_eol) = detect_eol(&text);
    Decoded { text: normalize_newlines(&text).into_owned(), encoding, eol, lossy, mixed_eol }
}

/// The line ending used most in `text` (CRLF when there are none) and whether others occur too.
pub fn detect_eol(text: &str) -> (Eol, bool) {
    let (mut crlf, mut lf, mut cr) = (0usize, 0usize, 0usize);
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\r' if b.get(i + 1) == Some(&b'\n') => {
                crlf += 1;
                i += 1;
            }
            b'\r' => cr += 1,
            b'\n' => lf += 1,
            _ => {}
        }
        i += 1;
    }
    let kinds = (crlf > 0) as u8 + (lf > 0) as u8 + (cr > 0) as u8;
    let eol = if crlf == 0 && lf == 0 && cr == 0 {
        Eol::platform()
    } else if crlf >= lf && crlf >= cr {
        Eol::Crlf
    } else if lf >= cr {
        Eol::Lf
    } else {
        Eol::Cr
    };
    (eol, kinds > 1)
}

/// `\r\n` and lone `\r` become `\n`.
pub fn normalize_newlines(text: &str) -> Cow<'_, str> {
    if !text.contains('\r') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(c);
        }
    }
    Cow::Owned(out)
}

/// Editor text (`\n` breaks) to file bytes. The second value: some characters could not be
/// written in that encoding (they were replaced), so the user should be warned.
pub fn encode(text: &str, encoding: TextEncoding, eol: Eol) -> (Vec<u8>, bool) {
    let with_eol: Cow<str> = if eol == Eol::Lf { Cow::Borrowed(text) } else { Cow::Owned(text.replace('\n', eol.as_str())) };
    match encoding {
        TextEncoding::Utf8 => (with_eol.as_bytes().to_vec(), false),
        TextEncoding::Utf8Bom => {
            let mut v = vec![0xEF, 0xBB, 0xBF];
            v.extend_from_slice(with_eol.as_bytes());
            (v, false)
        }
        TextEncoding::Utf16Le | TextEncoding::Utf16Be => {
            let le = encoding == TextEncoding::Utf16Le;
            let mut v = Vec::with_capacity(with_eol.len() * 2 + 2);
            v.extend_from_slice(if le { &[0xFF, 0xFE] } else { &[0xFE, 0xFF] });
            for u in with_eol.encode_utf16() {
                v.extend_from_slice(&if le { u.to_le_bytes() } else { u.to_be_bytes() });
            }
            (v, false)
        }
        TextEncoding::Legacy(e) => {
            let (bytes, _, unmappable) = e.encode(&with_eol);
            (bytes.into_owned(), unmappable)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sections_hold_every_choice_once() {
        let listed: Vec<TextEncoding> = sections().into_iter().flat_map(|(_, list)| list.into_iter().map(|(e, _)| e)).collect();
        let choices = TextEncoding::choices();
        assert_eq!(listed.len(), choices.len());
        assert!(choices.iter().all(|c| listed.contains(c)));
    }

    #[test]
    fn utf8_with_and_without_bom() {
        assert_eq!(detect("zażółć".as_bytes()), TextEncoding::Utf8);
        let mut b = vec![0xEF, 0xBB, 0xBF];
        b.extend_from_slice("x".as_bytes());
        let d = decode(&b, None);
        assert_eq!((d.encoding, d.text.as_str()), (TextEncoding::Utf8Bom, "x"));
    }

    #[test]
    fn utf16_round_trips_with_and_without_bom() {
        for enc in [TextEncoding::Utf16Le, TextEncoding::Utf16Be] {
            let (bytes, lossy) = encode("ab\nśc", enc, Eol::Crlf);
            assert!(!lossy);
            let d = decode(&bytes, None);
            assert_eq!((d.encoding, d.text.as_str(), d.eol), (enc, "ab\nśc", Eol::Crlf));
            // and without its BOM
            let d = decode(&bytes[2..], None);
            assert_eq!(d.encoding, enc);
            assert!(!looks_binary(&bytes[2..]));
        }
    }

    #[test]
    fn polish_windows_1250_is_guessed() {
        let text = "Zażółć gęślą jaźń. Pchnąć w tę łódź jeża lub ośm skrzyń fig. Źdźbło, żółw, więź.";
        let (bytes, lossy) = encode(text, TextEncoding::Legacy(encoding_rs::WINDOWS_1250), Eol::Lf);
        assert!(!lossy);
        let d = decode(&bytes, None);
        assert_eq!(d.encoding, TextEncoding::Legacy(encoding_rs::WINDOWS_1250));
        assert_eq!(d.text, text);
    }

    #[test]
    fn unmappable_characters_are_reported() {
        let (_, lossy) = encode("€ 日本", TextEncoding::Legacy(encoding_rs::WINDOWS_1250), Eol::Lf);
        assert!(lossy);
    }

    #[test]
    fn line_endings_are_detected_normalized_and_restored() {
        let d = decode(b"a\r\nb\r\nc\nd", None);
        assert_eq!((d.eol, d.mixed_eol, d.text.as_str()), (Eol::Crlf, true, "a\nb\nc\nd"));
        assert_eq!(decode(b"a\rb", None).eol, Eol::Cr);
        assert_eq!(decode(b"a\nb\n", None).eol, Eol::Lf);
        assert_eq!(encode("a\nb", TextEncoding::Utf8, Eol::Crlf).0, b"a\r\nb");
        assert_eq!(encode("a\nb", TextEncoding::Utf8, Eol::Cr).0, b"a\rb");
    }

    #[test]
    fn binary_files_are_recognised() {
        assert!(looks_binary(&[0x4D, 0x5A, 0x90, 0x00, 0x03, 0x00, 0x00, 0x00, 0x04, 0x00, 0xFF, 0xFF]));
        assert!(!looks_binary(b"plain text"));
    }

    #[test]
    fn labels_round_trip() {
        for e in TextEncoding::choices() {
            assert_eq!(TextEncoding::from_label(e.label()), Some(e), "{e}");
        }
    }
}
