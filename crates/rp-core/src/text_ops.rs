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
        Some(Edit {
            range: span.start..next_end,
            replacement: format!("{next}\n{block}"),
            selection: sel.start + shift..(sel.end + shift).min(text.len()),
        })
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
    // (in characters: indents can be of different ones, and a place in bytes can be inside one of them)
    let indent = content.iter().map(|l| l.chars().take_while(|c| c.is_whitespace()).count()).min().unwrap_or(0);
    // what changes in a line: where, how many bytes go, how many come
    let change = |l: &str| -> (usize, usize, usize) {
        if l.trim().is_empty() {
            (0, 0, 0)
        } else if all_commented {
            let lead = l.len() - l.trim_start().len();
            (lead, prefix.len() + l[lead + prefix.len()..].starts_with(' ') as usize, 0)
        } else {
            (l.char_indices().nth(indent).map_or(l.len(), |(i, _)| i), 0, prefix.len() + 1)
        }
    };
    let out: Vec<String> = lines
        .iter()
        .map(|l| {
            let (at, gone, come) = change(l);
            if come > 0 { format!("{}{prefix} {}", &l[..at], &l[at..]) } else { format!("{}{}", &l[..at], &l[at + gone..]) }
        })
        .collect();
    let replacement = out.join("\n");
    // where a place of the old text is in the new one
    let moved = |pos: usize| {
        let (mut old, mut new) = (span.start, span.start);
        for l in &lines {
            let (at, gone, come) = change(l);
            if pos <= old + l.len() {
                let col = pos - old;
                // (the line's start stays one, so that a selection of whole lines still is)
                let col = if col < at || col == 0 { col } else { at + come + col.saturating_sub(at + gone) };
                return new + col;
            }
            old += l.len() + 1;
            new += l.len() + 1 + come - gone;
        }
        // (the start of the line after the block)
        new
    };
    let (start, end) = (moved(sel.start), moved(sel.end));
    Some(Edit { range: span.clone(), replacement, selection: start..end.max(start) })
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
                // (an apostrophe within a word does not begin another: "don't", "l'été"; nor does a mark over a letter)
                if !start && matches!(c, '\'' | '’' | 'ʼ' | '\u{300}'..='\u{36f}') {
                    out.push(c);
                } else if c.is_alphanumeric() {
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

/// Compares as people order names: "file2" comes before "file10", and capitals count as small letters. Texts that
/// differ only in capitals or in zeros before a number are in the order of their characters, never equal.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    natural_parts(a).cmp(natural_parts(b)).then_with(|| a.cmp(b))
}

/// A part of a text as `natural_cmp` compares it. Numbers come before letters, as digits do. A number has its
/// length first: without zeros before them the longer of two is the larger, however many digits they have.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum NaturalPart<'a> {
    Sign(char),
    Number(usize, &'a str),
    /// In small letters, of which one capital can give up to three.
    Letter([char; 3]),
}

fn natural_parts(text: &str) -> impl Iterator<Item = NaturalPart<'_>> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let first = rest.chars().next()?;
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let (part, after) = rest.split_at(digits.max(first.len_utf8()));
        rest = after;
        Some(match first {
            '0'..='9' => {
                let number = part.trim_start_matches('0');
                NaturalPart::Number(number.len(), number)
            }
            // (signs that ASCII has before the digits: a space, a full stop, a hyphen)
            ..'0' => NaturalPart::Sign(first),
            _ => {
                let mut small = first.to_lowercase();
                NaturalPart::Letter(std::array::from_fn(|_| small.next().unwrap_or('\0')))
            }
        })
    })
}

/// Removes spaces and tabs at the ends of all lines. `None` when there are none.
pub fn trim_trailing_whitespace(text: &str) -> Option<String> {
    let out: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches([' ', '\t'])).collect();
    let joined = out.join("\n");
    (joined != text).then_some(joined)
}

