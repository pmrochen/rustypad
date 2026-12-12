//! Line operations of the Edit menu (duplicate, delete, move, comment, case, sort, trim, join).
//!
//! Each takes the whole text and the selection (byte offsets) and returns one [`Edit`]: the range
//! to replace, its replacement and the selection afterwards. The editor applies it as a single
//! undo step. Operations work on whole lines: the lines the selection touches (a selection that
//! ends at the very start of a line does not include that line, as in VS Code).

use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub replacement: String,
    pub selection: Range<usize>,
}

/// Byte range of the lines the selection touches, without the final line break.
pub fn line_span(text: &str, sel: &Range<usize>) -> Range<usize> {
    let start = text[..sel.start.min(text.len())].rfind('\n').map_or(0, |i| i + 1);
    let mut end_at = sel.end.min(text.len());
    if end_at > sel.start && end_at > 0 && text.as_bytes()[end_at - 1] == b'\n' {
        end_at -= 1;
    }
    let end = text[end_at..].find('\n').map_or(text.len(), |i| end_at + i);
    start..end.max(start)
}

pub fn duplicate_lines(text: &str, sel: Range<usize>) -> Edit {
    let span = line_span(text, &sel);
    let block = &text[span.clone()];
    let shift = block.len() + 1;
    Edit { range: span.end..span.end, replacement: format!("\n{block}"), selection: sel.start + shift..sel.end + shift }
}

pub fn delete_lines(text: &str, sel: Range<usize>) -> Edit {
    let span = line_span(text, &sel);
    // take the line break after the block, or the one before it on the last line
    let range = if span.end < text.len() {
        span.start..span.end + 1
    } else if span.start > 0 {
        span.start - 1..span.end
    } else {
        span.clone()
    };
    let caret = range.start.min(text.len() - (range.end - range.start));
    let after = &text[..range.start];
    let caret = if span.end >= text.len() && span.start > 0 { after.rfind('\n').map_or(0, |i| i + 1) } else { caret };
    Edit { range, replacement: String::new(), selection: caret..caret }
}

/// Moves the selected lines one line up (`up`) or down; `None` at the top / bottom.
pub fn move_lines(text: &str, sel: Range<usize>, up: bool) -> Option<Edit> {
    let span = line_span(text, &sel);
    let block = &text[span.clone()];
    if up {
        if span.start == 0 {
            return None;
        }
        let prev_start = text[..span.start - 1].rfind('\n').map_or(0, |i| i + 1);
        let prev = &text[prev_start..span.start - 1];
        let shift = prev.len() + 1;
        Some(Edit { range: prev_start..span.end, replacement: format!("{block}\n{prev}"), selection: sel.start - shift..sel.end - shift })
    } else {
        if span.end >= text.len() {
            return None;
        }
        let next_end = text[span.end + 1..].find('\n').map_or(text.len(), |i| span.end + 1 + i);
        let next = &text[span.end + 1..next_end];
        let shift = next.len() + 1;
        Some(Edit { range: span.start..next_end, replacement: format!("{next}\n{block}"), selection: sel.start + shift..sel.end + shift })
    }
}

