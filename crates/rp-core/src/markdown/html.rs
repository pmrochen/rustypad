//! A Markdown document as a web page (File › Export › HTML Document): one file that holds all it
//! needs, and looks like the preview in light and in dark, whichever the browser is set to.
//!
//! It starts from the text of the preview ([`prepare`](super::prepare)), so front matter, alerts,
//! footnotes and the ids of the headings are the same in both. What needs the app comes through
//! [`Options`]: the alerts' titles in the user's language and their icons, the colours of code, and
//! the pictures, which go into the page so that it can be moved or sent alone.
//!
//! HTML in the document stays HTML (GitHub's README files centre their pictures with it), but a page
//! made from somebody else's text must not run anything: the tags GitHub does not let through are
//! shown as text, and the page's own policy forbids scripts, the ones in attributes and
//! `javascript:` links too.
//!
//! The same document, or a part of it, for the clipboard ([`fragment`]) goes into an email or a word
//! processor, which drops the style sheet and has no place for links inside the document: the looks
//! are on the elements, in the light theme's colours, and only links to the web stay links.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::ops::Range;

use markdown::mdast::{AlignKind, Node};

use super::{ALERT_KINDS, AlertTitle, Prepared, percent_decode, prepare};
use crate::html::{CODE_FONTS, LINE, PANEL, TABLE, Token, attribute, coloured, document, escape};

/// Deeper than this, blocks and marks in one another become plain text: each level is a call.
const MAX_DEPTH: usize = 100;

/// Tags shown as text: GFM's list (they change how all that follows is read), and those that load
/// or change something outside the document's own place in the page.
const FILTERED: [&str; 18] = [
    "title",
    "textarea",
    "style",
    "xmp",
    "iframe",
    "noembed",
    "noframes",
    "script",
    "plaintext",
    "base",
    "meta",
    "link",
    "object",
    "embed",
    "applet",
    "frame",
    "frameset",
    "template",
];

/// The looks of a fragment's elements, as the page's style sheet has them.
mod look {
    pub const QUOTE: &str = "margin:0 0 1em 0;padding:0 1em;color:#59636e";
    pub const TASK: &str = "list-style:none";
    pub const PICTURE: &str = "max-width:100%";
}

/// The colour of an alert's bar and title in the light theme.
fn alert_colour(kind: &str) -> &'static str {
    match kind {
        "tip" => "#1a7f37",
        "important" => "#8250df",
        "warning" => "#9a6700",
        "caution" => "#d1242f",
        _ => "#0969da",
    }
}

/// What the app gives the page.
pub struct Options<'a> {
    /// The page's title when the document has no first-level heading (its file's name).
    pub title: &'a str,
    /// The title and the icon (an SVG) of an alert of this kind (one of [`ALERT_KINDS`]).
    pub alert: &'a dyn Fn(&str) -> (String, String),
    /// The coloured pieces of a block of code in this language, in order: classes for a page,
    /// declarations for a fragment.
    pub code: &'a dyn Fn(&str, &str) -> Vec<Token>,
    /// A picture's content as a `data:` URL; `None` leaves the address as it is.
    pub picture: &'a dyn Fn(&str) -> Option<String>,
    /// The CSS rules of the classes `code` gives, asked for once all code was seen.
    pub code_css: &'a dyn Fn() -> String,
}

/// The page for `source`, a Markdown document.
pub fn page(source: &str, options: &Options) -> String {
    let (title, body) = write(source, options, false);
    let title = title.filter(|t| !t.is_empty()).unwrap_or_else(|| options.title.to_string());
    document(&title, "", &[&(options.code_css)()], &body)
}

/// `source`, a Markdown document or a part of one, for the clipboard.
pub fn fragment(source: &str, options: &Options) -> String {
    write(source, options, true).1.trim_end().to_string()
}

/// The first first-level heading, and the document's blocks as HTML.
fn write(source: &str, options: &Options, fragment: bool) -> (Option<String>, String) {
    let prepared = prepare(source);
    let tree = markdown::to_mdast(&prepared.text, &markdown::ParseOptions::gfm()).ok();
    let mut anchors: HashMap<usize, Vec<&str>> = HashMap::new();
    for (id, at) in &prepared.anchors {
        anchors.entry(*at).or_default().push(id);
    }
    let mut w = Writer {
        prepared: &prepared,
        options,
        fragment,
        links: HashMap::new(),
        anchors,
        ids: HashMap::new(),
        known: HashSet::new(),
        title: None,
        out: String::with_capacity(source.len() * 2),
    };
    if let Some(tree) = &tree {
        w.look_through(tree, 0);
        for node in tree.children().into_iter().flatten() {
            w.top(node);
        }
    }
    (w.title.take(), w.out)
}

/// What a part of a Markdown document is, for the clipboard ([`parts`]).
#[derive(Debug, PartialEq)]
pub enum Part {
    /// Markdown to be made into a fragment: the part with what it needs from elsewhere in the document.
    Markdown(String),
    /// It lies in a code block (`lang` its language, `from` where its code begins) or in code within a
    /// line: the signs in it are not Markdown's.
    Code { lang: String, from: usize },
}

