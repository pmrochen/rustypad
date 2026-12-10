# markdown 1.0.0, vendored for now with one change

**Temporary.** This copy goes away once markdown-rs releases a fix for its edit map (issue 113; PR 197 makes the
same change, PR 233 another one) and gpui-base uses that release: then delete this folder and its line in the
workspace's `[patch.crates-io]`. If gpui-base moves to another `markdown` version before that, this copy no longer
applies (Cargo warns that the patch is unused): vendor that version with the same change if it still scans, or
drop it.

This is the `markdown` crate 1.0.0 from crates.io (markdown-rs, MIT, `license`; https://github.com/wooorm/markdown-rs),
which rustypad gets through gpui-base for the Markdown preview. It is used through `[patch.crates-io]` in the
workspace's `Cargo.toml`.

The change is marked with `rustypad` comments, in `src/util/edit_map.rs` only.

- `EditMap::add` and `add_before` (`add_impl`) looked for an edit already at the same place by scanning every edit
  recorded so far. Resolvers record their edits in one map for the whole document before it is consumed; GitHub
  tables record several for each cell. A document with many table cells therefore parsed in quadratic time: in
  rustypad's tests 3–5 s for 1 MB and 21 s for 2 MB of Markdown with a small table in each section, against 0.6 s
  for 1 MB with tables off. The map now keeps the place of each edit in a `BTreeMap` (`index`), cleared with the
  edits in `consume`: 0.55 s for 1 MB, 1.0 s for 2 MB. The syntax trees are the same.

Checked (December 2026) with markdown-rs' own tests of the 1.0.0 tag, unchanged: the 41 test files that need no
MDX (swc) or serde, including the CommonMark spec and the GFM tests (2,186 assertions), pass with this copy as
with the original. The MDX and serde tests were not run (their dependencies are not in the build).

The rest is the crate as published (without its `Cargo.toml.orig`, `Cargo.lock` and `.cargo-ok`).
