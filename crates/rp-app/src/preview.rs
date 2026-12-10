//! The live preview beside the editor (Notepad Pro's Preview): Markdown rendered, CSV and TSV as
//! a table, JSON as a tree that opens and closes. It follows the text as you type.
//!
//! Markdown goes through `rp_core::markdown` first (front matter as a table, footnotes, alert
//! titles) and is drawn by gpui-component's text view, with GitHub's alerts as containers of our
//! own. Its pictures are found from the document's folder, and its links open as they would on
//! GitHub: web pages in the browser, other text files as tabs, `#heading` and footnotes scroll.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::text::{MarkdownExtensions, TextView, TextViewState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rp_core::language::PreviewKind;
use rp_core::markdown::{AlertTitle, Prepared};

use crate::document::Document;
use crate::t;
use crate::theme::{self, Palette};
use crate::workspace::Workspace;

/// Larger documents are not previewed (the preview is redone on every change).
const MAX_BYTES: usize = 2 * 1024 * 1024;
/// Markdown up to this size is previewed as it is typed. A larger text is refreshed when typing
/// pauses for [`refresh_delay`] and made ready in the background: the view parses a whole text again
/// after each change, which takes seconds for a large one (timings in CLAUDE.md).
const LIVE_BYTES: usize = 64 * 1024;

/// How long typing must pause before a large Markdown text is shown again: Notepad Pro's preview
/// delay, 300 ms and 1 ms more for every 500 bytes (2.4 s for 1 MB), so a large text is parsed
/// less often while it is being edited.
fn refresh_delay(len: usize) -> Duration {
    Duration::from_millis(300 + len as u64 / 500)
}
const MAX_ROWS: usize = 2000;
const MAX_NODES: usize = 5000;

/// JSON nodes the user opened or closed, per document: (doc id, path) → open.
#[derive(Default)]
struct TreeState {
    toggled: HashSet<(u64, String)>,
}
impl Global for TreeState {}

/// A document's Markdown preview, kept by the document while the preview shows: the text view's
/// state (ours, so that a link can scroll it), and what the text was made into at which edit.
pub struct MdView {
    state: Entity<TextViewState>,
    /// The document's edit serial the view shows (`None`: not prepared yet).
    serial: Option<u64>,
    prepared: Arc<Prepared>,
    /// The alerts, with a container for each alert title of this text.
    extensions: MarkdownExtensions,
    too_large: bool,
    /// The pending update of a large text (a newer edit replaces it, which cancels it).
    job: Option<Task<()>>,
    /// Whether the view is still parsing the last text it was given.
    parsing: bool,
    /// A newer text made ready while the view was parsing, shown once that parse lands.
    waiting: Option<Prepared>,
    _parsed: Subscription,
}

impl MdView {
    fn new(cx: &mut Context<Document>) -> Self {
        let state = cx.new(|cx| TextViewState::markdown("", cx).selectable(true).scrollable(true));
        let _parsed = cx.observe(&state, |d, _, cx| {
            // (the alerts' containers may change with the text: the document's view reads them)
            if let Some(view) = d.preview.as_mut()
                && view.parsed(cx)
            {
                cx.notify();
            }
        });
        MdView {
            state,
            serial: None,
            prepared: Arc::default(),
            extensions: ALERTS.clone(),
            too_large: false,
            job: None,
            parsing: false,
            waiting: None,
            _parsed,
        }
    }

    /// Shows a text made ready by `rp_core::markdown`. While the view is still parsing an earlier
    /// text, the new one waits for it: the parser finishes a parse it has started even when a
    /// newer text comes, and the view then throws that result away, so handing the newer text
    /// over at once would only show nothing for longer.
    fn show(&mut self, prepared: Prepared, cx: &mut App) {
        if self.parsing {
            self.waiting = Some(prepared);
            return;
        }
        if prepared.titles != self.prepared.titles {
            self.extensions = extensions(&prepared.titles);
        }
        self.state.update(cx, |s, cx| s.set_text(&prepared.text, cx));
        self.prepared = Arc::new(prepared);
        // (a small text is parsed at once)
        self.parsing = !self.landed(cx);
    }