/// What each of `ranges` of a document is. A part is read on its own, so it gets the definitions of the
/// document's reference links (`[name]: address`, which show nothing), and the beginning of the code
/// block that it starts in.
pub fn parts(source: &str, ranges: &[Range<usize>]) -> Vec<Part> {
    fn collect<'n>(node: &'n Node, source: &str, depth: usize, links: &mut String, code: &mut Vec<&'n Node>) {
        match (node, node.position()) {
            (Node::Definition(_), Some(p)) => {
                // (one written over several lines in a quote has the quote's signs in it: left out)
                if let Some(text) = source.get(p.start.offset..p.end.offset).filter(|t| !t.contains('\n')) {
                    links.push_str(text);
                    links.push('\n');
                }
            }
            (Node::Code(_) | Node::InlineCode(_), Some(_)) => code.push(node),
            _ => {}
        }
        if depth < MAX_DEPTH {
            node.children().into_iter().flatten().for_each(|c| collect(c, source, depth + 1, links, code));
        }
    }
    let (mut links, mut code) = (String::new(), Vec::new());
    // (all of it needs nothing from elsewhere, and a large document takes a while to parse)
    let tree = match ranges {
        [all] if *all == (0..source.len()) => None,
        _ => markdown::to_mdast(source, &markdown::ParseOptions::gfm()).ok(),
    };
    if let Some(tree) = &tree {
        collect(tree, source, 0, &mut links, &mut code);
    }
    if !links.is_empty() {
        links.push('\n');
    }
    let part = |range: &Range<usize>| {
        let piece = source.get(range.clone()).unwrap_or_default();
        let mut before = "";
        for node in &code {
            let Some(p) = node.position() else { continue };
            let (start, end) = (p.start.offset, p.end.offset);
            if range.start < start || range.start >= end {
                continue;
            }
            let Node::Code(c) = node else {
                // within a line, the ticks not both in it
                if range.end <= end && *range != (start..end) {
                    return Part::Code { lang: String::new(), from: range.start };
                }
                continue;
            };
            // its code is between the fences (an indented block has none, one left open no last one)
            let block = &source[start..end];
            let fence = ["```", "~~~"].into_iter().find(|f| block.starts_with(f));
            let from = if fence.is_some() { block.find('\n').map_or(end, |n| start + n + 1) } else { start };
            let last = block.rfind('\n').map_or(start, |n| start + n + 1);
            let is_fence = |line: &str| fence.is_some_and(|f| line.trim_start_matches([' ', '>']).starts_with(f));
            let to = if last >= from && is_fence(&source[last..end]) { last } else { end };
            if range.start < from {
                // the opening line, or a part of it
                if range.start > start && range.end < from {
                    return Part::Code { lang: String::new(), from: range.start };
                }
            } else if range.end <= to {
                return Part::Code { lang: c.lang.clone().unwrap_or_default(), from };
            } else if from > start && range.start < to {
                before = &source[start..from];
            }
        }
        let links = if piece.contains('[') { links.as_str() } else { "" };
        Part::Markdown(format!("{links}{before}{piece}"))
    };
    ranges.iter().map(part).collect()
}

/// The HTML of a piece of one line without the paragraph around it, to be pasted within a sentence:
/// with the spaces at its ends, which HTML would leave out. None: it is more than a paragraph.
pub fn within_a_line(piece: &str, html: &str) -> Option<String> {
    let inner = html.strip_prefix("<p>")?.strip_suffix("</p>")?;
    if piece.contains('\n') || inner.contains("<p>") {
        return None;
    }
    let space = |there: bool| if there { "&nbsp;" } else { "" };
    Some(format!("{}{inner}{}", space(piece.starts_with([' ', '\t'])), space(piece.ends_with([' ', '\t']))))
}

struct Writer<'a> {
    prepared: &'a Prepared,
    options: &'a Options<'a>,
    /// For the clipboard.
    fragment: bool,
    /// Link reference definitions: the first of each name counts.
    links: HashMap<String, (String, Option<String>)>,
    /// The places links can point to, by where they are in the text.
    anchors: HashMap<usize, Vec<&'a str>>,
    /// The ids the page gives, by the place in the text of what has them, and all of them.
    ids: HashMap<usize, &'a str>,
    known: HashSet<&'a str>,
    /// The first first-level heading.
    title: Option<String>,
    out: String,
}

impl<'a> Writer<'a> {
    /// What must be known before anything is written: links can point to what comes after them.
    fn look_through(&mut self, node: &Node, depth: usize) {
        match node {
            Node::Definition(d) => {
                self.links.entry(d.identifier.clone()).or_insert_with(|| (d.url.clone(), d.title.clone()));
            }
            Node::Heading(h) => {
                if h.depth == 1 && self.title.is_none() {
                    self.title = Some(plain(node, 0).split_whitespace().collect::<Vec<_>>().join(" "));
                }
                self.know_id(node, |_| true);
            }
            Node::Link(_) => self.know_id(node, |id| id.starts_with("fnref-")),
            Node::ListItem(_) => self.know_id(node, |id| id.starts_with("fn-")),
            _ => {}
        }
        if depth < MAX_DEPTH {
            for c in node.children().into_iter().flatten() {
                self.look_through(c, depth + 1);
            }
        }
    }

    fn know_id(&mut self, node: &Node, wanted: impl Fn(&str) -> bool) {
        let Some(at) = start(node) else { return };
        // (a heading's place is its line's, up to three spaces before the heading)
        let text = &self.prepared.text;
        let place = match node {
            Node::Heading(_) => at - text[..at].bytes().rev().take_while(|&b| b == b' ').count(),
            _ => at,
        };
        if let Some(id) = self.anchors.get(&place).and_then(|ids| ids.iter().find(|id| wanted(id))) {
            self.ids.insert(at, id);
            self.known.insert(id);
        }
    }

    /// An element's opening tag; a fragment's has its look.
    fn open(&mut self, tag: &str, look: &str) {
        let _ = write!(self.out, "<{tag}");
        self.look(look);
        self.out.push('>');
    }

    fn look(&mut self, look: &str) {
        if self.fragment {
            attribute("style", look, &mut self.out);
        }
    }

