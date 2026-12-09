//! Word counting for the status bar. A word is a run of characters between whitespace that holds
//! at least one letter or digit, so Markdown's marks (`#`, `-`, `>`, `|`, `---`, `` ``` ``) and a
//! lone dash between words are not counted. Chinese and Japanese are written without spaces, so
//! each of their characters counts as a word, as Word and LibreOffice count them.
//!
//! The text is fed in pieces (a rope's chunks), so the count needs no copy of the text and can run
//! off the UI thread. Plain ASCII goes through a byte table and other characters are decoded by
//! hand: in an optimized build a text at the Large files limit (32 MB by default) takes about 25 ms
//! (English), 40 ms (Polish) or 75 ms (Japanese), see the ignored `timing` test. That is too long
//! for every keystroke on the UI thread, so the document counts large texts off it.

/// Whether a document in this language gets a word count: plain text and Markdown only. In code,
/// identifiers and symbols would make a number with no meaning.
pub fn counts_words(language: &str) -> bool {
    matches!(language, "" | "md")
}

/// A count in progress: feed it the text in pieces (each cut at a character boundary), then `finish`.
#[derive(Default, Clone, Copy)]
pub struct WordCounter {
    count: usize,
    /// Inside a run of non-space characters.
    in_run: bool,
    /// The current run has a letter or digit (so it is a word).
    run_has_word: bool,
}

/// What an ASCII byte is for counting.
const SPACE: u8 = 0;
const MARK: u8 = 1;
const ALNUM: u8 = 2;

const ASCII: [u8; 128] = {
    let mut t = [MARK; 128];
    let mut i = 0;
    while i < 128 {
        let b = i as u8;
        t[i] = if b.is_ascii_alphanumeric() {
            ALNUM
        } else if b.is_ascii_whitespace() || b == 0x0b {
            SPACE
        } else {
            MARK
        };
        i += 1;
    }
    t
};

impl WordCounter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Counts the words of one piece of the text, carrying a word that goes on into the next one.
    pub fn feed(&mut self, piece: &str) {
        let bytes = piece.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if b < 0x80 {
                match ASCII[b as usize] {
                    SPACE => self.end_run(),
                    ALNUM => {
                        self.in_run = true;
                        self.run_has_word = true;
                    }
                    _ => self.in_run = true,
                }
                i += 1;
                continue;
            }
            // a character of several bytes (the piece is valid UTF-8, cut at character boundaries)
            let (c, len) = decode(bytes, i);
            i += len;
            if is_space(c) {
                self.end_run();
            } else if is_cjk(c) {
                // each character is a word of its own, and ends a word before it
                self.end_run();
                self.count += 1;
            } else {
                self.in_run = true;
                // (once the run is a word, what the next characters are no longer matters)
                if !self.run_has_word && char::from_u32(c).is_some_and(char::is_alphanumeric) {
                    self.run_has_word = true;
                }
            }
        }
    }

    fn end_run(&mut self) {
        if self.run_has_word {
            self.count += 1;
        }
        self.in_run = false;
        self.run_has_word = false;
    }

    /// The number of words, the last one included.
    pub fn finish(mut self) -> usize {
        self.end_run();
        self.count
    }
}

/// The words of a whole text.
pub fn count(text: &str) -> usize {
    let mut c = WordCounter::new();
    c.feed(text);
    c.finish()
}

/// The words of a text given in pieces (a rope's chunks).
pub fn count_pieces<'a>(pieces: impl IntoIterator<Item = &'a str>) -> usize {
    let mut c = WordCounter::new();
    for p in pieces {
        c.feed(p);
    }
    c.finish()
}

/// The character starting at `i` (a lead byte of a multi-byte sequence) and its length in bytes.
#[inline]
fn decode(b: &[u8], i: usize) -> (u32, usize) {
    let first = b[i] as u32;
    let cont = |k: usize| (b.get(i + k).copied().unwrap_or(0x80) & 0x3f) as u32;
    if first >= 0xf0 {
        (((first & 0x07) << 18) | (cont(1) << 12) | (cont(2) << 6) | cont(3), 4)
    } else if first >= 0xe0 {
        (((first & 0x0f) << 12) | (cont(1) << 6) | cont(2), 3)
    } else {
        (((first & 0x1f) << 6) | cont(1), 2)
    }
}

/// Unicode's white space above ASCII (what `char::is_whitespace` says, without its table walk).
#[inline]
fn is_space(c: u32) -> bool {
    matches!(c, 0x85 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000)
}

