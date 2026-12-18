//! The prose of a Markdown document: everything but code and markup. A fenced code block in a
//! known language is checked as code (its comments only), any other code block, a code span, an
//! HTML tag, a link's address and the front matter's keys are not checked.

use std::ops::Range;

use super::{Ranges, code};
use crate::language;

/// The prose of `text`, which starts at byte `base` of the document. `strings`: also the strings
/// of code blocks.
pub(super) fn prose(text: &str, base: usize, strings: bool, out: &mut Ranges) {
    let mut doc = Ranges::default();
    prose_from_start(text, strings, &mut doc);
    for r in doc.0 {
        out.push(base + r.start..base + r.end);
    }
}

fn prose_from_start(text: &str, strings: bool, out: &mut Ranges) {
    let b = text.as_bytes();
    let mut at = 0;
    if let Some((end, toml)) = front_matter(text) {
        code::prose(&text[..end], 0, if toml { "toml" } else { "yaml" }, strings, out);
        at = end;
    }
    let mut prose_from = at;
    let mut blank_before = true;
    // whether an indented line after a blank one is code (not a list's continuation)
    let mut code_may_follow = true;
    while at < b.len() {
        let end = line_end(b, at);
        let line = &text[at..end];
        let quoted = line.trim_start().starts_with('>');
        let t = strip_quotes(line);
        if let Some((fence, n)) = fence_run(t).filter(|&(_, n)| n >= 3)
            && indent(line) <= 3
            && !(fence == b'`' && t[n..].contains('`'))
        {
            inline(text, prose_from..at, out);
            let info = t[n..].trim();
            let body = (end + 1).min(b.len());
            let mut close = body;
            while close < b.len() {
                let t = strip_quotes(&text[close..line_end(b, close)]);
                if fence_run(t).is_some_and(|(c, m)| c == fence && m >= n) && t.trim_start_matches(fence as char).trim().is_empty() {
                    break;
                }
                close = (line_end(b, close) + 1).min(b.len());
            }
            if !quoted && let Some(lang) = fence_language(info) {
                super::prose_at(&text[body..close], body, lang, strings, out);
            }
            at = (line_end(b, close) + 1).min(b.len());
            prose_from = at;
            blank_before = false;
            code_may_follow = true;
            continue;
        }
        let blank = line.trim().is_empty();
        if blank_before && code_may_follow && !blank && !quoted && indent(line) >= 4 {
            // an indented code block: up to the next line that is not indented (blank ones inside)
            inline(text, prose_from..at, out);
            let mut next = (end + 1).min(b.len());
            while next < b.len() {
                let l = &text[next..line_end(b, next)];
                if !l.trim().is_empty() && indent(l) < 4 {
                    break;
                }
                next = (line_end(b, next) + 1).min(b.len());
            }
            at = next;
            prose_from = at;
            blank_before = true;
            continue;
        }
        if !blank {
            code_may_follow = indent(line) == 0 && !is_list_item(t);
        }
        blank_before = blank;
        at = (end + 1).min(b.len());
    }
    inline(text, prose_from..b.len(), out);
}

/// The prose of a run of lines outside code blocks: all but code spans, HTML tags and link
/// addresses.
fn inline(text: &str, span: Range<usize>, out: &mut Ranges) {
    let b = text.as_bytes();
    let end = span.end;
    let mut from = span.start;
    let mut i = span.start;
    while i < end {
        let skip_to = match b[i] {
            b'\\' => {
                i += 1 + text[i + 1..].chars().next().map_or(0, char::len_utf8);
                continue;
            }
            b'`' => {
                let n = b[i..end].iter().take_while(|&&c| c == b'`').count();
                match code_span_end(b, i + n, n, end) {
                    Some(close) => close,
                    None => {
                        i += n;
                        continue;
                    }
                }
            }
            // a comment's words are prose; a tag, an autolink (`<https://…>`) are not
            b'<' if b[i..].starts_with(b"<!--") => {
                i += 4;
                continue;
            }
            b'<' => match paragraph_find(b, i, end, b'>').filter(|&close| is_tag(&b[i + 1..close])) {
                Some(close) => skip_element(text, i, close + 1, end),
                None => {
                    i += 1;
                    continue;
                }
            },
            // a link's or a picture's address: `[text](address "title")`
            b']' if b.get(i + 1) == Some(&b'(') => match closing_paren(b, i + 2, end) {
                Some(close) => {
                    out.push(from..i + 1);
                    from = close + 1;
                    i = close + 1;
                    continue;
                }
                None => {
                    i += 1;
                    continue;
                }
            },
            // a reference definition: `[label]: address "title"`
            b']' if b.get(i + 1) == Some(&b':') && {
                let ls = b[..i].iter().rposition(|&c| c == b'\n').map_or(0, |n| n + 1);
                let lead = text[ls..i].trim_start();
                lead.starts_with('[') && !lead.contains(']')
            } =>
            {
                out.push(from..i + 1);
                from = line_end(b, i).min(end);
                i = from;
                continue;
            }
            _ => {
                i += text[i..].chars().next().map_or(1, char::len_utf8);
                continue;
            }
        };
        out.push(from..i);
        from = skip_to;
        i = skip_to;
    }
    out.push(from..end);
}