    fn id(&self, node: &Node) -> Option<&'a str> {
        self.ids.get(&start(node)?).copied()
    }

    /// A block of the document itself: only there is a quote an alert, as on GitHub.
    fn top(&mut self, node: &Node) {
        if let Node::Blockquote(q) = node
            && let Some((kind, own, first)) = self.alert(&q.children)
        {
            let (title, icon) = (self.options.alert)(kind);
            if self.fragment {
                // (no icon: few programs take an SVG)
                let colour = alert_colour(kind);
                self.open("blockquote", &format!("margin:0 0 1em 0;padding:4px 1em;border-left:4px solid {colour}"));
                self.out.push('\n');
                self.open("p", &format!("color:{colour};font-weight:600"));
            } else {
                let _ = write!(self.out, "<div class=\"alert {kind}\">\n<p class=\"alert-title\">{icon}");
            }
            let title = own.and_then(|t| t.title.clone()).unwrap_or(title);
            escape(&title, &mut self.out);
            self.out.push_str("</p>\n");
            // (an alert of a title only holds an invisible line)
            if own.is_none_or(|t| t.body) {
                if let Some((text, rest)) = first {
                    self.out.push_str("<p>");
                    escape(text, &mut self.out);
                    self.inlines(rest, 1);
                    self.out.push_str("</p>\n");
                }
                self.blocks(&q.children[1..], 1);
            }
            self.out.push_str(if self.fragment { "</blockquote>\n" } else { "</div>\n" });
            return;
        }
        self.block(node, 0);
    }

    /// Whether a quote's blocks are an alert: its kind, its own title, and what of its first paragraph
    /// follows the marker (`None` when the marker is all of it).
    #[allow(clippy::type_complexity)]
    fn alert<'n>(&self, blocks: &'n [Node]) -> Option<(&'static str, Option<&'a AlertTitle>, Option<(&'n str, &'n [Node])>)> {
        let Some(Node::Paragraph(p)) = blocks.first() else { return None };
        let Some(Node::Text(t)) = p.children.first() else { return None };
        let (name, rest) = t.value.strip_prefix("[!")?.split_once(']')?;
        let (kind, own) = match name.rsplit_once("-t").and_then(|(kind, n)| Some((kind, n.parse::<usize>().ok()?))) {
            Some((kind, n)) => (kind, Some(self.prepared.titles.get(n)?)),
            None => (name, None),
        };
        let kind = *ALERT_KINDS.iter().find(|k| k.eq_ignore_ascii_case(kind))?;
        let after = &p.children[1..];
        // (the marker is alone on its line)
        let rest = rest.trim_start_matches([' ', '\t']);
        let first = match (rest.strip_prefix('\n'), after) {
            (Some(text), _) => Some((text, after)),
            (None, []) if rest.is_empty() => None,
            (None, [Node::Break(_), after @ ..]) if rest.is_empty() => Some(("", after)),
            _ => return None,
        };
        Some((kind, own, first))
    }

    fn blocks(&mut self, nodes: &[Node], depth: usize) {
        for n in nodes {
            self.block(n, depth);
        }
    }

    fn block(&mut self, node: &Node, depth: usize) {
        if depth > MAX_DEPTH {
            self.as_text(node);
            return;
        }
        let depth = depth + 1;
        match node {
            Node::Paragraph(p) => {
                self.out.push_str("<p>");
                self.inlines(&p.children, depth);
                self.out.push_str("</p>\n");
            }
            Node::Heading(h) => {
                let _ = write!(self.out, "<h{}", h.depth);
                self.id_attribute(node);
                self.out.push('>');
                self.inlines(&h.children, depth);
                let _ = writeln!(self.out, "</h{}>", h.depth);
            }
            Node::Blockquote(q) => {
                self.open("blockquote", &format!("{};border-left:4px solid {LINE}", look::QUOTE));
                self.out.push('\n');
                self.blocks(&q.children, depth);
                self.out.push_str("</blockquote>\n");
            }
            Node::List(l) => {
                let tag = if l.ordered { "ol" } else { "ul" };
                let _ = write!(self.out, "<{tag}");
                if let Some(n) = l.start.filter(|&n| l.ordered && n != 1) {
                    let _ = write!(self.out, " start=\"{n}\"");
                }
                self.out.push_str(">\n");
                // (paragraphs in a list without blank lines between its items are not set apart)
                let loose = l.spread || l.children.iter().any(|c| matches!(c, Node::ListItem(i) if i.spread));
                for c in &l.children {
                    self.item(c, loose, depth);
                }
                let _ = writeln!(self.out, "</{tag}>");
            }
            Node::Code(c) => {
                self.open(
                    "pre",
                    &format!("font-family:{CODE_FONTS};font-size:10pt;padding:12px;background-color:{PANEL};white-space:pre-wrap"),
                );
                self.out.push_str("<code>");
                let lang = c.lang.as_deref().unwrap_or_default();
                let tokens = if lang.is_empty() { Vec::new() } else { (self.options.code)(lang, &c.value) };
                coloured(&c.value, 0..c.value.len(), &tokens, if self.fragment { "style" } else { "class" }, &mut self.out);
                self.out.push_str("</code></pre>\n");
            }
            Node::Table(t) => {
                if !self.fragment {
                    self.out.push_str("<div class=\"table\">");
                }
                self.out.push_str(if self.fragment { TABLE } else { "<table>" });
                self.out.push('\n');
                for (i, row) in t.children.iter().enumerate() {
                    let cell = if i == 0 { "th" } else { "td" };
                    self.out.push_str(match i {
                        0 => "<thead>\n<tr>",
                        1 => "<tbody>\n<tr>",
                        _ => "<tr>",
                    });
                    for (k, c) in row.children().into_iter().flatten().enumerate() {
                        let mut look = match t.align.get(k) {
                            Some(AlignKind::Left) => "text-align: left",
                            Some(AlignKind::Center) => "text-align: center",
                            Some(AlignKind::Right) => "text-align: right",
                            _ => "",
                        }
                        .to_string();
                        if self.fragment {
                            let _ = write!(look, "{}border:1px solid {LINE}", if look.is_empty() { "" } else { ";" });
                            if i == 0 {
                                let _ = write!(look, ";background-color:{PANEL}");
                            }
                        }
                        let _ = write!(self.out, "<{cell}");
                        if !look.is_empty() {
                            attribute("style", &look, &mut self.out);
                        }
                        self.out.push('>');
                        self.inlines(c.children().map_or(&[], Vec::as_slice), depth);
                        let _ = write!(self.out, "</{cell}>");
                    }
                    self.out.push_str("</tr>\n");
                    if i == 0 {
                        self.out.push_str("</thead>\n");
                    }
                }
                self.out.push_str(if t.children.len() > 1 { "</tbody>\n</table>" } else { "</table>" });
                self.out.push_str(if self.fragment { "\n" } else { "</div>\n" });
            }
            Node::ThematicBreak(_) => self.out.push_str("<hr>\n"),
            Node::Html(h) => {
                let html = self.html(&h.value);
                self.out.push_str(&html);
                self.out.push('\n');
            }
            // (a link's address: nothing to show)
            Node::Definition(_) => {}
            other => self.inline(other, depth),
        }
    }

    fn item(&mut self, node: &Node, loose: bool, depth: usize) {
        let Node::ListItem(item) = node else { return };
        self.out.push_str("<li");
        if item.checked.is_some() {
            if self.fragment {
                self.look(look::TASK);
            } else {
                self.out.push_str(" class=\"task\"");
            }
        }
        self.id_attribute(node);
        self.out.push('>');
        if let Some(checked) = item.checked {
            // (a text has no place for a check box: its letter)
            self.out.push_str(match (self.fragment, checked) {
                (false, true) => "<input type=\"checkbox\" disabled checked> ",
                (false, false) => "<input type=\"checkbox\" disabled> ",
                (true, true) => "☑ ",
                (true, false) => "☐ ",
            });
        }
        for (i, c) in item.children.iter().enumerate() {
            match c {
                Node::Paragraph(p) if !loose => {
                    if i > 0 {
                        self.out.push('\n');
                    }
                    self.inlines(&p.children, depth + 1);
                }
                _ => {
                    if i == 0 || !loose {
                        self.out.push('\n');
                    }
                    self.block(c, depth);
                }
            }
        }
        self.out.push_str("</li>\n");
    }

    fn inlines(&mut self, nodes: &[Node], depth: usize) {
        for n in nodes {
            self.inline(n, depth);
        }
    }

    fn inline(&mut self, node: &Node, depth: usize) {
        if depth > MAX_DEPTH {
            self.as_text(node);
            return;
        }
        let depth = depth + 1;
        let within = |this: &mut Self, tag: &str, children: &[Node]| {
            let _ = write!(this.out, "<{tag}>");
            this.inlines(children, depth);
            let _ = write!(this.out, "</{tag}>");
        };
        match node {
            Node::Text(t) => escape(&t.value, &mut self.out),
            Node::Emphasis(e) => within(self, "em", &e.children),
            Node::Strong(s) => within(self, "strong", &s.children),
            Node::Delete(d) => within(self, "del", &d.children),
            Node::InlineCode(c) => {
                self.open("code", &format!("font-family:{CODE_FONTS};background-color:{PANEL}"));
                escape(&c.value, &mut self.out);
                self.out.push_str("</code>");
            }
            Node::Break(_) => self.out.push_str("<br>\n"),
            Node::Html(h) => {
                let html = self.html(&h.value);
                self.out.push_str(&html);
            }
            Node::Link(l) => {
                // a footnote's number: raised by the page rather than by its letters
                if self.fragment && self.ids.contains_key(&start(node).unwrap_or(usize::MAX)) && l.url.starts_with("#fn-") {
                    let _ = write!(self.out, "<sup>{}</sup>", &l.url[4..]);
                    return;
                }
                // (the way back from a footnote leads nowhere outside the page)
                if self.fragment && l.url.starts_with("#fnref-") {
                    return;
                }
                if let (Some(id), Some(n)) = (self.id(node), l.url.strip_prefix("#fn-")) {
                    let _ = write!(self.out, "<sup><a href=\"#fn-{n}\" id=\"{id}\">{n}</a></sup>");
                    return;
                }
                self.link(&l.url, l.title.as_deref(), &l.children, depth);
            }
            Node::LinkReference(l) => match self.links.get(&l.identifier).cloned() {
                Some((url, title)) => self.link(&url, title.as_deref(), &l.children, depth),
                None => self.as_text(node),
            },
            Node::Image(i) => self.image(&i.url, &i.alt, i.title.as_deref()),
            Node::ImageReference(i) => match self.links.get(&i.identifier).cloned() {
                Some((url, title)) => self.image(&url, &i.alt, title.as_deref()),
                None => self.as_text(node),
            },
            // (not made by the syntax used here; a later parser's additions show as written)
            other => self.as_text(other),
        }
    }

    fn link(&mut self, url: &str, title: Option<&str>, children: &[Node], depth: usize) {
        if self.fragment && !on_the_web(url) {
            self.inlines(children, depth);
            return;
        }
        self.out.push_str("<a");
        if !scripted(url) {
            let url = self.target(url);
            attribute("href", &url, &mut self.out);
        }
        if let Some(t) = title {
            attribute("title", t, &mut self.out);
        }
        self.out.push('>');
        self.inlines(children, depth);
        self.out.push_str("</a>");
    }

    /// A link's address. `#Heading` finds the heading as it does in the preview and on GitHub (any
    /// letter case, with or without GitHub's prefix), so it is written as the page's own id.
    fn target(&self, url: &str) -> String {
        let Some(fragment) = url.strip_prefix('#') else { return url.to_string() };
        let wanted = percent_decode(fragment).to_lowercase();
        let wanted = wanted.strip_prefix("user-content-").unwrap_or(&wanted);
        if self.known.contains(wanted) { format!("#{wanted}") } else { url.to_string() }
    }

    fn image(&mut self, url: &str, alt: &str, title: Option<&str>) {
        self.out.push_str("<img");
        attribute("src", &(self.options.picture)(url).unwrap_or_else(|| url.to_string()), &mut self.out);
        attribute("alt", alt, &mut self.out);
        if let Some(t) = title {
            attribute("title", t, &mut self.out);
        }
        self.look(look::PICTURE);
        self.out.push('>');
    }

    fn id_attribute(&mut self, node: &Node) {
        if let Some(id) = self.id(node).filter(|_| !self.fragment) {
            attribute("id", id, &mut self.out);
        }
    }

    /// A part of the document as it is written.
    fn as_text(&mut self, node: &Node) {
        if let Some(p) = node.position() {
            escape(self.prepared.text.get(p.start.offset..p.end.offset).unwrap_or_default(), &mut self.out);
        }
    }

    /// The document's own HTML: filtered tags as text, and its pictures in the page.
    fn html(&self, html: &str) -> String {
        let mut out = String::with_capacity(html.len());
        let mut rest = html;
        while let Some(i) = rest.find('<') {
            out.push_str(&rest[..i]);
            rest = &rest[i..];
            let name = rest[1..].strip_prefix('/').unwrap_or(&rest[1..]);
            let name = &name[..name.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(name.len())];
            if FILTERED.iter().any(|f| f.eq_ignore_ascii_case(name)) {
                out.push_str("&lt;");
                rest = &rest[1..];
            } else if ["img", "source"].iter().any(|t| t.eq_ignore_ascii_case(name)) {
                let end = tag_end(rest);
                out.push_str(&self.picture_tag(&self.harmless(&rest[..end])));
                rest = &rest[end..];
            } else if self.fragment && !name.is_empty() {
                let end = tag_end(rest);
                out.push_str(&self.harmless(&rest[..end]));
                rest = &rest[end..];
            } else {
                // (a comment may hold what looks like a tag; it is changed too, and nobody sees it)
                out.push('<');
                rest = &rest[1..];
            }
        }
        out.push_str(rest);
        out
    }

    /// A tag for a fragment without what runs a script. (A page's own policy forbids it; where a
    /// fragment goes, only that program's care does.)
    fn harmless<'t>(&self, tag: &'t str) -> Cow<'t, str> {
        if !self.fragment {
            return tag.into();
        }
        let mut out = String::new();
        let mut done = 0;
        for (name, value) in attributes(tag) {
            if name.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("on")) || scripted(&unescape(&tag[value.clone()])) {
                // (from the name to the end of the value, its quote included)
                out.push_str(&tag[done..name.as_ptr() as usize - tag.as_ptr() as usize]);
                done = value.end + usize::from(tag[..value.start].ends_with(['"', '\'']) && value.end < tag.len());
            }
        }
        if done == 0 {
            return tag.into();
        }
        out.push_str(&tag[done..]);
        out.into()
    }

    /// An `<img>` or `<source>` tag with its pictures' content in place of their addresses.
    fn picture_tag(&self, tag: &str) -> String {
        let mut out = String::with_capacity(tag.len());
        let mut done = 0;
        for (name, value) in attributes(tag) {
            let words = &tag[value.clone()];
            let new = if name.eq_ignore_ascii_case("src") {
                (self.options.picture)(&unescape(words))
            } else if name.eq_ignore_ascii_case("srcset") {
                // addresses, each with its size after a space, between commas
                let mut any = false;
                let parts: Vec<String> = words
                    .split(", ")
                    .map(|part| {
                        let part = part.trim();
                        let (url, size) = part.split_once(char::is_whitespace).unwrap_or((part, ""));
                        match (self.options.picture)(&unescape(url)) {
                            Some(data) => {
                                any = true;
                                format!("{data} {size}").trim_end().to_string()
                            }
                            None => part.to_string(),
                        }
                    })
                    .collect();
                any.then(|| parts.join(", "))
            } else {
                None
            };
            if let Some(new) = new {
                out.push_str(&tag[done..value.start]);
                // (a value without quotes ends at a space, which a srcset has)
                let quoted = tag[..value.start].ends_with(['"', '\'']);
                if !quoted {
                    out.push('"');
                }
                out.push_str(&new);
                if !quoted {
                    out.push('"');
                }
                done = value.end;
            }
        }
        out.push_str(&tag[done..]);
        out
    }
}

