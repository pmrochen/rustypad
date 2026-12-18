//! The prose of source code: its comments and its documentation strings (Python's and Julia's
//! docstrings, GraphQL's descriptions, Elixir's `@doc`, Clojure's and Lisp's), and, when asked for,
//! the text of its other strings. Identifiers and keywords are never checked. Strings are always
//! read, so that a comment marker inside one (`"http://…"`, `'#'`) is not taken for a comment.
//!
//! Each language's comment syntax is in `syntax`. It is a scanner, not a parser: it knows where a
//! comment or a string starts and ends, which is all that is needed here.

use super::Ranges;
use crate::language;

/// Where a line comment's marker counts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum At {
    Anywhere,
    /// At the start of a word: after a space or a `;` (shell, YAML: `$#`, `a#b` are no comments).
    WordStart,
    /// First on its line (INI, Batch, Dockerfile, .gitignore).
    LineStart,
}

struct Syntax {
    line: Vec<(&'static str, At)>,
    /// Block comments (open, close, where the opening counts), tried before the line comments,
    /// so that Lua's `--[[` is not read as `--`.
    block: Vec<(&'static str, &'static str, At)>,
    /// Block comments nest (Rust, Swift, Haskell, OCaml…).
    nested: bool,
    quotes: &'static [u8],
    /// `'x'` is a character, and a lone `'` (a Rust lifetime, a Haskell prime) is nothing.
    char_literals: bool,
    /// `"""` and `'''` are strings that may span lines.
    triple: bool,
    /// Which strings are documentation, checked as comments are.
    docs: Docs,
    /// A quote opens a string only where a value starts (YAML: `title: don't # comment`).
    quote_after_space: bool,
    /// Markers in letters match in any case (Batch's and Visual Basic's `REM`).
    any_case: bool,
}

impl Syntax {
    fn new(line: &[(&'static str, At)], block: &[(&'static str, &'static str)], quotes: &'static [u8]) -> Self {
        Syntax {
            line: line.to_vec(),
            block: block.iter().map(|&(o, c)| (o, c, At::Anywhere)).collect(),
            nested: false,
            quotes,
            char_literals: false,
            triple: false,
            docs: Docs::None,
            quote_after_space: false,
            any_case: false,
        }
    }
    fn nested(mut self) -> Self {
        self.nested = true;
        self
    }
    fn chars(mut self) -> Self {
        self.char_literals = true;
        self
    }
    fn triple(mut self) -> Self {
        self.triple = true;
        self
    }
    fn docs(mut self, docs: Docs) -> Self {
        self.docs = docs;
        self
    }
}

/// Where a language keeps documentation in strings.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Docs {
    None,
    /// A string that is a statement of its own (Python, Julia): first on its line, nothing after
    /// it, and not inside a bracket or an expression that the line before leaves open.
    Statement,
    /// A string first on its line (GraphQL's descriptions).
    LineStart,
    /// After `@doc`, `@moduledoc` or `@typedoc` (Elixir; also `@doc ~S"""`).
    Attribute,
    /// After a definition's name: `(defn name "…"`, `(ns name "…"` (Clojure).
    Clojure,
    /// After a function's arguments: `(defun name (args) "…"`, Scheme's `(define (f x) "…"`.
    Lisp,
}

const A: At = At::Anywhere;
const W: At = At::WordStart;
const L: At = At::LineStart;
const C_BLOCK: &[(&str, &str)] = &[("/*", "*/")];
const DQ: &[u8] = b"\"";
const DSQ: &[u8] = b"\"'";
const ALL_QUOTES: &[u8] = b"\"'`";

/// The comment syntax of a language (by id, as `language` gives it).
fn syntax(id: &str) -> Syntax {
    let slashes = &[("//", A)][..];
    let hash = &[("#", A)][..];
    match id {
        "c" | "cpp" | "m" => Syntax::new(slashes, C_BLOCK, DQ).chars(),
        "cs" | "java" => Syntax::new(slashes, C_BLOCK, DQ).chars().triple(),
        "js" | "ts" => Syntax::new(slashes, C_BLOCK, ALL_QUOTES),
        "go" => Syntax::new(slashes, C_BLOCK, b"\"`").chars(),
        "rs" => Syntax::new(slashes, C_BLOCK, DQ).chars().nested(),
        "kt" | "scala" => Syntax::new(slashes, C_BLOCK, DQ).chars().triple().nested(),
        "swift" => Syntax::new(slashes, C_BLOCK, DQ).triple().nested(),
        "dart" | "groovy" => Syntax::new(slashes, C_BLOCK, DSQ).triple(),
        "d" => Syntax::new(slashes, &[("/*", "*/"), ("/+", "+/")], b"\"`").chars(),
        "php" => Syntax::new(&[("//", A), ("#", A)], C_BLOCK, ALL_QUOTES),
        "proto" => Syntax::new(slashes, C_BLOCK, DSQ),
        "zig" => Syntax::new(slashes, &[], DQ).chars(),
        "json" => Syntax::new(slashes, C_BLOCK, DQ),
        "css" => Syntax::new(&[], C_BLOCK, DSQ),
        // `url(http://…)` is no comment
        "scss" | "less" => Syntax::new(&[("//", W)], C_BLOCK, DSQ),
        "fs" => Syntax::new(slashes, &[("(*", "*)")], DQ).chars().triple(),
        "ml" => Syntax::new(&[], &[("(*", "*)")], DQ).chars().nested(),
        "pas" => Syntax::new(slashes, &[("{", "}"), ("(*", "*)")], b"'"),
        "hs" => Syntax::new(&[("--", A)], &[("{-", "-}")], DQ).chars().nested(),
        "lua" => Syntax::new(&[("--", A)], &[("--[[", "]]")], DSQ),
        "sql" => Syntax::new(&[("--", A)], C_BLOCK, DSQ),
        "py" => Syntax::new(hash, &[], DSQ).triple().docs(Docs::Statement),
        "jl" => Syntax::new(hash, &[("#=", "=#")], DQ).chars().triple().docs(Docs::Statement).nested(),
        "nim" => Syntax::new(hash, &[("#[", "]#")], DQ).chars().triple().nested(),
        "graphql" => Syntax::new(hash, &[], DQ).triple().docs(Docs::LineStart),
        "ex" => Syntax::new(hash, &[], DSQ).triple().docs(Docs::Attribute),
        "rb" => {
            let mut s = Syntax::new(hash, &[], ALL_QUOTES);
            s.block = vec![("=begin", "=end", L)];
            s
        }
        "pl" => {
            let mut s = Syntax::new(&[("#", W)], &[], ALL_QUOTES);
            // POD, Perl's documentation
            s.block = ["=pod", "=head", "=over", "=item", "=begin", "=for", "=encoding"].iter().map(|&o| (o, "=cut", L)).collect();
            s
        }
        "sh" | "tcl" => Syntax::new(&[("#", W)], &[], ALL_QUOTES),
        "ps1" => Syntax::new(&[("#", W)], &[("<#", "#>")], DSQ),
        "r" => Syntax::new(hash, &[], ALL_QUOTES),
        "toml" => Syntax::new(hash, &[], DSQ).triple(),
        "yaml" => {
            let mut s = Syntax::new(&[("#", W)], &[], DSQ);
            s.quote_after_space = true;
            s
        }
        "cmake" => Syntax::new(hash, &[("#[[", "]]")], DQ),
        "nix" => Syntax::new(hash, C_BLOCK, DQ),
        "make" => Syntax::new(hash, &[], DSQ),
        "dockerfile" | "gitignore" => Syntax::new(&[("#", L)], &[], b""),
        "ini" => Syntax::new(&[(";", L), ("#", L)], &[], b""),
        "bat" => {
            let mut s = Syntax::new(&[("REM", L), ("::", L)], &[], DQ);
            s.any_case = true;
            s
        }
        "vb" => {
            let mut s = Syntax::new(&[("'", A), ("REM", L)], &[], DQ);
            s.any_case = true;
            s
        }
        "asm" => Syntax::new(&[(";", A)], &[], DSQ),
        "f90" => Syntax::new(&[("!", A)], &[], DSQ),
        "erl" => Syntax::new(&[("%", A)], &[], DQ),
        "clj" => Syntax::new(&[(";", A)], &[], DQ).docs(Docs::Clojure),
        "lisp" => Syntax::new(&[(";", A)], &[("#|", "|#")], DQ).nested().docs(Docs::Lisp),
        "html" => Syntax::new(&[("//", W)], &[("<!--", "-->"), ("/*", "*/")], b""),
        "xml" => Syntax::new(&[], &[("<!--", "-->")], b""),
        "svelte" | "vue" => Syntax::new(&[("//", W)], &[("<!--", "-->"), ("/*", "*/")], b"\"`"),
        // a language without a syntax of its own here: its comments as the Language menu has them
        _ => {
            let lang = language::by_id(id);
            let line = lang.map_or("", |l| l.line_comment).trim_end();
            let mut s = Syntax::new(&[], &[], DQ);
            if !line.is_empty() {
                s.line.push((line, A));
            }
            if let Some((o, c)) = lang.map(|l| l.block_comment).filter(|(o, _)| !o.is_empty()) {
                s.block.push((o, c, A));
            }
            s
        }
    }
}

/// The comments and documentation of `text` in language `id`, without their markers; with
/// `strings`, also the text of its other strings (`string_text`). `base` is where `text` starts in
/// the document (a code block in Markdown, a script in HTML).
pub(super) fn prose(text: &str, base: usize, id: &str, strings: bool, out: &mut Ranges) {
    let s = syntax(id);
    let b = text.as_bytes();
    let matches = |i: usize, marker: &str| {
        let m = marker.as_bytes();
        let Some(here) = b.get(i..i + m.len()) else { return false };
        let same = if s.any_case { here.eq_ignore_ascii_case(m) } else { here == m };
        // `REM` is a whole word (not `REMOVE`)
        same && (!s.any_case
            || !m.last().is_some_and(u8::is_ascii_alphabetic)
            || !b.get(i + m.len()).is_some_and(u8::is_ascii_alphanumeric))
    };
    let line_start = |i: usize| b[..i].iter().rposition(|&c| c == b'\n').map_or(0, |n| n + 1);
    let placed = |i: usize, at: At| match at {
        At::Anywhere => true,
        At::WordStart => i == 0 || matches!(b[i - 1], b' ' | b'\t' | b'\n' | b'\r' | b';'),
        At::LineStart => b[line_start(i)..i].iter().all(|c| matches!(c, b' ' | b'\t' | b'@')),
    };
    let line_end = |i: usize| b[i..].iter().position(|&c| c == b'\n').map_or(b.len(), |n| i + n);
    let mut i = 0;
    'scan: while i < b.len() {
        for &(open, close, at) in &s.block {
            // `(*)` is OCaml's and F#'s multiplication, not a comment
            if matches(i, open) && placed(i, at) && !(open == "(*" && b.get(i + 2) == Some(&b')')) {
                let start = i + open.len();
                let (end, after) = block_end(b, start, open, close, s.nested);
                out.push(base + start..base + end);
                i = after;
                continue 'scan;
            }
        }
        for &(marker, at) in &s.line {
            if matches(i, marker) && placed(i, at) {
                let start = i + marker.len();
                let end = line_end(start);
                out.push(base + start..base + end);
                i = end;
                continue 'scan;
            }
        }
        let c = b[i];
        if s.quotes.contains(&c)
            && (!s.quote_after_space || i == 0 || matches!(b[i - 1], b' ' | b'\t' | b'\n' | b':' | b'[' | b'{' | b',' | b'-'))
        {
            let (start, end, after) = if s.triple && (c == b'"' || c == b'\'') && b.get(i + 1) == Some(&c) && b.get(i + 2) == Some(&c) {
                let end = find_unescaped(b, i + 3, &[c, c, c]).unwrap_or(b.len());
                (i + 3, end, (end + 3).min(b.len()))
            } else {
                // a string ends at its quote or, unclosed, at the end of the line (backquoted
                // strings, JavaScript's templates and Go's raw strings, may span lines)
                let mut j = i + 1;
                while j < b.len() && b[j] != c && (b[j] != b'\n' || c == b'`') {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                let end = j.min(b.len());
                (i + 1, end, (end + 1).min(b.len()))
            };
            if is_documentation(s.docs, text, i, after) {
                out.push(base + start..base + end);
            } else if strings {
                string_text(text, start..end, base, out);
            }
            i = after;
            continue;
        }
        if c == b'\'' && s.char_literals {
            i += char_literal(b, i);
            continue;
        }
        i += 1;
    }
}

/// Where a block comment opened before `start` ends: (end of its text, after its marker).
fn block_end(b: &[u8], start: usize, open: &str, close: &str, nested: bool) -> (usize, usize) {
    let (open, close) = (open.as_bytes(), close.as_bytes());
    let mut depth = 0;
    let mut j = start;
    while j < b.len() {
        if b[j..].starts_with(close) {
            if depth == 0 {
                return (j, j + close.len());
            }
            depth -= 1;
            j += close.len();
        } else if nested && b[j..].starts_with(open) {
            depth += 1;
            j += open.len();
        } else {
            j += 1;
        }
    }
    (b.len(), b.len())
}

fn find_unescaped(b: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    let mut j = from;
    while j < b.len() {
        if b[j] == b'\\' {
            j += 2;
        } else if b[j..].starts_with(needle) {
            return Some(j);
        } else {
            j += 1;
        }
    }
    None
}

/// Whether the string whose opening quote is at `quote` and which ends before `after` is
/// documentation.
fn is_documentation(docs: Docs, text: &str, quote: usize, after: usize) -> bool {
    let line_start = text[..quote].rfind('\n').map_or(0, |n| n + 1);
    let before = &text[line_start..quote];
    // a prefix such as Python's `r` or `u`
    let letters = before.len() - before.trim_end_matches(|c: char| c.is_ascii_alphabetic()).len();
    let first_on_line = (if letters <= 2 { &before[..before.len() - letters] } else { before }).trim().is_empty();
    match docs {
        Docs::None => false,
        Docs::LineStart => first_on_line,
        Docs::Statement => {
            let rest = text[after..].split('\n').next().unwrap_or("").trim();
            // the code line before, past blank lines and comments
            let previous = text[..line_start].lines().rev().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#'));
            first_on_line
                && (rest.is_empty() || rest.starts_with('#'))
                && previous.is_none_or(|l| !l.ends_with(['(', '[', '{', ',', '=', '+', '-', '*', '/', '%', '&', '|', '<', '>', '\\']))
        }
        Docs::Attribute => {
            // `@doc ~S"""` and the like
            let t = before.trim_end();
            let t = match t.char_indices().rev().nth(1) {
                Some((n, '~')) if t[n + 1..].chars().all(|c| c.is_ascii_alphabetic()) => &t[..n],
                _ => t,
            };
            ["@doc", "@moduledoc", "@typedoc"].contains(&t.trim())
        }
        Docs::Clojure => {
            let (head, name) = last_two_tokens(&text[..quote]);
            ["(defn", "(defn-", "(defmacro", "(defmulti", "(defprotocol", "(ns", "(def"].contains(&head)
                && !name.starts_with(['(', '[', '"'])
        }
        Docs::Lisp => {
            // the argument list, then the name and the definition's head before it
            let t = text[..quote].trim_end();
            let Some(args) = t.strip_suffix(')').and_then(|_| list_start(t)) else { return false };
            let rest = t[..args].trim_end();
            if rest.ends_with("(define") {
                return true;
            }
            let (head, name) = last_two_tokens(rest);
            ["(defun", "(defmacro", "(defsubst", "(defgeneric", "(cl-defun", "(cl-defmacro"].contains(&head) && !name.starts_with('(')
        }
    }
}

/// The last two words of `text` (split at white space): the one before the last, and the last.
fn last_two_tokens(text: &str) -> (&str, &str) {
    let t = text.trim_end();
    let last_start = t.rfind(char::is_whitespace).map_or(0, |n| n + 1);
    let rest = t[..last_start].trim_end();
    let head_start = rest.rfind(char::is_whitespace).map_or(0, |n| n + 1);
    (&rest[head_start..], &t[last_start..])
}

/// Where the list that `text` ends with (its last `)`) opens.
fn list_start(text: &str) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in text.char_indices().rev() {
        match c {
            ')' => depth += 1,
            '(' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// The text of a string literal at `span` (between its quotes), for the setting that checks
/// strings: only a string of two words or more, which is likely a message (one word is more often
/// a name, a key or a format), and without its escapes (`\n`), placeholders (`{name}`, `${x}`,
/// `#{x}`, `$name`) and `printf` specifiers (`%s`, `%-5.2f`).
fn string_text(text: &str, span: std::ops::Range<usize>, base: usize, out: &mut Ranges) {
    let words = text[span.clone()].split_whitespace().filter(|w| w.chars().any(char::is_alphabetic)).count();
    if words < 2 {
        return;
    }
    let b = text.as_bytes();
    let end = span.end;
    let mut from = span.start;
    let mut i = span.start;
    while i < end {
        let next = |n: usize| b.get(i + n).copied().filter(|_| i + n < end);
        let stop = match b[i] {
            b'\\' => Some((i + 1 + text[i + 1..].chars().next().map_or(0, char::len_utf8)).min(end)),
            // `{{x}}`: a template's expression, or braces written double around a word
            b'{' if next(1) == Some(b'{') => Some(text[i..end].find("}}").map_or(i + 2, |n| i + n + 2)),
            b'{' => b[i..end].iter().position(|&c| c == b'}').map(|n| i + n + 1),
            b'$' | b'#' if next(1) == Some(b'{') => b[i..end].iter().position(|&c| c == b'}').map(|n| i + n + 1),
            b'$' if next(1).is_some_and(|c| c.is_ascii_alphabetic() || c == b'_') => {
                Some(i + 1 + b[i + 1..end].iter().take_while(|c| c.is_ascii_alphanumeric() || **c == b'_').count())
            }
            b'%' => {
                let spec = b[i + 1..end].iter().take_while(|c| matches!(c, b'-' | b'+' | b' ' | b'#' | b'0'..=b'9' | b'.')).count();
                match next(1 + spec) {
                    Some(b'%') if spec == 0 => Some(i + 2),
                    Some(c) if c.is_ascii_alphabetic() && !next(2 + spec).is_some_and(|c| c.is_ascii_alphabetic()) => Some(i + 2 + spec),
                    _ => None,
                }
            }
            _ => None,
        };
        match stop {
            Some(stop) => {
                out.push(base + from..base + i);
                from = stop;
                i = stop;
            }
            None => i += text[i..].chars().next().map_or(1, char::len_utf8),
        }
    }
    out.push(base + from..base + end);
}

/// How many bytes a `'` at `i` takes: a whole character literal (`'x'`, `'\n'`, `'\u{1F600}'`),
/// else the quote alone.
fn char_literal(b: &[u8], i: usize) -> usize {
    if b.get(i + 1) == Some(&b'\\') {
        let close = b[i + 2..].iter().take(12).position(|&c| c == b'\'' || c == b'\n');
        return match close {
            Some(n) if b[i + 2 + n] == b'\'' => n + 3,
            _ => 1,
        };
    }
    // one character (of any length in UTF-8), then the closing quote
    let Some(&first) = b.get(i + 1) else { return 1 };
    let len = match first {
        b'\n' | b'\'' => return 1,
        0..0x80 => 1,
        0xC0..0xE0 => 2,
        0xE0..0xF0 => 3,
        _ => 4,
    };
    if b.get(i + 1 + len) == Some(&b'\'') { len + 2 } else { 1 }
}