/// Comments the selected lines out with `prefix` ("//", "#"), or back in when all of them
/// already are. Blank lines are left alone. With no line comment the block delimiters wrap
/// the lines.
pub fn toggle_comment(text: &str, sel: Range<usize>, prefix: &str, block: (&str, &str)) -> Option<Edit> {
    let span = line_span(text, &sel);
    let lines: Vec<&str> = text[span.clone()].split('\n').collect();
    if prefix.is_empty() {
        let (open, close) = block;
        if open.is_empty() {
            return None;
        }
        let body = &text[span.clone()];
        let trimmed = body.trim();
        let replacement = if trimmed.starts_with(open) && trimmed.ends_with(close) && trimmed.len() >= open.len() + close.len() {
            let lead = &body[..body.len() - body.trim_start().len()];
            let inner = trimmed[open.len()..trimmed.len() - close.len()].trim_matches(' ');
            format!("{lead}{inner}")
        } else {
            let lead = &body[..body.len() - body.trim_start().len()];
            format!("{lead}{open} {} {close}", body.trim_start())
        };
        let end = span.start + replacement.len();
        return Some(Edit { range: span.clone(), replacement, selection: span.start..end });
    }
    let content: Vec<&&str> = lines.iter().filter(|l| !l.trim().is_empty()).collect();
    if content.is_empty() {
        return None;
    }
    let all_commented = content.iter().all(|l| l.trim_start().starts_with(prefix));
    let indent = content.iter().map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
    let out: Vec<String> = lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                l.to_string()
            } else if all_commented {
                let lead = l.len() - l.trim_start().len();
                let rest = &l[lead + prefix.len()..];
                format!("{}{}", &l[..lead], rest.strip_prefix(' ').unwrap_or(rest))
            } else {
                format!("{}{prefix} {}", &l[..indent], &l[indent..])
            }
        })
        .collect();
    let replacement = out.join("\n");
    let delta = replacement.len() as isize - (span.end - span.start) as isize;
    let first_delta: isize = if all_commented {
        let l = lines[0];
        if l.trim().is_empty() { 0 } else { -((prefix.len() + l.trim_start()[prefix.len()..].starts_with(' ') as usize) as isize) }
    } else if lines[0].trim().is_empty() {
        0
    } else {
        (prefix.len() + 1) as isize
    };
    let start = if sel.start == sel.end && sel.start == span.start {
        sel.start
    } else {
        (sel.start as isize + first_delta).max(span.start as isize) as usize
    };
    let end = if sel.start == sel.end {
        start.max((sel.end as isize + first_delta).max(span.start as isize) as usize)
    } else {
        (sel.end as isize + delta) as usize
    };
    Some(Edit { range: span, replacement, selection: start..end.max(start) })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    Upper,
    Lower,
    Title,
}

/// Changes the case of the selection (of the word under the caret when nothing is selected).
pub fn change_case(text: &str, sel: Range<usize>, case: Case) -> Edit {
    let range = if sel.is_empty() { word_at(text, sel.start) } else { sel.clone() };
    let s = &text[range.clone()];
    let replacement = match case {
        Case::Upper => s.to_uppercase(),
        Case::Lower => s.to_lowercase(),
        Case::Title => {
            let mut out = String::with_capacity(s.len());
            let mut start = true;
            for c in s.chars() {
                if c.is_alphanumeric() {
                    if start {
                        out.extend(c.to_uppercase());
                    } else {
                        out.extend(c.to_lowercase());
                    }
                    start = false;
                } else {
                    out.push(c);
                    start = true;
                }
            }
            out
        }
    };
    let selection = if sel.is_empty() { sel } else { range.start..range.start + replacement.len() };
    Edit { range, replacement, selection }
}

/// The word around `at` (letters, digits, `_`).
pub fn word_at(text: &str, at: usize) -> Range<usize> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let at = at.min(text.len());
    let start = text[..at].char_indices().rev().take_while(|(_, c)| is_word(*c)).last().map_or(at, |(i, _)| i);
    let end = text[at..].char_indices().find(|(_, c)| !is_word(*c)).map_or(text.len(), |(i, _)| at + i);
    start..end
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Ascending,
    Descending,
    /// Removes repeated lines, keeping the first.
    Unique,
    Reverse,
}

/// Sorts the selected lines (all lines when the selection is within one line).
pub fn sort_lines(text: &str, sel: Range<usize>, how: Sort) -> Edit {
    let mut span = line_span(text, &sel);
    if !text[span.clone()].contains('\n') {
        span = 0..text.len();
        if text.ends_with('\n') {
            span.end -= 1;
        }
    }
    let mut lines: Vec<&str> = text[span.clone()].split('\n').collect();
    match how {
        Sort::Ascending => lines.sort_by(|a, b| natural_cmp(a, b)),
        Sort::Descending => lines.sort_by(|a, b| natural_cmp(b, a)),
        Sort::Reverse => lines.reverse(),
        Sort::Unique => {
            let mut seen = std::collections::HashSet::new();
            lines.retain(|l| seen.insert(*l));
        }
    }
    let replacement = lines.join("\n");
    let end = span.start + replacement.len();
    Edit { range: span.clone(), replacement, selection: span.start..end }
}