    /// Whether the view shows the last text it was given.
    fn landed(&self, cx: &App) -> bool {
        self.state.read(cx).rendered_text().source() == self.prepared.text
    }

    /// The view changed: when it was parsing and that parse has landed, the text that waited
    /// for it is handed over (then `true`).
    fn parsed(&mut self, cx: &mut App) -> bool {
        if !self.parsing || !self.landed(cx) {
            return false;
        }
        self.parsing = false;
        let Some(prepared) = self.waiting.take() else { return false };
        self.show(prepared, cx);
        true
    }
}

pub fn render(doc: &Entity<Document>, kind: PreviewKind, ws: &WeakEntity<Workspace>, p: &Palette, cx: &mut App) -> AnyElement {
    let body: AnyElement = if kind == PreviewKind::Markdown {
        markdown(doc, ws, p, cx)
    } else {
        let d = doc.read(cx);
        let (id, text) = (d.id, d.editor.read(cx).text().clone());
        if text.len() > MAX_BYTES {
            note(p, t!("The document is too large to preview."))
        } else {
            let s = text.to_string();
            match kind {
                PreviewKind::Csv => table(&s, b',', p),
                PreviewKind::Tsv => table(&s, b'\t', p),
                _ => json(id, &s, p, cx),
            }
        }
    };
    div()
        .id(("preview", doc.entity_id()))
        .flex_1()
        .min_w_0()
        .h_full()
        // (the Markdown view scrolls itself, drawing only the rows in sight)
        .when(kind != PreviewKind::Markdown, |d| d.overflow_y_scroll())
        .font_family(crate::workspace::ui_font())
        .child(body)
        .into_any_element()
}

/// The Markdown view: prepared again only after an edit (the document's serial), then handed to the
/// text view, which parses it in the background. A large text waits for a pause in the typing
/// ([`refresh_delay`]), and for the view to finish parsing the text before it.
fn markdown(doc: &Entity<Document>, ws: &WeakEntity<Workspace>, p: &Palette, cx: &mut App) -> AnyElement {
    let (state, extensions, too_large) = doc.update(cx, |d, cx| {
        let serial = d.edit_serial();
        let editor = d.editor.clone();
        if d.preview.is_none() {
            d.preview = Some(MdView::new(cx));
        }
        let view = d.preview.as_mut().expect("made above");
        if view.serial != Some(serial) {
            let text = editor.read(cx).text().clone();
            // (a large text opened now shows at once, made ready in the background all the same)
            let delay = if view.serial.is_some() { refresh_delay(text.len()) } else { Duration::ZERO };
            view.serial = Some(serial);
            view.too_large = text.len() > MAX_BYTES;
            view.job = None;
            // (an older text that waited is not wanted any more: this one replaces it)
            view.waiting = None;
            if view.too_large {
                // (nothing to prepare: the preview says so)
            } else if text.len() <= LIVE_BYTES {
                view.show(rp_core::markdown::prepare(&text.to_string()), cx);
            } else {
                view.job = Some(cx.spawn(async move |doc, cx| {
                    cx.background_executor().timer(delay).await;
                    let prepared = cx.background_spawn(async move { rp_core::markdown::prepare(&text.to_string()) }).await;
                    let _ = doc.update(cx, |d, cx| {
                        if d.edit_serial() == serial
                            && let Some(view) = d.preview.as_mut()
                        {
                            view.show(prepared, cx);
                            cx.notify();
                        }
                    });
                }));
            }
        }
        (view.state.clone(), view.extensions.clone(), view.too_large)
    });
    if too_large {
        return note(p, t!("The document is too large to preview."));
    }
    let dir: Option<Arc<Path>> = doc.read(cx).path.as_deref().and_then(Path::parent).map(Arc::from);
    let pictures = dir.clone();
    let (weak, ws) = (doc.downgrade(), ws.clone());
    // (the view's flags win over the state's on every frame)
    let view = TextView::new(&state)
        .selectable(true)
        .scrollable(true)
        .size_full()
        .markdown_extensions(extensions)
        .image_source(move |uri| picture(uri, pictures.as_deref()))
        .on_link_click(move |url, _, window, cx| follow_link(url, &weak, &ws, dir.as_deref(), window, cx));
    div().size_full().pt_4().pl_4().pr_1().text_sm().child(view).into_any_element()
}

