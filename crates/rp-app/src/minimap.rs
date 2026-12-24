//! The minimap (Notepad Pro's): the whole file as small blocks beside the editor, with the visible
//! part marked. Click to jump (to the line, or to the same fraction of the file), drag the marked
//! part to scroll (a click on it only puts the cursor there), use the wheel over it. Lines are drawn two pixels high; a file taller than the
//! minimap scrolls along with the editor, as VS Code's does.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::input::{EditorState, Position};
use gpui_kit::*;
use rp_core::settings::MinimapClick;

use crate::document::Document;
use crate::theme::Palette;

/// The editor must have at least this much room left for the minimap to show.
pub const MIN_TEXT_W: f32 = 300.;
const ROW_H: f64 = 2.;
/// The marked part is at least this tall, so that it can be seen and caught in a long file.
const MIN_SLIDER_H: f64 = 8.;
/// How far the pointer moves, in px, before a press on the marked part is a drag and not a click.
const DRAG_FROM: f64 = 3.;
const COLS: usize = 100;

#[derive(IntoElement)]
pub struct Minimap {
    doc: Entity<Document>,
    palette: Palette,
    width: f32,
}

impl Minimap {
    pub fn new(doc: Entity<Document>, palette: Palette, text_w: f32) -> Self {
        // a tenth of the text area, between 60 and 160 px, in steps of 4
        let width = ((text_w * 0.10).clamp(60., 160.) / 4.).round() * 4.;
        Self { doc, palette, width }
    }
}

/// Which lines the editor shows, and from that where things are in the minimap. In lines of the file,
/// not pixels of the editor: a wrapped line is one line here and many rows there.
#[derive(Clone, Copy, Default)]
struct Geometry {
    /// The minimap's height, in px.
    height: f64,
    lines: f64,
    /// The line at the top of the editor, with the part of it scrolled away, and how many are in view.
    top: f64,
    view: f64,
}

impl Geometry {
    fn of(e: &EditorState, height: f32) -> Self {
        let lines = e.text().len_lines(ropey::LineType::LF).max(1) as f64;
        let Some(row_h) = row_height(e) else { return Self { height: height.into(), lines, top: 0., view: lines } };
        // (the editor's scroll position is 0 at the top and negative below it)
        let top_row = -e.scroll_y_f64() / row_h;
        let top = line_at_row(e, top_row);
        let bottom = line_at_row(e, top_row + viewport_height(e) / row_h);
        Self { height: height.into(), lines, top, view: bottom - top }
    }

    /// How far down the file the editor is, from 0 to 1.
    fn progress(&self) -> f64 {
        let hidden = self.lines - self.view;
        if hidden > 0. { (self.top / hidden).clamp(0., 1.) } else { 0. }
    }

    /// The minimap's own scroll, in px.
    fn offset(&self) -> f64 {
        (self.lines * ROW_H - self.height).max(0.) * self.progress()
    }

    fn slider_height(&self) -> f64 {
        (self.view * ROW_H).max(MIN_SLIDER_H).min(self.height)
    }

    /// How far the marked part can move, in px.
    fn travel(&self) -> f64 {
        ((self.lines * ROW_H).min(self.height) - self.slider_height()).max(0.)
    }

    fn slider_top(&self) -> f64 {
        self.travel() * self.progress()
    }

    fn on_slider(&self, y: f64) -> bool {
        (self.slider_top()..self.slider_top() + self.slider_height()).contains(&y)
    }

    /// The line drawn at `y`; the last one below the end of the file.
    fn line_at(&self, y: f64) -> usize {
        ((y + self.offset()) / ROW_H).clamp(0., self.lines - 1.) as usize
    }

    /// The line at the top of the editor that puts the marked part at `y`; None at the very end of the file.
    fn top_for_slider(&self, y: f64) -> Option<f64> {
        let travel = self.travel();
        if y <= 0. || travel <= 0. {
            return Some(0.);
        }
        (y < travel).then_some(y / travel * (self.lines - self.view))
    }
}

fn row_height(e: &EditorState) -> Option<f64> {
    e.line_height().map(|h| f64::from(f32::from(h))).filter(|h| *h > 0.)
}

fn viewport_height(e: &EditorState) -> f64 {
    f32::from(e.input_bounds().size.height).into()
}

/// The line that has the editor's row `row` (rows count wrapping and folding), and the part of the
/// line above it as a fraction.
fn line_at_row(e: &EditorState, row: f64) -> f64 {
    let map = e.display_map();
    if row <= 0. {
        return 0.;
    }
    if row >= map.display_row_count() as f64 {
        return e.text().len_lines(ropey::LineType::LF).max(1) as f64;
    }
    let line = map.display_row_to_buffer_line(row as usize);
    let part = map.buffer_line_to_display_row_range(line).map_or(0., |r| (row - r.start as f64) / r.len() as f64);
    line as f64 + part.clamp(0., 1.)
}

/// The other way round: the row where `line` is.
fn row_of_line(e: &EditorState, line: f64) -> f64 {
    let map = e.display_map();
    match map.buffer_line_to_display_row_range(line as usize) {
        Some(r) => r.start as f64 + line.fract() * r.len() as f64,
        None => map.buffer_line_to_display_row(line as usize) as f64,
    }
}

