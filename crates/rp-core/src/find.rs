//! Find and replace: plain text or a regular expression, with match case and whole word, as in
//! Notepad and VS Code. The find bar shows every match, steps through them and replaces one or
//! all; a regular-expression replacement may use `$1`, `${name}` and `$$`, and `\n`, `\t` and `\\`.

use std::borrow::Cow;
use std::ops::Range;

use regex::{Regex, RegexBuilder};

use crate::text_ops::Edit;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FindOptions {
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// More matches than this are not collected to be shown (the bar then says "1000000+"). Replacing has no limit.
pub const MAX_MATCHES: usize = 1_000_000;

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
        self.matches(text).take(MAX_MATCHES).collect()
    }

    fn matches<'t>(&self, text: &'t str) -> impl Iterator<Item = Range<usize>> + use<'t, '_> {
        let found = self.re.find_iter(text).map(|m| m.range());
        found.filter(|r| !r.is_empty()).filter(move |r| !self.opts.whole_word || is_whole_word(text, r.clone()))
    }

    /// What replaces the match at `range` (with `$1` and the like expanded for a regex).
    pub fn replacement(&self, text: &str, range: Range<usize>, with: &str) -> String {
        if !self.opts.regex {
            return with.to_string();
        }
        let with = &*unescape(with);
        match self.re.captures_at(text, range.start).filter(|c| c.get(0).is_some_and(|m| m.range() == range)) {
            Some(caps) => {
                let mut out = String::new();
                caps.expand(with, &mut out);
                out
            }
            None => with.to_string(),
        }
    }

    /// Replaces every match, in one edit that reaches from the first to the last, with the cursor kept at its
    /// letter.
    pub fn replace_all(&self, text: &str, with: &str, cursor: usize) -> Option<Edit> {
        let mut replacement = String::new();
        let mut range: Option<Range<usize>> = None;
        let mut moved = cursor;
        for r in self.matches(text) {
            let whole = range.get_or_insert(r.start..r.start);
            replacement.push_str(&text[whole.end..r.start]);
            replacement.push_str(&self.replacement(text, r.clone(), with));
            whole.end = r.end;
            if r.end <= cursor {
                moved = whole.start + replacement.len() + (cursor - r.end);
            } else if r.start < cursor {
                moved = whole.start + replacement.len();
            }
        }
        range.map(|range| Edit { range, replacement, selection: moved..moved })
    }
}

/// A line break and a tab written as `\n` and `\t` in what replaces a regular expression's match, as in the
/// expression itself.
fn unescape(with: &str) -> Cow<'_, str> {
    if !with.contains('\\') {
        return with.into();
    }
    let mut out = String::with_capacity(with.len());
    let mut chars = with.chars();
    while let Some(c) = chars.next() {
        match (c, chars.clone().next()) {
            ('\\', Some(next @ ('n' | 't' | '\\'))) => {
                chars.next();
                out.push(match next {
                    'n' => '\n',
                    't' => '\t',
                    c => c,
                });
            }
            _ => out.push(c),
        }
    }
    out.into()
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

/// Which of the matches `range` is.
pub fn index_of(matches: &[Range<usize>], range: &Range<usize>) -> Option<usize> {
    matches.binary_search_by_key(&range.start, |m| m.start).ok().filter(|i| matches[*i] == *range)
}

/// The match to go to from the selection: the first one after it (`forward`) or the last one
/// before it, wrapping around the ends of the document.
pub fn next_index(matches: &[Range<usize>], selection: &Range<usize>, forward: bool) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    if forward {
        // a selection that is itself a match moves past it
        let from = if index_of(matches, selection).is_some() { selection.end } else { selection.start };
        let next = matches.partition_point(|m| m.start < from);
        Some(if next < matches.len() { next } else { 0 })
    } else {
        Some(matches.partition_point(|m| m.end <= selection.start).checked_sub(1).unwrap_or(matches.len() - 1))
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
        let all = |q: &Query, text: &str, with: &str| {
            let e = q.replace_all(text, with, 0).unwrap();
            format!("{}{}{}", &text[..e.range.start], e.replacement, &text[e.range.end..])
        };
        assert_eq!(all(&q, "(a@b, c@d)", "$2 at $1"), "(b at a, d at c)");
        assert_eq!(all(&q, "a@b", r"$1\n\t\\n\d$2"), "a\n\t\\n\\db");
        let plain = Query::new("$1", PLAIN).unwrap().unwrap();
        assert_eq!(all(&plain, "x$1y", r"$$\n"), r"x$$\ny", "plain replacements are literal");
        assert_eq!(plain.replace_all("xy", "a", 0), None);
        let text = "k=v";
        let named = Query::new(r"(?P<k>\w)=(?P<v>\w)", o).unwrap().unwrap();
        assert_eq!(named.replacement(text, 0..3, "${v}=${k}"), "v=k");
    }

    #[test]
    fn replacing_has_no_limit_and_keeps_the_cursor() {
        let q = Query::new("ab", PLAIN).unwrap().unwrap();
        let text = "ab ".repeat(20_000);
        let e = q.replace_all(&text, "xyz", text.len()).unwrap();
        assert_eq!((e.range, e.selection), (0..text.len() - 1, 80_000..80_000));
        assert_eq!(e.replacement.matches("xyz").count(), 20_000);
        // before, at the start of, inside, at the end of and after the second match of "-ab-ab-"
        for (cursor, moved) in [(0, 0), (4, 5), (5, 8), (6, 8), (7, 9)] {
            assert_eq!(q.replace_all("-ab-ab-", "xyz", cursor).unwrap().selection, moved..moved, "{cursor}");
        }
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
