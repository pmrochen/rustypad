//! The minimap (Notepad Pro's): the whole file as small blocks beside the editor, with the visible
//! part marked. Click to jump (to the line, or to the same fraction of the file), drag the marked
//! part to scroll, use the wheel over it. Lines are drawn two pixels high; a file taller than the
//! minimap scrolls along with the editor, as VS Code's does.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::input::{EditorState, Position};
use gpui_kit::*;
use rp_core::settings::MinimapClick;

use crate::theme::Palette;

/// The editor must have at least this much room left for the minimap to show.
pub const MIN_TEXT_W: f32 = 300.;
const ROW_H: f32 = 2.;
const COLS: usize = 100;

#[derive(IntoElement)]
pub struct Minimap {
    editor: Entity<EditorState>,
    palette: Palette,
    width: f32,
}

impl Minimap {
    pub fn new(editor: Entity<EditorState>, palette: Palette, text_w: f32) -> Self {
        // a tenth of the text area, between 60 and 160 px, in steps of 4
        let width = ((text_w * 0.10).clamp(60., 160.) / 4.).round() * 4.;
        Self { editor, palette, width }
    }
}

/// What is needed to draw and to map a click: computed at paint time.
#[derive(Clone, Copy, Default)]
struct Geometry {
    rows: f32,
    /// Offset of the minimap's own scroll, in px.
    offset: f32,
    scroll_y: f64,
    content_h: f64,
    viewport_h: f64,
}

fn geometry(e: &EditorState, height: f32) -> Geometry {
    let rows = e.text().len_lines(ropey::LineType::LF).max(1) as f32;
    let content_h = e.content_height_f64().max(1.);
    let viewport_h = f64::from(f32::from(e.input_bounds().size.height)).max(1.);
    let scroll_y = e.scroll_y_f64();
    let total = rows * ROW_H;
    let max_scroll = (content_h - viewport_h).max(1.);
    let frac = (scroll_y / max_scroll).clamp(0., 1.) as f32;
    let offset = if total > height { (total - height) * frac } else { 0. };
    Geometry { rows, offset, scroll_y, content_h, viewport_h }
}

impl RenderOnce for Minimap {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let s = crate::settings::get(cx);
        let click_mode = s.minimap_click;
        let only_with_scrollbar = s.minimap_only_with_scrollbar;
        let e = self.editor.read(cx);
        if only_with_scrollbar && e.content_height_f64() <= f64::from(f32::from(e.input_bounds().size.height)) + 1. {
            return div().into_any_element();
        }
        let p = self.palette;
        let editor = self.editor.clone();
        let bounds_cell: Rc<Cell<Bounds<Pixels>>> = Rc::new(Cell::new(Bounds::default()));
        let dragging: Rc<Cell<bool>> = Rc::new(Cell::new(false));
        let paint_editor = editor.clone();
        let paint_bounds = bounds_cell.clone();
        let jump = {
            let editor = editor.clone();
            let bounds_cell = bounds_cell.clone();
            move |y: Pixels, drag: bool, window: &mut Window, cx: &mut App| {
                let b = bounds_cell.get();
                editor.update(cx, |e, cx| {
                    let g = geometry(e, f32::from(b.size.height));
                    let local = f32::from(y - b.origin.y) + g.offset;
                    let frac = (local / (g.rows * ROW_H)).clamp(0., 1.) as f64;
                    let target = (frac * g.content_h - g.viewport_h / 2.).clamp(0., (g.content_h - g.viewport_h).max(0.));
                    if !drag && click_mode == MinimapClick::Line {
                        let line = (frac * g.rows as f64) as u32;
                        e.set_cursor_position(Position { line, character: 0 }, window, cx);
                    }
                    e.set_scroll_y_f64(target, cx);
                });
            }
        };
        let jump_move = jump.clone();
        let (drag_down, drag_move, drag_up) = (dragging.clone(), dragging.clone(), dragging.clone());
        div()
            .id("minimap")
            .w(px(self.width))
            .h_full()
            .flex_shrink_0()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, window, cx| {
                drag_down.set(true);
                jump(ev.position.y, false, window, cx);
                cx.stop_propagation();
            })
            .on_mouse_move(move |ev: &MouseMoveEvent, window, cx| {
                if drag_move.get() && ev.pressed_button == Some(MouseButton::Left) {
                    jump_move(ev.position.y, true, window, cx);
                } else if drag_move.get() {
                    drag_move.set(false);
                }
            })
            .on_mouse_up(MouseButton::Left, move |_, _, _| drag_up.set(false))
            .on_scroll({
                let editor = editor.clone();
                move |ev: &ScrollEvent, window, cx| {
                    let dy = f64::from(f32::from(ev.delta.pixel_delta(window.line_height()).y));
                    editor.update(cx, |e, cx| {
                        let max = (e.content_height_f64() - f64::from(f32::from(e.input_bounds().size.height))).max(0.);
                        let y = (e.scroll_y_f64() - dy).clamp(0., max);
                        e.set_scroll_y_f64(y, cx);
                    });
                }
            })
            .child(
                canvas(
                    move |bounds, _, _| {
                        paint_bounds.set(bounds);
                    },
                    move |bounds, _, window, cx| {
                        let e = paint_editor.read(cx);
                        let height = f32::from(bounds.size.height);
                        let g = geometry(e, height);
                        let col_w = f32::from(bounds.size.width) / COLS as f32;
                        let first = (g.offset / ROW_H) as usize;
                        let visible = (height / ROW_H) as usize + 2;
                        let text = e.text();
                        let ink = p.text_tertiary.opacity(if p.dark { 0.55 } else { 0.45 });
                        let comment = p.added.opacity(0.55);
                        for (i, line) in text.lines_at(first.min(g.rows as usize), ropey::LineType::LF).take(visible).enumerate() {
                            let y = bounds.origin.y + px((first + i) as f32 * ROW_H - g.offset);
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
                                    window.paint_quad(fill(Bounds::new(point(x, y), size(w, px(ROW_H - 0.5))), color));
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
                        let total = g.rows * ROW_H;
                        let top = (g.scroll_y / g.content_h) as f32 * total - g.offset;
                        let h = ((g.viewport_h / g.content_h) as f32 * total).max(8.);
                        let slider = Bounds::new(point(bounds.origin.x, bounds.origin.y + px(top)), size(bounds.size.width, px(h)));
                        window.paint_quad(fill(slider, p.pressed));
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }
}
