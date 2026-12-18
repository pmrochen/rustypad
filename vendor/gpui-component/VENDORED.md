# gpui-component 1.0.0, vendored for now with one change

**Temporary.** This copy goes away once gpui-kit releases a syntect highlighter that runs one background parse at a
time (or highlights only around what is visible), and gpui-kit's `gpui-component` dependency uses that release:
then delete this folder and its line in the workspace's `[patch.crates-io]`. If rustypad moves to another
gpui-kit version before that, this copy no longer applies (Cargo warns that the patch is unused): vendor that
version with the same change if its highlighter still starts a parse per pause in typing, or drop it. 1.0.0 still
had the same `update()` (December 2026): the change made for 0.11.0 was carried over to it unchanged, its diff
applying without conflicts.

This is the `gpui-component` crate 1.0.0 from crates.io (gpui-kit, Apache-2.0, `LICENSE-APACHE`;
https://github.com/longbridge/gpui-kit, `crates/component`), which rustypad gets through `gpui-kit` for the editor.
It is used through `[patch.crates-io]` in the workspace's `Cargo.toml`.

The change is marked with `rustypad` comments, in `src/highlighter/syntect_backend.rs` only
(`SyntectInputHighlighter`).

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

The rest is the crate as published (without its `Cargo.toml.orig`, `Cargo.lock` and `.cargo-ok`).