/// Whether `<inside>` is a tag or an autolink (`<b>`, `</p>`, `<br/>`, `<a href="…">`,
/// `<https://…>`, `<user@host>`), not a comparison (`a<b and c>d`).
fn is_tag(inside: &[u8]) -> bool {
    match inside.first() {
        Some(b'/' | b'!' | b'?') => true,
        Some(c) if c.is_ascii_alphabetic() => {
            let name = inside.iter().take_while(|c| c.is_ascii_alphanumeric() || **c == b'-').count();
            match inside.get(name) {
                None | Some(b'/' | b':' | b'@' | b'.') => true,
                // attributes
                Some(c) if c.is_ascii_whitespace() => inside.contains(&b'='),
                _ => false,
            }
        }
        _ => false,
    }
}

/// After the tag at `start..after`: the end of what is not checked. `<script>`, `<style>`,
/// `<pre>` and `<code>` are skipped with their content.
fn skip_element(text: &str, start: usize, after: usize, end: usize) -> usize {
    let name: String = text[start + 1..after].chars().take_while(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    if !["script", "style", "pre", "code"].contains(&name.as_str()) || text[start..after].ends_with("/>") {
        return after;
    }
    let lower = text[after..end].to_ascii_lowercase();
    match lower.find(&format!("</{name}")) {
        Some(n) => text[after + n..end].find('>').map_or(end, |m| after + n + m + 1),
        None => after,
    }
}

/// The end of a code span opened by `n` backquotes before `from` (after its closing run), within
/// the paragraph.
fn code_span_end(b: &[u8], from: usize, n: usize, end: usize) -> Option<usize> {
    let mut j = from;
    while j < end {
        if b[j] == b'`' {
            let m = b[j..end].iter().take_while(|&&c| c == b'`').count();
            if m == n {
                return Some(j + m);
            }
            j += m;
        } else if b[j] == b'\n' && blank_line_after(b, j + 1, end) {
            return None;
        } else {
            j += 1;
        }
    }
    None
}

/// The first `c` after `from`, within the paragraph.
fn paragraph_find(b: &[u8], from: usize, end: usize, c: u8) -> Option<usize> {
    let mut j = from;
    while j < end {
        if b[j] == c {
            return Some(j);
        }
        if b[j] == b'\n' && blank_line_after(b, j + 1, end) {
            return None;
        }
        j += 1;
    }
    None
}

fn closing_paren(b: &[u8], from: usize, end: usize) -> Option<usize> {
    let mut depth = 0;
    let mut j = from;
    while j < end {
        match b[j] {
            b'\\' => j += 1,
            b'(' => depth += 1,
            b')' if depth == 0 => return Some(j),
            b')' => depth -= 1,
            b'\n' if blank_line_after(b, j + 1, end) => return None,
            _ => {}
        }
        j += 1;
    }
    None
}

fn blank_line_after(b: &[u8], from: usize, end: usize) -> bool {
    b[from..end].iter().take_while(|&&c| c != b'\n').all(|c| c.is_ascii_whitespace())
}

/// The end of the front matter (`---` … `---` YAML, `+++` … `+++` TOML), and whether it is TOML.
fn front_matter(text: &str) -> Option<(usize, bool)> {
    let first = text.split('\n').next()?.trim_end();
    let toml = match first {
        "---" => false,
        "+++" => true,
        _ => return None,
    };
    let mut at = text.find('\n')? + 1;
    while at < text.len() {
        let end = line_end(text.as_bytes(), at);
        let line = text[at..end].trim_end();
        if line == first || (!toml && line == "...") {
            return Some(((end + 1).min(text.len()), toml));
        }
        at = end + 1;
    }
    None
}

/// The language of a fenced code block from its info string (`rust`, `python title="x"`,
/// `{.js}`), if it is code rustypad knows. Prose (`text`, `markdown`) and output are not checked.
fn fence_language(info: &str) -> Option<&'static str> {
    let word: String =
        info.trim_start_matches(['{', '.']).chars().take_while(|c| c.is_alphanumeric() || matches!(c, '+' | '#' | '-' | '_')).collect();
    let word = match word.to_ascii_lowercase().as_str() {
        "csharp" => "cs".to_string(),
        "golang" => "go".to_string(),
        "objc" | "objectivec" => "m".to_string(),
        "docker" => "dockerfile".to_string(),
        "jsonc" | "json5" => "json".to_string(),
        w => w.to_string(),
    };
    if word.is_empty() {
        return None;
    }
    // (an HTML block's text is prose; Markdown or plain text in a block is an example, not prose)
    let lang = language::by_id(&word)?;
    (lang.id == "html" || !super::is_prose_language(lang.id)).then_some(lang.id)
}

fn line_end(b: &[u8], from: usize) -> usize {
    b[from..].iter().position(|&c| c == b'\n').map_or(b.len(), |n| from + n)
}

fn strip_quotes(line: &str) -> &str {
    let mut t = line.trim_start();
    while let Some(rest) = t.strip_prefix('>') {
        t = rest.trim_start();
    }
    t
}

fn fence_run(t: &str) -> Option<(u8, usize)> {
    let c = *t.as_bytes().first()?;
    (c == b'`' || c == b'~').then(|| (c, t.bytes().take_while(|&b| b == c).count()))
}

fn indent(line: &str) -> usize {
    line.chars().take_while(|c| *c == ' ' || *c == '\t').map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

fn is_list_item(t: &str) -> bool {
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    let rest = &t[digits..];
    let marker = if digits > 0 { rest.starts_with(['.', ')']) } else { rest.starts_with(['-', '*', '+']) };
    marker && rest[1..].chars().next().is_none_or(char::is_whitespace)
}
