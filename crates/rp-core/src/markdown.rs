//! Markdown made ready for the preview: the few things GitHub and Obsidian show that the preview's
//! Markdown view does not know, rewritten into Markdown it does know, and the places that links
//! inside the document point to (`#heading`, footnotes).
//!
//! - Front matter (YAML between `---` lines, TOML between `+++` lines, at the very start) becomes
//!   a table of its keys and values, as GitHub shows it, instead of a rule and a heading.
//! - An alert with words after its marker (Obsidian's `> [!tip] Title`, or `> [!tip]-` for one
//!   that folds) gets a marker of its own, `[!tip-t0]`, whose title the preview looks up in
//!   [`Prepared::titles`]; so does one with no text under it. The view draws only a bare marker.
//! - Footnotes (`[^1]` and `[^1]: text`) become raised numbers linked to a list at the end, each
//!   with a link back, as on GitHub. The view would show them as `[1]` and `[1]: text` in place.
//!
//! Nothing inside fenced code blocks changes. The preview reads the result only; the document
//! itself is never touched.
//!
//! [`html`] makes a web page of it (File › Export › HTML Document).

pub mod html;

/// The alerts, as their markers are written (any letter case): GitHub's five and Obsidian's `info`.
pub const ALERT_KINDS: [&str; 6] = ["note", "info", "tip", "important", "warning", "caution"];

/// The text the preview shows, with what it needs to draw and follow it.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Prepared {
    pub text: String,
    /// Alerts with a marker of their own: `[!kind-tN]` in `text` is `titles[N]`.
    pub titles: Vec<AlertTitle>,
    /// What `#id` links point to: (id, byte offset in `text`). Headings (GitHub's ids), footnotes
    /// (`fn-N`), their references (`fnref-N`, `fnref-N-2`…) and `<a name>` / `<a id>` anchors.
    pub anchors: Vec<(String, usize)>,
    /// Where each line of the document that is in `text` went: (its byte offset in the document, in
    /// `text`), in order.
    pub lines: Vec<(usize, usize)>,
}

/// An alert's own title (Obsidian), or one with nothing under its marker.
#[derive(Debug, Clone, PartialEq)]
pub struct AlertTitle {
    /// One of [`ALERT_KINDS`].
    pub kind: &'static str,
    /// The words after the marker; `None` keeps the kind's own title.
    pub title: Option<String>,
    /// Whether text follows under the title. Without it the preview adds an invisible line (the
    /// view draws no alert that holds nothing), which the title then covers.
    pub body: bool,
}

impl Prepared {
    /// Where a link's `#fragment` points, if it is in the document. Matches as GitHub does: any
    /// letter case, percent-encoded or not, with or without GitHub's `user-content-` prefix.
    pub fn anchor(&self, fragment: &str) -> Option<usize> {
        let f = percent_decode(fragment.strip_prefix('#').unwrap_or(fragment)).to_lowercase();
        let f = f.strip_prefix("user-content-").unwrap_or(&f);
        self.anchors.iter().find(|(id, _)| id == f).map(|&(_, at)| at)
    }

    /// The place in `text` of a place in the document: in the same line, or in the line before it
    /// for one that moved (a footnote's text, front matter).
    pub fn place(&self, offset: usize) -> usize {
        match self.lines.partition_point(|l| l.0 <= offset).checked_sub(1) {
            Some(i) => {
                let next = self.lines.get(i + 1).map_or(self.text.len(), |l| l.1);
                (self.lines[i].1 + (offset - self.lines[i].0)).min(next.saturating_sub(1).max(self.lines[i].1))
            }
            None => 0,
        }
    }
}

