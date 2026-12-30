//! The scrollbars of the editor and of the Markdown preview, shown for a moment whenever the text
//! moves under them: by the wheel, but also by the arrow keys, Page Down, typing at the end or Find.
//! Since gpui-kit 1.2 its scrollbars show themselves only for the wheel, touch and the bar itself,
//! as macOS' do (and in the Markdown preview not even for the wheel, fixed upstream after 1.2.0:
//! gpui-kit PR 5287). In a text editor the bar is how one sees the place in the file.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::component::input::EditorState;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarHandle as _, ScrollbarMode};
use gpui_kit::*;

/// When the text last moved, by the offset a scrollbar was drawn at before.
#[derive(Clone, Default)]
pub struct Moves(Rc<Cell<State>>);

#[derive(Clone, Copy, Default)]
struct State {
    offset: Point<Pixels>,
    moved: Option<Instant>,
    /// A redraw is on its way for when the bar has been shown long enough.
    waiting: bool,
}

impl Moves {
    /// Whether the scrollbar of a text now at `offset` is to show because the text has just moved.
    /// Asked for on every frame; it has the view drawn again when the time is up.
    fn recent(&self, offset: Point<Pixels>, window: &mut Window, cx: &mut App) -> bool {
        let now = Instant::now();
        let mut s = self.0.get();
        if s.offset != offset {
            (s.offset, s.moved) = (offset, Some(now));
        }
        let idle = gpui_kit::base::Theme::global(cx).scrollbar.motion().idle();
        let left = s.moved.and_then(|at| idle.checked_sub(now.saturating_duration_since(at))).filter(|d| !d.is_zero());
        if let Some(left) = left
            && !s.waiting
        {
            s.waiting = true;
            let (state, view) = (self.0.clone(), window.current_view());
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor().timer(left).await;
                    state.set(State { waiting: false, ..state.get() });
                    let _ = cx.update(|_, cx| cx.notify(view));
                })
                .detach();
        }
        self.0.set(s);
        left.is_some()
    }
}

/// Has the editor draw its scrollbar (gpui-base's own, at its own place) with [`Moves`].
pub fn in_editor(editor: &mut EditorState) {
    let moves = Moves::default();
    editor.set_scrollbar_renderer(Some(Rc::new(move |place, window, cx| {
        let bar = Scrollbar::new(&place).axis(place.axis()).placement(place.placement()).viewport_bounds(place.viewport_bounds());
        // (otherwise as the theme has it; the bar fades out when it goes from one to the other)
        let recent = moves.recent(place.offset(), window, cx);
        if recent { bar.mode(ScrollbarMode::Always) } else { bar }.into_any_element()
    })));
}

/// A scrollbar over the one of a text view, which has no say in when its own shows. It lies exactly
/// on it, and is seen and takes the mouse only while the text has just moved. To be removed with a
/// gpui-kit that has PR 5287.
pub fn over_text_view(list: &ListState, moves: &Moves, window: &mut Window, cx: &mut App) -> Scrollbar {
    let recent = moves.recent(list.scroll_px_offset_for_scrollbar(), window, cx);
    let mode = if recent { ScrollbarMode::Always } else { ScrollbarMode::Scrolling };
    Scrollbar::vertical(list).viewport_from_layout().mode(mode)
}