// ------------------------------------------------------------------------------------ alerts

/// GitHub's alerts: a quote that opens with `[!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]` or
/// `[!CAUTION]` on its first line, drawn as GitHub draws it (a coloured bar, the kind's icon and
/// title), with Obsidian's `[!INFO]` as a note titled Info. The marker matches in any case. As on
/// GitHub, only a quote at the top level is an alert. Words after the marker are its title, as in
/// Obsidian (`rp_core::markdown` gives such an alert a marker of its own, see [`extensions`]). The
/// quote's blocks stay the document's text (selection and copy go through them); the kind's title
/// is the app's, so it follows the UI language.
///
/// rustyfiles rewrites the marker into a bold title in a plain quote (its viewer's toolkit has no
/// such hook); gpui-base 0.11 draws such quotes in a container of our own (`block_surface`). Built
/// once: equal registrations keep the parsed document between frames.
static ALERTS: LazyLock<MarkdownExtensions> = LazyLock::new(|| {
    ALERT_KINDS
        .iter()
        .fold(MarkdownExtensions::default(), |ext, &kind| ext.block_surface(kind.0, move |window, cx| alert(kind, None, true, window, cx)))
});

/// The alerts, and a container for each alert of this text with a marker of its own (`[!tip-t0]`):
/// a title of its own, or no text under it.
fn extensions(titles: &[AlertTitle]) -> MarkdownExtensions {
    titles.iter().enumerate().fold(ALERTS.clone(), |ext, (n, t)| {
        let kind = *ALERT_KINDS.iter().find(|k| k.0 == t.kind).unwrap_or(&ALERT_KINDS[0]);
        let (title, body) = (t.title.clone().map(SharedString::from), t.body);
        ext.block_surface(format!("{}-t{n}", t.kind), move |window, cx| alert(kind, title.clone(), body, window, cx))
    })
}

/// (marker, icon, GitHub's colour on light and on dark backgrounds)
type AlertKind = (&'static str, L, u32, u32);

const ALERT_KINDS: [AlertKind; 6] = [
    ("note", L::Info, 0x0969DA, 0x4493F8),
    ("info", L::Info, 0x0969DA, 0x4493F8),
    ("tip", L::Lightbulb, 0x1A7F37, 0x3FB950),
    ("important", L::MessageSquareWarning, 0x8250DF, 0xAB7DF8),
    ("warning", L::TriangleAlert, 0x9A6700, 0xD29922),
    ("caution", L::OctagonAlert, 0xD1242F, 0xF85149),
];

/// The container of one alert: the text view adds the quote's blocks after the title. `title`
/// replaces the kind's; `body: false` is an alert of a title only, whose one invisible line (see
/// `rp_core::markdown::AlertTitle`) the title covers.
fn alert((marker, icon, light, dark): AlertKind, title: Option<SharedString>, body: bool, window: &mut Window, cx: &mut App) -> Div {
    let p = Palette::for_window(window, cx);
    let color: Hsla = rgb(if p.dark { dark } else { light }).into();
    let title = title.unwrap_or_else(|| {
        match marker {
            "note" => t!("Note"),
            "info" => t!("Info"),
            "tip" => t!("Tip"),
            "important" => t!("Important"),
            "warning" => t!("Warning"),
            _ => t!("Caution"),
        }
        .into()
    });
    let covered = window.line_height();
    div().border_l_2().border_color(color).pl_3().py_1().child(
        h_flex()
            // (the title is not document text: a screen reader hears it from this label)
            .id("md-alert-title")
            .role(Role::Label)
            .aria_value(title.clone())
            .map(|d| if body { d.mb_2() } else { d.mb(-covered) })
            .gap_2()
            .items_center()
            .text_color(color)
            .font_weight(FontWeight::SEMIBOLD)
            .child(Icon::new(icon).size(px(16.)).flex_shrink_0())
            .child(title),
    )
}

// ------------------------------------------------------------------------- pictures and links

/// Where a picture of the document comes from: a path from the document's folder (or a full path,
/// or a `file:` URL) is read from disk; a `data:` URL is decoded here (the view leaves that to us
/// once we resolve its pictures); a web address stays one (GPUI has no HTTP client here, so it
/// shows nothing, as before).
fn picture(uri: &SharedUri, dir: Option<&Path>) -> ImageSource {
    let s: &str = uri.as_ref();
    if s.starts_with("data:") {
        return data_picture(s).map_or_else(|| uri.clone().into(), ImageSource::Image);
    }
    if has_scheme(s) && !s.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("file:")) {
        return uri.clone().into();
    }
    match local_path(s, dir) {
        Some(path) => ImageSource::Resource(Resource::Path(path.into())),
        None => uri.clone().into(),
    }
}

