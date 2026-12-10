//! The live preview beside the editor (Notepad Pro's Preview): Markdown rendered (with GitHub's
//! alerts), CSV and TSV as a table, JSON as a tree that opens and closes. It follows the text as you type.

use std::collections::HashSet;
use std::sync::LazyLock;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::input::EditorState;
use gpui_kit::component::text::{MarkdownExtensions, TextView};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rp_core::language::PreviewKind;

use crate::t;
use crate::theme::{self, Palette};

/// Larger documents are not previewed (the preview is redone on every change).
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_ROWS: usize = 2000;
const MAX_NODES: usize = 5000;

/// JSON nodes the user opened or closed, per document: (doc id, path) → open.
#[derive(Default)]
struct TreeState {
    toggled: HashSet<(u64, String)>,
}
impl Global for TreeState {}

pub fn render(doc_id: u64, kind: PreviewKind, editor: &Entity<EditorState>, p: &Palette, cx: &mut App) -> AnyElement {
    let text = editor.read(cx).text().clone();
    let body: AnyElement = if text.len() > MAX_BYTES {
        note(p, t!("The document is too large to preview."))
    } else {
        let s = text.to_string();
        match kind {
            PreviewKind::Markdown => {
                let view = TextView::markdown(("md-preview", doc_id), s).selectable(true).markdown_extensions(ALERTS.clone());
                div().p_4().text_sm().child(view).into_any_element()
            }
            PreviewKind::Csv => table(&s, b',', p),
            PreviewKind::Tsv => table(&s, b'\t', p),
            PreviewKind::Json => json(doc_id, &s, p, cx),
        }
    };
    div()
        .id(("preview", doc_id))
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_y_scroll()
        .font_family(crate::workspace::ui_font())
        .child(body)
        .into_any_element()
}

/// GitHub's alerts: a quote that opens with `[!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]` or
/// `[!CAUTION]` alone on its first line, drawn as GitHub draws it (a coloured bar, the kind's icon and
/// title), with Obsidian's `[!INFO]` as a note titled Info. The marker matches in any case. As on
/// GitHub, only a quote at the top level is an alert, and one with text after the marker stays a
/// quote. The quote's blocks stay the document's text (selection and copy go through them); the
/// title is the app's, so it follows the UI language.
///
/// rustyfiles rewrites the marker into a bold title in a plain quote (its viewer's toolkit has no
/// such hook); gpui-base 0.11 draws such quotes in a container of our own (`block_surface`). Built
/// once: equal registrations keep the parsed document between frames.
static ALERTS: LazyLock<MarkdownExtensions> = LazyLock::new(|| {
    ALERT_KINDS
        .iter()
        .fold(MarkdownExtensions::default(), |ext, &kind| ext.block_surface(kind.0, move |window, cx| alert(kind, window, cx)))
});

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

/// The container of one alert: the text view adds the quote's blocks after the title.
fn alert((marker, icon, light, dark): AlertKind, window: &mut Window, cx: &mut App) -> Div {
    let p = Palette::for_window(window, cx);
    let color: Hsla = rgb(if p.dark { dark } else { light }).into();
    let title = match marker {
        "note" => t!("Note"),
        "info" => t!("Info"),
        "tip" => t!("Tip"),
        "important" => t!("Important"),
        "warning" => t!("Warning"),
        _ => t!("Caution"),
    };
    div().border_l_2().border_color(color).pl_3().py_1().child(
        h_flex()
            // (the title is not document text: a screen reader hears it from this label)
            .id("md-alert-title")
            .role(Role::Label)
            .aria_value(title)
            .mb_2()
            .gap_2()
            .items_center()
            .text_color(color)
            .font_weight(FontWeight::SEMIBOLD)
            .child(Icon::new(icon).size(px(16.)))
            .child(title),
    )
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