/// Scrolls the editor so that `row` is at its top (the editor keeps it within the file).
fn scroll_to_row(e: &mut EditorState, row: f64, cx: &mut Context<EditorState>) {
    if let Some(row_h) = row_height(e) {
        // (not `set_scroll_y_f64`: `Document::settle_top` says why)
        let delta = -row * row_h - e.scroll_y_f64();
        e.scroll_by_y_f64(delta, cx);
    }
}

/// Scrolls the editor so that the marked part's top is at `y` in the minimap.
fn scroll_to_slider(e: &mut EditorState, g: &Geometry, y: f64, cx: &mut Context<EditorState>) {
    let row = match g.top_for_slider(y) {
        Some(line) => row_of_line(e, line),
        None => e.content_height_f64() / row_height(e).unwrap_or(1.),
    };
    scroll_to_row(e, row, cx);
}

/// The marked part being dragged.
#[derive(Clone, Copy)]
struct Drag {
    /// Where the pointer holds it, from its top.
    grab: f64,
    /// The geometry when the drag began. The number of lines in view changes on the way when lines
    /// wrap, and the marked part would jump under the pointer if it were counted again.
    start: Geometry,
    /// While the pointer has not moved: where it was pressed, and the line it is on. Letting go then is
    /// a click on that line.
    click: Option<(f64, usize)>,
}

