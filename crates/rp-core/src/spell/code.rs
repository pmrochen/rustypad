//! The comments of source code, the only part of a program that is checked: identifiers,
//! keywords and string literals are not prose. Strings are still read, so that a comment marker
//! inside one (`"http://…"`, `'#'`) is not taken for a comment.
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
    /// A triple-quoted string first on its line is documentation (Python, Julia, GraphQL), and so
    /// is one after Elixir's `@doc`: it is checked as a comment.
    docstrings: bool,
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
            docstrings: false,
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
    fn docstrings(mut self) -> Self {
        self.triple = true;
        self.docstrings = true;
        self
    }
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
        "py" => Syntax::new(hash, &[], DSQ).docstrings(),
        "jl" => Syntax::new(hash, &[("#=", "=#")], DQ).chars().docstrings().nested(),
        "nim" => Syntax::new(hash, &[("#[", "]#")], DQ).chars().triple().nested(),
        "graphql" => Syntax::new(hash, &[], DQ).docstrings(),
        "ex" => Syntax::new(hash, &[], DSQ).docstrings(),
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
        "clj" => Syntax::new(&[(";", A)], &[], DQ),
        "lisp" => Syntax::new(&[(";", A)], &[("#|", "|#")], DQ).nested(),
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

/// The comments of `text` in language `id`, without their markers.
pub(super) fn comments(text: &str, id: &str, out: &mut Ranges) {
    comments_at(text, 0, id, out)
}

/// The same for a piece of a larger text starting at byte `base` (a code block in Markdown).
pub(super) fn comments_at(text: &str, base: usize, id: &str, out: &mut Ranges) {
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
            if s.triple && (c == b'"' || c == b'\'') && b.get(i + 1) == Some(&c) && b.get(i + 2) == Some(&c) {
                let start = i + 3;
                let end = find_unescaped(b, start, &[c, c, c]).unwrap_or(b.len());
                if s.docstrings && is_docstring(&text[line_start(i)..i]) {
                    out.push(base + start..base + end);
                }
                i = (end + 3).min(b.len());
                continue;
            }
            // a string ends at its quote or, unclosed, at the end of the line (backquoted
            // strings, JavaScript's templates and Go's raw strings, may span lines)
            let mut j = i + 1;
            while j < b.len() && b[j] != c && (b[j] != b'\n' || c == b'`') {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            i = (j + 1).min(b.len());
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

/// Whether a triple-quoted string after `before` (its line up to the quotes) is documentation:
/// first on its line (prefixes such as Python's `r` aside), or after `@doc` and the like.
fn is_docstring(before: &str) -> bool {
    let letters = before.len() - before.trim_end_matches(|c: char| c.is_ascii_alphabetic()).len();
    let t = if letters <= 2 { &before[..before.len() - letters] } else { before }.trim();
    t.is_empty() || ["@doc", "@moduledoc", "@typedoc"].contains(&t)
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