/// `data:` pictures, decoded once (the view asks on every frame). Failures are kept too.
static DATA_PICTURES: LazyLock<parking_lot::Mutex<HashMap<u64, Option<Arc<Image>>>>> = LazyLock::new(Default::default);

fn data_picture(url: &str) -> Option<Arc<Image>> {
    use std::hash::{BuildHasher as _, RandomState};
    static SEED: LazyLock<RandomState> = LazyLock::new(RandomState::new);
    let key = SEED.hash_one(url);
    let mut cache = DATA_PICTURES.lock();
    if let Some(found) = cache.get(&key) {
        return found.clone();
    }
    let decoded = (|| {
        let data = data_url::DataUrl::process(url).ok()?;
        let mime = data.mime_type();
        let format = ImageFormat::from_mime_type(&format!("{}/{}", mime.type_, mime.subtype))?;
        let (bytes, _) = data.decode_to_vec().ok()?;
        Some(Arc::new(Image::from_bytes(format, bytes)))
    })();
    if cache.len() >= 64 {
        cache.clear();
    }
    cache.insert(key, decoded.clone());
    decoded
}

/// Whether `s` starts with a URL scheme (`https:`, `mailto:`), not a drive letter (`C:`).
fn has_scheme(s: &str) -> bool {
    s.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

/// The file a link or picture names: a `file:` URL or a full path as it is, anything else from the
/// document's folder (an untitled document has none). `%20` and the like are decoded.
fn local_path(s: &str, dir: Option<&Path>) -> Option<PathBuf> {
    let s = s.trim().trim_start_matches('<').trim_end_matches('>');
    let s = match s.get(..5).filter(|p| p.eq_ignore_ascii_case("file:")) {
        Some(_) => {
            let rest = s[5..].trim_start_matches('/');
            // (file:///C:/x is C:/x on Windows; file:///home/x is /home/x)
            if rest.get(1..2) == Some(":") { rest.to_string() } else { format!("/{rest}") }
        }
        None => s.to_string(),
    };
    if s.is_empty() {
        return None;
    }
    let path = PathBuf::from(rp_core::markdown::percent_decode(&s));
    if path.is_absolute() || path.has_root() { Some(path) } else { dir.map(|d| d.join(path)) }
}

/// A link of the preview, clicked: `#id` scrolls to that heading or footnote, a web address (or
/// `mailto:` and the like) opens in the browser, a file next to the document opens as a tab when
/// it is text, and with its app when it is not (a folder in Explorer). A missing file does nothing.
fn follow_link(url: &str, doc: &WeakEntity<Document>, ws: &WeakEntity<Workspace>, dir: Option<&Path>, window: &mut Window, cx: &mut App) {
    if let Some(fragment) = url.strip_prefix('#') {
        scroll_to(doc, fragment, cx);
        return;
    }
    if has_scheme(url) && !url.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("file:")) {
        cx.open_url(url);
        return;
    }
    // (another file's `#heading` and `?query` are not part of its name)
    let name = url.split(['#', '?']).next().unwrap_or(url);
    let Some(path) = local_path(name, dir) else { return };
    let ws = ws.clone();
    window
        .spawn(cx, async move |cx| {
            let probe = path.clone();
            let text = cx
                .background_spawn(async move {
                    if probe.is_dir() {
                        return Some(false);
                    }
                    let mut head = Vec::with_capacity(8192);
                    std::io::Read::read_to_end(&mut std::io::Read::take(std::fs::File::open(&probe).ok()?, 8192), &mut head).ok()?;
                    Some(!rp_core::encoding::looks_binary(&head))
                })
                .await;
            match text {
                Some(true) => {
                    let _ = ws.update_in(cx, |ws, window, cx| ws.open_path(path, None, None, window, cx));
                }
                Some(false) => {
                    let _ = cx.update(|_, cx| cx.open_with_system(&path));
                }
                None => {}
            }
        })
        .detach();
}