/// The text the preview shows for `source`, a Markdown document.
pub fn prepare(source: &str) -> Prepared {
    let whole = source.len();
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let mut p = Prepared { text: String::with_capacity(source.len() + 256), ..Default::default() };
    let (table, body) = front_matter(source);
    if let Some(table) = table {
        p.text.push_str(&table);
        p.text.push('\n');
    }
    let lines: Vec<&str> = body.split('\n').collect();
    let code = code_lines(&lines);
    let (defs, dropped) = footnote_definitions(&lines, &code);
    // (footnote number → its definition, numbered as first referred to; and how often each was referred to)
    let mut order: Vec<usize> = Vec::new();
    let mut refs: Vec<usize> = vec![0; defs.len()];
    let mut prev_quote = false;
    let mut next = whole - body.len();
    for (i, line) in lines.iter().enumerate() {
        let at = next;
        next += line.len() + 1;
        if dropped[i] {
            continue;
        }
        let line_start = p.text.len();
        p.lines.push((at, line_start));
        if code[i] {
            p.text.push_str(line);
        } else {
            let opens = (!prev_quote).then(|| alert_line(line, &lines[i + 1..], &mut p.titles)).flatten();
            let line = opens.unwrap_or_else(|| line.to_string());
            let line = footnote_references(&line, line_start, &defs, &mut order, &mut refs, &mut p.anchors);
            p.text.push_str(&line);
        }
        prev_quote = line.trim_start().starts_with('>');
        if i + 1 < lines.len() {
            p.text.push('\n');
        }
    }
    footnote_list(&mut p, &defs, &order, &refs);
    heading_anchors(&mut p);
    p
}

// ------------------------------------------------------------------------------- front matter

/// The front matter at the start of `src` as a Markdown table (keys over values, as GitHub shows
/// it), and the text after it. No front matter, or one that never closes: `(None, src)`.
fn front_matter(src: &str) -> (Option<String>, &str) {
    let (fence, toml) = match src.split('\n').next().map(str::trim_end) {
        Some("---") => ("---", false),
        Some("+++") => ("+++", true),
        _ => return (None, src),
    };
    let mut at = src.find('\n').map_or(src.len(), |n| n + 1);
    let start = at;
    loop {
        if at >= src.len() {
            return (None, src);
        }
        let end = src[at..].find('\n').map_or(src.len(), |n| at + n);
        let line = src[at..end].trim_end();
        if line == fence || (!toml && line == "...") {
            let rest = &src[(end + 1).min(src.len())..];
            let pairs = if toml { toml_pairs(&src[start..at]) } else { yaml_pairs(&src[start..at]) };
            return ((!pairs.is_empty()).then(|| table(&pairs)), rest);
        }
        at = end + 1;
    }
}

/// A table with the keys as its head and their values as its one row.
fn table(pairs: &[(String, String)]) -> String {
    let cell = |s: &str| s.replace('|', "\\|");
    let mut out = String::new();
    for row in [0, 1, 2] {
        out.push('|');
        for (k, v) in pairs {
            out.push(' ');
            out.push_str(&match row {
                0 => cell(k),
                1 => "---".into(),
                _ => cell(v),
            });
            out.push_str(" |");
        }
        out.push('\n');
    }
    out
}

/// YAML's top-level keys with their values as one line: a list's items and a nested map's entries
/// joined with commas, a block of text (`|`, `>`) with spaces.
fn yaml_pairs(block: &str) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut text_block = false;
    for line in block.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if !line.starts_with([' ', '\t', '-'])
            && let Some((k, v)) = line.split_once(':')
        {
            let v = v.trim();
            text_block = v.starts_with(['|', '>']);
            let v = if text_block { String::new() } else { scalar(v) };
            pairs.push((unquote(k.trim()).to_string(), v));
        } else if let Some((_, v)) = pairs.last_mut() {
            let item = if text_block { t.to_string() } else { scalar(t.strip_prefix("- ").unwrap_or(t)) };
            if !v.is_empty() {
                v.push_str(if text_block { " " } else { ", " });
            }
            v.push_str(&item);
        }
    }
    pairs
}