/// Chinese characters, Japanese kana and the CJK punctuation block's neighbours that are letters.
/// Korean is written with spaces between words, so Hangul counts like any other letter.
#[inline]
fn is_cjk(c: u32) -> bool {
    matches!(c,
        0x3040..=0x30ff      // Hiragana, Katakana
        | 0x31f0..=0x31ff    // Katakana phonetic extensions
        | 0x3400..=0x4dbf    // CJK Extension A
        | 0x4e00..=0x9fff    // CJK Unified Ideographs
        | 0xf900..=0xfaff    // CJK Compatibility Ideographs
        | 0xff66..=0xff9d    // half-width Katakana
        | 0x20000..=0x3134f  // CJK Extensions B–G
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_words() {
        assert_eq!(count(""), 0);
        assert_eq!(count("   \n\t "), 0);
        assert_eq!(count("one"), 1);
        assert_eq!(count("one two  three\nfour\r\nfive"), 5);
        assert_eq!(count("  leading and trailing  "), 3);
    }

    #[test]
    fn punctuation_belongs_to_its_word() {
        assert_eq!(count("Hello, world! It's 3.14 — e-mail (yes)."), 6);
        assert_eq!(count("a - b"), 2);
        assert_eq!(count("... !!! ---"), 0);
    }

    #[test]
    fn markdown_marks_are_not_words() {
        let md = "# Title\n\n- item one\n- item two\n\n> quoted\n\n```\ncode\n```\n\n| a | b |\n|---|---|\n";
        // Title, item, one, item, two, quoted, code, a, b
        assert_eq!(count(md), 9);
        assert_eq!(count("**bold** and _italic_ [link](http://x.y)"), 4);
    }

    #[test]
    fn other_scripts() {
        assert_eq!(count("Zażółć gęślą jaźń"), 3);
        assert_eq!(count("Привет мир"), 2);
        assert_eq!(count("안녕하세요 세계"), 2);
        assert_eq!(count("日本語のテキスト"), 8);
        assert_eq!(count("中文 abc"), 3);
        assert_eq!(count("abc中文def"), 4);
        assert_eq!(count("مرحبا بالعالم"), 2);
        assert_eq!(count("emoji 🎉 here"), 2);
    }

    #[test]
    fn pieces_give_the_same_count() {
        let text = "The quick brown fox, jumps over the lazy dog. Zażółć 日本語 end";
        let whole = count(text);
        for cut in 0..=text.len() {
            if text.is_char_boundary(cut) {
                assert_eq!(count_pieces([&text[..cut], &text[cut..]]), whole, "cut at {cut}");
            }
        }
    }

    /// How long a text at the default Large files limit (32 MB) takes, in pieces like a rope's.
    /// `cargo test -p rp-core --release words::tests::timing -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn timing() {
        let samples: [(&str, &str); 3] = [
            ("English prose", "The quick brown fox jumps over the lazy dog, again and again. "),
            ("Polish prose", "Zażółć gęślą jaźń, pchnąć w tę łódź jeża lub ośm skrzyń fig. "),
            ("Japanese", "日本語のテキストを数える。速いかどうか確かめる。"),
        ];
        for (name, unit) in samples {
            let text = unit.repeat(32 * 1024 * 1024 / unit.len());
            let pieces: Vec<&str> = {
                let mut v = Vec::new();
                let mut start = 0;
                while start < text.len() {
                    let mut end = (start + 1024).min(text.len());
                    while !text.is_char_boundary(end) {
                        end += 1;
                    }
                    v.push(&text[start..end]);
                    start = end;
                }
                v
            };
            let mut best = std::time::Duration::MAX;
            let mut words = 0;
            for _ in 0..5 {
                let t = std::time::Instant::now();
                words = count_pieces(pieces.iter().copied());
                best = best.min(t.elapsed());
            }
            println!("{name}: {:.1} MB, {words} words, {:.1} ms", text.len() as f64 / 1048576.0, best.as_secs_f64() * 1000.0);
        }
    }

    #[test]
    fn space_table_matches_unicode() {
        for c in (0x80u32..0x110000).filter_map(char::from_u32) {
            assert_eq!(is_space(c as u32), c.is_whitespace(), "{:#x}", c as u32);
        }
    }

    #[test]
    fn which_languages() {
        assert!(counts_words(""));
        assert!(counts_words("md"));
        assert!(!counts_words("rs"));
        assert!(!counts_words("json"));
    }
}