/// Scrolls the preview to `#fragment`: a heading (GitHub's id), a footnote or a reference to one,
/// or an `<a name>` anchor.
fn scroll_to(doc: &WeakEntity<Document>, fragment: &str, cx: &mut App) {
    let Some(doc) = doc.upgrade() else { return };
    let Some((state, prepared)) = doc.read(cx).preview.as_ref().map(|v| (v.state.clone(), v.prepared.clone())) else { return };
    let Some(at) = prepared.anchor(fragment) else { return };
    state.update(cx, |s, cx| {
        // (the first text drawn from there on: a heading's `#` marks and an anchor's tags draw nothing)
        let text = &prepared.text;
        let mut end = (at + 4096).min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        if let Some(r) = s.rendered_text().range_for_source(at..end) {
            // from the end, a reveal scrolls up only as far as the line: it comes to the top, as a
            // browser shows the heading a link goes to
            let list = s.list_state().clone();
            list.scroll_to(ListOffset { item_ix: list.item_count(), offset_in_item: px(0.) });
            let _ = s.reveal_range(r.start..r.start, cx);
        }
    });
}

fn note(p: &Palette, text: &str) -> AnyElement {
    div().p_4().text_sm().text_color(p.text_secondary).child(text.to_string()).into_any_element()
}

fn table(text: &str, delimiter: u8, p: &Palette) -> AnyElement {
    let mut rdr = csv::ReaderBuilder::new().delimiter(delimiter).has_headers(false).flexible(true).from_reader(text.as_bytes());
    let rows: Vec<Vec<String>> =
        rdr.records().take(MAX_ROWS).filter_map(Result::ok).map(|r| r.iter().map(str::to_string).collect()).collect();
    if rows.is_empty() {
        return note(p, t!("Nothing to show."));
    }
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    // column widths from the longest cell (in characters), within limits
    let widths: Vec<f32> = (0..cols)
        .map(|c| {
            rows.iter().take(200).map(|r| r.get(c).map_or(0, |s| s.chars().count())).max().unwrap_or(0).clamp(3, 40) as f32 * 7.5 + 16.
        })
        .collect();
    let mut grid = v_flex().min_w_full();
    for (ri, row) in rows.iter().enumerate() {
        let mut line = h_flex().border_b_1().border_color(p.divider).when(ri == 0, |d| d.font_weight(FontWeight::SEMIBOLD).bg(p.hover));
        for (c, w) in widths.iter().enumerate() {
            line = line.child(
                div()
                    .w(px(*w))
                    .flex_shrink_0()
                    .px_2()
                    .py_1()
                    .text_xs()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .border_r_1()
                    .border_color(p.divider)
                    .child(row.get(c).cloned().unwrap_or_default()),
            );
        }
        grid = grid.child(line);
    }
    div().id("csv-table").overflow_x_scroll().p_2().child(grid).into_any_element()
}

