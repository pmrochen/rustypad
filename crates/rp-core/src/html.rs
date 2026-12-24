//! Documents as HTML. A page (File › Export › HTML Document) is one file that holds all it needs and
//! follows the browser's light or dark theme: a Markdown document is written by
//! [`markdown::html`](crate::markdown::html), and here code with its colours, a CSV as a table and a
//! JSON as a tree that opens and closes, as their previews.
//!
//! A fragment (Copy and Cut) is made for the clipboard: an email or a word processor drops a page's
//! style sheet, so the looks are on the elements themselves, in the light theme's colours.
//!
//! The highlighter is the app's: the coloured pieces of a text come as [`Token`]s.

use std::fmt::Write as _;
use std::ops::Range;

use serde_json::Value;
use unicode_bidi::{BidiClass, bidi_class};

/// The look every page has: the preview's sizes, GitHub's colours.
const PAGE: &str = include_str!("html/page.css");
const SOURCE: &str = include_str!("html/source.css");
const DATA: &str = include_str!("html/data.css");

/// A piece of text and its colour: a CSS class in a page, CSS declarations in a fragment.
pub type Token = (Range<usize>, String);

/// The fonts of code in a fragment, after the editor's own.
pub(crate) const CODE_FONTS: &str = "Consolas,Menlo,'Liberation Mono',monospace";
/// Colours of a fragment: the page's in light.
pub(crate) const TEXT: &str = "#1f2328";
pub(crate) const PANEL: &str = "#f6f8fa";
pub(crate) const LINE: &str = "#d1d9e0";

/// A fragment's table. (Room around the words as an attribute: LibreOffice makes the columns too narrow
/// for the words when it is in the cells' `style`.)
pub(crate) const TABLE: &str = "<table cellspacing=\"0\" cellpadding=\"6\" style=\"border-collapse:collapse;margin:0 0 1em 0\">";

/// A whole page around `body`. `css` follows the common look; `class` is the body's.
pub fn document(title: &str, class: &str, css: &[&str], body: &str) -> String {
    let mut out = String::with_capacity(body.len() + PAGE.len() + 4096);
    out.push_str("<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n");
    // (no script runs, whatever the document holds)
    out.push_str("<meta http-equiv=\"Content-Security-Policy\" content=\"script-src 'none'; object-src 'none'; base-uri 'none'\">\n");
    out.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>");
    escape(title, &mut out);
    out.push_str("</title>\n<style>\n");
    out.push_str(PAGE);
    for part in css {
        out.push_str(part);
    }
    let _ = write!(out, "</style>\n</head>\n<body dir=\"{}\"", direction(body));
    if !class.is_empty() {
        attribute("class", class, &mut out);
    }
    let _ = write!(out, ">\n{body}</body>\n</html>\n");
    out
}

/// The direction of a page: its first letter's. (`dir="auto"` would say the same, but Chromium looks for
/// that letter again with every element it adds, which takes minutes for a large table.)
fn direction(body: &str) -> &'static str {
    let (mut tag, mut entity) = (false, false);
    for c in body.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            '&' => entity = true,
            ';' if entity => entity = false,
            // (a bare `&` in the document's own HTML does not begin one)
            c if entity && !c.is_ascii_alphanumeric() && c != '#' => entity = false,
            _ if tag || entity => {}
            c => match bidi_class(c) {
                BidiClass::L => return "ltr",
                BidiClass::R | BidiClass::AL => return "rtl",
                _ => {}
            },
        }
    }
    "ltr"
}

// ------------------------------------------------------------------------------ code and text

/// How [`source_page`] shows a text.
pub struct Source<'a> {
    pub title: &'a str,
    /// The coloured pieces, in order, and the CSS rules of their classes.
    pub tokens: &'a [Token],
    pub css: &'a str,
    /// Numbers beside the lines.
    pub numbers: bool,
    /// Prose, not code: a text in Arabic or Hebrew goes from the right.
    pub prose: bool,
    /// Columns of a tab character.
    pub tab: u8,
}

