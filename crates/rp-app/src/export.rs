//! File › Export: a document written as a file of another format, asking only for its name. HTML is
//! made here (a Markdown document as a web page, `rp_core::markdown::html`); the PDF comes from the
//! Print dialog's pages (`print_dialog::export_pdf`) and shares the questions and messages here.
//!
//! The page is made and written in the background. Pictures next to the document go into it, so the
//! one file can be moved or sent; pictures on the web keep their address.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui_kit::base::input::HighlightStyleResolver;
use gpui_kit::component::highlighter::{HighlightTheme, highlight_code};
use gpui_kit::component::notification::NotificationType;
use gpui_kit::*;
use rp_core::language::PreviewKind;
use rp_core::markdown::html;

use crate::preview;
use crate::t;
use crate::workspace::{Workspace, notice};

/// A larger picture is not put into the page (it would be a third larger still): its address stays.
const MAX_PICTURE: u64 = 32 * 1024 * 1024;

/// File › Export › HTML Document (*.html): the window's active Markdown document as a web page.
pub fn export_html(ws: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(doc) = ws.active_doc().cloned() else { return };
    let d = doc.read(cx);
    // (the menu grays the item out; the command palette and a key do not)
    if d.preview_kind() != Some(PreviewKind::Markdown) {
        ws.error(t!("Only Markdown documents can be exported to HTML."), window, cx);
        return;
    }
    let (text, title, path) = (d.text(cx), d.title(), d.path.clone());
    let assets = cx.asset_source().clone();
    cx.spawn_in(window, async move |ws, cx| {
        let result = async {
            let asked = cx.update(|_, cx| ask_file(&title, path.as_deref(), "html", cx))?;
            let Some(to) = asked.await?? else { return Ok(None) };
            let Some(to) = with_extension(to, &["html", "htm"], cx).await? else { return Ok(None) };
            let name = to.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            // (its steps cannot be counted, so the ring turns)
            let progress = cx.update(|_, cx| {
                let title = crate::i18n::tf("Exporting {file}", &[("file", &name)]);
                crate::tasks::begin(title, t!("Making the web page…"), |_, _| String::new(), cx)
            })?;
            cx.background_spawn(async move {
                let page = markdown_page(&text, &stem(&title), path.as_deref().and_then(Path::parent), &*assets, &|| progress.cancelled());
                // (a page cut short is not written)
                if progress.cancelled() {
                    return Ok(None);
                }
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

/// The web page of a Markdown text whose pictures are found from `dir`. Once `cancelled` says so, the
/// slow parts (code to colour, pictures to read) are left out: the page is not wanted any more.
fn markdown_page(text: &str, title: &str, dir: Option<&Path>, assets: &dyn AssetSource, cancelled: &dyn Fn() -> bool) -> String {
    let names = Names::default();
    let pictures = RefCell::new(HashMap::new());
    html::page(
        text,
        &html::Options {
            title,
            alert: &|kind| {
                let icon = preview::ALERT_KINDS.iter().find(|k| k.0 == kind).map(|k| k.1.path());
                let icon = icon.and_then(|path| assets.load(&path).ok().flatten());
                let icon = icon.map(|svg| String::from_utf8_lossy(&svg).trim().replacen("<svg", "<svg aria-hidden=\"true\"", 1));
                (preview::alert_title(kind).to_string(), icon.unwrap_or_default())
            },
            code: &|lang, code| if cancelled() { Vec::new() } else { names.tokens(lang, code) },
            picture: &|url| {
                if cancelled() { None } else { pictures.borrow_mut().entry(url.to_string()).or_insert_with(|| picture(url, dir)).clone() }
            },
            code_css: &|| names.css(),
        },
    )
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
    fn tokens(&self, lang: &str, code: &str) -> Vec<html::Token> {
        let runs = highlight_code(lang, code, self);
        let names = self.0.lock().map(|n| n.clone()).unwrap_or_default();
        runs.into_iter().filter_map(|(range, style)| Some((range, class(names.get(style.fade_out? as usize)?)))).collect()
    }

    fn css(&self) -> String {
        let names = self.0.lock().map(|n| n.clone()).unwrap_or_default();
        let rules = |theme: Arc<HighlightTheme>, indent: &str| {
            // (names of one look share a rule)
            let mut looks: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for name in &names {
                if let Some(look) = theme.style(name).map(declarations).filter(|d| !d.is_empty()) {
                    looks.entry(look).or_default().push(format!(".{}", class(name)));
                }
            }
            looks.into_iter().map(|(look, classes)| format!("{indent}{} {{ {look} }}\n", classes.join(", "))).collect::<String>()
        };
        if names.is_empty() {
            return String::new();
        }
        format!(
            "{}@media (prefers-color-scheme: dark) {{\n{}}}\n",
            rules(HighlightTheme::default_light(), ""),
            rules(HighlightTheme::default_dark(), "  ")
        )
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
    use super::{base64, markdown_page, picture};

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
        let page = markdown_page("```rust\nlet x = 1; // one\n```\n\n> [!TIP]\n> text", "t", None, &gpui_kit::assets::Assets, &|| false);
        assert!(page.contains("<span class=\"c-keyword\">let</span>"), "{page}");
        assert!(page.contains("<span class=\"c-comment\">// one</span>"));
        assert_eq!(page.matches(".c-comment").count(), 2);
        assert!(page.contains("Tip</p>\n<p>text</p>"));
    }
}