/// What a save changes in the text by the settings: no spaces at the ends of lines (`trim`), a line break at the
/// end (`final_newline`). The selection stays at the same letters. `typing`: the save comes while somebody types,
/// so the line of the cursor keeps its spaces.
pub fn tidy_for_save(text: &str, sel: Range<usize>, trim: bool, final_newline: bool, typing: bool) -> Option<Edit> {
    let sel = sel.start.min(text.len())..sel.end.min(text.len());
    let mut cuts: Vec<Range<usize>> = Vec::new();
    let mut at = 0;
    for line in text.split('\n').take_while(|_| trim) {
        let end = at + line.len();
        let kept = at + line.trim_end_matches([' ', '\t']).len();
        if kept < end && !(typing && (at..=end).contains(&sel.end)) {
            cuts.push(kept..end);
        }
        at = end + 1;
    }
    let newline = final_newline && !text.is_empty() && !text.ends_with('\n');
    if cuts.is_empty() && !newline {
        return None;
    }
    let start = cuts.first().map_or(text.len(), |c| c.start);
    let end = if newline { text.len() } else { cuts.last().map_or(text.len(), |c| c.end) };
    let mut replacement = String::with_capacity(end - start + 1);
    let mut from = start;
    for cut in &cuts {
        replacement.push_str(&text[from..cut.start]);
        from = cut.end;
    }
    replacement.push_str(&text[from..end]);
    if newline {
        replacement.push('\n');
    }
    let moved = |pos: usize| pos - cuts.iter().map(|c| pos.clamp(c.start, c.end) - c.start).sum::<usize>();
    Some(Edit { range: start..end, replacement, selection: moved(sel.start)..moved(sel.end) })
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
    fn comments_go_between_characters() {
        // a no-break space, an ideographic one and an ordinary one: 2, 3 and 1 bytes
        let t = "\u{a0}a\n\u{3000}\u{3000}b\n c";
        let e = toggle_comment(t, 0..t.len(), "//", ("", "")).unwrap();
        let once = apply(t, &e);
        assert_eq!(once, "\u{a0}// a\n\u{3000}// \u{3000}b\n // c");
        assert_eq!(e.selection, 0..once.len());
        let back = toggle_comment(&once, e.selection, "//", ("", "")).unwrap();
        assert_eq!(apply(&once, &back), t);
    }

    /// Every text of a few characters that break easily, with every selection: no command may cut inside a
    /// character, and the selection it leaves must be one in the new text.
    #[test]
    fn no_command_cuts_a_character() {
        let pieces = ["\n", " ", "\u{a0}", "\u{3000}", "ż", "//", "// "];
        let mut texts = vec![String::new()];
        for from in [0, 1, 8] {
            let longer: Vec<String> = texts[from..].iter().flat_map(|t| pieces.iter().map(move |p| format!("{t}{p}"))).collect();
            texts.extend(longer);
        }
        for t in &texts {
            let places: Vec<usize> = (0..=t.len()).filter(|i| t.is_char_boundary(*i)).collect();
            for (n, &a) in places.iter().enumerate() {
                for &b in &places[n..] {
                    let mut edits = vec![duplicate_lines(t, a..b), delete_lines(t, a..b)];
                    edits.extend([true, false].into_iter().filter_map(|up| move_lines(t, a..b, up)));
                    edits.extend([("//", ("", "")), ("", ("/*", "*/"))].into_iter().filter_map(|(p, d)| toggle_comment(t, a..b, p, d)));
                    edits.extend([Case::Upper, Case::Title].map(|c| change_case(t, a..b, c)));
                    edits.extend([Sort::Ascending, Sort::Unique].map(|s| sort_lines(t, a..b, s)));
                    edits.extend(join_lines(t, a..b));
                    for (i, e) in edits.iter().enumerate() {
                        let new = apply(t, e);
                        let sel = &e.selection;
                        assert!(new.get(sel.clone()).is_some(), "{t:?} {a}..{b} #{i}: {sel:?} in {new:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn case_changes() {
        assert_eq!(change_case("hello world", 0..5, Case::Upper).replacement, "HELLO");
        assert_eq!(change_case("hello world", 7..7, Case::Upper).replacement, "WORLD");
        let t = "ZAŻÓŁĆ gęślą";
        assert_eq!(change_case(t, 0..t.len(), Case::Title).replacement, "Zażółć Gęślą");
        let title = |t: &str| change_case(t, 0..t.len(), Case::Title).replacement;
        assert_eq!(title("DON'T stop l’ÉTÉ"), "Don't Stop L’été");
        assert_eq!(title("the 'quoted' dogs' bones rock-n-roll"), "The 'Quoted' Dogs' Bones Rock-N-Roll");
        assert_eq!(title("e\u{301}te\u{301}"), "E\u{301}te\u{301}");
    }

    #[test]
    fn sorting() {
        let t = "b10\nb2\na\nb2";
        assert_eq!(apply(t, &sort_lines(t, 0..0, Sort::Ascending)), "a\nb2\nb2\nb10");
        assert_eq!(apply(t, &sort_lines(t, 0..0, Sort::Unique)), "b10\nb2\na");
        assert_eq!(apply(t, &sort_lines(t, 0..0, Sort::Reverse)), "b2\na\nb2\nb10");
    }

    #[test]
    fn a_save_keeps_the_cursor_at_its_letter() {
        let text = "ab  \ncd\t\n  \nef gh  ";
        let tidy = |at: usize, typing| {
            let e = tidy_for_save(text, at..at, true, true, typing).unwrap();
            (format!("{}{}{}", &text[..e.range.start], e.replacement, &text[e.range.end..]), e.selection.start)
        };
        assert_eq!(tidy(14, false), ("ab\ncd\n\nef gh\n".into(), 9));
        // at the end of a line that is cut, and in the middle of what is cut
        assert_eq!(tidy(text.len(), false).1, 12);
        assert_eq!(tidy(3, false).1, 2);
        // while typing, the word after the space is still to come
        assert_eq!(tidy(text.len(), true), ("ab\ncd\n\nef gh  \n".into(), 14));
        assert_eq!(tidy(7, true), ("ab\ncd\t\n\nef gh\n".into(), 5));
        assert_eq!(tidy_for_save("a\nb\n", 0..0, true, true, false), None);
        assert_eq!(tidy_for_save("a ", 0..0, false, false, false), None);
        assert_eq!(tidy_for_save("", 0..0, true, true, false), None);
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
