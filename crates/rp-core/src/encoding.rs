//! Reading and writing text files: encodings (with and without BOM), line endings, binary
//! detection.
//!
//! The editor always holds text with `\n` line breaks; the document remembers the file's own
//! line ending ([`Eol`]) and encoding ([`TextEncoding`]) and they are put back on save, as
//! Notepad does. Detection: a BOM decides; otherwise UTF-16 without a BOM is recognised by its zero
//! bytes; otherwise valid UTF-8 is UTF-8, and so is a text that is UTF-8 but for a few damaged bytes;
//! otherwise `chardetng` guesses the legacy code page (Windows-1250 for Polish text, Shift_JIS, …).
//!
//! A file can hold what does not come back from the editor's text: bytes that are not text
//! (`Decoded::lossy`), line endings of several kinds (`Decoded::mixed_eol`). And the text can have characters
//! that the encoding does not (`unmappable`). The app asks or says so before that is written over a file.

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
    /// Known by its BOM only, and written with it.
    Utf32Le,
    Utf32Be,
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
            TextEncoding::Utf32Le => "utf-32le",
            TextEncoding::Utf32Be => "utf-32be",
            TextEncoding::Legacy(e) => e.name(),
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        Some(match label.trim().to_ascii_lowercase().as_str() {
            "utf-8" | "utf8" => TextEncoding::Utf8,
            "utf-8-bom" | "utf8bom" | "utf-8 with bom" => TextEncoding::Utf8Bom,
            "utf-16le" | "utf-16" | "unicode" => TextEncoding::Utf16Le,
            "utf-16be" => TextEncoding::Utf16Be,
            "utf-32le" | "utf-32" => TextEncoding::Utf32Le,
            "utf-32be" => TextEncoding::Utf32Be,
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
            TextEncoding::Utf32Le => "UTF-32 LE".into(),
            TextEncoding::Utf32Be => "UTF-32 BE".into(),
            TextEncoding::Legacy(e) => e.name().into(),
        }
    }

    pub fn is_unicode(self) -> bool {
        !matches!(self, TextEncoding::Legacy(_))
    }

    /// The encodings offered in "Save with encoding" / "Reopen with encoding".
    pub fn choices() -> Vec<TextEncoding> {
        let mut v = vec![
            TextEncoding::Utf8,
            TextEncoding::Utf8Bom,
            TextEncoding::Utf16Le,
            TextEncoding::Utf16Be,
            TextEncoding::Utf32Le,
            TextEncoding::Utf32Be,
        ];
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
            vec![
                (TextEncoding::Utf8, None),
                (TextEncoding::Utf8Bom, None),
                (TextEncoding::Utf16Le, None),
                (TextEncoding::Utf16Be, None),
                (TextEncoding::Utf32Le, None),
                (TextEncoding::Utf32Be, None),
            ],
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
    if bom(head).is_some() || utf16_without_bom(head).is_some() {
        return false;
    }
    head.contains(&0)
}

/// The encoding a byte order mark at the start tells, and the mark's length.
fn bom(bytes: &[u8]) -> Option<(TextEncoding, usize)> {
    // (UTF-32's little-endian mark starts with UTF-16's: a UTF-16 text would have to start with a zero
    // character to look like it)
    if bytes.starts_with(&[0xFF, 0xFE, 0, 0]) && bytes.len().is_multiple_of(4) {
        Some((TextEncoding::Utf32Le, 4))
    } else if bytes.starts_with(&[0, 0, 0xFE, 0xFF]) && bytes.len().is_multiple_of(4) {
        Some((TextEncoding::Utf32Be, 4))
    } else if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        Some((TextEncoding::Utf8Bom, 3))
    } else if bytes.starts_with(&[0xFF, 0xFE]) {
        Some((TextEncoding::Utf16Le, 2))
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        Some((TextEncoding::Utf16Be, 2))
    } else {
        None
    }
}