/// TOML's `key = value` lines (a table's keys under `[name]` too, as `name.key`).
fn toml_pairs(block: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut section = String::new();
    for line in block.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            section = t.trim_matches(['[', ']']).trim().to_string();
        } else if let Some((k, v)) = t.split_once('=')
            && !t.starts_with('#')
        {
            let k = unquote(k.trim());
            let k = if section.is_empty() { k.to_string() } else { format!("{section}.{k}") };
            pairs.push((k, scalar(v.trim())));
        }
    }
    pairs
}

/// A value as it reads: without quotes, and a `[a, b]` list as `a, b`.
fn scalar(v: &str) -> String {
    match v.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
        Some(list) => list.split(',').map(|s| unquote(s.trim())).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "),
        None => unquote(v).to_string(),
    }
}

fn unquote(s: &str) -> &str {
    for q in ['"', '\''] {
        if let Some(inner) = s.strip_prefix(q).and_then(|s| s.strip_suffix(q)) {
            return inner;
        }
    }
    s
}

// ---------------------------------------------------------------------------------- code

/// Which lines are in fenced code blocks (their fences included), in quotes too.
fn code_lines(lines: &[&str]) -> Vec<bool> {
    let mut code = vec![false; lines.len()];
    let mut fence: Option<(u8, usize)> = None;
    for (i, line) in lines.iter().enumerate() {
        let t = strip_quotes(line).trim_start();
        let run = fence_run(t);
        match fence {
            Some((c, n)) => {
                code[i] = true;
                if run.is_some_and(|(rc, rn)| rc == c && rn >= n) && t.trim_start_matches(c as char).trim().is_empty() {
                    fence = None;
                }
            }
            None => {
                if let Some((c, n)) = run.filter(|&(_, n)| n >= 3) {
                    fence = Some((c, n));
                    code[i] = true;
                }
            }
        }
    }
    code
}

/// The fence character and how many of it open `t`.
fn fence_run(t: &str) -> Option<(u8, usize)> {
    let c = *t.as_bytes().first()?;
    (c == b'`' || c == b'~').then(|| (c, t.bytes().take_while(|&b| b == c).count()))
}

fn strip_quotes(line: &str) -> &str {
    let mut t = line.trim_start();
    while let Some(rest) = t.strip_prefix('>') {
        t = rest.trim_start();
    }
    t
}

fn indent(line: &str) -> usize {
    line.chars().take_while(|c| *c == ' ' || *c == '\t').map(|c| if c == '\t' { 4 } else { 1 }).sum()
}

// ---------------------------------------------------------------------------------- alerts

/// `line` with the marker of its own when it opens an alert that has a title (Obsidian), folds, or
/// holds nothing. Only the first line of a quote at the start of a line opens one, as only such a
/// quote is an alert (`prepare` looks at the line before).
fn alert_line(line: &str, next: &[&str], titles: &mut Vec<AlertTitle>) -> Option<String> {
    let inner = line.strip_prefix('>')?.trim_start().strip_prefix("[!")?;
    let (kind, after) = inner.split_once(']')?;
    let kind = *ALERT_KINDS.iter().find(|k| k.eq_ignore_ascii_case(kind))?;
    let folds = after.starts_with(['+', '-']);
    let title = after.trim_start_matches(['+', '-']).trim();
    // (the alert goes on while lines follow, up to a blank one; a lone ">" adds nothing to it)
    let body = next.iter().take_while(|l| !l.trim().is_empty()).any(|l| !l.trim_start().strip_prefix('>').unwrap_or(l).trim().is_empty());
    if title.is_empty() && !folds && body {
        return None;
    }
    let n = titles.len();
    titles.push(AlertTitle { kind, title: (!title.is_empty()).then(|| plain_inline(title)), body });
    let mut out = format!("> [!{kind}-t{n}]");
    if !body {
        out.push_str("\n> \u{200B}");
    }
    Some(out)
}

// ------------------------------------------------------------------------------- footnotes

/// A footnote's label (lower case) and its text, a line each.
type Def = (String, Vec<String>);

