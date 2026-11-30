//! The platform-independent half of spell checking (the checking itself is the system's, see
//! `rp_win::spell`): which parts of a document are prose, which flagged words to leave alone,
//! and which word was just finished (for auto-correction).
//!
//! Plain text, Markdown and LaTeX are checked whole. In code only comments and string literals
//! are: identifiers and keywords are not words, and underlining them all would make the feature
//! useless in exactly the files a developer opens most.

use std::ops::Range;

use crate::language;

/// Documents larger than this are not checked (the check reruns after edits).
pub const MAX_BYTES: usize = 512 * 1024;

/// Whether a language is prose throughout.
pub fn is_prose_language(id: &str) -> bool {
    matches!(id, "" | "md" | "tex" | "txt")
}

/// The byte ranges of `text` to spell-check for a document in `language_id`.
pub fn prose_ranges(text: &str, language_id: &str) -> Vec<Range<usize>> {
    if is_prose_language(language_id) {
        // one range: the whole text
        let whole = 0..text.len();
        return if whole.is_empty() { Vec::new() } else { vec![whole] };
    }
    let lang = language::by_id(language_id);
    let line_comment = lang.map_or("", |l| l.line_comment).trim_end();
    let (block_open, block_close) = match lang.map(|l| l.block_comment) {
        Some((o, c)) if !o.is_empty() => (o, c),
        // the C family's block comment, unless the language says otherwise
        _ if line_comment == "//" => ("/*", "*/"),
        _ => ("", ""),
    };
    let quotes: &[u8] = match language_id {
        "py" | "js" | "ts" | "php" | "rb" | "sh" | "ps1" | "lua" | "sql" | "yaml" | "toml" | "pl" | "r" => b"\"'`",
        // where a single quote is a character literal or an apostrophe-like token, only double quotes
        _ => b"\"",
    };
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let rest = &text[i..];
        if !line_comment.is_empty() && rest.starts_with(line_comment) {
            let start = i + line_comment.len();
            let end = rest.find('\n').map_or(text.len(), |n| i + n);
            out.push(start..end);
            i = end;
        } else if !block_open.is_empty() && rest.starts_with(block_open) {
            let start = i + block_open.len();
            let end = text[start..].find(block_close).map_or(text.len(), |n| start + n);
            out.push(start..end);
            i = (end + block_close.len()).min(text.len());
        } else if quotes.contains(&b[i]) {
            let q = b[i];
            let start = i + 1;
            let mut j = start;
            while j < b.len() && b[j] != q && b[j] != b'\n' {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            let end = j.min(b.len());
            out.push(start..end);
            i = (end + 1).min(b.len());
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    out.retain(|r| r.end > r.start);
    out
}

/// A flagged word that is better left alone: it has digits or underscores, is an abbreviation in
/// capitals, is camelCase, or is part of a URL, an e-mail address or a path.
pub fn ignorable(text: &str, range: &Range<usize>) -> bool {
    let word = &text[range.clone()];
    if word.chars().any(|c| c.is_ascii_digit() || c == '_') {
        return true;
    }
    let letters: Vec<char> = word.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() > 1 && letters.iter().all(|c| c.is_uppercase()) {
        return true;
    }
    if letters.iter().skip(1).any(|c| c.is_uppercase()) && letters.first().is_some_and(|c| c.is_lowercase()) {
        return true;
    }
    // the run of non-space characters around the word
    let start = text[..range.start].rfind(char::is_whitespace).map_or(0, |i| i + 1);
    let end = text[range.end..].find(char::is_whitespace).map_or(text.len(), |i| range.end + i);
    let token = &text[start..end];
    token.contains("://") || token.contains('@') || token.contains('/') || token.contains('\\') || token.starts_with("www.")
}

/// Characters that end a word as you type (auto-correction then looks at the word before them).
pub fn ends_word(c: char) -> bool {
    c.is_whitespace() || matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '"' | '\u{201D}')
}

/// The word that ends right before `at` (letters and apostrophes inside a word), if any.
pub fn word_before(text: &str, at: usize) -> Option<Range<usize>> {
    let at = at.min(text.len());
    let is_word = |c: char| c.is_alphabetic() || c == '\'' || c == '\u{2019}';
    let start = text[..at].char_indices().rev().take_while(|(_, c)| is_word(*c)).last().map(|(i, _)| i)?;
    // (an apostrophe at either end is a quote, not part of the word)
    let word = text[start..at].trim_matches(['\'', '\u{2019}']);
    if word.is_empty() {
        return None;
    }
    let lead = text[start..at].len() - text[start..at].trim_start_matches(['\'', '\u{2019}']).len();
    Some(start + lead..start + lead + word.len())
}

/// Whether `at` lies in the prose of a document (for auto-correction while typing). Only the
/// current line is looked at in code, which is enough for comments and strings typed now.
pub fn is_prose_at(text: &str, language_id: &str, at: usize) -> bool {
    if is_prose_language(language_id) {
        return true;
    }
    let line_start = text[..at.min(text.len())].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[at.min(text.len())..].find('\n').map_or(text.len(), |i| at + i);
    prose_ranges(&text[line_start..line_end], language_id).iter().any(|r| r.start + line_start <= at && at <= r.end + line_start)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces<'a>(text: &'a str, lang: &str) -> Vec<&'a str> {
        prose_ranges(text, lang).into_iter().map(|r| &text[r]).collect()
    }

    #[test]
    fn plain_text_is_checked_whole() {
        assert_eq!(pieces("Hello wrold", ""), ["Hello wrold"]);
        assert_eq!(pieces("# Title", "md"), ["# Title"]);
        assert!(pieces("", "").is_empty());
    }

    #[test]
    fn code_is_checked_in_comments_and_strings_only() {
        let rust = "let x = \"helo world\"; // a coment\n/* blok */ let y = 'c';";
        assert_eq!(pieces(rust, "rs"), ["helo world", " a coment", " blok "]);
        let py = "x = 'singel' # note\n";
        assert_eq!(pieces(py, "py"), ["singel", " note"]);
        let esc = r#"s = "a \"quoted\" wrd""#;
        assert_eq!(pieces(esc, "rs"), [r#"a \"quoted\" wrd"#]);
    }

    #[test]
    fn some_words_are_left_alone() {
        let t = "HTTP url2 snake_case camelCase https://exmple.com/x user@exmple.com C:\\fodler fine";
        let find = |w: &str| {
            let s = t.find(w).unwrap();
            s..s + w.len()
        };
        for w in ["HTTP", "url2", "snake_case", "camelCase", "exmple", "fodler"] {
            assert!(ignorable(t, &find(w)), "{w}");
        }
        assert!(!ignorable(t, &find("fine")));
    }

    #[test]
    fn the_word_just_typed() {
        assert_eq!(word_before("the teh ", 7), Some(4..7));
        assert_eq!(word_before("don't ", 5), Some(0..5));
        assert_eq!(word_before("'quoted' ", 8), Some(1..7));
        assert_eq!(word_before("a1 ", 2), None);
        assert_eq!(word_before("zażółć", "zażółć".len()), Some(0.."zażółć".len()));
    }

    #[test]
    fn prose_while_typing() {
        let t = "let a = 1; // teh";
        assert!(is_prose_at(t, "rs", t.len()));
        assert!(!is_prose_at(t, "rs", 4));
        assert!(is_prose_at("anything", "", 3));
    }
}