/// UTF-16 without a BOM: in ASCII-heavy text every other byte is zero, and in any other (Cyrillic,
/// Chinese) the spaces, line breaks and digits have one.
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
    } else if even0 + odd0 > 0 && bytes.len().is_multiple_of(2) {
        // (a zero byte alone does not tell which one it is: 一, a common character, is U+4E00)
        let (le, be) = (reads_as_utf16(head, u16::from_le_bytes), reads_as_utf16(head, u16::from_be_bytes));
        match le.cmp(&be) {
            std::cmp::Ordering::Greater => Some(TextEncoding::Utf16Le),
            std::cmp::Ordering::Less => Some(TextEncoding::Utf16Be),
            std::cmp::Ordering::Equal => None,
        }
    } else {
        None
    }
}

/// How much UTF-16 code units look like a text: the number of spaces, line breaks and ideographic stops. 0 when
/// they are none, with half characters, control characters or ones without a meaning of their own.
/// (Programs and pictures have some within a few bytes.)
fn reads_as_utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> usize {
    let units = bytes.as_chunks::<2>().0.iter().map(|c| unit(*c));
    let mut signs = 0;
    let mut decoded = char::decode_utf16(units).peekable();
    while let Some(c) = decoded.next() {
        let sound = match c {
            Ok('\t' | '\n' | '\r' | '\u{c}' | ' ' | '\u{3000}'..='\u{3002}' | '\u{ff0c}') => {
                signs += 1;
                true
            }
            Ok(c) => !c.is_control() && !matches!(c, '\u{e000}'..='\u{f8ff}' | '\u{fff0}'..='\u{ffff}'),
            // (the piece looked at can end inside a character)
            Err(_) => decoded.peek().is_none(),
        };
        if !sound {
            return 0;
        }
    }
    signs
}

/// Whether `bytes` are UTF-8 with a little damage: characters of several bytes that are whole, and far
/// fewer bytes that fit nowhere. In other encodings letters follow each other in a way that is almost
/// never UTF-8.
fn nearly_utf8(bytes: &[u8]) -> bool {
    let (mut whole, mut broken) = (0usize, 0usize);
    for chunk in bytes.utf8_chunks() {
        whole += chunk.valid().bytes().filter(|b| *b >= 0xC0).count();
        broken += !chunk.invalid().is_empty() as usize;
    }
    whole >= 4 * broken
}

/// Detects the encoding of `bytes`.
pub fn detect(bytes: &[u8]) -> TextEncoding {
    if let Some((encoding, _)) = bom(bytes) {
        return encoding;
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
    let parts = telling_parts(bytes);
    if nearly_utf8(&parts) {
        return TextEncoding::Utf8;
    }
    let guess = guess_legacy(&parts);
    // GB18030 is GBK and every other character: a file that has some of those would lose them if it were
    // saved as GBK. The two write the euro sign differently (GBK as 0x80), so a file with GBK's stays GBK.
    if guess == encoding_rs::GBK && !has_gbk_euro(bytes) {
        return TextEncoding::Legacy(encoding_rs::GB18030);
    }
    TextEncoding::from_encoding(guess, false)
}

fn guess_legacy(bytes: &[u8]) -> &'static Encoding {
    let mut det = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
    det.feed(bytes, true);
    det.guess(None, chardetng::Utf8Detection::Deny)
}

/// What the encoding of a large text is guessed from, as the guess takes 30 ms for each megabyte: words with
/// letters beyond ASCII, as many from each part of the text. A small text is taken whole.
fn telling_parts(bytes: &[u8]) -> Cow<'_, [u8]> {
    const WHOLE: usize = 512 * 1024;
    const PARTS: usize = 32;
    const FROM_EACH: usize = 8 * 1024;
    /// The ASCII kept after a word, as the letters are judged by what is beside them.
    const AFTER: usize = 16;
    if bytes.len() <= WHOLE {
        return Cow::Borrowed(bytes);
    }
    // (a space, a line break, a comma… is never the second byte of a character, so a word can begin after one)
    let between = |b: &u8| *b < 0x30;
    let mut out = Vec::with_capacity(PARTS * (FROM_EACH + 1024));
    // (up to here it is taken or looked through)
    let mut done = 0;
    for part in 0..PARTS {
        let end = if part + 1 == PARTS { bytes.len() } else { bytes.len() / PARTS * (part + 1) };
        let mut at = done.max(bytes.len() / PARTS * part);
        let full = out.len() + FROM_EACH;
        while out.len() < full
            && at < end
            && let Some(letter) = bytes[at..end].iter().position(|b| *b >= 0x80)
        {
            let letter = at + letter;
            let from = bytes[done..letter].iter().rposition(between).map_or(done, |n| done + n);
            let mut to = letter;
            // (to the end of a word, as half a character would rule its encoding out)
            let enough = |to: usize| to - from >= FROM_EACH || bytes[to.saturating_sub(AFTER)..to].is_ascii();
            while to < bytes.len() && !(between(&bytes[to]) && enough(to)) {
                to += 1;
            }
            out.extend_from_slice(&bytes[from..to]);
            (at, done) = (to, to);
        }
        out.push(b'\n');
    }
    Cow::Owned(out)
}

