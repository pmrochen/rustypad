//! The prose of an HTML page: the text between its tags, its comments, and the attributes that
//! hold text for people (`alt`, `title`, `placeholder`, `aria-label`…). Not checked: the tags and
//! their other attributes, character references (`&nbsp;`), template expressions (`{{ name }}`,
//! `{% tag %}`), and code: `<pre>`, `<code>`, `<kbd>` and `<samp>` are skipped, a `<script>` and a
//! `<style>` are checked as JavaScript and CSS (their comments).

use super::{Ranges, code};

/// Attributes whose values are text read by people.
const TEXT_ATTRIBUTES: &[&str] =
    &["alt", "title", "placeholder", "label", "aria-label", "aria-description", "aria-placeholder", "aria-roledescription"];

/// Elements whose content is code, not checked.
const CODE: &[&str] = &["pre", "code", "kbd", "samp"];

/// The prose of `text`, which starts at byte `base` of the document (an HTML code block in
/// Markdown). `strings`: also the strings of scripts.
pub(super) fn prose(text: &str, base: usize, strings: bool, out: &mut Ranges) {
    let b = text.as_bytes();
    let mut from = 0;
    let mut i = 0;
    while i < b.len() {
        let rest = &b[i..];
        if rest.starts_with(b"<!--") {
            // a comment's words are prose; its markers are not
            let close = find(b, i + 4, b"-->");
            out.push(base + from..base + i);
            out.push(base + i + 4..base + close);
            from = (close + 3).min(b.len());
            i = from;
        } else if rest.starts_with(b"<!") || rest.starts_with(b"<?") {
            // a declaration (`<!DOCTYPE html>`), a processing instruction
            out.push(base + from..base + i);
            from = (find(b, i, b">") + 1).min(b.len());
            i = from;
        } else if b[i] == b'<' && b.get(i + 1).is_some_and(|c| c.is_ascii_alphabetic() || *c == b'/') {
            out.push(base + from..base + i);
            let (name, closing, after) = tag(text, i, base, out);
            from = after;
            i = after;
            if closing || text[..after].ends_with("/>") {
                continue;
            }
            let content_end = |name: &str| find_ignoring_case(text, after, &format!("</{name}"));
            match name.as_str() {
                "script" | "style" => {
                    let end = content_end(&name);
                    let lang = if name == "script" { "js" } else { "css" };
                    code::prose(&text[after..end], base + after, lang, strings, out);
                    from = end;
                    i = end;
                }
                n if CODE.contains(&n) => {
                    from = content_end(n);
                    i = from;
                }
                _ => {}
            }
        } else if b[i] == b'&'
            && let Some(len) = reference(&b[i..])
        {
            out.push(base + from..base + i);
            from = i + len;
            i = from;
        } else if rest.starts_with(b"{{") || rest.starts_with(b"{%") {
            let close = find(b, i + 2, if rest[1] == b'{' { b"}}" } else { b"%}" });
            out.push(base + from..base + i);
            from = (close + 2).min(b.len());
            i = from;
        } else {
            i += text[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out.push(base + from..base + b.len());
}

/// Reads the tag at `start` (a `<`): its name in lower case, whether it closes an element, and
/// where it ends (after its `>`). The values of its text attributes go to `out`.
fn tag(text: &str, start: usize, base: usize, out: &mut Ranges) -> (String, bool, usize) {
    let b = text.as_bytes();
    let closing = b.get(start + 1) == Some(&b'/');
    let mut j = start + 1 + closing as usize;
    let name_len = b[j..].iter().take_while(|c| !c.is_ascii_whitespace() && !matches!(c, b'>' | b'/')).count();
    let name = text[j..j + name_len].to_ascii_lowercase();
    j += name_len;
    loop {
        j += b[j..].iter().take_while(|c| c.is_ascii_whitespace() || **c == b'/').count();
        match b.get(j) {
            None => return (name, closing, b.len()),
            Some(b'>') => return (name, closing, j + 1),
            _ => {}
        }
        let attr_len = b[j..].iter().take_while(|c| !c.is_ascii_whitespace() && !matches!(c, b'=' | b'>' | b'/')).count().max(1);
        let attr = text[j..j + attr_len].to_ascii_lowercase();
        j += attr_len;
        let k = j + b[j..].iter().take_while(|c| c.is_ascii_whitespace()).count();
        if b.get(k) != Some(&b'=') {
            continue;
        }
        j = k + 1 + b[k + 1..].iter().take_while(|c| c.is_ascii_whitespace()).count();
        let value = match b.get(j) {
            Some(&q @ (b'"' | b'\'')) => {
                let close = b[j + 1..].iter().position(|&c| c == q).map_or(b.len(), |n| j + 1 + n);
                let value = j + 1..close;
                j = (close + 1).min(b.len());
                value
            }
            _ => {
                let len = b[j..].iter().take_while(|c| !c.is_ascii_whitespace() && **c != b'>').count();
                j += len;
                j - len..j
            }
        };
        if TEXT_ATTRIBUTES.contains(&attr.as_str()) {
            out.push(base + value.start..base + value.end);
        }
    }
}

/// The length of a character reference at the start of `b` (`&amp;`, `&#8212;`, `&#x2014;`).
fn reference(b: &[u8]) -> Option<usize> {
    let body = b[1..].iter().take(32).take_while(|c| c.is_ascii_alphanumeric() || **c == b'#').count();
    (body > 0 && b.get(1 + body) == Some(&b';')).then_some(body + 2)
}

/// Where `needle` starts after `from`, or the end of the text.
fn find(b: &[u8], from: usize, needle: &[u8]) -> usize {
    b[from.min(b.len())..].windows(needle.len()).position(|w| w == needle).map_or(b.len(), |n| from + n)
}

fn find_ignoring_case(text: &str, from: usize, needle: &str) -> usize {
    let b = text.as_bytes();
    b[from.min(b.len())..].windows(needle.len()).position(|w| w.eq_ignore_ascii_case(needle.as_bytes())).map_or(b.len(), |n| from + n)
}