/// The footnote definitions (`[^label]: text`, with the lines under it), and which lines they take.
fn footnote_definitions(lines: &[&str], code: &[bool]) -> (Vec<Def>, Vec<bool>) {
    let mut defs: Vec<Def> = Vec::new();
    let mut dropped = vec![false; lines.len()];
    let mut i = 0;
    while i < lines.len() {
        let Some((label, first)) = (!code[i]).then(|| definition_start(lines[i])).flatten() else {
            i += 1;
            continue;
        };
        dropped[i] = true;
        let mut text = vec![first.to_string()];
        let mut j = i + 1;
        while j < lines.len() {
            let l = lines[j];
            if l.trim().is_empty() {
                // a blank line, then more of the footnote only if it is indented
                let k = (j..lines.len()).find(|&k| !lines[k].trim().is_empty()).unwrap_or(lines.len());
                if k == lines.len() || indent(lines[k]) < 4 {
                    break;
                }
                dropped[j..k].fill(true);
                text.extend(std::iter::repeat_n(String::new(), k - j));
                j = k;
                continue;
            } else if indent(l) >= 4 {
                // (an indented code block in the footnote is the footnote's too)
                text.push(dedent(l, 4).to_string());
            } else if !code[j] && definition_start(l).is_none() && !starts_block(l) {
                // (a lazy line: the paragraph goes on)
                text.push(l.trim().to_string());
            } else {
                break;
            }
            dropped[j] = true;
            j += 1;
        }
        if !defs.iter().any(|(l, _)| *l == label) {
            defs.push((label, text));
        }
        i = j;
    }
    (defs, dropped)
}

/// `[^label]: text` at the start of a line (up to three spaces in): the label in lower case and the text.
fn definition_start(line: &str) -> Option<(String, &str)> {
    if indent(line) > 3 {
        return None;
    }
    let rest = line.trim_start().strip_prefix("[^")?;
    let (label, text) = rest.split_once("]:")?;
    (!label.is_empty() && !label.contains(char::is_whitespace)).then(|| (label.to_lowercase(), text.trim_start()))
}

/// Whether a line starts a block of its own (so it is no lazy continuation of a paragraph).
fn starts_block(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with(['#', '>', '-', '*', '+', '|', '`', '~', '<'])
        || t.split_once(['.', ')']).is_some_and(|(n, _)| !n.is_empty() && n.len() < 10 && n.bytes().all(|b| b.is_ascii_digit()))
}

fn dedent(line: &str, cols: usize) -> &str {
    let mut taken = 0;
    for (i, c) in line.char_indices() {
        if taken >= cols || !(c == ' ' || c == '\t') {
            return &line[i..];
        }
        taken += if c == '\t' { 4 } else { 1 };
    }
    ""
}

/// `line` with each reference to a defined footnote as its raised number, linked to the footnote.
/// `at` is where the line starts in the text, for the references' anchors.
fn footnote_references(
    line: &str,
    at: usize,
    defs: &[Def],
    order: &mut Vec<usize>,
    refs: &mut [usize],
    anchors: &mut Vec<(String, usize)>,
) -> String {
    if defs.is_empty() || !line.contains("[^") {
        return line.to_string();
    }
    let b = line.as_bytes();
    let mut out = String::with_capacity(line.len() + 16);
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' if i + 1 < b.len() => {
                let n = line[i + 1..].chars().next().map_or(1, char::len_utf8);
                out.push_str(&line[i..i + 1 + n]);
                i += 1 + n;
                continue;
            }
            // inline code stays as it is, up to the closing run of as many backticks
            b'`' => {
                let n = b[i..].iter().take_while(|&&c| c == b'`').count();
                let close = "`".repeat(n);
                let end = line[i + n..].find(&close).map_or(i + n, |e| i + n + e + n);
                out.push_str(&line[i..end]);
                i = end;
                continue;
            }
            b'[' if b.get(i + 1) == Some(&b'^') => {
                if let Some(e) = line[i + 2..].find(']') {
                    let label = line[i + 2..i + 2 + e].to_lowercase();
                    let after = b.get(i + 3 + e).copied();
                    if let Some(d) = defs.iter().position(|(l, _)| *l == label)
                        && !label.contains(char::is_whitespace)
                        && after != Some(b':')
                        && after != Some(b'(')
                    {
                        let num = order.iter().position(|&o| o == d).unwrap_or_else(|| {
                            order.push(d);
                            order.len() - 1
                        }) + 1;
                        refs[d] += 1;
                        let id = if refs[d] == 1 { format!("fnref-{num}") } else { format!("fnref-{num}-{}", refs[d]) };
                        anchors.push((id, at + out.len()));
                        out.push_str(&format!("[{}](#fn-{num})", superscript(num)));
                        i += 3 + e;
                        continue;
                    }
                }
            }
            _ => {}
        }
        let n = line[i..].chars().next().map_or(1, char::len_utf8);
        out.push_str(&line[i..i + n]);
        i += n;
    }
    out
}