/// The page of a program, a script, or any other text.
pub fn source_page(text: &str, look: &Source) -> String {
    let mut body = String::with_capacity(text.len() * 2);
    let _ = write!(body, "<pre style=\"tab-size: {}", look.tab);
    // (a last line break does not begin another line)
    let count = text.lines().count();
    if look.numbers {
        let _ = write!(body, "; --digits: {}", count.max(1).ilog10() + 1);
    }
    body.push_str("\"><code>");
    if look.numbers {
        // every line an element of its own, for its number; what is coloured across lines (a comment) in
        // each of them. The line breaks stay, so the text is right also without the style sheet
        let mut tokens = look.tokens;
        let mut at = 0;
        for line in text.split_inclusive('\n') {
            let range = at..at + line.len();
            at = range.end;
            while tokens.first().is_some_and(|t| t.0.end <= range.start) {
                tokens = &tokens[1..];
            }
            body.push_str("<span class=\"l\">");
            coloured(text, range, tokens, "class", &mut body);
            body.push_str("</span>");
        }
    } else {
        coloured(text, 0..text.len(), look.tokens, "class", &mut body);
    }
    body.push_str("</code></pre>\n");
    document(look.title, if look.prose { "source text" } else { "source" }, &[SOURCE, look.css], &body)
}

/// Code for the clipboard: `range` of `text`, whose tokens may begin before it. `font` is the editor's. A
/// piece of one line has no element that would put it on a line of its own.
pub fn source_fragment(text: &str, range: Range<usize>, tokens: &[Token], font: &str) -> String {
    let piece = text.get(range.clone()).unwrap_or_default();
    let tag = if piece.contains('\n') { "pre" } else { "span" };
    let mut out = String::with_capacity(piece.len() * 2);
    let _ =
        write!(out, "<{tag} style=\"font-family:{};font-size:10pt;color:{TEXT};background-color:#ffffff;white-space:pre-wrap", fonts(font));
    out.push_str(if tag == "pre" { ";margin:0\">" } else { "\">" });
    // (HTML leaves out a line break right after `<pre>`)
    if piece.starts_with('\n') {
        out.push('\n');
    }
    coloured(text, range, tokens, "style", &mut out);
    let _ = write!(out, "</{tag}>");
    out
}

/// Text for the clipboard as it is, without a look of its own.
pub fn plain_fragment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    escape(text, &mut out);
    out.replace('\n', "<br>\n")
}

/// Whether nothing is seen of a fragment: a comment, or a list's sign alone.
pub fn shows_nothing(html: &str) -> bool {
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        if !rest[..at].trim().is_empty() {
            return false;
        }
        rest = &rest[at..];
        let end = if rest.starts_with("<!--") { "-->" } else { ">" };
        if ["<img", "<hr", "<input", "<video", "<svg"].iter().any(|t| rest.get(..t.len()).is_some_and(|r| r.eq_ignore_ascii_case(t))) {
            return false;
        }
        let Some(to) = rest.find(end) else { return true };
        rest = &rest[to + end.len()..];
    }
    rest.trim().is_empty()
}

/// The fonts of code with `font` first, for a `style` attribute.
fn fonts(font: &str) -> String {
    // (a name that would end the attribute or the declaration is not one)
    let plain = !font.is_empty() && font.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'));
    if plain { format!("'{font}',{CODE_FONTS}") } else { CODE_FONTS.to_string() }
}

/// `range` of `text` with its tokens' colours, as a `class` or a `style`.
pub(crate) fn coloured(text: &str, range: Range<usize>, tokens: &[Token], attr: &str, out: &mut String) {
    let mut at = range.start;
    for (r, look) in tokens {
        if r.start >= range.end {
            break;
        }
        let (start, end) = (r.start.max(at), r.end.min(range.end));
        if start >= end {
            continue;
        }
        let (Some(before), Some(piece)) = (text.get(at..start), text.get(start..end)) else { continue };
        escape(before, out);
        if look.is_empty() {
            escape(piece, out);
        } else {
            let _ = write!(out, "<span {attr}=\"{look}\">");
            escape(piece, out);
            out.push_str("</span>");
        }
        at = end;
    }
    escape(text.get(at..range.end).unwrap_or_default(), out);
}

// ------------------------------------------------------------------------------ CSV and JSON

/// The page of a CSV or TSV: a table, whose first row is its head as in the preview.
pub fn table_page(title: &str, rows: &[Vec<String>]) -> String {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut body = String::from("<table>\n");
    for (i, row) in rows.iter().enumerate() {
        let cell = if i == 0 { "th" } else { "td" };
        body.push_str(match i {
            0 => "<thead>\n<tr>",
            1 => "<tbody>\n<tr>",
            _ => "<tr>",
        });
        for k in 0..columns {
            let _ = write!(body, "<{cell}>");
            escape(row.get(k).map_or("", |c| c), &mut body);
            let _ = write!(body, "</{cell}>");
        }
        body.push_str(if i == 0 { "</tr>\n</thead>\n" } else { "</tr>\n" });
    }
    body.push_str(if rows.len() > 1 { "</tbody>\n</table>\n" } else { "</table>\n" });
    document(title, "data", &[DATA], &body)
}