/// Case-insensitive comparison that orders "file2" before "file10".
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut n = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        n.push(c);
                        it.next();
                    }
                    n
                };
                let (na, nb) = (take(&mut ai), take(&mut bi));
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x.to_lowercase().cmp(y.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                ai.next();
                bi.next();
            }
        }
    }
}

/// Removes spaces and tabs at the ends of all lines. `None` when there are none.
pub fn trim_trailing_whitespace(text: &str) -> Option<String> {
    let out: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches([' ', '\t'])).collect();
    let joined = out.join("\n");
    (joined != text).then_some(joined)
}

/// Whether any line ends in spaces or tabs (what [`trim_trailing_whitespace`] removes), read in
/// pieces (a rope's chunks) so that the text is not copied to find out.
pub fn has_trailing_whitespace<'a>(chunks: impl IntoIterator<Item = &'a str>) -> bool {
    let mut blank_before = false;
    for chunk in chunks {
        for b in chunk.bytes() {
            match b {
                b'\n' if blank_before => return true,
                b' ' | b'\t' => {
                    blank_before = true;
                    continue;
                }
                _ => {}
            }
            blank_before = false;
        }
    }
    blank_before
}

/// Joins the selected lines (the line and the next one when nothing spans lines) with one space.
pub fn join_lines(text: &str, sel: Range<usize>) -> Option<Edit> {
    let mut span = line_span(text, &sel);
    if !text[span.clone()].contains('\n') {
        if span.end >= text.len() {
            return None;
        }
        span.end = text[span.end + 1..].find('\n').map_or(text.len(), |i| span.end + 1 + i);
    }
    let parts: Vec<&str> = text[span.clone()].split('\n').collect();
    let mut out = parts[0].trim_end().to_string();
    for p in &parts[1..] {
        let p = p.trim();
        if !p.is_empty() {
            out.push(' ');
            out.push_str(p);
        }
    }
    let caret = span.start + parts[0].trim_end().len();
    Some(Edit { range: span, replacement: out, selection: caret..caret })
}

/// Line and column (both 1-based, column in characters) of a byte offset.
pub fn line_col(text: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(text.len());
    let before = &text[..offset];
    let line = before.matches('\n').count() + 1;
    let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
    (line, col)
}

/// Byte offset of a 1-based line and column (clamped to the text).
pub fn offset_of(text: &str, line: usize, col: usize) -> usize {
    let mut start = 0;
    for _ in 1..line.max(1) {
        match text[start..].find('\n') {
            Some(i) => start += i + 1,
            None => return text.len(),
        }
    }
    let line_end = text[start..].find('\n').map_or(text.len(), |i| start + i);
    text[start..line_end].char_indices().nth(col.saturating_sub(1)).map_or(line_end, |(i, _)| start + i)
}

/// Words, characters and lines, for the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    pub chars: usize,
    pub words: usize,
    pub lines: usize,
}

