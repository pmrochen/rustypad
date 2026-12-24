//! File › Export: a document written as a file of another format, asking only for its name. HTML is
//! made here, for every document (`HtmlSource`): Markdown as it is read, a CSV as a table, a JSON as a
//! tree, the rest as code with its colours. The PDF comes from the Print dialog's pages
//! (`print_dialog::export_pdf`) and shares the questions and messages here.
//!
//! The page is made and written in the background. Pictures next to the document go into it, so the
//! one file can be moved or sent; pictures on the web keep their address.
//!
//! Copy and Cut in the editor put the selection on the clipboard in the same ways, beside its plain text
//! (`copy`): Markdown and CSV always, code when the user wants its colours. An email or a word processor
//! takes the HTML, a text editor the text.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::base::input::HighlightStyleResolver;
use gpui_kit::component::highlighter::{HighlightTheme, highlight_code};
use gpui_kit::component::notification::NotificationType;
use gpui_kit::*;
use rp_core::html::{self as pages, Token};
use rp_core::language::PreviewKind;
use rp_core::markdown::html;

use crate::document::Document;
use crate::preview;
use crate::t;
use crate::workspace::{Workspace, notice};

/// A larger picture is not put into the page (it would be a third larger still): its address stays.
const MAX_PICTURE: u64 = 32 * 1024 * 1024;

/// A document to be made into HTML: all that is needed, so that it can be done in the background, or
/// without a window.
pub struct HtmlSource {
    pub text: String,
    /// The file's name, or the tab's.
    pub title: String,
    /// The document's file: pictures are found from its folder.
    pub path: Option<PathBuf>,
    /// Its language's id (`rp_core::language`; "" is plain text).
    pub language: String,
    /// Whether code gets its colours (not in a text over the Large files setting, as in the editor).
    pub colours: bool,
    /// Whether code gets line numbers. Plain text has none.
    pub numbers: bool,
    /// Columns of a tab character.
    pub tab: u8,
    /// The nodes of a JSON tree that the user opened or closed, by path.
    pub toggled: HashSet<String>,
    /// For the alerts' icons.
    pub assets: Arc<dyn AssetSource>,
}

impl HtmlSource {
    pub fn of(doc: &Document, cx: &App) -> Self {
        Self {
            text: doc.text(cx),
            title: doc.title(),
            path: doc.path.clone(),
            language: doc.language.clone(),
            colours: !doc.large,
            numbers: crate::settings::get(cx).line_numbers,
            tab: doc.indent_width,
            toggled: preview::toggled(cx).into_iter().filter(|(id, _)| *id == doc.id).map(|(_, path)| path).collect(),
            assets: cx.asset_source().clone(),
        }
    }

    fn kind(&self) -> Option<PreviewKind> {
        let name = self.path.as_ref().and_then(|p| p.file_name()).and_then(|n| n.to_str());
        rp_core::language::preview_kind(&self.language, name)
    }

    /// The document as a web page. Once `cancelled` says so, the slow parts (code to colour, pictures to
    /// read) are left out: the page is not wanted any more.
    pub fn page(&self, cancelled: &dyn Fn() -> bool) -> String {
        match self.kind() {
            Some(PreviewKind::Markdown) => {
                let names = Names::default();
                let code = |lang: &str, code: &str| if cancelled() { Vec::new() } else { names.tokens(lang, code) };
                return self.with_markdown(&code, &|| names.css(), cancelled, |options| html::page(&self.text, options));
            }
            Some(kind @ (PreviewKind::Csv | PreviewKind::Tsv)) => {
                let rows = rows(&self.text, kind);
                if !rows.is_empty() {
                    return pages::table_page(&self.title, &rows);
                }
            }
            Some(PreviewKind::Json) => {
                // (one that is not valid has no tree: its text)
                if let Ok(value) = serde_json::from_str(&self.text) {
                    return pages::tree_page(&self.title, &value, &|path, depth| preview::is_open(depth, self.toggled.contains(path)));
                }
            }
            None => {}
        }
        let names = Names::default();
        let tokens = if self.colours && !cancelled() { names.tokens(&self.language, &self.text) } else { Vec::new() };
        let prose = self.language.is_empty();
        pages::source_page(
            &self.text,
            &pages::Source {
                title: &self.title,
                tokens: &tokens,
                css: &names.css(),
                numbers: self.numbers && !prose,
                prose,
                tab: self.tab,
            },
        )
    }