/// 0x80 as a character of its own in GBK text, not as the second byte of one.
fn has_gbk_euro(bytes: &[u8]) -> bool {
    let mut rest = bytes;
    loop {
        rest = match rest {
            [] => return false,
            [0x80, ..] => return true,
            [0x81..=0xFE, 0x30..=0x39, _, _, after @ ..] => after,
            [0x81..=0xFE, _, after @ ..] => after,
            [_, after @ ..] => after,
        };
    }
}

/// Decodes `bytes`, detecting the encoding unless `forced` is given ("Reopen with encoding").
pub fn decode(bytes: &[u8], forced: Option<TextEncoding>) -> Decoded {
    let encoding = forced.unwrap_or_else(|| detect(bytes));
    let (text, lossy): (Cow<str>, bool) = match encoding {
        TextEncoding::Utf8 | TextEncoding::Utf8Bom => UTF_8.decode_with_bom_removal(bytes),
        TextEncoding::Utf16Le => UTF_16LE.decode_with_bom_removal(bytes),
        TextEncoding::Utf16Be => UTF_16BE.decode_with_bom_removal(bytes),
        TextEncoding::Utf32Le => utf32(bytes, u32::from_le_bytes),
        TextEncoding::Utf32Be => utf32(bytes, u32::from_be_bytes),
        // (not `decode`, which obeys a byte order mark more than the encoding asked for)
        TextEncoding::Legacy(e) => e.decode_without_bom_handling(bytes),
    };
    let (eol, mixed_eol) = detect_eol(&text);
    Decoded { text: normalize_newlines(&text).into_owned(), encoding, eol, lossy, mixed_eol }
}

fn utf32(bytes: &[u8], unit: fn([u8; 4]) -> u32) -> (Cow<'_, str>, bool) {
    let (units, rest) = bytes.as_chunks::<4>();
    let mut lossy = !rest.is_empty();
    let mut text = String::with_capacity(units.len());
    for (i, c) in units.iter().map(|c| unit(*c)).enumerate() {
        if i == 0 && c == 0xFEFF {
            continue;
        }
        text.push(char::from_u32(c).unwrap_or_else(|| {
            lossy = true;
            char::REPLACEMENT_CHARACTER
        }));
    }
    (Cow::Owned(text), lossy)
}

