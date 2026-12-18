//! The prose of a LaTeX document: its text and comments, the arguments of text commands
//! (`\section{…}`, `\emph{…}`). Not checked: command names, math, verbatim and code
//! environments, and the arguments that are names rather than text (`\usepackage{…}`,
//! `\label{…}`, `\begin{…}`, a figure's `[htbp]`).

use super::Ranges;

/// Commands whose arguments (all of them) are names, keys, sizes or addresses.
const NAME_ARGUMENTS: &[&str] = &[
    "documentclass",
    "documentstyle",
    "usepackage",
    "RequirePackage",
    "input",
    "include",
    "includeonly",
    "includegraphics",
    "graphicspath",
    "label",
    "ref",
    "eqref",
    "pageref",
    "autoref",
    "cref",
    "Cref",
    "nameref",
    "cite",
    "citep",
    "citet",
    "citeauthor",
    "citeyear",
    "nocite",
    "parencite",
    "textcite",
    "autocite",
    "footcite",
    "bibliography",
    "bibliographystyle",
    "addbibresource",
    "url",
    "path",
    "nolinkurl",
    "newcommand",
    "renewcommand",
    "providecommand",
    "newenvironment",
    "renewenvironment",
    "DeclareMathOperator",
    "def",
    "let",
    "setlength",
    "addtolength",
    "setcounter",
    "addtocounter",
    "newcounter",
    "newlength",
    "numberwithin",
    "pagestyle",
    "thispagestyle",
    "pagenumbering",
    "hypersetup",
    "geometry",
    "lstset",
    "definecolor",
    "color",
    "pagecolor",
    "vspace",
    "hspace",
    "linespread",
    "fontsize",
    "newtheorem",
    "theoremstyle",
    "usetikzlibrary",
    "tikzset",
    "captionsetup",
    "setmainfont",
    "setsansfont",
    "setmonofont",
    "newfontfamily",
    "selectlanguage",
    "foreignlanguage",
    "ensuremath",
    "si",
    "SI",
    "num",
    "end",
];

/// Commands whose first argument is a name or an address and the next one text.
const FIRST_ARGUMENT: &[&str] = &["href", "textcolor", "colorbox", "fcolorbox", "bibitem", "hyperlink", "hypertarget"];

/// Environments whose content is not prose: math, verbatim text and code, drawings.
const NOT_PROSE: &[&str] = &[
    "equation",
    "align",
    "gather",
    "multline",
    "eqnarray",
    "math",
    "displaymath",
    "flalign",
    "alignat",
    "verbatim",
    "Verbatim",
    "lstlisting",
    "minted",
    "comment",
    "filecontents",
    "tikzpicture",
];

/// The prose of `text`, which starts at byte `base` of the document.
pub(super) fn prose(text: &str, base: usize, out: &mut Ranges) {
    let mut doc = Ranges::default();
    prose_from_start(text, &mut doc);
    for r in doc.0 {
        out.push(base + r.start..base + r.end);
    }
}

fn prose_from_start(text: &str, out: &mut Ranges) {
    let b = text.as_bytes();
    let mut from = 0;
    let mut i = 0;
    while i < b.len() {
        let end = match b[i] {
            // a comment is prose: go past it, so that a `$` or `\` in it starts nothing
            b'%' => {
                i = line_end(b, i);
                continue;
            }
            b'\\' => command(text, i),
            b'$' => {
                let double = b.get(i + 1) == Some(&b'$');
                let open = if double { 2 } else { 1 };
                match math_end(b, i + open, double) {
                    Some(e) => e,
                    None => {
                        i += open;
                        continue;
                    }
                }
            }
            _ => {
                i += text[i..].chars().next().map_or(1, char::len_utf8);
                continue;
            }
        };
        out.push(from..i);
        from = end;
        i = end;
    }
    out.push(from..b.len());
}