    /// Whether a copy of this document has HTML too: Markdown and tables always, code when `code` is on,
    /// plain text never.
    fn copied_as_html(&self, code: bool) -> bool {
        match self.kind() {
            Some(PreviewKind::Markdown | PreviewKind::Csv | PreviewKind::Tsv) => true,
            Some(PreviewKind::Json) | None => code && !self.language.is_empty(),
        }
    }

    /// Parts of the document for the clipboard (one, or as many as there are selections), code in `font`
    /// first. None when there is nothing to format in them (a word, a cell), or nothing would be seen (a
    /// comment of Markdown's): their text says it all.
    pub fn fragment(&self, ranges: &[Range<usize>], font: &str, cancelled: &dyn Fn() -> bool) -> Option<String> {
        let mut out = String::new();
        // whether the last part stands within a line, and whether any part has a look
        let (mut in_line, mut formatted) = (false, false);
        // (each selection on a line of its own, as in the text)
        let mut add = |html: &str, is_in_line: bool| {
            if in_line {
                out.push_str("<br>");
            }
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(html);
            in_line = is_in_line;
        };
        match self.kind() {
            Some(PreviewKind::Markdown) => {
                for (range, part) in ranges.iter().zip(html::parts(&self.text, ranges)) {
                    let piece = &self.text[range.clone()];
                    match part {
                        html::Part::Code { lang, from } => {
                            let tokens = if cancelled() { Vec::new() } else { self.tokens_before(&lang, from, range.end) };
                            add(&pages::source_fragment(&self.text, range.clone(), &tokens, font), !piece.contains('\n'));
                            formatted = true;
                        }
                        html::Part::Markdown(text) => {
                            let code = |lang: &str, code: &str| if cancelled() { Vec::new() } else { light_tokens(lang, code) };
                            let html = self.with_markdown(&code, &String::new, cancelled, |options| html::fragment(&text, options));
                            if let Some(inner) = html::within_a_line(piece, &html) {
                                formatted |= inner.contains('<');
                                add(&inner, true);
                            } else if pages::shows_nothing(&html) {
                                add(&pages::plain_fragment(piece), true);
                            } else {
                                add(&html, false);
                                formatted = true;
                            }
                        }
                    }
                }
            }
            Some(kind @ (PreviewKind::Csv | PreviewKind::Tsv)) => {
                for range in ranges {
                    let piece = &self.text[range.clone()];
                    let rows = rows(piece, kind);
                    // (a word of a cell is no table)
                    if rows.len() > 1 || rows.first().is_some_and(|r| r.len() > 1) {
                        add(&pages::table_fragment(&rows, range.start == 0), false);
                        formatted = true;
                    } else {
                        add(&pages::plain_fragment(piece), true);
                    }
                }
            }
            Some(PreviewKind::Json) | None => {
                let last = ranges.iter().map(|r| r.end).max().unwrap_or(0);
                let tokens = if self.colours { self.tokens_before(&self.language, 0, last) } else { Vec::new() };
                for range in ranges {
                    let in_line = !self.text[range.clone()].contains('\n');
                    add(&pages::source_fragment(&self.text, range.clone(), &tokens, font), in_line);
                }
                formatted = !tokens.is_empty();
            }
        }
        formatted.then_some(out)
    }

    /// The colours of code that begins at `from`, to the end of the line of `to`. (What comes before a
    /// selection decides them, a comment that began there for one.)
    fn tokens_before(&self, lang: &str, from: usize, to: usize) -> Vec<Token> {
        let end = self.text[to..].find('\n').map_or(self.text.len(), |n| to + n);
        let tokens = light_tokens(lang, &self.text[from..end]);
        tokens.into_iter().map(|(r, look)| (r.start + from..r.end + from, look)).collect()
    }

