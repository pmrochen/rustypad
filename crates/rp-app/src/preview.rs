//! The live preview beside the editor (Notepad Pro's Preview): Markdown rendered, CSV and TSV as
//! a table, JSON as a tree that opens and closes. It follows the text as you type: a small text at
//! once, a larger one (over 64 KB) when typing pauses, made ready in the background, as the word
//! count does. What a document's preview shows is kept by the document ([`Preview`]), so a frame
//! only draws it, and only the rows in sight.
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
use gpui_kit::component::{Icon, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rp_core::json::Value;
use rp_core::language::PreviewKind;
use rp_core::markdown::{AlertTitle, Prepared};

use crate::controls::Look as _;
use crate::document::Document;
use crate::t;
use crate::theme::{self, Palette};
use crate::workspace::Workspace;

/// Larger documents are not previewed (the preview is redone on every change).
pub(crate) const MAX_BYTES: usize = 2 * 1024 * 1024;
/// Markdown up to this size is previewed as it is typed. A larger text is refreshed when typing
/// pauses for [`refresh_delay`] and made ready in the background: the view parses a whole text again
/// after each change, which takes seconds for a large one (timings in CLAUDE.md).
pub(crate) const LIVE_BYTES: usize = 64 * 1024;

/// How long typing must pause before a large text is shown again in the preview: 300 ms and 1 ms
/// more for every 2 KB (0.8 s for 1 MB, 1.3 s for 2 MB), so a large text is parsed less often while
/// it is being edited. Notepad Pro waits 1 ms for every 500 bytes; with the vendored `markdown`
/// (linear parsing) the wait now takes about as long as the parse after it (timings in CLAUDE.md).
fn refresh_delay(len: usize) -> Duration {
    Duration::from_millis(300 + len as u64 / 2048)
}
/// The table shows up to this many rows, the JSON tree up to this many nodes.
pub(crate) const MAX_ROWS: usize = 50_000;
pub(crate) const MAX_NODES: usize = 50_000;

/// JSON nodes the user opened or closed, per document: (doc id, path) → open. `generation`
/// changes with each of them, so a tree laid out for an older one is laid out again.
#[derive(Default)]
struct TreeState {
    toggled: HashSet<(u64, String)>,
    generation: u64,
}
impl Global for TreeState {}

/// The JSON nodes opened or closed so far (for printing the tree as it shows).
pub(crate) fn toggled(cx: &App) -> HashSet<(u64, String)> {
    cx.try_global::<TreeState>().map(|t| t.toggled.clone()).unwrap_or_default()
}

/// What a document's preview shows, kept by the document while the preview shows.
pub enum Preview {
    Markdown(Box<MdView>),
    Data(DataView),
}

impl Preview {
    fn kind(&self) -> PreviewKind {
        match self {
            Preview::Markdown(_) => PreviewKind::Markdown,
            Preview::Data(view) => view.kind,
        }
    }
}

/// Lets go of what a document's preview kept when the preview is hidden (`shown: None`) or
/// shows another kind of text.
pub fn release(doc: &Entity<Document>, shown: Option<PreviewKind>, cx: &mut App) {
    let kept = doc.read(cx).preview.as_ref().map(Preview::kind);
    if kept.is_some() && kept != shown {
        doc.update(cx, |d, _| d.preview = None);
    }
}

/// A document's Markdown preview, kept by the document while the preview shows: the text view's
/// state (ours, so that a link can scroll it), and what the text was made into at which edit.
pub struct MdView {
    state: Entity<TextViewState>,
    moves: crate::scrollbar::Moves,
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
            if let Some(Preview::Markdown(view)) = d.preview.as_mut()
                && view.parsed(cx)
            {
                cx.notify();
            }
        });
        MdView {
            state,
            moves: Default::default(),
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

pub fn render(
    doc: &Entity<Document>,
    kind: PreviewKind,
    ws: &WeakEntity<Workspace>,
    p: &Palette,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let body: AnyElement = if kind == PreviewKind::Markdown { markdown(doc, ws, p, window, cx) } else { data(doc, kind, p, cx) };
    // (each view scrolls itself, drawing only the rows in sight)
    div()
        .id(("preview", doc.entity_id()))
        .flex_1()
        .min_w_0()
        .h_full()
        .font_family(crate::workspace::ui_font())
        .child(body)
        .into_any_element()
}

/// The Markdown view: prepared again only after an edit (the document's serial), then handed to the
/// text view, which parses it in the background. A large text waits for a pause in the typing
/// ([`refresh_delay`]), and for the view to finish parsing the text before it.
fn markdown(doc: &Entity<Document>, ws: &WeakEntity<Workspace>, p: &Palette, window: &mut Window, cx: &mut App) -> AnyElement {
    let (state, moves, extensions, too_large) = doc.update(cx, |d, cx| {
        let serial = d.edit_serial();
        let editor = d.editor.clone();
        if !matches!(d.preview, Some(Preview::Markdown(_))) {
            d.preview = Some(Preview::Markdown(Box::new(MdView::new(cx))));
        }
        let Some(Preview::Markdown(view)) = d.preview.as_mut() else { unreachable!("made above") };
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
                            && let Some(Preview::Markdown(view)) = d.preview.as_mut()
                        {
                            view.show(prepared, cx);
                            cx.notify();
                        }
                    });
                }));
            }
        }
        (view.state.clone(), view.moves.clone(), view.extensions.clone(), view.too_large)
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
    let list = state.read(cx).list_state().clone();
    let bar = crate::scrollbar::over_text_view(&list, &moves, window, cx);
    div()
        .size_full()
        .pt_4()
        .pl_4()
        .pr_1()
        .text_sm()
        .child(div().relative().size_full().child(view).child(div().absolute().inset_0().child(bar)))
        .into_any_element()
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
/// gpui-base draws such quotes in a container of our own (`block_surface`). Built once: equal registrations keep the parsed document between frames.
pub(crate) static ALERTS: LazyLock<MarkdownExtensions> = LazyLock::new(|| {
    ALERT_KINDS
        .iter()
        .fold(MarkdownExtensions::default(), |ext, &kind| ext.block_surface(kind.0, move |window, cx| alert(kind, None, true, window, cx)))
});

