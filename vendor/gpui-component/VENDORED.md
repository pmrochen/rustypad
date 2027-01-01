# gpui-component 1.2.0, vendored for now with five changes

**Temporary.** This copy goes away once gpui-kit's monospace-font check no longer looks up a missing family when the
default one is installed (below) and its `gpui-component` dependency is that release: then delete this folder and its
line in the workspace's `[patch.crates-io]`. Three of the other changes are small options upstream does not have: when the
copy goes, either gpui-kit has them by then, or rustypad draws the three window buttons itself
(`TitleBar::window_controls(false)`) and calls syntect directly for code blocks; the build fails until that is done (but not for the
fourth, without which a bracket in a string or a comment is outlined as another's partner, nor for the fifth, without which
the export of large code takes up to three times as long). If
rustypad moves to another gpui-kit version before that, this copy no longer applies (Cargo warns that the patch is
unused): vendor that version with the same changes. 1.0.0, 1.1.0 and 1.2.0 have the same font check (December 2026).

This is the `gpui-component` crate 1.2.0 from crates.io (gpui-kit, Apache-2.0, `LICENSE-APACHE`;
https://github.com/longbridge/gpui-kit, `crates/component`), which rustypad gets through `gpui-kit` for the editor.
It is used through `[patch.crates-io]` in the workspace's `Cargo.toml`.

The changes are marked with `rustypad` comments, in `src/theme/mono_font.rs` (`family_is_installed`),
`src/title_bar.rs` (`TitleBar::window_control_width`), `src/highlighter/mod.rs` and `syntect_backend.rs`
(`highlight_code`), and `syntect_backend.rs` (`syntax_contexts`, `parse_in_parts`).

Up to 1.1.0 there was another: the syntect highlighter ran one background parse of a large text at a time, instead of
one for each pause in typing. 1.2.0 parses only what an edit changed (gpui-kit PR 5225), so that change is gone.

## The monospace-font check at start-up

`init` checks that the theme's default monospace family (Consolas on Windows) is installed: `family_is_installed`
resolved it and a family that cannot exist, and compared the two. On Windows (`gpui_platform_windows` 0.3.0) each
family that fails to load makes the text system reload the system font collection, checking for updates, and the
missing family fails four times (itself, then `.ZedMono`, `.ZedSans` and Helvetica of GPUI's fallback stack) before
Segoe UI loads: 71 ms of every start-up, against 0.6 ms for Consolas. The check now returns at once when the family
resolved to itself (`TextSystem::get_font_for_id` names only fonts that resolved directly, not through a fallback);
a family that is not installed is still compared with the missing one, as before.

Measured on Windows 11 (December 2026, release builds, the median of 15 starts with a new profile): the first
window was on screen 278 ms after the process started with gpui-kit 0.11, 312 ms with 1.0, and 235 ms with 1.0
and this change; `gpui_kit::init` took 2 ms with 0.11 and 74 ms with 1.0, 72 of them in this check. rustypad sets
the theme's monospace family to its own editor font when a window opens, so it does not use the check's answer.

## The width of the window buttons

The minimize, maximize and close buttons the title bar draws on Windows and Linux are 34 px wide, a constant.
`TitleBar::window_control_width` sets another width (34 px stays the default); rustypad's are 45 px, near Windows'
own (December 2026, the owner's choice).

## Code highlighting for the app

`highlighter::highlight_code` (syntect build) is public, for the colours of code blocks in a printed Markdown preview
(`print_preview.rs`) and in a page exported as HTML (`export.rs`).

## Strings and comments for matching brackets

The editor outlines the bracket at the cursor and its partner, and asks the highlighter which text is a string or a
comment, where brackets do not count (`InputHighlighter::syntax_contexts`). The syntect highlighter did not answer, so
in `(1, "a ) b")` the first bracket's partner was the one in the string. It now answers from the highlights it has.

## Large code in several threads

`highlight_code` took one processor core's time, line after line: 2 MB of Rust about 6 s, for which an export to HTML
waits. A text of 128 KB or more is now cut into up to eight parts (at most one for every two cores), at a line at the
margin after an empty one, and each part is parsed in a thread of its own as if nothing were open at its start. A part
whose guess was wrong (it begins in a long comment) is parsed again from the state that the part before it ended in, so
the result is the one of a single pass. rustypad's export of 2 MB of Rust: 3 s instead of 9 (Windows 11 x64, `fast`
build, January 2027). The editor's own highlighting does not use it.

The rest is the crate as published (without its `Cargo.toml.orig`, `Cargo.lock` and `.cargo-ok`).