    fn with_markdown(
        &self,
        code: &dyn Fn(&str, &str) -> Vec<Token>,
        code_css: &dyn Fn() -> String,
        cancelled: &dyn Fn() -> bool,
        make: impl FnOnce(&html::Options) -> String,
    ) -> String {
        let title = stem(&self.title);
        let dir = self.path.as_deref().and_then(Path::parent);
        let pictures = RefCell::new(HashMap::new());
        make(&html::Options {
            title: &title,
            alert: &|kind| {
                let icon = preview::ALERT_KINDS.iter().find(|k| k.0 == kind).map(|k| k.1.path());
                let icon = icon.and_then(|path| self.assets.load(&path).ok().flatten());
                let icon = icon.map(|svg| String::from_utf8_lossy(&svg).trim().replacen("<svg", "<svg aria-hidden=\"true\"", 1));
                (preview::alert_title(kind).to_string(), icon.unwrap_or_default())
            },
            code,
            picture: &|url| {
                if cancelled() { None } else { pictures.borrow_mut().entry(url.to_string()).or_insert_with(|| picture(url, dir)).clone() }
            },
            code_css,
        })
    }
}

fn rows(text: &str, kind: PreviewKind) -> Vec<Vec<String>> {
    let delimiter = if kind == PreviewKind::Csv { b',' } else { b'\t' };
    preview::every_record(text, delimiter).map(|r| r.iter().map(str::to_string).collect()).collect()
}

/// File › Export › HTML Document (*.html): the window's active document as a web page.
pub fn export_html(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(doc) = ws.active_doc().cloned() else { return };
    let source = HtmlSource::of(doc.read(cx), cx);
    cx.spawn_in(window, async move |ws, cx| {
        let result = async {
            let asked = cx.update(|_, cx| ask_file(&source.title, source.path.as_deref(), "html", cx))?;
            let Some(to) = asked.await?? else { return Ok(None) };
            let Some(to) = with_extension(to, &["html", "htm"], cx).await? else { return Ok(None) };
            let name = to.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            // (its steps cannot be counted, so the ring turns)
            let progress = cx.update(|_, cx| {
                let title = crate::i18n::tf("Exporting {file}", &[("file", &name)]);
                crate::tasks::begin(title, t!("Making the web page…"), |_, _| String::new(), cx)
            })?;
            let worker = progress.clone();
            let page = cx.background_spawn(async move { source.page(&|| worker.cancelled()) });
            // (a page cut short is not written; the highlighter cannot stop, so it is not waited for)
            let Some(page) = progress.unless_cancelled(page, cx).await.filter(|_| !progress.cancelled()) else { return Ok(None) };
            cx.background_spawn(async move {
                rp_core::paths::write_atomic(&to, page.as_bytes()).map_err(|e| anyhow::anyhow!("{}: {e}", to.display()))?;
                anyhow::Ok(Some(to))
            })
            .await
        }
        .await;
        let _ = ws.update_in(cx, |ws, window, cx| tell(result, ws, window, cx));
    })
    .detach();
}

/// A larger selection is copied as text only: no email takes it formatted.
const MAX_COPY: usize = 2 * 1024 * 1024;

/// How long Copy waits for the HTML, so that the clipboard is set once: most selections take less.
const COPY_WAIT: Duration = Duration::from_millis(40);

/// The number of the last copy: an older one that is still being made stops.
static COPIES: AtomicUsize = AtomicUsize::new(0);

