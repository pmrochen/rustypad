# gpui-component 1.1.0, vendored for now with four changes

**Temporary.** This copy goes away once gpui-kit releases both fixes: a syntect highlighter that runs one background parse at a
time (or highlights only around what is visible) and a monospace-font check that does not look up a missing
family when the default one is installed (below), and gpui-kit's `gpui-component` dependency uses that release:
then delete this folder and its line in the workspace's `[patch.crates-io]`. The third change, the width of the
window buttons, is an option upstream does not have: when the copy goes, either gpui-kit has one by then, or rustypad
draws the three buttons itself (`TitleBar::window_controls(false)`); the build fails until that is done. If rustypad moves to another
gpui-kit version before that, this copy no longer applies (Cargo warns that the patch is unused): vendor that
version with the same change if its highlighter still starts a parse per pause in typing, or drop it. 1.0.0 and
1.1.0 still had the same `update()` and the same font check (December 2026; both files are identical in the two
versions): the changes were carried over unchanged, their diff applying without conflicts.

This is the `gpui-component` crate 1.1.0 from crates.io (gpui-kit, Apache-2.0, `LICENSE-APACHE`;
https://github.com/longbridge/gpui-kit, `crates/component`), which rustypad gets through `gpui-kit` for the editor.
It is used through `[patch.crates-io]` in the workspace's `Cargo.toml`.

The fourth change makes `highlighter::highlight_code` (syntect build) public, for the colours of code blocks in a
printed Markdown preview (`print_preview.rs`) and in a page exported as HTML (`export.rs`). When the copy goes and upstream's is still private, print code
blocks in one colour or call syntect directly.

The changes are marked with `rustypad` comments, in `src/highlighter/syntect_backend.rs`
(`SyntectInputHighlighter`, `highlight_code`), `src/highlighter/mod.rs`, `src/theme/mono_font.rs` (`family_is_installed`) and `src/title_bar.rs`
(`TitleBar::window_control_width`).

## One background parse at a time

- A text over 64 KB is highlighted by a background parse of the whole text, 150 ms after an edit. A newer edit
  cancelled a parse still waiting out those 150 ms but not one already running, and syntect is slow on large
  files (Markdown: 1.9 s at 200 KB, 8.5 s at 1 MB, 16 s at 2 MB on one thread). Typing with pauses over 150 ms
  therefore started one parse per pause; they piled up on the shared background threads, and the app's other
  background work (the Markdown preview's parse) waited behind them.
- Now one parse runs at a time. An edit made while it runs only leaves the newest text (`pending`); when the parse
  is done, its highlights are moved by the edits made meanwhile (`edits_since`, as the old highlights already were)
  and shown, and the newest text is parsed next, after the same 150 ms. The fold ranges are taken only from a
  parse of the current text. A text replaced without an edit while a parse runs throws that parse's result away.

Measured in rustypad (December 2026, Linux sandbox, `--profile fast`): after typing at the top of a large Markdown
file with the preview on, the preview showed the last edit of a burst after 2.8 s at 2 MB instead of 9.6 s, and
an edit made in slow typing after 5.1 s instead of 16.9 s (1 MB: 4.0 s instead of 7.3 s). The highlighting of the
final text is ready about as soon as before (1 MB: 10–11 s, 2 MB: 18–19 s after the last edit, which is syntect's
pass over the whole text), without the extra passes beside it.

The crate's own unit tests could not be built from the package (they read files from the gpui-kit repository that
are not packaged); the tests of the highlighter's `parse`, `shift` and fold ranges cover code this change does not
touch.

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

The rest is the crate as published (without its `Cargo.toml.orig`, `Cargo.lock` and `.cargo-ok`).