/// The end of what is not prose in the command at `i` (a `\`).
fn command(text: &str, i: usize) -> usize {
    let b = text.as_bytes();
    let name_len = b[i + 1..].iter().take_while(|c| c.is_ascii_alphabetic() || **c == b'@').count();
    if name_len == 0 {
        return match b.get(i + 1) {
            Some(b'(') => find(text, i + 2, "\\)"),
            Some(b'[') => find(text, i + 2, "\\]"),
            // `\\`, `\%`, `\&`, `\,` and the like
            _ => i + 1 + text[i + 1..].chars().next().map_or(0, char::len_utf8),
        };
    }
    let name = &text[i + 1..i + 1 + name_len];
    let mut j = i + 1 + name_len;
    if b.get(j) == Some(&b'*') {
        j += 1;
    }
    match name {
        "begin" => {
            let open = skip_spaces(b, j);
            let Some(env_end) = group_end(b, open).filter(|_| b[open] == b'{') else { return j };
            let inner_end = if b[env_end - 1] == b'}' { env_end - 1 } else { env_end };
            let env = text.get(open + 1..inner_end).unwrap_or("").trim();
            let base = env.trim_end_matches('*');
            if NOT_PROSE.contains(&base) {
                return find(text, env_end, &format!("\\end{{{env}}}"));
            }
            // an environment's own arguments: `{tabular}{|l|r|}`, `{figure}[htbp]`
            all_groups(b, env_end)
        }
        "verb" | "lstinline" => {
            let k = skip_group(b, j, b'[');
            match b.get(k) {
                Some(b'{') => group_end(b, k).unwrap_or(k),
                Some(&d) if !d.is_ascii_whitespace() => {
                    b[k + 1..].iter().position(|&c| c == d || c == b'\n').map_or(b.len(), |n| k + 2 + n)
                }
                _ => k,
            }
        }
        _ if NAME_ARGUMENTS.contains(&name) => all_groups(b, j),
        _ if FIRST_ARGUMENT.contains(&name) => {
            let k = skip_group(b, skip_spaces(b, j), b'[');
            group_end(b, skip_spaces(b, k)).unwrap_or(k)
        }
        _ => j,
    }
}

/// After the arguments that follow `from` on the same line (`[…]` and `{…}`, spaces between).
fn all_groups(b: &[u8], from: usize) -> usize {
    let mut j = from;
    loop {
        let k = skip_spaces(b, j);
        match group_end(b, k) {
            Some(e) => j = e,
            None => return j,
        }
    }
}

/// Past an optional group opened by `open` at `at`.
fn skip_group(b: &[u8], at: usize, open: u8) -> usize {
    if b.get(at) == Some(&open) { group_end(b, at).unwrap_or(at) } else { at }
}

/// After the `{…}` or `[…]` group at `at` (nested ones inside), if one starts there.
fn group_end(b: &[u8], at: usize) -> Option<usize> {
    let (open, close) = match b.get(at)? {
        b'{' => (b'{', b'}'),
        b'[' => (b'[', b']'),
        _ => return None,
    };
    let mut depth = 0;
    let mut j = at;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 1,
            c if c == open => depth += 1,
            c if c == close => {
                depth -= 1;
                if depth == 0 {
                    return Some(j + 1);
                }
            }
            _ => {}
        }
        j += 1;
    }
    Some(b.len())
}

fn skip_spaces(b: &[u8], from: usize) -> usize {
    from + b[from..].iter().take_while(|c| matches!(c, b' ' | b'\t')).count()
}

/// After the end of inline math (`$…$`, not past a blank line) or display math (`$$…$$`).
fn math_end(b: &[u8], from: usize, double: bool) -> Option<usize> {
    let mut j = from;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 1,
            b'$' if !double => return Some(j + 1),
            b'$' if b.get(j + 1) == Some(&b'$') => return Some(j + 2),
            b'\n' if !double && b[j + 1..].iter().take_while(|&&c| c != b'\n').all(u8::is_ascii_whitespace) => return None,
            _ => {}
        }
        j += 1;
    }
    None
}

/// After `needle` searched from `from`, or the end of the text.
fn find(text: &str, from: usize, needle: &str) -> usize {
    text[from.min(text.len())..].find(needle).map_or(text.len(), |n| from + n + needle.len())
}

fn line_end(b: &[u8], from: usize) -> usize {
    b[from..].iter().position(|&c| c == b'\n').map_or(b.len(), |n| from + n)
}