/// Copy or Cut in the editor, before the editor's own: puts the selection on the clipboard as HTML and as
/// text when the document has a look (`HtmlSource::copied_as_html`), else leaves it to the editor. The
/// text is there at once in any case; HTML that takes longer is added when it is ready, unless something
/// else was copied meanwhile.
pub fn copy(doc: &WeakEntity<Document>, cut: bool, window: &mut Window, cx: &mut App) {
    let number = COPIES.fetch_add(1, Ordering::Relaxed) + 1;
    let Some(doc) = doc.upgrade().filter(|_| rp_win::clipboard::AVAILABLE) else { return };
    let mut ranges: Vec<_> = doc.read(cx).editor.read(cx).selections().into_iter().map(|s| s.0).filter(|r| !r.is_empty()).collect();
    if doc.read(cx).large || ranges.is_empty() || ranges.iter().map(Range::len).sum::<usize>() > MAX_COPY {
        return;
    }
    ranges.sort_by_key(|r| r.start);
    let source = HtmlSource::of(doc.read(cx), cx);
    if !source.copied_as_html(crate::settings::get(cx).copy_code_colors) {
        return;
    }
    // (the ranges are the text's own; anything else must not end the app)
    let Some(text) = ranges.iter().map(|r| source.text.get(r.clone())).collect::<Option<Vec<_>>>() else { return };
    // as the editor puts it there
    let text = text.join("\n");
    let font = crate::theme::editor_font(window.text_system(), &crate::settings::get(cx).font_family);
    let html = cx.background_spawn(async move { source.fragment(&ranges, &font, &|| COPIES.load(Ordering::Relaxed) != number) });
    let set = move |html: &str, text: &str, window: &Window| {
        rp_win::clipboard::set_html(window, html, text).inspect_err(|e| log::warn!("copied as text only: {e}")).is_ok()
    };
    match cx.foreground_executor().block_with_timeout(COPY_WAIT, html) {
        Ok(None) => {}
        // (Cut is the editor's: after it)
        Ok(Some(html)) if cut => window.defer(cx, move |window, _| {
            set(&html, &text, window);
        }),
        Ok(Some(html)) => {
            if set(&html, &text, window) {
                cx.stop_propagation();
            }
        }
        Err(html) => window
            .spawn(cx, async move |cx| {
                let Some(html) = html.await else { return };
                let _ = cx.update(|window, cx| {
                    let ours = |c: ClipboardItem| c.text().is_some_and(|t| t.replace('\r', "") == text.replace('\r', ""));
                    if COPIES.load(Ordering::Relaxed) == number
                        && (window.is_window_active() || rp_win::clipboard::seen_without_focus(window))
                        && cx.read_from_clipboard().is_some_and(ours)
                    {
                        set(&html, &text, window);
                    }
                });
            })
            .detach(),
    }
}

/// Says how an export went. `None`: it was cancelled.
pub fn tell(result: anyhow::Result<Option<PathBuf>>, ws: &Workspace, window: &mut Window, cx: &mut App) {
    match result {
        Ok(Some(path)) => {
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            notice(NotificationType::Success, crate::i18n::tf("Exported to {file}", &[("file", &name)]), window, cx);
        }
        Ok(None) => {}
        Err(e) => ws.error(&crate::i18n::tf("Couldn't export: {error}", &[("error", &e.to_string())]), window, cx),
    }
}

fn stem(title: &str) -> String {
    Path::new(title).file_stem().map_or_else(|| title.to_string(), |s| s.to_string_lossy().to_string())
}