fn start(node: &Node) -> Option<usize> {
    node.position().map(|p| p.start.offset)
}

/// The words of a node, without marks.
fn plain(node: &Node, depth: usize) -> String {
    match node {
        Node::Text(t) => t.value.clone(),
        Node::InlineCode(c) => c.value.clone(),
        Node::Image(i) => i.alt.clone(),
        Node::ImageReference(i) => i.alt.clone(),
        Node::Break(_) => " ".into(),
        _ if depth > MAX_DEPTH => String::new(),
        _ => node.children().into_iter().flatten().map(|c| plain(c, depth + 1)).collect(),
    }
}

/// Whether an address runs something when followed. (The page's policy stops it too; a browser
/// ignores spaces and control characters in the scheme.)
fn scripted(url: &str) -> bool {
    let scheme: String = url.chars().take_while(|&c| c != ':').filter(|c| !c.is_whitespace() && !c.is_control()).collect();
    url.contains(':') && ["javascript", "vbscript", "data"].iter().any(|s| s.eq_ignore_ascii_case(&scheme))
}

/// Whether an address means the same outside the document's folder: a web page, a mail address.
fn on_the_web(url: &str) -> bool {
    url.starts_with("//")
        || url.split_once(':').is_some_and(|(scheme, _)| {
            scheme.len() > 1 && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) && !scripted(url)
        }) && !url.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("file:"))
}

