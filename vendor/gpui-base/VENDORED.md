# gpui-base 1.2.0, vendored for now with three changes

**Temporary.** This copy goes away once gpui-kit has the same and rustypad uses that release: then delete this folder and
its line in the workspace's `[patch.crates-io]`. If rustypad moves to another gpui-kit version before that, this copy no
longer applies (Cargo warns that the patch is unused): vendor that version's gpui-base with the same changes, or do
without them. Without the first rustypad is only slower where it helped, without the second a selection is not seen in an
inactive window, and without the third it does not build: `menus.rs` in rp-app asks `can_undo` and `can_redo`.

This is the `gpui-base` crate 1.2.0 from crates.io (gpui-kit, Apache-2.0, `LICENSE-APACHE`;
https://github.com/longbridge/gpui-kit, `crates/base`), which rustypad gets through `gpui-kit` for the editor and the
Markdown preview. It is used through `[patch.crates-io]` in the workspace's `Cargo.toml`.

The changes are marked with `rustypad` comments. The first is in `src/input`: `editor/display_map/text_wrapper.rs` and the
new `text_wrapper/long_lines.rs`, `display_map.rs`, `wrap_map.rs`, `base/element.rs` and `base/state.rs`.

## Word wrap without freezes

Since 1.1 gpui-base wraps a text whose width or font changed over several frames: the lines on screen first, the others
a few milliseconds a frame, their rows estimated until then. Two cases were still done at once, and the window froze:

1. **A large edit** (a paste, Sort lines, Replace all, another letter case). Every line it changed was wrapped before the
   next frame. Now an edit wraps its first 64 KB, and the lines after that wait for the next frames in the same way
   (`EDIT_WRAP_BYTES`, `left_for_frames`).
2. **A very long line** (a minified file, JSON without line breaks). A line was wrapped as a whole, at opening and again
   after each letter typed into it. Now a line of 64 KB or more is wrapped in pieces of 32 KB (`long_lines.rs`). After an
   edit the rows in front of it are kept, wrapping begins two rows before it, and ends as soon as a new row starts where
   an old one did; the rest moves along. Lines with inline elements or inlays in them are still wrapped as a whole.

A scroll to a place (the cursor after a paste, Go to line) waited for all the lines in front of it. It now waits 12 ms,
then goes by the estimated rows, and moves with its text while the lines in front of it are wrapped
(`SCROLL_WRAP_BUDGET`, `estimated_scroll_y`).

Fields as tall as their text (auto grow) and single lines are wrapped at once, as before.

## A selection in an inactive window

An input painted its selection only while its window was active, and the Markdown view at full strength always. Both now
paint it at half strength while the window is not active (`selection_color` in `src/lib.rs`; `input/base/element.rs`,
`text/inline.rs`, `text/inline_object.rs`, `text/node.rs`).

## Whether there is something to undo or redo

`InputBaseState::can_undo` and `can_redo` (`input/base/state.rs`, `input/base/undo_manager.rs`), for the host's menus.

## Tests

The crate's own tests of the input (`cargo test --lib --features test-support -- input::`, 860) pass on it; those that make
a `LineItem` by hand got the new field. So do those of the text view (`text::`), one of which now
activates its window, as it looks for the selection's full color; they need a `README.md` two folders above the copy. `long_lines_and_large_edits_end_as_a_full_wrap` is new (Windows, with the system's fonts): random
edits in long lines, wrapped in pieces, give the rows of a wrap at once. To run them, copy the folder out of the workspace.

The rest is the crate as published (without its `Cargo.toml.orig`, `Cargo.lock`, `.cargo-ok`, `.cargo_vcs_info.json` and `benches`).