/// Asks where to save the document called `title`: next to its own file, else in Documents, under its
/// name with the new extension.
pub fn ask_file(title: &str, path: Option<&Path>, ext: &str, cx: &mut App) -> futures::channel::oneshot::Receiver<Result<Option<PathBuf>>> {
    let dir = path
        .and_then(Path::parent)
        .filter(|d| !d.as_os_str().is_empty())
        .map(PathBuf::from)
        .or_else(crate::workspace::documents_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    cx.prompt_for_new_path(&dir, Some(&format!("{}.{ext}", stem(title))))
}

/// The file with the first of `exts` at its end, unless it has one of them (the system's dialog adds
/// none to a name typed without it). It asked only about replacing the name as typed, so a file that
/// has the longer one is asked about here.
pub async fn with_extension(path: PathBuf, exts: &[&str], cx: &mut AsyncWindowContext) -> anyhow::Result<Option<PathBuf>> {
    if path.extension().is_some_and(|e| exts.iter().any(|x| e.eq_ignore_ascii_case(x))) {
        return Ok(Some(path));
    }
    let mut longer = path.into_os_string();
    longer.push(".");
    longer.push(exts[0]);
    let path = PathBuf::from(longer);
    let file = path.clone();
    if !cx.background_spawn(async move { file.exists() }).await {
        return Ok(Some(path));
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let answer = cx.update(|window, cx| {
        use crate::prompt::Kind;
        crate::prompt::ask(
            crate::i18n::tf("{name} already exists. Do you want to replace it?", &[("name", &name)]),
            None,
            // (Enter must not write over a file)
            vec![(t!("Replace").into(), Kind::Normal), (t!("Cancel").into(), Kind::Primary)],
            window,
            cx,
        )
    })?;
    Ok((answer.await == Ok(0)).then_some(path))
}

// ------------------------------------------------------------------------------------- HTML

/// Code's coloured pieces for the clipboard: the light theme's colours as CSS declarations.
fn light_tokens(lang: &str, code: &str) -> Vec<Token> {
    let theme = HighlightTheme::default_light();
    highlight_code(lang, code, &*theme).into_iter().map(|(range, style)| (range, declarations(style))).filter(|t| !t.1.is_empty()).collect()
}

/// The highlighter's names in the order it first gave them. It takes a theme and gives styles; this
/// theme's styles carry the place of the name in this list (as `fade_out`), so that the page can have
/// classes, with the colours of both the light and the dark theme.
#[derive(Default)]
struct Names(Mutex<Vec<String>>);

impl HighlightStyleResolver for Names {
    fn style(&self, name: &str) -> Option<HighlightStyle> {
        let mut names = self.0.lock().ok()?;
        let at = names.iter().position(|n| n == name).unwrap_or_else(|| {
            names.push(name.to_string());
            names.len() - 1
        });
        Some(HighlightStyle { fade_out: Some(at as f32), ..Default::default() })
    }
}

impl Names {
    fn tokens(&self, lang: &str, code: &str) -> Vec<Token> {
        let runs = highlight_code(lang, code, self);
        let names = self.0.lock().map(|n| n.clone()).unwrap_or_default();
        runs.into_iter().filter_map(|(range, style)| Some((range, class(names.get(style.fade_out? as usize)?)))).collect()
    }

    fn css(&self) -> String {
        let names = self.0.lock().map(|n| n.clone()).unwrap_or_default();
        let rules = |theme: Arc<HighlightTheme>| {
            // (names of one look share a rule)
            let mut looks: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for name in &names {
                if let Some(look) = theme.style(name).map(declarations).filter(|d| !d.is_empty()) {
                    looks.entry(look).or_default().push(format!(".{}", class(name)));
                }
            }
            looks.into_iter().map(|(look, classes)| format!("  {} {{ {look} }}\n", classes.join(", "))).collect::<String>()
        };
        if names.is_empty() {
            return String::new();
        }
        // (each theme by itself: a name with a colour in one only must not keep it in the other)
        let theme = |media: &str, theme| format!("@media {media} {{\n{}}}\n", rules(theme));
        theme("not all and (prefers-color-scheme: dark)", HighlightTheme::default_light())
            + &theme("(prefers-color-scheme: dark)", HighlightTheme::default_dark())
    }
}

/// `string.escape` as a class: `c-string-escape`.
fn class(name: &str) -> String {
    format!("c-{}", name.replace(['.', '_'], "-"))
}

fn declarations(style: HighlightStyle) -> String {
    let mut out = Vec::new();
    if let Some(c) = style.color.map(Rgba::from) {
        let [r, g, b, a] = [c.r, c.g, c.b, c.a].map(|v| (v * 255.).round() as u8);
        out.push(if a == 255 { format!("color: #{r:02x}{g:02x}{b:02x}") } else { format!("color: #{r:02x}{g:02x}{b:02x}{a:02x}") });
    }
    if let Some(w) = style.font_weight {
        out.push(format!("font-weight: {}", w.0));
    }
    if style.font_style.is_some_and(|f| f != FontStyle::Normal) {
        out.push("font-style: italic".into());
    }
    out.join("; ")
}

/// A picture's file as a `data:` URL. `None` for one on the web, one that is not there, and a file
/// that is no picture, whose content must not end up in the page.
fn picture(url: &str, dir: Option<&Path>) -> Option<String> {
    if preview::has_scheme(url) && !url.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("file:")) {
        return None;
    }
    let path = preview::local_path(url, dir)?;
    // (a pipe or a device never ends)
    if !path.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_PICTURE) {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    Some(format!("data:{};base64,{}", mime(&bytes)?, base64(&bytes)))
}

/// The type of a picture that browsers show, by its content.
fn mime(b: &[u8]) -> Option<&'static str> {
    Some(match b {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', b'f' | b's', ..] => "image/avif",
        [b'B', b'M', ..] => "image/bmp",
        [0, 0, 1, 0, ..] => "image/x-icon",
        // (after an XML declaration, comments and a document type, if any)
        _ if String::from_utf8_lossy(&b[..b.len().min(4096)]).contains("<svg") => "image/svg+xml",
        _ => return None,
    })
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let n = three.iter().fold(0u32, |n, &b| n << 8 | b as u32) << (8 * (3 - three.len()));
        for i in 0..4 {
            out.push(if i <= three.len() { LETTERS[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    // (not everything: GPUI has a `test` of its own)
    use std::collections::HashSet;
    use std::sync::Arc;

    use super::{HtmlSource, base64, picture};

    fn source(name: &str, language: &str, text: &str) -> HtmlSource {
        HtmlSource {
            text: text.into(),
            title: name.into(),
            path: Some(name.into()),
            language: language.into(),
            colours: true,
            numbers: true,
            tab: 4,
            toggled: HashSet::new(),
            assets: Arc::new(gpui_kit::assets::Assets),
        }
    }

    #[test]
    fn base64_as_the_standard_s_examples() {
        for (from, to) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(from.as_bytes()), to);
        }
    }

    #[test]
    fn only_pictures_go_into_the_page() {
        let dir = std::env::temp_dir().join(format!("rustypad-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a b.svg"), "<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\"/>").unwrap();
        std::fs::write(dir.join("secret.png"), "password").unwrap();
        let (folder, dir) = (&dir, Some(dir.as_path()));
        assert!(picture("a%20b.svg", dir).is_some_and(|u| u.starts_with("data:image/svg+xml;base64,PD94")));
        assert_eq!(picture("secret.png", dir), None);
        assert_eq!(picture("missing.png", dir), None);
        assert_eq!(picture("https://example.com/a.png", dir), None);
        assert_eq!(picture("a%20b.svg", None), None);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn code_has_classes_with_both_themes_colours() {
        let page = source("t.md", "md", "```rust\nlet x = 1; // one\n```\n\n> [!TIP]\n> text").page(&|| false);
        assert!(page.contains("<span class=\"c-keyword\">let</span>"), "{page}");
        assert!(page.contains("<span class=\"c-comment\">// one</span>"));
        assert_eq!(page.matches(".c-comment").count(), 2);
        assert!(page.contains("Tip</p>\n<p>text</p>"));
    }

    #[test]
    fn every_document_has_a_page() {
        let page = |name, language, text| source(name, language, text).page(&|| false);
        let code = page("a.rs", "rs", "let x = 1; /* a\nb */\n");
        assert!(code.contains("<span class=\"c-keyword\">let</span>") && code.contains("<title>a.rs</title>"), "{code}");
        assert_eq!(code.matches("class=\"l\"").count(), 2);
        assert_eq!(code.matches(".c-comment").count(), 2);
        let text = page("a.txt", "", "a <b>\n");
        assert!(text.contains("a &lt;b&gt;") && !text.contains("class=\"l\""));
        assert!(page("a.csv", "csv", "a,\"b\nc\"\n1,2").contains("<th>b\nc</th>"));
        assert!(page("a.tsv", "csv", "a\tb,c").contains("<th>b,c</th>"));
        assert!(page("a.json", "json", "{\"a\": {\"b\": {\"c\": 1}}}").matches("<details open>").count() == 2);
        // no table and no tree: the text
        assert!(page("a.csv", "csv", "").contains("<code></code>"));
        assert!(page("a.json", "json", "{\"a\": ").contains("class=\"l\""));
    }

    #[test]
    fn a_selection_for_the_clipboard() {
        let try_copy = |name, language, text: &str, piece: &str| {
            let at = text.find(piece).unwrap();
            source(name, language, text).fragment(&[at..at + piece.len()], "Consolas", &|| false)
        };
        let copy = |name, language, text: &str, piece: &str| try_copy(name, language, text, piece).unwrap();
        // inside a comment that began before it
        let code = copy("a.rs", "rs", "/* one\ntwo\nthree */ let", "two\nthr");
        assert!(code.starts_with("<pre style=") && code.contains(">two\nthr</span></pre>") && code.contains("color: #"), "{code}");
        assert!(copy("a.rs", "rs", "let x = 1;", "let").starts_with("<span style="));
        assert!(
            copy("a.md", "md", "a\n\n**b** [c][d]\n\n[d]: https://e/", "**b** [c][d]")
                .contains("<strong>b</strong> <a href=\"https://e/\">")
        );
        let table = copy("a.csv", "csv", "a,b\n1,2\n", "a,b\n1,2\n");
        assert!(table.matches("<th ").count() == 2 && table.matches("<td ").count() == 2);
        assert!(!copy("a.csv", "csv", "a,b\n1,2\n", "1,2").contains("<th "));
        let two = source("a.rs", "rs", "let x; let y;").fragment(&[0..3, 7..10], "", &|| false).unwrap();
        assert!(two.matches("let</span></span>").count() == 2 && two.contains("</span><br>\n<span"), "{two}");
        assert!(copy("a.json", "json", "{\"a\": 1}", "\"a\": 1").contains("&quot;a&quot;"));
        // code in Markdown: its signs stay, with its colours
        let md = "a\n\n```rust\n/* __b__\n__c__ */\n```\n\n`__d__` e <!-- f -->\n\n<!-- g -->\n";
        let code = copy("a.md", "md", md, "__c__");
        assert!(code.starts_with("<span style=") && code.contains("color: #") && code.contains(">__c__</span></span>"), "{code}");
        assert!(copy("a.md", "md", md, "__d__").contains(">__d__</span>"));
        // nothing to format, or nothing to see
        assert_eq!(try_copy("a.csv", "csv", "a,b\n1,2\n", "1"), None);
        assert_eq!(try_copy("a.md", "md", md, "e"), None);
        assert_eq!(try_copy("a.md", "md", md, "<!-- g -->\n"), None);
        assert_eq!(try_copy("a.md", "md", "[a]: https://b/\n\nc", "[a]: https://b/\n"), None);
        let both = source("a.md", "md", "*a* b\n\n# c\n").fragment(&[0..3, 4..5, 7..10], "", &|| false).unwrap();
        assert_eq!(both, "<em>a</em><br>\nb<br>\n<h1>c</h1>");
    }

    #[test]
    fn what_a_copy_has_beside_its_text() {
        let html = |name, language, code| source(name, language, "a").copied_as_html(code);
        assert!(html("a.md", "md", false) && html("a.csv", "csv", false) && html("a.tsv", "csv", false));
        assert!(!html("a.rs", "rs", false) && !html("a.json", "json", false) && !html("a.txt", "", false));
        assert!(html("a.rs", "rs", true) && html("a.json", "json", true) && !html("a.txt", "", true));
    }
}
