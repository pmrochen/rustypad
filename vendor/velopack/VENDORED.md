# Velopack 1.2.161, vendored for now with two changes

**Temporary.** This copy goes away once upstream Velopack has both fixes (or lets the app choose the TLS roots
and passes on a delta's progress itself): then delete this folder and its line in the workspace's
`[patch.crates-io]`, and depend on the released crate again.

This is the `velopack` crate 1.2.161 from crates.io (MIT, `LICENSE`, https://github.com/velopack/velopack), used
through `[patch.crates-io]` in the workspace's `Cargo.toml`. rustyfiles carries the same copy with the same changes
(its `vendor/velopack`). Each change is marked with a `rustypad` comment.

1. `src/download.rs` (`get_download_agent`): the HTTP agent verifies servers with ureq's platform verifier, that is
   Windows' own certificate store and policy, instead of only the roots built into the program (webpki). Behind a
   proxy, a filter or a company network that adds its own root certificate to Windows, the update check failed with
   "invalid peer certificate: UnknownIssuer" (rustyfiles issue 121). `Cargo.toml` turns on ureq's
   `platform-verifier` feature for it (one more crate on Windows, `rustls-platform-verifier`).
2. `src/manager.rs` (`download_and_apply_delta_updates`): each delta package's download progress is passed on into
   the overall progress (0-70 %) instead of `None`. A single delta showed 0 % until it had arrived, minutes on a slow
   line. After each delta the overall progress is that delta's end, `(i + 1) / count`, not its start, `i / count`, as
   upstream sends: with the progress passed on, the start made the bar drop back for an instant after each delta.

The rest is the crate as published (without its `Cargo.toml.orig`, `Cargo.lock` and `.cargo-ok`).

To move to a newer Velopack before upstream fixes it: copy the new crate here and make the same changes again, and
keep `VPK_VERSION` in `.github/workflows/release.yml` and the version in `crates/rp-app/Cargo.toml` in step.