/// The first character of `text` that `encoding` does not have: it would be written as a code such as
/// `&#28450;`, which is not the same text any more.
pub fn unmappable(text: &str, encoding: TextEncoding) -> Option<char> {
    let TextEncoding::Legacy(e) = encoding else { return None };
    let mut encoder = e.new_encoder();
    let mut out = vec![0u8; 16 * 1024];
    let mut rest = text;
    loop {
        let (result, read, _) = encoder.encode_from_utf8_without_replacement(rest, &mut out, true);
        rest = &rest[read..];
        match result {
            encoding_rs::EncoderResult::InputEmpty => return None,
            encoding_rs::EncoderResult::OutputFull => {}
            encoding_rs::EncoderResult::Unmappable(c) => return Some(c),
        }
    }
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
        TextEncoding::Utf32Le | TextEncoding::Utf32Be => {
            let le = encoding == TextEncoding::Utf32Le;
            let chars = std::iter::once('\u{feff}').chain(with_eol.chars());
            (chars.flat_map(|c| if le { (c as u32).to_le_bytes() } else { (c as u32).to_be_bytes() }).collect(), false)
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
    fn a_large_text_is_guessed_as_a_small_one() {
        let texts = [
            (encoding_rs::WINDOWS_1250, "Zażółć gęślą jaźń, a potem śpij: wiele źdźbeł i łąk.\r\n"),
            (encoding_rs::ISO_8859_2, "Zażółć gęślą jaźń, a potem śpij: wiele źdźbeł i łąk.\n"),
            (encoding_rs::WINDOWS_1251, "Съешь ещё этих мягких французских булок, да выпей чаю.\n"),
            (encoding_rs::IBM866, "Съешь ещё этих мягких французских булок, да выпей чаю.\n"),
            (encoding_rs::WINDOWS_1253, "Ξεσκεπάζω την ψυχοφθόρα βδελυγμία, και άλλα πολλά.\n"),
            (encoding_rs::SHIFT_JIS, "いろはにほへとちりぬるを。漢字とカタカナも入っています。\n"),
            (encoding_rs::EUC_JP, "いろはにほへとちりぬるを。漢字とカタカナも入っています。\n"),
            (encoding_rs::BIG5, "天地玄黃，宇宙洪荒。日月盈昃，辰宿列張。這是繁體中文。\n"),
            (encoding_rs::EUC_KR, "다람쥐 헌 쳇바퀴에 타고파. 한국어 문장입니다.\n"),
            (encoding_rs::GB18030, "天地玄黄，宇宙洪荒。日月盈昃，辰宿列张。这是简体中文。"),
        ];
        for (encoding, text) in texts {
            let bytes = encoding.encode(text).0;
            let text = encoding.encode(&text.repeat(1 + (1 << 21) / bytes.len())).0.into_owned();
            assert_eq!(detect(&text), TextEncoding::Legacy(encoding));
            // mostly English, with a few words of it here and there
            let mut text = "Plain words of another language, and numbers: 12, 13.\n".repeat(40_000).into_bytes();
            for at in (1..40).rev() {
                let at = text[..at * 50_000].iter().rposition(|b| *b == b'\n').unwrap() + 1;
                text.splice(at..at, bytes.iter().copied());
            }
            assert_eq!(detect(&text), TextEncoding::Legacy(encoding));
            assert!(telling_parts(&text).len() < 20_000);
            // (one word, wherever it is)
            for at in [0, 65_536, 1_000_000, 2_200_000] {
                let mut text = b"plain words\n".repeat(200_000);
                text.splice(at..at, bytes.iter().copied());
                assert_eq!(detect(&text), detect(&bytes), "{encoding:?} at {at}");
            }
        }
        // a large text in UTF-8 with a little damage
        let mut text = "Zażółć gęślą jaźń. ".repeat(100_000).into_bytes();
        text[1_000_002] = 0xff;
        assert_eq!(detect(&text), TextEncoding::Utf8);
    }

    /// How the texts in the folder RP_TEXTS are recognised, and how long a large one takes.
    #[test]
    #[ignore = "needs a folder of texts"]
    fn recognise_a_folder() {
        for file in std::fs::read_dir(std::env::var("RP_TEXTS").unwrap()).unwrap().flatten() {
            let small = std::fs::read(file.path()).unwrap();
            let large = small.repeat(1 + (20 << 20) / small.len().max(1));
            let start = std::time::Instant::now();
            let found = detect(&large);
            let took = start.elapsed();
            let same = if std::str::from_utf8(&large).is_ok() { "" } else { guess_legacy(&large).name() };
            println!("{:28} {:12} {:12} whole: {same:12} {took:?}", file.file_name().display(), detect(&small).label(), found.label());
        }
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
    fn utf16_without_its_mark_is_found_in_any_script() {
        let texts = ["Привет, мир\r\nкак дела", "中文的一行，没有空格。\n第二行", "ไทย 1\n", "Ελληνικά και 😀 μαζί"];
        for text in texts {
            for enc in [TextEncoding::Utf16Le, TextEncoding::Utf16Be] {
                let bytes = encode(text, enc, Eol::Lf).0;
                assert_eq!(detect(&bytes[2..]), enc, "{text}");
                assert!(!looks_binary(&bytes[2..]));
            }
        }
        // other encodings have no zero bytes, and a program is no text
        for bytes in [&b"\xcf\xf0\xe8\xe2\xe5\xf2 \xec\xe8\xf0"[..], b"MZ\x90\0\x03\0\0\0\x04\0\0\0", b"a,b\0c,d\0"] {
            assert_eq!(utf16_without_bom(bytes), None);
        }
    }

    #[test]
    fn utf32_round_trips() {
        for enc in [TextEncoding::Utf32Le, TextEncoding::Utf32Be] {
            let (bytes, _) = encode("ab\nś漢😀", enc, Eol::Crlf);
            let d = decode(&bytes, None);
            assert_eq!((d.encoding, d.text.as_str(), d.eol, d.lossy), (enc, "ab\nś漢😀", Eol::Crlf, false));
            assert!(!looks_binary(&bytes));
            assert!(decode(&[&bytes[..], &[0xFF; 4]].concat(), None).lossy);
        }
    }

    #[test]
    fn a_few_damaged_bytes_do_not_change_the_encoding() {
        let mut bytes = "Zażółć gęślą jaźń".as_bytes().to_vec();
        bytes.extend(b" \xff end");
        let d = decode(&bytes, None);
        assert_eq!((d.encoding, d.text.as_str(), d.lossy), (TextEncoding::Utf8, "Zażółć gęślą jaźń \u{fffd} end", true));
        // but a text in another encoding is not damaged UTF-8
        for (text, e) in [
            ("Zażółć gęślą jaźń", encoding_rs::WINDOWS_1250),
            ("Это обычный русский текст, в нём много букв.", encoding_rs::WINDOWS_1251),
            ("これは日本語の文章です。漢字もあります。", encoding_rs::SHIFT_JIS),
            ("这是一个中文句子，里面有很多字。", encoding_rs::GBK),
            ("Äpfel, Öl und Übermut: das Süße", encoding_rs::WINDOWS_1252),
        ] {
            assert!(!nearly_utf8(&e.encode(text).0), "{text}");
        }
    }

    #[test]
    fn rare_chinese_characters_survive_a_save() {
        let text = "这是一个中文句子，里面有很多字。㐀㐁𠀀";
        let bytes = encoding_rs::GB18030.encode(text).0.into_owned();
        let d = decode(&bytes, None);
        assert_eq!(d.text, text);
        assert_eq!(encode(&d.text, d.encoding, d.eol), (bytes, false));
        // (GBK's euro sign is one byte, which GB18030 would write as two)
        let bytes = encoding_rs::GBK.encode("这是一个中文句子，里面有很多字。€ 5").0.into_owned();
        let d = decode(&bytes, None);
        assert_eq!(encode(&d.text, d.encoding, d.eol).0, bytes);
    }

    #[test]
    fn the_encoding_asked_for_is_used_whatever_the_mark_says() {
        let bytes = "\u{feff}ż".as_bytes();
        let d = decode(bytes, Some(TextEncoding::Legacy(encoding_rs::WINDOWS_1250)));
        assert_eq!(d.text, "ď»żĹĽ");
        assert_eq!(encode(&d.text, d.encoding, d.eol).0, bytes);
    }

    #[test]
    fn the_first_character_an_encoding_lacks_is_found() {
        let pl = TextEncoding::Legacy(encoding_rs::WINDOWS_1250);
        assert_eq!(unmappable(&format!("{}漢字", "ż".repeat(40_000)), pl), Some('漢'));
        assert_eq!(unmappable("Zażółć gęślą jaźń", pl), None);
        assert_eq!(unmappable("漢字😀", TextEncoding::Utf8), None);
        assert_eq!(unmappable("漢字😀", TextEncoding::Legacy(encoding_rs::GB18030)), None);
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