pub fn counts(text: &str) -> Counts {
    Counts { chars: text.chars().count(), words: text.split_whitespace().count(), lines: text.matches('\n').count() + 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailing_whitespace_is_found_across_pieces() {
        assert!(!has_trailing_whitespace(["a\nb", "\nc"]));
        assert!(has_trailing_whitespace(["a ", "\nb"]));
        assert!(has_trailing_whitespace(["a\nb\t"]));
        assert!(!has_trailing_whitespace([" a\n\tb"]));
        for text in ["x \ny", "x\ny", "\t\n", "a  b\nc"] {
            assert_eq!(has_trailing_whitespace([text]), trim_trailing_whitespace(text).is_some(), "{text:?}");
        }
    }

    fn apply(text: &str, e: &Edit) -> String {
        let mut s = text.to_string();
        s.replace_range(e.range.clone(), &e.replacement);
        s
    }

    #[test]
    fn spans() {
        let t = "one\ntwo\nthree";
        assert_eq!(&t[line_span(t, &(5..5))], "two");
        assert_eq!(&t[line_span(t, &(1..6))], "one\ntwo");
        assert_eq!(&t[line_span(t, &(0..4))], "one", "ending at a line start excludes that line");
    }

    #[test]
    fn duplicate_and_delete() {
        let t = "a\nb\nc";
        let e = duplicate_lines(t, 2..2);
        assert_eq!(apply(t, &e), "a\nb\nb\nc");
        assert_eq!(e.selection, 4..4);
        let e = delete_lines(t, 2..2);
        assert_eq!(apply(t, &e), "a\nc");
        let e = delete_lines(t, 4..4);
        assert_eq!(apply(t, &e), "a\nb");
        assert_eq!(apply("x", &delete_lines("x", 0..0)), "");
    }

    #[test]
    fn move_up_and_down() {
        let t = "a\nb\nc";
        let e = move_lines(t, 2..3, true).unwrap();
        assert_eq!((apply(t, &e).as_str(), e.selection), ("b\na\nc", 0..1));
        let e = move_lines(t, 2..3, false).unwrap();
        assert_eq!((apply(t, &e).as_str(), e.selection), ("a\nc\nb", 4..5));
        assert!(move_lines(t, 0..0, true).is_none());
        assert!(move_lines(t, 4..4, false).is_none());
    }

    #[test]
    fn comments_toggle() {
        let t = "fn x() {\n    a();\n\n    b();\n}";
        let e = toggle_comment(t, 9..25, "//", ("", "")).unwrap();
        let once = apply(t, &e);
        assert_eq!(once, "fn x() {\n    // a();\n\n    // b();\n}");
        let e = toggle_comment(&once, 9..30, "//", ("", "")).unwrap();
        assert_eq!(apply(&once, &e), t);
        let e = toggle_comment("<b>", 0..0, "", ("<!--", "-->")).unwrap();
        assert_eq!(apply("<b>", &e), "<!-- <b> -->");
        let back = toggle_comment("<!-- <b> -->", 0..0, "", ("<!--", "-->")).unwrap();
        assert_eq!(apply("<!-- <b> -->", &back), "<b>");
    }

    #[test]
    fn case_changes() {
        assert_eq!(change_case("hello world", 0..5, Case::Upper).replacement, "HELLO");
        assert_eq!(change_case("hello world", 7..7, Case::Upper).replacement, "WORLD");
        let t = "ZAŻÓŁĆ gęślą";
        assert_eq!(change_case(t, 0..t.len(), Case::Title).replacement, "Zażółć Gęślą");
    }

    #[test]
    fn sorting() {
        let t = "b10\nb2\na\nb2";
        assert_eq!(apply(t, &sort_lines(t, 0..0, Sort::Ascending)), "a\nb2\nb2\nb10");
        assert_eq!(apply(t, &sort_lines(t, 0..0, Sort::Unique)), "b10\nb2\na");
        assert_eq!(apply(t, &sort_lines(t, 0..0, Sort::Reverse)), "b2\na\nb2\nb10");
    }

    #[test]
    fn trimming_and_joining() {
        assert_eq!(trim_trailing_whitespace("a \t\nb  \nc").as_deref(), Some("a\nb\nc"));
        assert_eq!(trim_trailing_whitespace("a\nb"), None);
        let t = "one  \n   two\nthree";
        let e = join_lines(t, 0..0).unwrap();
        assert_eq!(apply(t, &e), "one two\nthree");
    }

    #[test]
    fn positions() {
        let t = "ab\nżółw\n";
        assert_eq!(line_col(t, 0), (1, 1));
        assert_eq!(line_col(t, 5), (2, 2));
        assert_eq!(offset_of(t, 2, 2), 5);
        assert_eq!(offset_of(t, 9, 1), t.len());
        assert_eq!(counts("a b\nc").words, 3);
    }
}