/// The entities an address is written with in HTML.
fn unescape(s: &str) -> String {
    s.trim().replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&")
}

/// Where the tag at the start of `s` ends (after its `>`), quoted values passed over.
fn tag_end(s: &str) -> usize {
    let mut quote = None;
    for (i, b) in s.bytes().enumerate() {
        match (quote, b) {
            (Some(q), b) if q == b => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(b),
            (None, b'>') => return i + 1,
            _ => {}
        }
    }
    s.len()
}

/// The attributes of a tag that have a value: the name, and where the value is, without its quotes.
fn attributes(tag: &str) -> Vec<(&str, Range<usize>)> {
    let b = tag.as_bytes();
    let space = |b: u8| b.is_ascii_whitespace() || b == b'/';
    let mut out = Vec::new();
    let mut i = 1 + b[1..].iter().take_while(|b| b.is_ascii_alphanumeric()).count();
    while i < b.len() && b[i] != b'>' {
        if space(b[i]) {
            i += 1;
            continue;
        }
        let from = i;
        i += 1;
        while i < b.len() && !space(b[i]) && b[i] != b'=' && b[i] != b'>' {
            i += 1;
        }
        let name = &tag[from..i];
        let mut k = i;
        while k < b.len() && b[k].is_ascii_whitespace() {
            k += 1;
        }
        if b.get(k) != Some(&b'=') {
            continue;
        }
        k += 1;
        while k < b.len() && b[k].is_ascii_whitespace() {
            k += 1;
        }
        let value = match b.get(k) {
            Some(&q @ (b'"' | b'\'')) => {
                let end = b[k + 1..].iter().position(|&c| c == q).map_or(b.len(), |e| k + 1 + e);
                i = (end + 1).min(b.len());
                k + 1..end
            }
            _ => {
                let end = b[k..].iter().position(|&c| c.is_ascii_whitespace() || c == b'>').map_or(b.len(), |e| k + e);
                i = end;
                k..end
            }
        };
        out.push((name, value));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(md: &str) -> String {
        page(
            md,
            &Options {
                title: "notes",
                alert: &|kind| (format!("<{kind}>"), "<svg></svg>".into()),
                code: &|lang, code| if lang == "rs" && code.starts_with("fn") { vec![(0..2, "keyword".into())] } else { Vec::new() },
                picture: &|url| url.ends_with(".png").then(|| format!("data:{}", url.trim_end_matches(".png"))),
                code_css: &|| ".keyword { color: red }\n".into(),
            },
        )
    }

    fn body(md: &str) -> String {
        let page = whole(md);
        let from = page.find("<body dir=\"ltr\">\n").unwrap() + 17;
        page[from..page.rfind("</body>").unwrap()].to_string()
    }

    #[test]
    fn a_page_has_its_title_and_no_scripts() {
        let p = whole("text\n\n# The *first* `one` & more\n\n# Second");
        assert!(p.starts_with("<!DOCTYPE html>\n"));
        assert!(p.contains("<title>The first one &amp; more</title>"));
        assert!(p.contains("script-src 'none'"));
        assert!(p.contains(".keyword { color: red }"));
        assert!(whole("## no first level").contains("<title>notes</title>"));
        assert_eq!(body(""), "");
    }

    #[test]
    fn blocks_and_marks() {
        assert_eq!(
            body("a *b* **c** ~~d~~ `<e>` & f"),
            "<p>a <em>b</em> <strong>c</strong> <del>d</del> <code>&lt;e&gt;</code> &amp; f</p>\n"
        );
        assert_eq!(body("a  \nb\nc"), "<p>a<br>\nb\nc</p>\n");
        assert_eq!(body("> a\n\n---"), "<blockquote>\n<p>a</p>\n</blockquote>\n<hr>\n");
        assert_eq!(body("```rs\nfn a<T>()\n```"), "<pre><code><span class=\"keyword\">fn</span> a&lt;T&gt;()</code></pre>\n");
        assert_eq!(body("```\n<b>\n```"), "<pre><code>&lt;b&gt;</code></pre>\n");
    }

    #[test]
    fn lists_tight_and_loose() {
        assert_eq!(body("- a\n- b"), "<ul>\n<li>a</li>\n<li>b</li>\n</ul>\n");
        assert_eq!(body("3. a\n\n4. b"), "<ol start=\"3\">\n<li>\n<p>a</p>\n</li>\n<li>\n<p>b</p>\n</li>\n</ol>\n");
        assert_eq!(body("- a\n  - b"), "<ul>\n<li>a\n<ul>\n<li>b</li>\n</ul>\n</li>\n</ul>\n");
        assert_eq!(
            body("- [x] a\n- [ ] b"),
            "<ul>\n<li class=\"task\"><input type=\"checkbox\" disabled checked> a</li>\n<li class=\"task\"><input type=\"checkbox\" disabled> b</li>\n</ul>\n"
        );
    }

    #[test]
    fn tables_keep_their_alignment() {
        assert_eq!(
            body("|a|b|\n|--|-:|\n|1|2|"),
            "<div class=\"table\"><table>\n<thead>\n<tr><th>a</th><th style=\"text-align: right\">b</th></tr>\n</thead>\n<tbody>\n<tr><td>1</td><td style=\"text-align: right\">2</td></tr>\n</tbody>\n</table></div>\n"
        );
        assert!(body("---\nname: x\n---\ntext").contains("<th>name</th>"));
    }

    #[test]
    fn headings_have_ids_and_links_find_them() {
        assert_eq!(body("## My Title\n\n   ## My Title"), "<h2 id=\"my-title\">My Title</h2>\n<h2 id=\"my-title-1\">My Title</h2>\n");
        assert!(body("[x](#My-Title)\n\n## My Title").contains("<a href=\"#my-title\">"));
        assert!(body("[x](#user-content-my-title)\n\n## My Title").contains("<a href=\"#my-title\">"));
        // an anchor of the document's own HTML keeps its letters, and so do the links to it
        let own = body("<a name=\"Here\"></a>\n\n[x](#Here) [y](#nowhere)");
        assert!(own.contains("<a name=\"Here\">") && own.contains("<a href=\"#Here\">") && own.contains("<a href=\"#nowhere\">"));
    }

    #[test]
    fn footnotes_link_both_ways() {
        let b = body("a[^n] b[^n]\n\n[^n]: note");
        assert!(b.contains("a<sup><a href=\"#fn-1\" id=\"fnref-1\">1</a></sup>"), "{b}");
        assert!(b.contains("<sup><a href=\"#fn-1\" id=\"fnref-1-2\">1</a></sup>"));
        assert!(b.contains("<li id=\"fn-1\">note <a href=\"#fnref-1\">"));
    }

    #[test]
    fn alerts() {
        assert_eq!(
            body("> [!NOTE]\n> one *two*\n>\n> three"),
            "<div class=\"alert note\">\n<p class=\"alert-title\"><svg></svg>&lt;note&gt;</p>\n<p>one <em>two</em></p>\n<p>three</p>\n</div>\n"
        );
        let own = body("> [!tip] My title\n> text");
        assert!(own.contains("class=\"alert tip\"") && own.contains("My title</p>\n<p>text</p>"), "{own}");
        assert!(body("> [!warning]").ends_with("&lt;warning&gt;</p>\n</div>\n"));
        assert!(body("> [!tip]\n>\n> - a").contains("</p>\n<ul>"));
        assert!(body("> [!other]\n> one").starts_with("<blockquote>"));
        assert!(body("> > [!note]\n> > one").starts_with("<blockquote>"));
        assert!(body("> [!tip-t7]\n> one").starts_with("<blockquote>"));
    }

    #[test]
    fn links_and_pictures() {
        assert_eq!(body("[a][b]\n\n[b]: x.md \"T\""), "<p><a href=\"x.md\" title=\"T\">a</a></p>\n");
        assert_eq!(
            body("![a \"b\"](c.png) ![d](https://e/f.gif)"),
            "<p><img src=\"data:c\" alt=\"a &quot;b&quot;\"> <img src=\"https://e/f.gif\" alt=\"d\"></p>\n"
        );
        assert_eq!(body("[a](javascript:alert(1))"), "<p><a>a</a></p>\n");
        assert_eq!(body("[a](https://e/?a=1&b=2)"), "<p><a href=\"https://e/?a=1&amp;b=2\">a</a></p>\n");
    }

    #[test]
    fn html_stays_but_not_what_runs_or_loads() {
        assert_eq!(body("<p align=\"center\"><b>x</b></p>"), "<p align=\"center\"><b>x</b></p>\n");
        assert_eq!(body("a <kbd>b</kbd> <!-- c -->"), "<p>a <kbd>b</kbd> <!-- c --></p>\n");
        assert_eq!(body("<SCRIPT>x</script>"), "&lt;SCRIPT>x&lt;/script>\n");
        assert_eq!(body("<style>x</style>"), "&lt;style>x&lt;/style>\n");
        assert_eq!(
            body("<div><img width=5 src='a b.png' alt=\"src=c.png\"></div>"),
            "<div><img width=5 src='data:a b' alt=\"src=c.png\"></div>\n"
        );
        assert_eq!(body("<div><img src=a.png/></div>"), "<div><img src=a.png/></div>\n");
        assert_eq!(body("<div><IMG SRC=a.png></div>"), "<div><IMG SRC=\"data:a\"></div>\n");
        assert_eq!(body("<div><source srcset=\"a.png 1x, b.gif 2x\"></div>"), "<div><source srcset=\"data:a 1x, b.gif 2x\"></div>\n");
        assert_eq!(body("<div>\n<img src=\"a.png"), "<div>\n<img src=\"data:a\n");
    }

    fn copied(md: &str) -> String {
        fragment(
            md,
            &Options {
                title: "",
                alert: &|kind| (kind.to_uppercase(), "<svg></svg>".into()),
                code: &|_, _| vec![(0..2, "color: red".into())],
                picture: &|url| url.ends_with(".png").then(|| format!("data:{}", url.trim_end_matches(".png"))),
                code_css: &|| unreachable!("no style sheet"),
            },
        )
    }

    #[test]
    fn a_fragment_has_its_looks_on_the_elements() {
        assert_eq!(copied("# T\n\na *b*"), "<h1>T</h1>\n<p>a <em>b</em></p>");
        let code = copied("```rs\nfn x\n```");
        assert!(
            code.starts_with("<pre style=\"font-family:") && code.ends_with("<code><span style=\"color: red\">fn</span> x</code></pre>"),
            "{code}"
        );
        let table = copied("|a|b|\n|--|-:|\n|1|2|");
        assert!(table.starts_with(TABLE) && table.contains("text-align: right;border:1px solid"), "{table}");
        let alert = copied("> [!TIP]\n> text");
        assert!(
            alert.contains("solid #1a7f37") && alert.contains("font-weight:600\">TIP</p>\n<p>text</p>") && !alert.contains("svg"),
            "{alert}"
        );
        assert_eq!(copied("- [x] a").matches("☑ a").count(), 1);
        for md in ["# T", "> [!TIP]\n> text", "- [x] a", "|a|\n|-|", "a[^1]\n\n[^1]: b"] {
            let f = copied(md);
            assert!(!f.contains("class=") && !f.contains(" id=") && !f.contains("href=\"#"), "{f}");
        }
    }

    #[test]
    fn a_fragment_keeps_links_to_the_web_only() {
        assert_eq!(
            copied("[a](https://e/) [b](x.md) [c](#d) [e](mailto:x@y) [f](javascript:g) [h](file:///i)"),
            "<p><a href=\"https://e/\">a</a> b c <a href=\"mailto:x@y\">e</a> f h</p>"
        );
        let notes = copied("a[^n]\n\n[^n]: note");
        assert!(notes.contains("a<sup>1</sup>") && notes.contains("<li>note") && !notes.contains('↩'), "{notes}");
    }

    #[test]
    fn a_fragment_runs_nothing() {
        assert_eq!(copied("<p align=\"center\" onclick=\"a('>')\" title=x>b</p>"), "<p align=\"center\"  title=x>b</p>");
        assert_eq!(copied("<a ONMOUSEOVER=x href=' java\nscript:y'>b</a>"), "<p><a  >b</a></p>");
        assert_eq!(copied("<div><img onerror=x src=\"a.png\"></div>"), "<div><img  src=\"data:a\"></div>");
        assert_eq!(copied("<script>x</script>"), "&lt;script>x&lt;/script>");
    }

    /// What `piece` of a document is (its first place there).
    fn part(doc: &str, piece: &str) -> Part {
        let at = doc.find(piece).unwrap();
        parts(doc, &[at..at + piece.len()]).remove(0)
    }

    #[test]
    fn a_part_of_a_document_finds_its_links() {
        let doc = "# T\n\n[a][b] and [c]\n\n[b]: https://e/\n[c]: https://f/ \"G\"\n";
        let Part::Markdown(text) = part(doc, "[a][b]") else { panic!() };
        assert_eq!(text, "[b]: https://e/\n[c]: https://f/ \"G\"\n\n[a][b]");
        assert_eq!(copied(&text), "<p><a href=\"https://e/\">a</a></p>");
        assert_eq!(part(doc, "# T"), Part::Markdown("# T".into()));
        assert_eq!(part(doc, doc), Part::Markdown(doc.into()));
    }

    #[test]
    fn a_part_of_code_is_code() {
        let code = |lang: &str, from| Part::Code { lang: lang.into(), from };
        let md = |text: &str| Part::Markdown(text.into());
        let doc = "a\n\n```py\n__init__ = 1\n# b\n```\n\nc `__d__` e\n\n    __f__\n\n~~~\n*g*\n~~~~\n";
        assert_eq!(part(doc, "__init__"), code("py", 9));
        assert_eq!(part(doc, "__init__ = 1\n# b\n"), code("py", 9));
        assert_eq!(part(doc, "py"), code("", 6));
        // its end, and what follows it
        assert_eq!(part(doc, "# b\n```\n\nc"), md("```py\n# b\n```\n\nc"));
        assert_eq!(part(doc, "```py\n__init__"), md("```py\n__init__"));
        assert_eq!(part(doc, "a\n\n```py\n__init__"), md("a\n\n```py\n__init__"));
        assert_eq!(part(doc, "```\n\nc"), md("```\n\nc"));
        // within a line
        assert_eq!(part(doc, "__d__"), code("", doc.find("__d__").unwrap()));
        assert_eq!(part(doc, "`__d__`"), md("`__d__`"));
        assert_eq!(part(doc, "c `__d__` e"), md("c `__d__` e"));
        assert_eq!(part(doc, "__f__"), code("", doc.find("    __f__").unwrap()));
        assert_eq!(part(doc, "*g*"), code("", doc.find("*g*").unwrap()));
        assert_eq!(part("- a\n\n  ```\n  *b*\n  ```\n", "*b*"), code("", 11));
        assert_eq!(part("```\n*b*", "*b*"), code("", 4));
    }

    #[test]
    fn a_piece_of_a_line_is_no_paragraph() {
        let within = |piece: &str| within_a_line(piece, &copied(piece));
        assert_eq!(within("a *b*").as_deref(), Some("a <em>b</em>"));
        assert_eq!(within(" *b* ").as_deref(), Some("&nbsp;<em>b</em>&nbsp;"));
        assert_eq!(within("a\n"), None);
        assert_eq!(within("# a"), None);
        assert_eq!(within("- a"), None);
    }

    #[test]
    fn deep_nesting_ends_as_text() {
        let b = body(&format!("{}x", "> ".repeat(300)));
        assert!(b.matches("<blockquote>").count() <= MAX_DEPTH + 1 && b.contains('x'));
        let b = body(&format!("{}x{}", "*a **b ".repeat(150), "** *".repeat(150)));
        assert!(b.contains('x'));
    }
}