/// The footnotes, numbered, after a rule at the end; each links back to where it was referred to.
fn footnote_list(p: &mut Prepared, defs: &[Def], order: &[usize], refs: &[usize]) {
    if order.is_empty() {
        return;
    }
    if !p.text.ends_with('\n') {
        p.text.push('\n');
    }
    p.text.push_str("\n---\n\n");
    for (ix, &d) in order.iter().enumerate() {
        let num = ix + 1;
        p.anchors.push((format!("fn-{num}"), p.text.len()));
        let prefix = format!("{num}. ");
        let pad = " ".repeat(prefix.len());
        let backs: String = (1..=refs[d])
            .map(|k| if k == 1 { format!(" [↩](#fnref-{num})") } else { format!(" [↩{}](#fnref-{num}-{k})", superscript(k)) })
            .collect();
        let mut text = defs[d].1.clone();
        while text.len() > 1 && text.last().is_some_and(|l| l.trim().is_empty()) {
            text.pop();
        }
        // (after a code block the links back are a line of their own, not more code)
        if text.last().is_some_and(|l| fence_run(l.trim_start()).is_some_and(|(_, n)| n >= 3)) {
            text.push(String::new());
            text.push(backs.trim_start().to_string());
        } else if let Some(last) = text.last_mut() {
            last.push_str(&backs);
        }
        for (k, l) in text.iter().enumerate() {
            p.text.push_str(if k == 0 {
                &prefix
            } else if l.is_empty() {
                ""
            } else {
                &pad
            });
            p.text.push_str(l);
            p.text.push('\n');
        }
    }
}

fn superscript(n: usize) -> String {
    const DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    n.to_string().bytes().map(|b| DIGITS[(b - b'0') as usize]).collect()
}

// --------------------------------------------------------------------------------- anchors

/// The ids of the headings (GitHub's: lower case, punctuation dropped, spaces as hyphens, `-1`, `-2`…
/// after repeats) and of `<a name>` / `<a id>` anchors, where they are in the text.
fn heading_anchors(p: &mut Prepared) {
    let lines: Vec<&str> = p.text.split('\n').collect();
    let code = code_lines(&lines);
    let mut seen: Vec<String> = Vec::new();
    let mut at = 0;
    let mut found = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let start = at;
        at += line.len() + 1;
        if code[i] {
            continue;
        }
        let heading = atx_heading(line).or_else(|| {
            let next = lines.get(i + 1).filter(|_| !code.get(i + 1).copied().unwrap_or(true))?;
            let n = next.trim();
            let underline = indent(next) < 4 && !n.is_empty() && (n.bytes().all(|b| b == b'=') || n.bytes().all(|b| b == b'-'));
            (underline && !line.trim().is_empty() && indent(line) < 4 && !starts_block(line)).then(|| line.trim())
        });
        if let Some(text) = heading {
            let base = slug(&plain_inline(text));
            let count = seen.iter().filter(|s| **s == base).count();
            seen.push(base.clone());
            found.push((if count == 0 { base } else { format!("{base}-{count}") }, start));
        }
        let mut rest = *line;
        while let Some(ix) = rest.find("<a ") {
            let tag = &rest[ix..rest[ix..].find('>').map_or(rest.len(), |e| ix + e)];
            if let Some(id) = attr(tag, "name").or_else(|| attr(tag, "id")) {
                found.push((id.to_lowercase(), start));
            }
            rest = &rest[ix + 3..];
        }
    }
    p.anchors.extend(found);
}