fn json(doc_id: u64, text: &str, p: &Palette, cx: &mut App) -> AnyElement {
    let value: serde_json::Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => {
            return note(p, &crate::i18n::tf("Not valid JSON: {error}", &[("error", &e.to_string())]));
        }
    };
    if !cx.has_global::<TreeState>() {
        cx.set_global(TreeState::default());
    }
    let toggled = cx.global::<TreeState>().toggled.clone();
    let mut rows = Vec::new();
    let mut budget = MAX_NODES;
    walk(doc_id, None, "", &value, 0, &toggled, p, &mut rows, &mut budget);
    v_flex().p_2().children(rows).into_any_element()
}

/// Nodes deeper than this start closed.
const OPEN_DEPTH: usize = 2;

#[allow(clippy::too_many_arguments)]
fn walk(
    doc_id: u64,
    key: Option<String>,
    path: &str,
    v: &serde_json::Value,
    depth: usize,
    toggled: &HashSet<(u64, String)>,
    p: &Palette,
    out: &mut Vec<AnyElement>,
    budget: &mut usize,
) {
    if *budget == 0 {
        return;
    }
    *budget -= 1;
    let indent = px(depth as f32 * 16.);
    let label = key.map(|k| format!("{k}: ")).unwrap_or_default();
    let container = matches!(v, serde_json::Value::Object(_) | serde_json::Value::Array(_));
    if !container {
        let (shown, color) = match v {
            serde_json::Value::String(s) => (format!("\"{s}\""), p.added),
            serde_json::Value::Number(n) => (n.to_string(), p.accent),
            serde_json::Value::Bool(b) => (b.to_string(), p.modified),
            _ => ("null".into(), p.text_tertiary),
        };
        out.push(
            h_flex()
                .pl(indent + px(18.))
                .h(px(22.))
                .gap_1()
                .text_xs()
                .child(div().text_color(p.text_secondary).child(label))
                .child(div().text_color(color).overflow_hidden().whitespace_nowrap().text_ellipsis().child(shown))
                .into_any_element(),
        );
        return;
    }
    let default_open = depth < OPEN_DEPTH;
    let open = default_open != toggled.contains(&(doc_id, path.to_string()));
    let (summary, children): (String, Vec<(String, &serde_json::Value)>) = match v {
        serde_json::Value::Object(m) => (format!("{{{}}}", m.len()), m.iter().map(|(k, v)| (k.clone(), v)).collect()),
        serde_json::Value::Array(a) => (format!("[{}]", a.len()), a.iter().enumerate().map(|(i, v)| (i.to_string(), v)).collect()),
        _ => unreachable!(),
    };
    let key_path = path.to_string();
    out.push(
        h_flex()
            .id(SharedString::from(format!("json-{doc_id}-{path}")))
            .pl(indent)
            .h(px(22.))
            .gap_1()
            .text_xs()
            .rounded(theme::RADIUS_SM)
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .child(Icon::new(if open { L::ChevronDown } else { L::ChevronRight }).size(px(14.)).text_color(p.text_secondary))
            .child(div().text_color(p.text_secondary).child(label))
            .child(div().text_color(p.text_tertiary).child(summary))
            .on_click(move |_, window, cx| {
                let st = cx.global_mut::<TreeState>();
                let k = (doc_id, key_path.clone());
                if !st.toggled.remove(&k) {
                    st.toggled.insert(k);
                }
                window.refresh();
            })
            .into_any_element(),
    );
    if open {
        for (k, child) in children {
            let child_path = format!("{path}/{k}");
            walk(doc_id, Some(k), &child_path, child, depth + 1, toggled, p, out, budget);
        }
    }
}