impl RenderOnce for Minimap {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let s = crate::settings::get(cx);
        let click_mode = s.minimap_click;
        let only_with_scrollbar = s.minimap_only_with_scrollbar;
        // (kept between frames: each scroll draws the minimap again in the middle of a drag)
        let drag = window.use_keyed_state("minimap-drag", cx, |_, _| Rc::new(Cell::new(None::<Drag>))).read(cx).clone();
        let editor = self.doc.read(cx).editor.clone();
        let e = editor.read(cx);
        if only_with_scrollbar && e.content_height_f64() <= viewport_height(e) + 1. {
            return div().into_any_element();
        }
        let p = self.palette;
        let doc = self.doc.clone();
        let bounds_cell: Rc<Cell<Bounds<Pixels>>> = Rc::new(Cell::new(Bounds::default()));
        let paint_editor = editor.clone();
        let paint_bounds = bounds_cell.clone();
        let (drag_down, drag_up) = (drag.clone(), drag.clone());
        let (down_editor, up_editor) = (editor.clone(), editor.clone());
        div()
            .id("minimap")
            .w(px(self.width))
            .h_full()
            .flex_shrink_0()
            .cursor_pointer()
            // The marked part is dragged from where it is; a press elsewhere jumps there
            .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
                let b = bounds_cell.get();
                let height = f32::from(b.size.height);
                let y = f64::from(f32::from(ev.position.y - b.origin.y));
                cx.stop_propagation();
                let g = Geometry::of(down_editor.read(cx), height);
                if !g.on_slider(y) {
                    match click_mode {
                        MinimapClick::Line => {
                            let line = g.line_at(y);
                            doc.update(cx, |d, cx| {
                                d.editor.update(cx, |e, cx| {
                                    // The line in the middle. Before the cursor moves: moving it scrolls as
                                    // little as it can, and that wins over a scroll made after it
                                    let rows = row_height(e).map_or(0., |h| viewport_height(e) / h);
                                    let row = row_of_line(e, line as f64) + 0.5 - rows / 2.;
                                    scroll_to_row(e, row.max(0.), cx);
                                    e.set_cursor_position(Position { line: line as u32, character: 0 }, window, cx);
                                });
                                d.keep_cursor_in_view(window, cx);
                            });
                            // (no drag from here: it would pull against keeping the line in view, and in
                            // a long file the marked part is not under the pointer now)
                            return;
                        }
                        MinimapClick::Proportional => {
                            down_editor.update(cx, |e, cx| scroll_to_slider(e, &g, y - g.slider_height() / 2., cx));
                        }
                    }
                }
                let start = Geometry::of(down_editor.read(cx), height);
                let click = (g.on_slider(y) && click_mode == MinimapClick::Line).then(|| (y, g.line_at(y)));
                drag_down.set(Some(Drag { grab: y - start.slider_top(), start, click }));
            })
            .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                // a click on the marked part: the line is in view, only the cursor goes there
                if let Some((_, line)) = drag_up.take().and_then(|d| d.click) {
                    up_editor.update(cx, |e, cx| e.set_cursor_position(Position { line: line as u32, character: 0 }, window, cx));
                }
            })
            .on_scroll({
                let editor = editor.clone();
                move |ev: &ScrollEvent, window, cx| {
                    let dy = f64::from(f32::from(ev.delta.pixel_delta(window.line_height()).y));
                    editor.update(cx, |e, cx| e.scroll_by_y_f64(dy, cx));
                }
            })
            .child(
                canvas(
                    move |bounds, _, _| {
                        paint_bounds.set(bounds);
                    },
                    move |bounds, _, window, cx| {
                        // (on the window, so that a drag goes on when the pointer leaves the minimap)
                        let drag_editor = paint_editor.clone();
                        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                            let Some(d) = drag.get().filter(|_| phase == DispatchPhase::Capture) else { return };
                            if ev.pressed_button == Some(MouseButton::Left) {
                                let y = f64::from(f32::from(ev.position.y - bounds.origin.y));
                                if d.click.is_some_and(|(from, _)| (y - from).abs() < DRAG_FROM) {
                                    return;
                                }
                                drag.set(Some(Drag { click: None, ..d }));
                                drag_editor.update(cx, |e, cx| scroll_to_slider(e, &d.start, y - d.grab, cx));
                            } else {
                                drag.set(None);
                            }
                        });
                        let e = paint_editor.read(cx);
                        let g = Geometry::of(e, f32::from(bounds.size.height));
                        let offset = g.offset();
                        let col_w = f32::from(bounds.size.width) / COLS as f32;
                        let first = (offset / ROW_H) as usize;
                        let visible = (g.height / ROW_H) as usize + 2;
                        let text = e.text();
                        let ink = p.text_tertiary.opacity(if p.dark { 0.55 } else { 0.45 });
                        let comment = p.added.opacity(0.55);
                        for (i, line) in text.lines_at(first.min(g.lines as usize), ropey::LineType::LF).take(visible).enumerate() {
                            let y = bounds.origin.y + px(((first + i) as f64 * ROW_H - offset) as f32);
                            // a run of blocks per word, so the shape of the code shows
                            let mut col = 0usize;
                            let mut run_start: Option<usize> = None;
                            let line_str: String = line.chars().take(COLS * 2).collect();
                            let is_comment = {
                                let t = line_str.trim_start();
                                t.starts_with("//") || t.starts_with('#') || t.starts_with("--") || t.starts_with(';')
                            };
                            let color = if is_comment { comment } else { ink };
                            let flush = |start: usize, end: usize, window: &mut Window| {
                                if end > start && start < COLS {
                                    let x = bounds.origin.x + px(start as f32 * col_w);
                                    let w = px((end.min(COLS) - start) as f32 * col_w);
                                    window.paint_quad(fill(Bounds::new(point(x, y), size(w, px(ROW_H as f32 - 0.5))), color));
                                }
                            };
                            for ch in line_str.chars() {
                                if ch == '\n' || ch == '\r' {
                                    break;
                                }
                                let wide = if ch == '\t' { 4 } else { 1 };
                                if ch.is_whitespace() {
                                    if let Some(s0) = run_start.take() {
                                        flush(s0, col, window);
                                    }
                                } else if run_start.is_none() {
                                    run_start = Some(col);
                                }
                                col += wide;
                                if col >= COLS {
                                    break;
                                }
                            }
                            if let Some(s0) = run_start {
                                flush(s0, col, window);
                            }
                        }
                        // the visible part of the file
                        let (top, h) = (g.slider_top() as f32, g.slider_height() as f32);
                        let slider = Bounds::new(point(bounds.origin.x, bounds.origin.y + px(top)), size(bounds.size.width, px(h)));
                        window.paint_quad(fill(slider, p.pressed));
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    // (not everything: gpui has a `test` attribute of its own)
    use super::{Geometry, ROW_H};

    fn at(lines: f64, top: f64) -> Geometry {
        Geometry { height: 600., lines, top, view: 30. }
    }

    #[test]
    fn a_short_file_stands_still() {
        let g = at(200., 85.);
        assert_eq!(g.offset(), 0.);
        assert_eq!((g.slider_top(), g.slider_height()), (170., 60.));
        assert_eq!(g.line_at(301.), 150);
        // below the end of the file
        assert_eq!(g.line_at(599.), 199);
    }

    #[test]
    fn a_long_file_scrolls_along() {
        assert_eq!(at(5000., 0.).line_at(300.), 150);
        assert_eq!(at(5000., 4970.).line_at(599.), 4999);
        // the marked part is where the lines in view are drawn
        for top in [0., 1., 1234.5, 2500., 4970.] {
            let g = at(5000., top);
            assert!((top * ROW_H - g.offset() - g.slider_top()).abs() < 1e-6, "{top}");
        }
    }

    #[test]
    fn dragging_reaches_both_ends_and_what_is_between() {
        for lines in [100., 5000.] {
            let g = at(lines, 20.);
            assert_eq!(g.top_for_slider(-5.), Some(0.));
            assert_eq!(g.top_for_slider(g.travel()), None);
            let top = g.top_for_slider(g.slider_top()).unwrap();
            assert!((top - 20.).abs() < 1e-6, "{top}");
        }
    }

    #[test]
    fn a_file_in_view_whole_has_nowhere_to_go() {
        let g = Geometry { height: 600., lines: 10., top: 0., view: 10. };
        assert_eq!((g.offset(), g.slider_top(), g.travel()), (0., 0., 0.));
        assert_eq!(g.top_for_slider(50.), Some(0.));
        assert_eq!(g.line_at(9.), 4);
    }
}