/// The text of an ATX heading line (`## Title ##`).
fn atx_heading(line: &str) -> Option<&str> {
    if indent(line) > 3 {
        return None;
    }
    let t = line.trim_start();
    let hashes = t.bytes().take_while(|&b| b == b'#').count();
    let rest = &t[hashes..];
    if !(1..=6).contains(&hashes) || !(rest.is_empty() || rest.starts_with([' ', '\t'])) {
        return None;
    }
    let rest = rest.trim();
    let closed = rest.trim_end_matches('#');
    Some(if closed.is_empty() || closed.ends_with([' ', '\t']) { closed.trim_end() } else { rest })
}

/// GitHub's id for a heading's text.
fn slug(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == '_')
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

/// The words of a piece of Markdown as they show: links and pictures as their text, without the
/// marks for bold, italic, code and strikethrough, and without HTML tags.
fn plain_inline(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix("![").or_else(|| rest.strip_prefix('['))
            && let Some(close) = r.find("](")
            && let Some(end) = r[close..].find(')')
        {
            out.push_str(&plain_inline(&r[..close]));
            rest = &r[close + end + 1..];
            continue;
        }
        if rest.starts_with('<')
            && let Some(end) = rest.find('>')
            && rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/')
        {
            rest = &rest[end + 1..];
            continue;
        }
        let c = rest.chars().next().unwrap_or_default();
        if !matches!(c, '*' | '`' | '~') {
            out.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    out.trim().to_string()
}

/// An attribute's value in an HTML tag's text (`a name="x"`), quoted or not.
fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name).map(|i| i + from) {
        let rest = tag[i + name.len()..].trim_start();
        if lower.as_bytes().get(i.wrapping_sub(1)).is_some_and(u8::is_ascii_whitespace)
            && let Some(v) = rest.strip_prefix('=')
        {
            let v = v.trim_start();
            return match v.chars().next() {
                Some(q @ ('"' | '\'')) => v[1..].find(q).map(|e| v[1..1 + e].to_string()),
                _ => v.split(|c: char| c.is_whitespace() || c == '>').next().map(str::to_string),
            };
        }
        from = i + name.len();
    }
    None
}

