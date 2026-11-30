//! Find and replace: plain text or a regular expression, with match case and whole word, as in
//! Notepad and VS Code. The find bar shows every match, steps through them and replaces one or
//! all; a regular-expression replacement may use `$1`, `${name}` and `$$`.

use std::ops::Range;

use regex::{Regex, RegexBuilder};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FindOptions {
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// More matches than this are not collected (the bar then says "10000+").
pub const MAX_MATCHES: usize = 10_000;

/// A compiled query.
#[derive(Debug, Clone)]
pub struct Query {
    re: Regex,
    opts: FindOptions,
}

impl Query {
    /// `None` for an empty query; an error message for a regular expression that does not compile.
    pub fn new(query: &str, opts: FindOptions) -> Result<Option<Self>, String> {
        if query.is_empty() {
            return Ok(None);
        }
        let pattern = if opts.regex { query.to_string() } else { regex::escape(query) };
        let re = RegexBuilder::new(&pattern)
            .case_insensitive(!opts.match_case)
            .multi_line(true)
            // a backslash-n in a regex means the editor's line break
            .crlf(false)
            .size_limit(1 << 22)
            .build()
            .map_err(|e| match e {
                regex::Error::Syntax(s) => s.lines().last().unwrap_or("invalid regular expression").trim().to_string(),
                other => other.to_string(),
            })?;
        Ok(Some(Self { re, opts }))
    }

    /// Every match in `text`, in order (empty matches and non-word-bounded ones left out).
    pub fn find_all(&self, text: &str) -> Vec<Range<usize>> {
        self.re
            .find_iter(text)
            .filter(|m| !m.range().is_empty())
            .filter(|m| !self.opts.whole_word || is_whole_word(text, m.range()))
            .take(MAX_MATCHES)
            .map(|m| m.range())
            .collect()
    }

    /// What replaces the match at `range` (with `$1` and the like expanded for a regex).
    pub fn replacement(&self, text: &str, range: Range<usize>, with: &str) -> String {
        if !self.opts.regex {
            return with.to_string();
        }
        match self.re.captures_at(text, range.start).filter(|c| c.get(0).is_some_and(|m| m.range() == range)) {
            Some(caps) => {
                let mut out = String::new();
                caps.expand(with, &mut out);
                out
            }
            None => with.to_string(),
        }
    }

    /// The text with every match replaced, and how many were.
    pub fn replace_all(&self, text: &str, with: &str) -> (String, usize) {
        let matches = self.find_all(text);
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for r in &matches {
            out.push_str(&text[last..r.start]);
            out.push_str(&self.replacement(text, r.clone(), with));
            last = r.end;
        }
        out.push_str(&text[last..]);
        (out, matches.len())
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The match is not glued to a word character on either side.
fn is_whole_word(text: &str, r: Range<usize>) -> bool {
    let before = text[..r.start].chars().next_back();
    let after = text[r.end..].chars().next();
    let first = text[r.clone()].chars().next();
    let last = text[r].chars().next_back();
    let ok_start = !(before.is_some_and(is_word_char) && first.is_some_and(is_word_char));
    let ok_end = !(after.is_some_and(is_word_char) && last.is_some_and(is_word_char));
    ok_start && ok_end
}

/// The match to go to from the selection: the first one after it (`forward`) or the last one
/// before it, wrapping around the ends of the document.
pub fn next_index(matches: &[Range<usize>], selection: &Range<usize>, forward: bool) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    if forward {
        // a selection that is itself a match moves past it
        let from = if matches.iter().any(|m| m == selection) { selection.end } else { selection.start };
        Some(matches.iter().position(|m| m.start >= from && m != selection).unwrap_or(0))
    } else {
        Some(matches.iter().rposition(|m| m.end <= selection.start && m != selection).unwrap_or(matches.len() - 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(q: &str, text: &str, opts: FindOptions) -> Vec<&'static str> {
        let text: &'static str = Box::leak(text.to_string().into_boxed_str());
        Query::new(q, opts).unwrap().unwrap().find_all(text).into_iter().map(|r| &text[r]).collect()
    }

    const PLAIN: FindOptions = FindOptions { match_case: false, whole_word: false, regex: false };

    #[test]
    fn plain_text_is_literal_and_case_insensitive_by_default() {
        assert_eq!(all("a.b", "a.b axb A.B", PLAIN), ["a.b", "A.B"]);
        assert_eq!(all("a.b", "a.b A.B", FindOptions { match_case: true, ..PLAIN }), ["a.b"]);
        assert_eq!(all("żółw", "Żółw żółw", PLAIN), ["Żółw", "żółw"]);
    }

    #[test]
    fn whole_words_only() {
        let o = FindOptions { whole_word: true, ..PLAIN };
        assert_eq!(all("cat", "cat concat cats cat_ cat.", o), ["cat", "cat"]);
        // a query that starts or ends with punctuation still matches next to words
        assert_eq!(all("->x", "a->x b->xy", o), ["->x"]);
        assert_eq!(all("zaż", "zażółć zaż", o), ["zaż"]);
    }

    #[test]
    fn regular_expressions() {
        let o = FindOptions { regex: true, ..PLAIN };
        assert_eq!(all(r"\d+", "a1 b22 c", o), ["1", "22"]);
        assert_eq!(all(r"^fn \w+", "fn a()\n  fn b()\nfn c()", o), ["fn a", "fn c"]);
        assert_eq!(all(r"x*", "abc", o), Vec::<&str>::new(), "empty matches are left out");
        assert!(Query::new("(", o).is_err());
        assert!(Query::new("", o).unwrap().is_none());
    }

    #[test]
    fn replacing_expands_groups() {
        let o = FindOptions { regex: true, ..PLAIN };
        let q = Query::new(r"(\w+)@(\w+)", o).unwrap().unwrap();
        assert_eq!(q.replace_all("a@b, c@d", "$2 at $1"), ("b at a, d at c".to_string(), 2));
        let plain = Query::new("$1", PLAIN).unwrap().unwrap();
        assert_eq!(plain.replace_all("x$1y", "$$"), ("x$$y".to_string(), 1), "plain replacements are literal");
        let text = "k=v";
        let named = Query::new(r"(?P<k>\w)=(?P<v>\w)", o).unwrap().unwrap();
        assert_eq!(named.replacement(text, 0..3, "${v}=${k}"), "v=k");
    }

    #[test]
    fn stepping_wraps_around() {
        let m = vec![2..4, 10..12, 20..22];
        assert_eq!(next_index(&m, &(0..0), true), Some(0));
        assert_eq!(next_index(&m, &(2..4), true), Some(1), "the selected match moves on");
        assert_eq!(next_index(&m, &(25..25), true), Some(0), "wraps to the first");
        assert_eq!(next_index(&m, &(10..12), false), Some(0));
        assert_eq!(next_index(&m, &(0..0), false), Some(2), "wraps to the last");
        assert_eq!(next_index(&[], &(0..0), true), None);
    }
}