/// The alerts, and a container for each alert of this text with a marker of its own (`[!tip-t0]`):
/// a title of its own, or no text under it.
pub(crate) fn extensions(titles: &[AlertTitle]) -> MarkdownExtensions {
    titles.iter().enumerate().fold(ALERTS.clone(), |ext, (n, t)| {
        let kind = *ALERT_KINDS.iter().find(|k| k.0 == t.kind).unwrap_or(&ALERT_KINDS[0]);
        let (title, body) = (t.title.clone().map(SharedString::from), t.body);
        ext.block_surface(format!("{}-t{n}", t.kind), move |window, cx| alert(kind, title.clone(), body, window, cx))
    })
}

/// (marker, icon, GitHub's colour on light and on dark backgrounds)
pub(crate) type AlertKind = (&'static str, L, u32, u32);

pub(crate) const ALERT_KINDS: [AlertKind; 6] = [
    ("note", L::Info, 0x0969DA, 0x4493F8),
    ("info", L::Info, 0x0969DA, 0x4493F8),
    ("tip", L::Lightbulb, 0x1A7F37, 0x3FB950),
    ("important", L::MessageSquareWarning, 0x8250DF, 0xAB7DF8),
    ("warning", L::TriangleAlert, 0x9A6700, 0xD29922),
    ("caution", L::OctagonAlert, 0xD1242F, 0xF85149),
];

/// An alert's title when it has none of its own.
pub(crate) fn alert_title(marker: &str) -> &'static str {
    match marker {
        "note" => t!("Note"),
        "info" => t!("Info"),
        "tip" => t!("Tip"),
        "important" => t!("Important"),
        "warning" => t!("Warning"),
        _ => t!("Caution"),
    }
}