/// `%XX` sequences decoded (as UTF-8); anything else as it is.
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_in_the_document_is_found_in_the_preview_s_text() {
        let src = "---\ntitle: x\n---\n# One\n\n[^1]: note\n\ntext[^1] and more\nlast";
        let p = prepare(src);
        let find = |s: &str| p.text[p.place(src.find(s).unwrap())..].starts_with(s);
        assert!(find("# One") && find("text") && find("last"));
        // in what moved or is not there: some place before it, never past the end
        assert!(p.place(src.find("note").unwrap()) <= p.text.find("text").unwrap());
        assert_eq!(p.place(0), 0);
        assert!(p.place(src.len()) <= p.text.len());
        assert_eq!(prepare("").place(5), 0);
    }

    #[test]
    fn plain_text_is_left_alone() {
        let md = "# Title\n\nSome *text* with `[^1]` and a [link](x.md).\n\n> [!NOTE]\n> Body.\n";
        let p = prepare(md);
        assert_eq!(p.text, md);
        assert!(p.titles.is_empty());
        assert_eq!(p.anchor("#title"), Some(0));
    }

    #[test]
    fn yaml_front_matter_becomes_a_table() {
        let md = "---\ntitle: \"My page\"\ntags: [a, b]\nauthors:\n  - Ann\n  - Bob\nabout: |\n  Two\n  lines\n---\n# Body\n";
        let p = prepare(md);
        assert_eq!(
            p.text,
            "| title | tags | authors | about |\n| --- | --- | --- | --- |\n| My page | a, b | Ann, Bob | Two lines |\n\n# Body\n"
        );
        assert_eq!(p.anchor("body"), p.text.find("# Body"));
    }

    #[test]
    fn toml_front_matter_and_pipes() {
        let p = prepare("+++\ntitle = 'a|b'\n[extra]\nx = 1\n+++\ntext\n");
        assert_eq!(p.text, "| title | extra.x |\n| --- | --- |\n| a\\|b | 1 |\n\ntext\n");
    }

    #[test]
    fn a_rule_at_the_start_is_no_front_matter() {
        assert_eq!(prepare("---\nno end").text, "---\nno end");
        // (an empty front matter is hidden)
        assert_eq!(prepare("---\n---\ntext").text, "text");
    }

    #[test]
    fn obsidian_titles_get_a_marker_of_their_own() {
        let p = prepare("> [!tip] Use **this**\n> Body.\n\n> [!Warning]-\n> Folded.\n\n> [!note] Title only\n\n> [!NOTE]\n> Plain.\n");
        assert_eq!(p.text, "> [!tip-t0]\n> Body.\n\n> [!warning-t1]\n> Folded.\n\n> [!note-t2]\n> \u{200B}\n\n> [!NOTE]\n> Plain.\n");
        assert_eq!(
            p.titles,
            vec![
                AlertTitle { kind: "tip", title: Some("Use this".into()), body: true },
                AlertTitle { kind: "warning", title: None, body: true },
                AlertTitle { kind: "note", title: Some("Title only".into()), body: false },
            ]
        );
        // unknown kinds and quotes inside lists or code stay as they are
        for md in ["> [!todo] Later\n", "- item\n  > [!tip] Nested\n", "```\n> [!tip] Code\n```\n"] {
            assert_eq!(prepare(md).text, md);
        }
    }

    #[test]
    fn footnotes_are_numbered_and_listed_at_the_end() {
        let md = "Second[^b] and first[^a], again[^b].\n\n[^a]: Note A\n    more A\n[^b]: Note *B*\n\nAfter.\n\n`[^a]` stays, [^x] too.\n";
        let p = prepare(md);
        assert_eq!(
            p.text,
            "Second[¹](#fn-1) and first[²](#fn-2), again[¹](#fn-1).\n\n\nAfter.\n\n`[^a]` stays, [^x] too.\n\n---\n\n\
             1. Note *B* [↩](#fnref-1) [↩²](#fnref-1-2)\n2. Note A\n   more A [↩](#fnref-2)\n"
        );
        assert_eq!(p.anchor("#fn-2"), p.text.find("2. Note A"));
        assert_eq!(p.anchor("fnref-1"), p.text.find("[¹]"));
        assert_eq!(p.anchor("fnref-1-2"), p.text.rfind("[¹]"));
    }

    #[test]
    fn a_footnote_ending_in_code_links_back_on_a_line_of_its_own() {
        let p = prepare("x[^1]\n\n[^1]: Code:\n\n    ```\n    a\n    ```\n");
        assert!(p.text.ends_with("1. Code:\n\n   ```\n   a\n   ```\n\n   [↩](#fnref-1)\n"), "{}", p.text);
    }

    #[test]
    fn heading_ids_follow_github() {
        let p = prepare(
            "# Hello, *World*!\n\nSetext\n======\n\n## Hello World\n\n### `code` & [link](u)\n\n<a name=\"Here\"></a>\n\n```\n# not a heading\n```\n",
        );
        let ids: Vec<&str> = p.anchors.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["hello-world", "setext", "hello-world-1", "code--link", "here"]);
        assert_eq!(p.anchor("#Hello-World-1"), p.text.find("## Hello"));
        assert_eq!(p.anchor("#user-content-here"), p.text.find("<a"));
        assert_eq!(prepare("# Zażółć gęślą").anchor("za%C5%BC%C3%B3%C5%82%C4%87-g%C4%99%C5%9Bl%C4%85"), Some(0));
    }
}
