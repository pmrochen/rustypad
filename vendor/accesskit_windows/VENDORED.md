# accesskit_windows 0.34.0, vendored for now with two changes

**Temporary.** This copy goes away once AccessKit releases both fixes and GPUI uses that release (official gpui 0.3.0's
`gpui_platform_windows` takes `accesskit_windows` ^0.34, so a 0.34.x patch release would do; gpui-pre >= 0.3.15
took ^0.35.2, and the same changes apply to 0.35.3 without conflicts): then delete this folder and its line in the
workspace's `[patch.crates-io]`. If GPUI moves to another `accesskit_windows` version before that, this copy no
longer applies (Cargo warns that the patch is unused): vendor that version with the same changes, or drop it.

This is the `accesskit_windows` crate 0.34.0 from crates.io (MIT OR Apache-2.0, `LICENSE-MIT`, `LICENSE-APACHE`,
parts derived from Chromium under `LICENSE.chromium`; https://github.com/AccessKit/accesskit), which rustypad gets
through GPUI (`gpui_platform_windows` 0.3.0, gpui-kit 1.0; before that gpui-pre-windows 0.3.14). It is used through `[patch.crates-io]` in the workspace's `Cargo.toml`.

The changes are marked with `rustypad` comments.

1. Shortcuts for UI Automation: `NodeWrapper::accelerator_key` and `access_key` (`src/node.rs`) give UIA's
   `AcceleratorKey` and `AccessKey` properties the node's `keyboard_shortcut` and `access_key`, which 0.34 never
   passes on (AccessKit issue 867, still open and the same on AccessKit's main in December 2026). Screen readers
   say a menu item's or a button's shortcut from `AcceleratorKey` ("Save, Ctrl+S"); without it rustypad would
   have to repeat the shortcut in each description. Both are listed in `properties!`, so a change raises
   UIA's property-changed event like the other properties.
2. `client_top_left` (`src/util.rs`, `Context::client_top_left` in `src/context.rs`) returns a `Result` instead of
   unwrapping `ClientToScreen`. That call fails when the window is gone. A UI Automation client (a screen reader,
   Narrator, Inspect, a test driver) asks for positions on its own thread at any time, also while a window is
   being destroyed, and the unwrap then panicked, which with `panic = "abort"` ends the app (seen after "Don't
   save" in about half of the runs under a UIA test driver). Now the client gets `UIA_E_ELEMENTNOTAVAILABLE`
   (`element_not_available()`), the error UI Automation defines for an element that no longer exists. The four
   callers, which already return a UIA `Result`, pass it on with `?`: `BoundingRectangle` and
   `ElementProviderFromPoint` (`src/node.rs`), `RangeFromPoint` (`src/node.rs`, the text pattern) and
   `GetBoundingRectangles` (`src/text.rs`). The same code is still in 0.35.3 and on AccessKit's main (December
   2026); the change is the one proposed to AccessKit.

The rest is the crate as published (without its `Cargo.toml.orig`, `Cargo.lock` and `.cargo-ok`).