/// The container of one alert: the text view adds the quote's blocks after the title. `title`
/// replaces the kind's; `body: false` is an alert of a title only, whose one invisible line (see
/// `rp_core::markdown::AlertTitle`) the title covers.
fn alert((marker, icon, light, dark): AlertKind, title: Option<SharedString>, body: bool, window: &mut Window, cx: &mut App) -> Div {
    let p = Palette::for_window(window, cx);
    let color: Hsla = rgb(if p.dark { dark } else { light }).into();
    let title = title.unwrap_or_else(|| alert_title(marker).into());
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

pub(crate) fn data_picture(url: &str) -> Option<Arc<Image>> {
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
pub(crate) fn has_scheme(s: &str) -> bool {
    s.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

/// The file a link or picture names: a `file:` URL or a full path as it is, anything else from the
/// document's folder (an untitled document has none). `%20` and the like are decoded.
pub(crate) fn local_path(s: &str, dir: Option<&Path>) -> Option<PathBuf> {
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
                    let _ = ws.update_in(cx, |ws, window, cx| ws.open_path(path, window, cx));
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
    let Some(Preview::Markdown(view)) = doc.read(cx).preview.as_ref() else { return };
    let (state, prepared) = (view.state.clone(), view.prepared.clone());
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

// --------------------------------------------------------------------------- CSV, TSV and JSON

/// A document's CSV, TSV or JSON preview: the text parsed at an edit, kept until the next one.
pub struct DataView {
    kind: PreviewKind,
    /// The document's edit serial the view shows (`None`: not parsed yet).
    serial: Option<u64>,
    /// The parsed text (`None` until the first parse lands).
    data: Option<Arc<Data>>,
    /// The JSON tree's rows, laid out for this generation of the opened and closed nodes.
    tree: Option<(u64, Arc<Vec<JsonRow>>)>,
    /// The pending parse of a large text (a newer edit replaces it, which cancels it).
    job: Option<Task<()>>,
}

enum Data {
    TooLarge,
    Table(Table),
    Json(Result<Value, String>),
}

struct Table {
    rows: Vec<Vec<SharedString>>,
    /// Each column's width.
    widths: Vec<f32>,
    /// There are more rows than are shown.
    cut: bool,
}

fn parse(kind: PreviewKind, text: &str) -> Data {
    match kind {
        PreviewKind::Csv | PreviewKind::Tsv => Data::Table(parse_table(text, delimiter(kind, text))),
        _ => Data::Json(text.parse()),
    }
}

/// The CSV, TSV or JSON view: parsed again only after an edit (the document's serial), at once when
/// the text is small, otherwise in the background when typing pauses ([`refresh_delay`]); the last
/// parse shows meanwhile.
fn data(doc: &Entity<Document>, kind: PreviewKind, p: &Palette, cx: &mut App) -> AnyElement {
    let (data, tree, doc_id) = doc.update(cx, |d, cx| {
        let serial = d.edit_serial();
        let (doc_id, editor) = (d.id, d.editor.clone());
        if !matches!(&d.preview, Some(Preview::Data(view)) if view.kind == kind) {
            d.preview = Some(Preview::Data(DataView { kind, serial: None, data: None, tree: None, job: None }));
        }
        let Some(Preview::Data(view)) = d.preview.as_mut() else { unreachable!("made above") };
        if view.serial != Some(serial) {
            let text = editor.read(cx).text().clone();
            // (a large text opened now shows at once, parsed in the background all the same)
            let delay = if view.serial.is_some() { refresh_delay(text.len()) } else { Duration::ZERO };
            view.serial = Some(serial);
            view.job = None;
            if text.len() > MAX_BYTES {
                view.data = Some(Arc::new(Data::TooLarge));
            } else if text.len() <= LIVE_BYTES {
                view.data = Some(Arc::new(parse(kind, &text.to_string())));
                view.tree = None;
            } else {
                view.job = Some(cx.spawn(async move |doc, cx| {
                    cx.background_executor().timer(delay).await;
                    let data = cx.background_spawn(async move { parse(kind, &text.to_string()) }).await;
                    let _ = doc.update(cx, |d, cx| {
                        if d.edit_serial() == serial
                            && let Some(Preview::Data(view)) = d.preview.as_mut()
                        {
                            view.data = Some(Arc::new(data));
                            view.tree = None;
                            cx.notify();
                        }
                    });
                }));
            }
        }
        // (the tree is laid out again when the text changed or a node was opened or closed)
        let tree = match view.data.as_deref() {
            Some(Data::Json(Ok(value))) => {
                let state = cx.try_global::<TreeState>();
                let generation = state.map_or(0, |t| t.generation);
                if view.tree.as_ref().is_none_or(|t| t.0 != generation) {
                    let none = HashSet::new();
                    let toggled = state.map_or(&none, |t| &t.toggled);
                    view.tree = Some((generation, Arc::new(json_rows(doc_id, value, Some(toggled)))));
                }
                view.tree.as_ref().map(|t| t.1.clone())
            }
            _ => None,
        };
        (view.data.clone(), tree, doc_id)
    });
    let Some(data) = data else {
        // (the first parse of a large text has not landed yet)
        return div().into_any_element();
    };
    match &*data {
        Data::TooLarge => note(p, t!("The document is too large to preview.")),
        Data::Json(Err(e)) => note(p, &crate::i18n::tf("Not valid JSON: {error}", &[("error", e)])),
        Data::Json(Ok(_)) => {
            let tree = tree.unwrap_or_default();
            let cut = tree.len() >= MAX_NODES;
            with_cut(tree_view(doc_id, tree, doc.entity_id(), p), cut, p)
        }
        Data::Table(t) if t.rows.is_empty() => note(p, t!("Nothing to show.")),
        Data::Table(t) => with_cut(table_view(data.clone(), doc.entity_id(), p), t.cut, p),
    }
}

/// That a table or a tree goes on after its last row.
pub(crate) fn only_first() -> String {
    const { assert!(MAX_ROWS == MAX_NODES) };
    crate::i18n::tf("Only the first {count} rows are shown.", &[("count", &MAX_ROWS.to_string())])
}

/// The rows, and under them, when it is so, that there are more.
fn with_cut(rows: AnyElement, cut: bool, p: &Palette) -> AnyElement {
    if !cut {
        return rows;
    }
    let words = div()
        .id("preview-cut")
        .role(Role::Label)
        .aria_value(only_first())
        .flex_shrink_0()
        .px_4()
        .py_1()
        .border_t_1()
        .border_color(p.divider)
        .text_xs()
        .text_color(p.text_secondary)
        .child(only_first());
    div().size_full().flex().flex_col().child(div().flex_1().min_h_0().child(rows)).child(words).into_any_element()
}

fn note(p: &Palette, text: &str) -> AnyElement {
    div().p_4().text_sm().text_color(p.text_secondary).child(text.to_string()).into_any_element()
}

/// What separates a table's cells. A .csv file may have semicolons (Excel's, where the comma is for decimals) or
/// tabs as well: the one that gives the first rows the same number of cells, before one that gives them more.
pub(crate) fn delimiter(kind: PreviewKind, text: &str) -> u8 {
    const LOOKED_AT: usize = 64 * 1024;
    const ROWS: usize = 50;
    if kind != PreviewKind::Csv {
        return b'\t';
    }
    // (Excel's own way to say it)
    let first = text.lines().next().unwrap_or_default();
    if let Some(&[sign @ (b',' | b';' | b'\t')]) = first.strip_prefix("sep=").map(str::as_bytes) {
        return sign;
    }
    let start = &text[..text.floor_char_boundary(LOOKED_AT)];
    // how many rows in a thousand have as many cells as most have, and how many those are
    let fit = |sign: u8| {
        let mut cells: Vec<usize> = every_record(start, sign).take(ROWS + 1).map(|row| row.len()).collect();
        // (the last one may be cut short)
        if start.len() < text.len() && cells.len() > 1 {
            cells.pop();
        }
        let usual = cells.iter().copied().filter(|n| *n > 1).max_by_key(|n| cells.iter().filter(|m| *m == n).count())?;
        let share = cells.iter().filter(|n| **n == usual).count() * 1000 / cells.len();
        // (a single row tells nothing by that)
        Some((share, if cells.len() > 1 { 0 } else { usual }))
    };
    // (of equals the last: "12,50;13,40" has two cells in each row, not three)
    let signs = *b",;\t";
    signs.into_iter().filter_map(|sign| Some((fit(sign)?, sign))).max_by_key(|(fit, _)| *fit).map_or(b',', |(_, sign)| sign)
}

/// A CSV or TSV text's rows as far as they are shown, and whether there are more.
pub(crate) fn records(text: &str, delimiter: u8) -> (Vec<csv::StringRecord>, bool) {
    let mut all = every_record(text, delimiter);
    let rows = all.by_ref().take(MAX_ROWS).collect();
    (rows, all.next().is_some())
}

/// All its rows, for an export to HTML.
pub(crate) fn every_record(text: &str, delimiter: u8) -> impl Iterator<Item = csv::StringRecord> {
    let rdr = csv::ReaderBuilder::new().delimiter(delimiter).has_headers(false).flexible(true).from_reader(text.as_bytes());
    rdr.into_records().filter_map(Result::ok)
}

fn parse_table(text: &str, delimiter: u8) -> Table {
    let (rows, cut) = records(text, delimiter);
    let rows: Vec<Vec<SharedString>> = rows.iter().map(|r| r.iter().map(|c| SharedString::from(c.to_string())).collect()).collect();
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    // column widths from the longest cell (in characters), within limits
    let widths = (0..cols)
        .map(|c| {
            rows.iter().take(200).map(|r| r.get(c).map_or(0, |s| s.chars().count())).max().unwrap_or(0).clamp(3, 40) as f32 * 7.5 + 16.
        })
        .collect();
    Table { rows, widths, cut }
}

/// The table, drawing only the rows in sight (rows have one height: their cells do not wrap).
fn table_view(data: Arc<Data>, id: EntityId, p: &Palette) -> AnyElement {
    let Data::Table(t) = &*data else { unreachable!("a table") };
    let (count, p) = (t.rows.len(), *p);
    let list = uniform_list(("csv-rows", id), count, move |range, _, _| {
        let Data::Table(t) = &*data else { return Vec::new() };
        range.map(|ri| table_row(t, ri, &p)).collect()
    })
    .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
    .size_full();
    div().size_full().p_2().child(list).into_any_element()
}

fn table_row(t: &Table, ri: usize, p: &Palette) -> AnyElement {
    let row = &t.rows[ri];
    let mut line = h_flex()
        .id(ri)
        .role(Role::Row)
        .aria_label(row.iter().map(SharedString::as_ref).collect::<Vec<_>>().join(", "))
        .border_b_1()
        .border_color(p.divider)
        .when(ri == 0, |d| d.font_weight(FontWeight::SEMIBOLD).bg(p.hover));
    for (c, w) in t.widths.iter().enumerate() {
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
    line.into_any_element()
}

/// Nodes deeper than this start closed.
const OPEN_DEPTH: usize = 2;

/// Whether a node at this depth is open, `toggled` once it was opened or closed by hand.
pub(crate) fn is_open(depth: usize, toggled: bool) -> bool {
    (depth < OPEN_DEPTH) != toggled
}

/// A longer value is cut to this many characters (the row shows one line anyway).
const MAX_VALUE_CHARS: usize = 500;

/// One row of the JSON tree: a value, or a node (an object or an array) that opens and closes.
pub(crate) struct JsonRow {
    pub depth: usize,
    pub label: SharedString,
    /// A value's text, or a node's summary (`{3}`, `[10]`).
    pub text: SharedString,
    pub tone: Tone,
    /// Where it is in the document (`/items/0/name`).
    path: String,
    /// A node: whether it is open.
    pub open: Option<bool>,
}

/// The tree's rows with these nodes opened or closed; `None`: every node open and every value whole,
/// as an export must not leave anything out.
pub(crate) fn json_rows(doc_id: u64, value: &Value, toggled: Option<&HashSet<(u64, String)>>) -> Vec<JsonRow> {
    let (mut rows, mut budget) = (Vec::new(), MAX_NODES);
    flatten(doc_id, None, "", value, 0, toggled, &mut rows, &mut budget);
    rows
}

#[derive(Clone, Copy)]
pub(crate) enum Tone {
    Str,
    Num,
    Bool,
    Null,
    Summary,
}

impl Tone {
    pub fn color(self, p: &Palette) -> Hsla {
        match self {
            Tone::Str => p.added,
            Tone::Num => p.accent,
            Tone::Bool => p.modified,
            Tone::Null | Tone::Summary => p.text_tertiary,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn flatten(
    doc_id: u64,
    key: Option<String>,
    path: &str,
    v: &Value,
    depth: usize,
    toggled: Option<&HashSet<(u64, String)>>,
    out: &mut Vec<JsonRow>,
    budget: &mut usize,
) {
    if *budget == 0 {
        return;
    }
    *budget -= 1;
    let label = SharedString::from(key.map(|k| format!("{k}: ")).unwrap_or_default());
    let summary = match v {
        Value::Object(m) => format!("{{{}}}", m.len()),
        Value::Array(a) => format!("[{}]", a.len()),
        _ => {
            let (text, tone) = match v {
                Value::String(s) => (
                    match s.char_indices().nth(MAX_VALUE_CHARS).filter(|_| toggled.is_some()) {
                        Some((end, _)) => format!("\"{}…\"", &s[..end]),
                        None => format!("\"{s}\""),
                    },
                    Tone::Str,
                ),
                Value::Number(n) => (n.clone(), Tone::Num),
                Value::Bool(b) => (b.to_string(), Tone::Bool),
                _ => ("null".into(), Tone::Null),
            };
            out.push(JsonRow { depth, label, text: text.into(), tone, path: path.to_string(), open: None });
            return;
        }
    };
    let open = toggled.is_none_or(|t| is_open(depth, t.contains(&(doc_id, path.to_string()))));
    out.push(JsonRow { depth, label, text: summary.into(), tone: Tone::Summary, path: path.to_string(), open: Some(open) });
    if open {
        for child in v.children() {
            let child_path = format!("{path}/{}", child.step);
            flatten(doc_id, Some(child.name), &child_path, child.value, depth + 1, toggled, out, budget);
        }
    }
}

/// The JSON tree, drawing only the rows in sight.
fn tree_view(doc_id: u64, rows: Arc<Vec<JsonRow>>, id: EntityId, p: &Palette) -> AnyElement {
    let p = *p;
    let list = uniform_list(("json-rows", id), rows.len(), move |range, _, _| range.map(|i| tree_row(doc_id, &rows[i], &p)).collect())
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::FitList)
        .size_full();
    div().size_full().p_2().child(list).into_any_element()
}

/// Opens a node that is closed, or closes one that is open.
fn toggle(doc_id: u64, path: &str, window: &mut Window, cx: &mut App) {
    let st = cx.default_global::<TreeState>();
    let k = (doc_id, path.to_string());
    if !st.toggled.remove(&k) {
        st.toggled.insert(k);
    }
    st.generation += 1;
    window.refresh();
}

fn tree_row(doc_id: u64, row: &JsonRow, p: &Palette) -> AnyElement {
    let color = row.tone.color(p);
    let base = h_flex()
        .id(SharedString::from(format!("json-{doc_id}-{}", row.path)))
        .w_full()
        .overflow_hidden()
        .pl(px(row.depth as f32 * 16.))
        .h(px(22.))
        .gap_1()
        .text_xs()
        .aria_label(SharedString::from(format!("{}{}", row.label, row.text)))
        .role(Role::TreeItem);
    let Some(open) = row.open else {
        return base
            .child(div().w(px(14.)).flex_shrink_0())
            .child(div().flex_shrink_0().text_color(p.text_secondary).child(row.label.clone()))
            .child(div().one_line().text_color(color).child(row.text.clone()))
            .into_any_element();
    };
    let (click, a11y) = (row.path.clone(), row.path.clone());
    base.aria_expanded(open)
        .rounded(theme::RADIUS_SM)
        .cursor_pointer()
        .hover(|s| s.bg(p.hover))
        .child(Icon::new(if open { L::ChevronDown } else { L::ChevronRight }).size(px(14.)).text_color(p.text_secondary))
        .child(div().text_color(p.text_secondary).child(row.label.clone()))
        .child(div().text_color(color).child(row.text.clone()))
        .on_click(move |_, window, cx| toggle(doc_id, &click, window, cx))
        .on_a11y_action(if open { AccessibleAction::Collapse } else { AccessibleAction::Expand }, move |_, window, cx| {
            toggle(doc_id, &a11y, window, cx)
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    // (not everything: GPUI has a `test` of its own)
    use super::{MAX_ROWS, PreviewKind, delimiter, parse_table};

    #[test]
    fn a_table_s_separator_is_found() {
        let csv = |text: &str| delimiter(PreviewKind::Csv, text) as char;
        assert_eq!(csv("a,b\n1,2\n"), ',');
        assert_eq!(csv("Nazwa;Cena\nChleb;12,50\nMleko;3,20\n"), ';');
        assert_eq!(csv("12,50;13,40\n1,00;2,00\n"), ';');
        assert_eq!(csv("a\tb\n1,5\t2\n"), '\t');
        // a list within a cell, a separator in quotes, one column
        assert_eq!(csv("id,tags\n1,a;b\n2,c;d\n3,e;f;g\n"), ',');
        assert_eq!(csv("\"a;b\",c\n\"d;e\",f\n"), ',');
        assert_eq!(csv("name\nAnna\n"), ',');
        assert_eq!(csv("a;b;c,d"), ';');
        assert_eq!(csv(""), ',');
        // a title above the table, and what Excel writes itself
        assert_eq!(csv("Report, 2026\n\nname;price\na;1\nb;2\nc;3\n"), ';');
        assert_eq!(csv("sep=;\na,b\n"), ';');
        // (a text cut within a row)
        assert_eq!(csv(&"ż;1,5;2\n".repeat(20_000)), ';');
        assert_eq!(delimiter(PreviewKind::Tsv, "a,b\n1,2\n"), b'\t');
    }

    #[test]
    fn a_long_table_says_that_it_goes_on() {
        assert!(!parse_table(&"a,b\n".repeat(MAX_ROWS), b',').cut);
        let table = parse_table(&"a,b\n".repeat(MAX_ROWS + 1), b',');
        assert!(table.cut && table.rows.len() == MAX_ROWS);
    }
}