/// A table for the clipboard. `head`: its first row is one.
pub fn table_fragment(rows: &[Vec<String>], head: bool) -> String {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = format!("{TABLE}\n");
    for (i, row) in rows.iter().enumerate() {
        let (cell, more) =
            if head && i == 0 { ("th", format!(";background-color:{PANEL};text-align:left")) } else { ("td", String::new()) };
        out.push_str("<tr>");
        for k in 0..columns {
            let _ = write!(out, "<{cell} style=\"border:1px solid {LINE};vertical-align:top{more}\">");
            for (n, line) in row.get(k).map_or("", |c| c).split('\n').enumerate() {
                if n > 0 {
                    // (Excel would begin another cell)
                    out.push_str("<br style=\"mso-data-placement:same-cell\">");
                }
                escape(line.trim_end_matches('\r'), &mut out);
            }
            let _ = write!(out, "</{cell}>");
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</table>");
    out
}

/// The page of a JSON: a tree of the browser's own elements that open and close, so it needs no script.
/// `open` says which nodes are open at first, by their path (`/items/0`) and depth.
pub fn tree_page(title: &str, value: &Value, open: &dyn Fn(&str, usize) -> bool) -> String {
    let mut body = String::from("<div class=\"tree\">\n");
    node(None, value, &mut String::new(), 0, open, &mut body);
    body.push_str("</div>\n");
    document(title, "data", &[DATA], &body)
}

/// (serde_json reads no more than 128 levels, so this does not go deep)
fn node(key: Option<&str>, value: &Value, path: &mut String, depth: usize, open: &dyn Fn(&str, usize) -> bool, out: &mut String) {
    let label = |out: &mut String| {
        if let Some(k) = key {
            out.push_str("<span class=\"k\">");
            escape(k, out);
            out.push_str(": </span>");
        }
    };
    let count = match value {
        Value::Object(m) => m.len(),
        Value::Array(a) => a.len(),
        _ => 0,
    };
    let summary = match value {
        Value::Object(_) => format!("{{{count}}}"),
        Value::Array(_) => format!("[{count}]"),
        _ => String::new(),
    };
    if count == 0 {
        out.push_str("<div>");
        label(out);
        let (class, text) = match value {
            Value::String(s) => ("s", format!("\"{s}\"")),
            Value::Number(n) => ("n", n.to_string()),
            Value::Bool(b) => ("b", b.to_string()),
            Value::Null => ("o", "null".into()),
            _ => ("o", summary),
        };
        let _ = write!(out, "<span class=\"{class}\">");
        escape(&text, out);
        out.push_str("</span></div>\n");
        return;
    }
    out.push_str(if open(path, depth) { "<details open><summary>" } else { "<details><summary>" });
    label(out);
    let _ = writeln!(out, "<span class=\"o\">{summary}</span></summary>");
    let len = path.len();
    let mut child = |k: &str, v: &Value| {
        let _ = write!(path, "/{k}");
        node(Some(k), v, path, depth + 1, open, out);
        path.truncate(len);
    };
    match value {
        Value::Object(m) => m.iter().for_each(|(k, v)| child(k, v)),
        Value::Array(a) => a.iter().enumerate().for_each(|(i, v)| child(&i.to_string(), v)),
        _ => {}
    }
    out.push_str("</details>\n");
}

// ----------------------------------------------------------------------------------- writing

pub(crate) fn escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

pub(crate) fn attribute(name: &str, value: &str, out: &mut String) {
    let _ = write!(out, " {name}=\"");
    escape(value, out);
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(page: &str) -> &str {
        let from = page.find("<body").unwrap();
        &page[from + page[from..].find(">\n").unwrap() + 2..page.rfind("</body>").unwrap()]
    }

    fn source(text: &str, tokens: &[Token], numbers: bool) -> String {
        body(&source_page(text, &Source { title: "a<b", tokens, css: ".kw { color: red }\n", numbers, prose: false, tab: 4 })).to_string()
    }

    #[test]
    fn a_fragment_that_shows_nothing() {
        for html in ["", "<!-- a > b -->\n", "<ul>\n<li></li>\n</ul>", "<p"] {
            assert!(shows_nothing(html), "{html}");
        }
        for html in ["a", "<p>a</p>", "<!-- a -->b", "<p><img src=\"a\"></p>", "<hr>", "<ł>a"] {
            assert!(!shows_nothing(html), "{html}");
        }
        assert_eq!(plain_fragment("a <b>\nc"), "a &lt;b&gt;<br>\nc");
    }

    #[test]
    fn code_has_its_colours_and_line_numbers() {
        let tokens = [(0..2, "kw".to_string()), (5..13, "c".to_string())];
        assert_eq!(
            source("fn a /*x\n\ny*/<", &tokens, false),
            "<pre style=\"tab-size: 4\"><code><span class=\"kw\">fn</span> a <span class=\"c\">/*x\n\ny*/</span>&lt;</code></pre>\n"
        );
        // a comment goes on in every line's element, and no line break is lost
        assert_eq!(
            source("fn a /*x\n\ny*/<", &tokens, true),
            "<pre style=\"tab-size: 4; --digits: 1\"><code><span class=\"l\"><span class=\"kw\">fn</span> a <span class=\"c\">/*x\n</span></span>\
             <span class=\"l\"><span class=\"c\">\n</span></span><span class=\"l\"><span class=\"c\">y*/</span>&lt;</span></code></pre>\n"
        );
        assert!(source(&"x\n".repeat(100), &[], true).contains("--digits: 3"));
        assert_eq!(source("a\n", &[], true).matches("class=\"l\"").count(), 1);
        assert_eq!(source("", &[], true), "<pre style=\"tab-size: 4; --digits: 1\"><code></code></pre>\n");
        let page = source_page("", &Source { title: "a<b", tokens: &[], css: ".kw {}\n", numbers: false, prose: true, tab: 2 });
        assert!(page.contains("<title>a&lt;b</title>") && page.contains(".kw {}") && page.contains("class=\"source text\""));
        assert!(page.contains("script-src 'none'"));
    }

    #[test]
    fn a_piece_of_code_for_the_clipboard() {
        let tokens = [(0..2, "color: red".to_string()), (3..9, "color: blue".to_string())];
        let text = "fn /*a\nb*/ c";
        // the selection begins and ends inside the comment
        let f = source_fragment(text, 5..8, &tokens, "Cascadia Mono");
        assert!(f.starts_with("<pre style=\"font-family:'Cascadia Mono',Consolas,"), "{f}");
        assert!(f.ends_with(";margin:0\"><span style=\"color: blue\">a\nb</span></pre>"), "{f}");
        let f = source_fragment(text, 0..2, &tokens, "x\"y");
        assert!(
            f.starts_with("<span style=\"font-family:Consolas,") && f.ends_with("\"><span style=\"color: red\">fn</span></span>"),
            "{f}"
        );
        assert!(source_fragment("\na", 0..2, &[], "").ends_with(">\n\na</pre>"));
    }

    #[test]
    fn a_page_goes_the_way_of_its_first_letter() {
        assert_eq!(direction("<p class=\"x\">1 &amp; שלום a</p>"), "rtl");
        assert_eq!(direction("<p>& a שלום</p>"), "ltr");
        assert_eq!(direction("<p>12</p>"), "ltr");
    }

    #[test]
    fn a_table_has_all_columns_in_every_row() {
        let rows = vec![vec!["a".into(), "b".into()], vec!["<1>".into()], vec!["x\ny".into(), "2".into(), "3".into()]];
        assert_eq!(
            body(&table_page("t", &rows)),
            "<table>\n<thead>\n<tr><th>a</th><th>b</th><th></th></tr>\n</thead>\n<tbody>\n<tr><td>&lt;1&gt;</td><td></td><td></td></tr>\n\
             <tr><td>x\ny</td><td>2</td><td>3</td></tr>\n</tbody>\n</table>\n"
        );
        let f = table_fragment(&rows, true);
        assert_eq!((f.matches("<th ").count(), f.matches("<td ").count()), (3, 6));
        assert!(f.contains("x<br style=\"mso-data-placement:same-cell\">y"));
        assert!(!table_fragment(&rows, false).contains("<th "));
    }

    #[test]
    fn a_tree_opens_the_nodes_asked_for() {
        let value: Value = serde_json::from_str(r#"{"a": [1, true, null, "<x>"], "b": {}}"#).unwrap();
        let page = tree_page("t", &value, &|path, depth| depth == 0 || path == "/b");
        assert_eq!(
            body(&page),
            "<div class=\"tree\">\n<details open><summary><span class=\"o\">{2}</span></summary>\n\
             <details><summary><span class=\"k\">a: </span><span class=\"o\">[4]</span></summary>\n\
             <div><span class=\"k\">0: </span><span class=\"n\">1</span></div>\n<div><span class=\"k\">1: </span><span class=\"b\">true</span></div>\n\
             <div><span class=\"k\">2: </span><span class=\"o\">null</span></div>\n<div><span class=\"k\">3: </span><span class=\"s\">&quot;&lt;x&gt;&quot;</span></div>\n\
             </details>\n<div><span class=\"k\">b: </span><span class=\"o\">{0}</span></div>\n</details>\n</div>\n"
        );
    }
}
