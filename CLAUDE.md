# CLAUDE.md

Guidance for working on rustypad. Read it before changing anything.

## What rustypad is

A Windows Notepad replacement in Rust that looks like the modern Notepad, adds syntax highlighting
and basic developer features out of the box, and stays a **pure, fast text editor**. It is the
companion of [rustyfiles](https://rustyfiles.com) (<https://github.com/gelenmedya/rustyfiles>) and
follows it for UI, project layout, codebase style and workflow.

Goals, in order: **light** (fast start, responsive while running), **never lose text**, **feels like
Notepad and like rustyfiles**.

### Never add

- Compiling or running code, a terminal, debugging.
- Grammar or style checking, or a dictionary of our own: spelling uses the system's dictionaries only.
- Anything that makes start-up slower without a strong reason (measure first).

### References

- Feature set: Windhawk's **Notepad Pro** mod (line-number gutter with change markers, minimap,
  syntax highlighting, indent guides, Markdown/CSV/JSON preview). Its source is
  `mods/notepad-pro.wh.cpp` in `ramensoftware/windhawk-mods` (windhawk.net is not reachable from
  the cloud sandbox; GitHub raw is).
- UI, layout, code and workflow: rustyfiles. Options that exist in both apps must look the same
  (icon, title, description wording, control): language, startup, theme, background material,
  accent colour, tabs as wide as their names, animations, compact window, keyboard shortcuts,
  start with Windows, run in background, updates, beta versions, export/import/edit settings, About.
  rustyfiles' source strings are Turkish; its English is in `crates/rf-app/src/i18n_en.rs`.

## Decisions made with the owner (keep them unless asked)

| Topic | Decision |
| --- | --- |
| Editor engine | gpui-component's code editor (`EditorState` / `Editor` from gpui-kit); extend it, don't write a new one |
| Highlighting | syntect + two-face (gpui-kit feature `syntect`), not tree-sitter |
| GPUI | latest upstream gpui-kit (0.11, gpui-pre 0.3.14), **not** rustyfiles' gpui-pre-windows fork |
| UI languages | 16: en, pl-PL, de-DE, fr-FR, es-ES, it-IT, pt-BR, ru-RU, uk-UA, tr-TR, ja-JP, ko-KR, zh-CN, zh-TW, ar, he-IL |
| Replacing Notepad | opt-in, both ways: per-user file associations (HKCU) **and** an IFEO `notepad.exe` redirect (elevated helper); both off by default |
| rustyfiles companion | same look & settings layout; CLI/single-instance hooks so rustyfiles can use rustypad as its editor; "Open containing folder" opens the folder in rustyfiles when it is installed (`rustyfiles.exe --select <file>`: a new tab, the file selected), else Explorer; same Velopack/update/About setup. No "Match rustyfiles" option: rustypad never reads rustyfiles' settings (removed at the owner's request) |
| App icon | graphite notepad sheet with orange `</>` brackets, rustyfiles' palette (`#4a4a4f→#1c1c1f`, `#ffd2a6→#ff6a1a`) |
| Wordmark | the icon beside the name, made like rustyfiles' (`tools/make_wordmark.py` there): its font (Bricolage Grotesque 96pt SemiBold), sizes and colours, "rusty" in ink and "pad" in ember. At the top of About, on the installer splash (placed as rustyfiles' splash, the logo in 3-D as there; the flat one with `--splash-2d`) and in the README |
| Defaults | system theme and language; the editor font is the first installed of `ui-monospace, Menlo, Monaco, 'Cascadia Mono', 'Segoe UI Mono', 'Roboto Mono', 'Oxygen Mono', 'Ubuntu Mono', 'Source Code Pro', 'Fira Mono', 'Droid Sans Mono', Consolas, 'Courier New', monospace` (the universal list, as a reference across systems); word wrap on; line numbers on; minimap off; Auto Save off; recovery of unsaved text on; word count off (status bar, plain text and Markdown only) |
| Spelling | opt-in, off by default: Spell checking and Autocorrect (separate switches) with the system's own dictionaries — Windows' Spell Checking API (`ISpellChecker`) in `rp_win::spell`, nothing downloaded or shipped; code files are checked in comments and strings only. Ports: NSSpellChecker (macOS), Hunspell (Linux) |
| Versions | below 1.0.0 until the owner decides otherwise (start: 0.1.0) |
| Platforms | Windows x64 + ARM64; Linux x64 + ARM64 in progress (December 2026): an AppImage through Velopack (channels `linux-x64`, `linux-arm64`) and a tar.gz, built on Ubuntu 22.04 as the oldest base; what is not ported yet is hidden on Linux, not shown disabled. macOS port planned, so keep code portable |

Ask the owner before any other major decision (new dependency of weight, changing a decision above,
removing a feature, changing file formats).

## Layout

```
crates/rp-core   platform-independent logic, no GPUI: settings (TOML), encodings, sessions and
                 recovery store, Auto Save rules, command/keymap table, language detection,
                 line operations, find/replace (regex, whole word), change-marker diff, CLI parsing, word count,
                 spelling helpers (prose ranges, words to skip), print layout (pages in mm, shared
                 by the preview and the printer: wrapping, header/footer, pages per sheet, ranges),
                 freedesktop entries (desktop_entry: the menu entry with its MIME types, autostart)
crates/rp-win    Windows integration with the same API everywhere (stubs where not ported): tray,
                 file associations, Notepad (IFEO) redirect, start with Windows, accent/version (on
                 Linux the accent and reduced motion from the XDG settings portal), spell checking
                 (ISpellChecker on its own COM thread), whether rustypad runs inside another app's
                 package (package.rs), the menus' popup windows (no activation on click, rounded
                 corners, Mica / Mica Alt / Acrylic backdrop),
                 printing (printers and their papers via winspool, GDI output, the system print dialog).
                 On Linux: the tray as a StatusNotifierItem (ksni), file types and start at sign-in
                 through the user's desktop entries (desktop.rs), the file manager over D-Bus
crates/rp-app    the GPUI app (binary `rustypad`)
  src/lib.rs          start-up order: Velopack hooks → elevated helper → single instance → GPUI
  src/app.rs          windows, session saving, settings side effects, quit/background
  src/workspace.rs    a window: tab strip (rustyfiles' look), commands, file open/save, close logic
  src/document.rs     one document: EditorState + path/encoding/EOL/dirty, markers, recovery, reload
  src/editor_view.rs  editor + minimap + preview; minimap.rs, preview.rs
  src/find_bar.rs     find/replace bar (match case, whole word, regex), match highlights
  src/print_dialog.rs the Print dialog (Ctrl+P), Firefox's layout in rustyfiles' look: preview left,
                      options right, the window dimmed (0.35, as rustyfiles' prompts); printers that save
                      a file (PDF, XPS) get the app's own save prompt, then print in the background
  src/spelling.rs     dictionary choice, wavy underlines, the spelling actions (suggestions are in ctx_menu)
  src/ctx_menu.rs     the app's menus, like rustyfiles' modern menu (its sizes): the editor's right-click
                      menu (a row of icon buttons with their names; Undo and Redo side by side on one row when both
                      names fit in the UI's language, else one above the other; `ctx_menu::NAMED_BUTTONS = false`
                      brings back the look before December 2026, icon-only buttons with Undo and Redo among them;
                      both looks leave a separator's gap under the buttons' line), the menu bar's File/Edit/View,
                      the status bar's lists and the tab's right-click menu (icon rows, submenus, ticks,
                      scrolling, keys). On
                      Windows each level is a popup window (`MenuLevel`, material from Popup menu
                      material via rp_win::popup); elsewhere drawn in the window. RUSTYPAD_POPUP_MENUS=0/1
                      overrides (1 runs the popup path on Linux too)
                      Screen readers see the menus through `a11y_tree`: invisible menu / menu item nodes in
                      the main window (which keeps the focus), the highlighted row as the focused item
  src/menus.rs        Notepad menu bar (menus open on hover once one is open) and the items of its menus,
                      rustyfiles-style toolbar buttons, the lists shared with the status bar, tab context
                      menu; status_bar.rs; palette.rs (Ctrl+Shift+P). An item that would do nothing now is
                      grayed out (`DocState`, read when a menu opens); long lists (Language, Encoding) have
                      section headings (`Item::Label`, sections from rp_core::language / encoding)
  src/settings_view.rs  the Settings page (cards, rustyfiles style) incl. keyboard shortcut editor
  src/settings.rs     settings global: get / update (saves + applies) / update_quiet
  src/theme.rs        Palette (rustyfiles' Fluent values), backdrop, gpui-component theme sync
  src/i18n.rs         t!() / tf(), locale loading, RTL
  src/installer.rs    Velopack: hooks, periodic checks, restart to update (same model as rustyfiles)
  src/single_instance.rs, background.rs, actions.rs, assets.rs
  locales/            <code>.json ({"English": "translation"}), _source.json (all keys)
  assets/             rustypad.svg (+ -small.svg), generated .ico/.png/splash.png and the wordmark
                      (rustypad-wordmark.svg for dark backgrounds, -on-light.svg; About and the README)
vendor/          temporary patched copies of crates.io crates (velopack, accesskit_windows), see each
                 VENDORED.md and "Vendored crates" below
tools/make-icon  renders the SVGs into rustypad.ico, rustypad.png and splash.png, and writes the wordmark
                 (the logo beside the name, as rustyfiles': Bricolage Grotesque 96pt SemiBold as outlines,
                 "rusty" #f2f0ec / #1b1a1f, "pad" #ff6a1a; the splash's name in Bold and one colour; the
                 fonts are in tools/make-icon/fonts, OFL). The splash's logo is the 3-D render in
                 tools/make-icon/splash; `cargo run -p make-icon -- --splash-2d` puts the flat logo instead
                 (its `</>` glowing as rustyfiles' bolt). The choice is not remembered: a run without the
                 flag puts the 3-D logo back, so to keep the flat splash, pass the flag every time
tools/splash3d   the splash's 3-D logo, as rustyfiles' splash scene (three.js in headless Chrome, software
                 WebGL): extruded sheets with bevels, the `</>` glowing in slots. After changing the logo:
                 `cd tools/splash3d && npm install && node render.js` (CHROME=path if Chrome is elsewhere),
                 then `cargo run -p make-icon`
scripts/         i18n_source.py, i18n_check.py, i18n_merge.py
```

Rules: rp-core never depends on GPUI or Windows; rp-win functions compile everywhere (cfg inside
the function, stub outside Windows) so callers need no `cfg`; platform-specific UI code in rp-app
uses `cfg!(windows)` checks rather than separate files where possible.

## Commands

```bash
cargo build -p rp-app                       # debug build (deps optimized, see [profile.dev])
cargo test --workspace                      # unit tests (rp-core has most of them)
cargo clippy --workspace -- -D warnings     # must be clean (CI enforces it)
cargo fmt --all                             # rustfmt.toml: max_width 140
cargo build --profile fast -p rp-app        # optimized without LTO, for quick perf checks
cargo run -p make-icon                      # after editing assets/rustypad*.svg (icon, wordmark, 3-D splash)
cargo run -p make-icon -- --splash-2d       # the same, with the flat logo on the splash instead of the 3-D one
cd tools/splash3d && npm install && node render.js   # redraw the splash's 3-D logo (Node + Chrome), then make-icon
python3 scripts/i18n_source.py              # after adding/changing UI strings
python3 scripts/i18n_check.py [--strict]    # translation coverage and placeholder check
```

Checking Windows-only code from Linux: `cargo check -p rp-app --target x86_64-pc-windows-gnu`
(needs `gcc-mingw-w64-x86-64`; the MSVC target fails only because `ring` needs a C compiler).

Running on Linux (development; the cloud sandbox has no display): install
`libxkbcommon-dev libxkbcommon-x11-dev libfontconfig1-dev libfreetype-dev libxcb1-dev xvfb xdotool imagemagick`, then
`Xvfb :99 &` and `DISPLAY=:99 RUSTYPAD_CONFIG_DIR=/tmp/rp target/debug/rustypad file.rs`;
screenshot with `DISPLAY=:99 import -window root shot.png`, drive it with `xdotool`.
`RUSTYPAD_CONFIG_DIR` keeps settings, session and recovery copies out of the real profile and makes
a separate single-instance group.

## Conventions

- **Comments** say why, in plain sentences, like rustyfiles. Every module starts with a `//!`
  paragraph explaining what it is for.
- **UI text**: always `t!("English text")` (or `i18n::tf("… {name} …", &[("name", v)])` for
  placeholders). English is the key. After changing text run `i18n_source.py`, then add the
  translations to every locale (all 15 are expected to stay at 100%; `i18n_check.py --strict`).
  Placeholders must match exactly. Product names (rustypad, rustyfiles, JSON, Mica, Windows) stay.
- **Settings**: add the field to `rp_core::settings::Settings` with a default (the struct is
  `#[serde(default)]`, unknown/bad keys are dropped by `parse_lenient`); change it only through
  `crate::settings::update` (saves and applies; side effects are deferred, so it is safe inside
  handlers) or `update_quiet` (remembered state such as zoom, window place, recent files). Add its
  card to the right page in `settings_view.rs` with an icon and a one-line description. If
  rustyfiles has the same option, copy its wording and icon.
- **Commands and shortcuts**: add the command to `rp_core::keymap::COMMANDS` (action name, label,
  group, default keys with `secondary-` for Ctrl/Cmd), the action to `actions.rs`, the handler to
  `Workspace::render`, and a menu item if it belongs in a menu. The Actions page, the command
  palette and menu shortcut hints pick it up automatically. Default keys must not conflict
  (a test checks it).
- **Indentation** of a document: detected from the file (Detect indentation), else the Tab size /
  Insert spaces settings; the status bar shows it and can change it for one tab
  (`Document::set_indentation`). The editor's own search panel is off (`searchable(false)`): find
  and replace is rustypad's `find_bar.rs` on top of `rp_core::find`.
- **Never block the UI thread** with file or network I/O: use `cx.background_spawn` /
  `cx.spawn_in(window, …)` and come back with `update_in`.
- **Re-entrancy**: never update the entity or window you are inside of (GPUI panics, or a window
  update silently fails). Defer with `cx.defer` when a change fans out to all windows. Reading
  counts too: anything that walks `app::workspaces(cx)` (saving the session, `next_untitled`)
  must not run inside a workspace's update. With `panic = "abort"` such a panic is a crash that
  Windows takes seconds to tear down, which looks like a slow close rather than a crash.
- **Look**: colours come from `theme::Palette` (rustyfiles' values); radius 8 / 6; cards on
  `p.hover` with `p.border`; Lucide icons via `gpui_kit::assets::IconName` — a new icon must be
  added to `icon_assets!` in `assets.rs` (only listed icons are embedded).
- **Keep it light**: avoid new heavy dependencies; check `cargo tree -p rp-app` growth; the release
  profile is thin LTO, `panic = "abort"`, stripped.
- **Screen readers**: every UI element must be exposed to UI Automation. A new control, dialog, list
  or message is not finished until a screen reader can find it, read its name, value and state, and
  use it without the mouse (check it with a UIA client, as in "Testing the UI on Windows from a
  script" below). Every control has a role, a name and its state (GPUI makes an accessibility node
  only for an element with an id and a role). gpui-kit's `Button`, `Input`, `Slider`, `Switch` and
  menus do it themselves; rustypad's own drawn controls set it: `.role(…)`, `.aria_label(…)`,
  `.aria_toggled` / `.aria_expanded` / `.aria_selected`, `.aria_keyshortcuts` (UIA's AcceleratorKey),
  `.on_a11y_action(Click, …)` (or `Expand` / `Collapse`) beside the mouse handler (`.on_press(cx, …)`
  from `workspace::OnPress` sets both; GPUI's stand-in for a missing Click handler is a click at the
  node's centre, which misses a control scrolled out of sight), a spin button's `Increment` /
  `Decrement` / `SetValue` (`workspace::a11y_number`), a disabled one
  through `a11y_synthetic_children(|b| b.parent_node().set_disabled())`. A `Role::Label`'s words are
  its value (`aria_value`), not its label. Text that changes and should be heard (the find bar's
  count, warnings) is a live region (`set_live(Live::Polite)` the same way). In Settings a control is
  named by its card: build cards with `card!` / `card_with_notes!` / `expander!` / `sub_row!`, or
  `named(title, desc, || control)` for a control made earlier.

## Release workflow

1. Bump `version` in the root `Cargo.toml` (`[workspace.package]`, stays `0.x.y` for now).
2. Commit, then tag `vX.Y.Z` (a hyphen, e.g. `v0.2.0-beta.1`, makes a beta = GitHub pre-release).
3. Pushing the tag runs `.github/workflows/release.yml`: builds x64 and ARM64, packs with Velopack
   (`vpk`, version pinned to the `velopack` crate), publishes Setup.exe, the portable zip and the
   update packages to the GitHub release. Each architecture is its own Velopack channel (`win-x64`,
   `win-arm64`; x64 was the unnamed `win` channel up to 0.3.0, whose copies don't see later releases).
   Linux is built at the same time (job `linux`: x64 on `ubuntu-22.04`, ARM64 on `ubuntu-22.04-arm`):
   an AppImage per architecture (channels `linux-x64`, `linux-arm64`, the only Linux copies that
   update themselves) and `rustypad-linux-<arch>.tar.gz` (the binary, icons, licence). Job
   `linux-publish` merges them into the release after the Windows job has made it.
4. Installed copies check 30 s after start and every 2 h, download in the background, and apply at
   the next start or via About › Restart and update. Not inside another app's package (see Known gaps).

CI (`.github/workflows/ci.yml`) runs on pushes to main and PRs: fmt, clippy, tests and the
translation check on Windows, release builds for x64 and ARM64, and on Linux x64 and ARM64 (Ubuntu
22.04) tests, a release build and a start under Xvfb (`scripts/smoke_linux.sh`: the window must
show; its screenshot is in the job's artifact).

## Known gaps / next steps

- **Menus as popup windows** (December 2026, PR 15), on upstream GPUI: upstream's
  `WindowKind::PopUp` windows (no native anchored popups on Windows), one per level, made by
  `ctx_menu::sync_popups` outside the menu's updates (`open_window` draws at once). `rp_win::popup`
  subclasses each to answer `WM_MOUSEACTIVATE` with `MA_NOACTIVATE` (GPUI answers `MA_ACTIVATE`, which
  would take the focus and the active look from the main window), sets small rounded corners and the
  backdrop (GPUI is asked for Mica so it draws a transparent background). The main window keeps the
  keyboard and the click-away; another app taking the focus closes the menu. Levels keep to the
  display's work area (`window.bounds().origin` is the client area's screen origin). Upstream issues
  to watch: a second monitor of another DPI (such windows are placed wrong: zed PR 65002 is open) and
  the 1 px system border (removed upstream after 0.3.15, zed PR 66680). The in-window menus remain
  (elsewhere than Windows, and with `RUSTYPAD_POPUP_MENUS=0`); the default is in `ctx_menu::popup_menus`.
- Per-document right-to-left reading order (Notepad's Ctrl+Right Shift) is not available: the
  editor aligns RTL paragraphs automatically, and the UI mirrors for Arabic and Hebrew. Long wrapped
  Arabic/Hebrew lines are misplaced by GPUI's Linux text backend; check the Windows rendering.
- Printing (`print_dialog.rs`) was checked on Windows (December 2026) with Microsoft Print to PDF,
  a Brother colour laser (IPP class driver) and "Print using the system dialog…", which Windows 11
  shows as its modern print dialog. Text prints at the editor's font size (pixels × 0.75 pt) with
  the editor's Line spacing setting (Settings › Editor, in percent: 150 % by default, gpui-component's
  `EDITOR_LINE_HEIGHT`; a button sets Notepad's 130 %), or the font's own line height if taller.
  "Fit to page width" (the default, as in Firefox) shrinks the text so the longest line fits, down
  to half size, then wraps; "Scale" keeps the size and wraps. The header and footer keep the
  editor's size × 0.85 whatever the scale. Two-sided printing on paper is not checked yet. Off
  Windows the dialog shows its preview but has no printers (stubs).
- **Known issue: unsaved text can end up in another app's private storage** (found December 2026, not
  fixed). A program inside an MSIX package (seen with the Claude desktop app) can start rustypad inside
  that package. Windows can then redirect what rustypad writes under `%LOCALAPPDATA%` and `%APPDATA%`
  to `%LOCALAPPDATA%\Packages\<package>\LocalCache\Local` and `…\Roaming`, which only processes in that
  package see. rustypad keeps `session.json` and the recovery copies (`backup\`) in
  `%LOCALAPPDATA%\rustypad` and the settings in `%APPDATA%\rustypad` (`rp_core::paths`).
  - *Effect*: tabs and unsaved text of such a run are missing at the next ordinary start (and the other
    way round), and the settings can differ. The text is not deleted, it is in the package's folder; it
    would go with that app's data if the app is uninstalled or reset. Later launches are handed to the
    running instance, so files opened from Explorer meanwhile are in the same session.
  - *Seen*: `Packages\Claude_pzs8sxrjxfjjc\LocalCache` had `Local\rustypad` (`session.json`,
    `backup\1.txt`, the log) and `Roaming\rustypad\settings.toml`, all of 7 December 2026.
  - *When*: in a test with a dummy folder, files were redirected when the package's storage already had
    a folder of that name, and not when only the real one existed. A child process stays in the package
    only if its parent's process tree prevents breakaway; by default it leaves.
  - *Idea, not tried in rustypad*: at start-up, before the single-instance check, a process for which
    `rp_win::package::is_packaged()` is true starts itself again outside the package, with the same
    arguments and working directory, and ends: `CreateProcessW` with
    `PROC_THREAD_ATTRIBUTE_DESKTOP_APP_POLICY` =
    `PROCESS_CREATION_DESKTOP_APP_BREAKAWAY_ENABLE_PROCESS_TREE` (1). A child started that way by a
    small test program was outside Claude's package. It needs a guard against starting itself for ever,
    and a decision about text that is already in a package's folder.
  - *Updates* had the same cause and are handled: inside a package none is checked for, downloaded or
    applied (`installer::applies_at_start`, `State::InOtherApp`), because it could delete the installed
    `current` and put the new one in the package's folder (rustyfiles issue 2022).
- **Vendored crates (temporary)**: `vendor/` holds patched copies of two crates.io crates, used
  through the workspace's `[patch.crates-io]` and excluded from the workspace. Each stays only until
  its fix is released upstream; its `VENDORED.md` says what changed and when to drop it. Changes are
  marked with `rustypad` comments. When a copy can go, delete its folder and its `[patch.crates-io]`
  line. Cargo warns that a patch is unused once the dependency moves to another version.
  - `vendor/velopack` (1.2.161, the same copy as rustyfiles'): update checks trust the Windows
    certificate store (ureq's platform verifier), so they work behind proxies and company networks
    that add their own root certificate (rustyfiles issue 121). A delta's download progress is
    passed on instead of 0 % until it arrives. Moving to a newer Velopack means vendoring it again
    with the same changes, keeping `VPK_VERSION` in `release.yml` in step.
  - `vendor/accesskit_windows` (0.34.0, through gpui-pre-windows 0.3.14), two changes. 1)
    `keyboard_shortcut` and `access_key` reach UIA's AcceleratorKey and AccessKey properties, which
    0.34 leaves empty (AccessKit issue 867, open and still so on main in December 2026): screen
    readers announce menu items' and buttons' shortcuts from them. 2) `client_top_left` no longer
    unwraps `ClientToScreen`, which fails once the window is gone. A UI Automation client (screen
    reader, Narrator, test driver) can ask for an element's position on its own thread while a window
    is being destroyed. That panicked, and with `panic = "abort"` the app ended (seen after
    "Don't save" in about half of the runs under a UIA test driver). The client now gets
    `UIA_E_ELEMENTNOTAVAILABLE`. Upstream's unwrap is on purpose (its comment: "an unexpected
    condition, so we should fail loudly"), and it is still there in 0.35.3 (2026-12-06) and on
    AccessKit's main. An issue for AccessKit is drafted, not filed yet (December 2026). rustyfiles
    has the same panic (its fork also uses 0.34). The copy goes once AccessKit has released both
    fixes and GPUI uses them (gpui-pre >= 0.3.15 takes ^0.35.2, so a 0.35.x patch would do); if GPUI
    moves to another `accesskit_windows` first, vendor that version with the same changes. Dropping
    it with only the panic fixed upstream loses the shortcuts in UIA (screen readers no longer say
    them) unless they go back into the descriptions.
- Testing the UI on Windows from a script: when the desktop is locked, SendInput and screen capture
  are refused, but UI Automation still works. The app exposes its tree (title-bar Close, menu bar,
  menu items, the editor); the app's questions (`prompt.rs`, drawn in the window) and the Print
  dialog are in the main window's tree, their buttons UIA-invokable;
  GPUI buttons without UIA Invoke can be clicked with posted `WM_LBUTTONDOWN/UP` at their bounding
  box (to the HWND owning the element, as menus are popups), and text typed with posted `WM_CHAR`.
  A synthetic click on a title-bar button (Close, Maximize) is often ignored unless the mouse moved
  onto the button first: move, then click.
- Menus and screen readers: the menus' accessibility tree is in the main window (`ctx_menu::a11y_tree`),
  also when the levels are popup windows, because only the focused window reports focus; the popups'
  own trees are empty, so pointing at a popup (Narrator's mouse reading, Inspect's hover) finds no
  items. GPUI has no API for the disabled state, so it is set on the node through
  `a11y_synthetic_children`.
- **Still to do: Narrator and NVDA checks.** All screen reader support so far was checked with a
  UI Automation client only, never by ear. Listen with Narrator and with NVDA to the menus, tabs,
  toolbar, editor, find bar, command palette, status bar, Settings, the questions and the Print
  dialog. Check what is said when the focus moves, when a value or state changes, and when a live
  region updates (the find bar's count, the palette's chosen entry, the preview's page, warnings).
- The rest of the UI and screen readers (checked with a UI Automation client, not yet by ear with
  Narrator or NVDA): gaps left are in gpui-component. Its `Dialog` does not pass a name to the base
  dialog (gpui-base's `accessibility_label`), so Go to line is an unnamed dialog (its box is named);
  the items of its dropdown menus (Settings' lists) have no Invoke (the keyboard works); a Settings
  list opens for a screen reader by `settings_view::press`, a click where the button is drawn, as
  GPUI does for a Click without a handler. The command palette keeps the keyboard in its box, so the
  chosen entry is announced through a live region rather than as the focus. A question (`prompt.rs`)
  is a dialog named by its title and described by its message, the button with the keyboard ring its
  active descendant (heard as the focus). The Print dialog keeps the keyboard on itself too: its
  fields are combo boxes (Expand opens their lists, which take the focus), the page shown in the
  preview is a live region. Static text (a card's
  words, About) is heard through the controls' names and descriptions, not as text of its own.
- **Linux port, phase 1** (December 2026), checked in the cloud sandbox on GNOME (Wayland, headless
  gnome-shell), KDE Plasma (X11, and Wayland nested in Xvfb), XFCE and Cinnamon: one copy, files
  handed over, session restored, dark theme from the settings portal, live switches. The window
  decorates itself (`WindowDecorations::Client`): rustypad's tab strip is the title bar, with
  gpui-component's buttons in the desktop's button layout and its resize edges and shadow
  (`window_border`, in gpui-component's Root). GPUI falls back to the window manager's title bar on
  X11 without a compositor; then `workspace::title_strip_w` keeps no room for buttons. The X11 icon is
  `assets/rustypad.png` (`WindowOptions::icon`); Wayland takes it from the .desktop file of app id
  `rustypad` (phase 2). The accent colour and reduced motion come from the settings portal
  (`rp_win::system::watch_desktop`, ashpd on a thread of its own); XFCE has no Settings portal, so
  it stays light with the default accent. Hidden on Linux until ported: Print (`keymap::WINDOWS_ONLY`,
  `rp_win::print::AVAILABLE`), spelling (Settings and the context menu), window and menu materials,
  and the Notepad redirect. Phase 3 (release and CI jobs): see Release workflow.
- **Linux port, phase 2** (December 2026, desktop integration), checked on KDE (X11), Cinnamon and
  the XFCE panel:
  - `rp_win::desktop` writes `~/.local/share/applications/rustypad.desktop` (text from
    `rp_core::desktop_entry`, Comment and the New window action in all 15 languages) and the icon
    in hicolor (256 px PNG and SVG), on a thread at start. It does this from an AppImage, a release
    build, or with `RUSTYPAD_DESKTOP_ENTRY=1`; debug builds leave the user's menu alone. Exec is
    `$APPIMAGE` when set (the binary sits in the image's mount, gone after it quits).
  - Settings › Files and saving › Desktop: "Open with" adds or removes the entry's `MimeType`
    line and runs `update-desktop-database` (the file manager then offers to make it the default).
    `desktop-file-validate` passes.
  - Open rustypad when you sign in: `$XDG_CONFIG_HOME/autostart/rustypad.desktop`, Exec with
    `--background`.
  - Open containing folder: `org.freedesktop.FileManager1.ShowItems` (the file selected; checked
    with Nemo), else the portal's OpenDirectory, else `xdg-open` on the folder.
  - Keep running in the background: a StatusNotifierItem through ksni (async-io, blocking API) on
    its own thread; its picture is the app's PNG as pixmaps. It waits for a watcher that is not
    there yet (`assume_sni_available`), so a panel starting after rustypad at sign-in still gets
    the icon (checked). Plain GNOME has no tray without the AppIndicator extension; the process
    stays all the same and a second launch opens a window. Notifications off Windows are a no-op
    (nothing calls them yet).
  - Wayland's window icon comes from that entry (app id `rustypad`), so a copy that writes none (a
    debug build without `RUSTYPAD_DESKTOP_ENTRY=1`) shows a generic icon there.
- Minimap blocks are monochrome (comments tinted), not syntax-coloured.
- Undo and Redo are never grayed out, and Unfold all only when nothing can fold: gpui-base 0.11 keeps
  its undo history and the folded ranges private (`undo_manager`, `display_map`).
- Checked on Windows by the owner (December 2026): spell checking (including the underlines of a
  recovered unsaved file after a restart), Autocorrect (with an entry added to the system's
  `default.acl`), and Velopack updates (0.1.0 → 0.2.0, and ARM64 0.3.0 → 0.4.0 with the vendored
  Velopack and a delta package). Still to check on a real Windows machine: an x64 update on the
  `win-x64` channel (first possible from 0.4.0 to the next release) and the file associations. The
  Linux sandbox has no spell checker: there the settings say "not available".
- Checked on Windows 11 (build 26300, December 2026) with a debug build:
  - **Window material**: Mica, Mica Alt, Acrylic and Solid all show and switch at runtime, active and
    inactive, in the Light and Dark themes. GPUI sets the material's light/dark variant
    (`DWMWA_USE_IMMERSIVE_DARK_MODE`) from Windows' own setting only (`configure_dwm_dark_mode` in
    gpui-pre-windows), which gave a mid-grey window for the Dark theme on a light Windows.
    `theme::apply` now sets it from the app's palette (`rp_win::system::set_window_dark`), right
    away and again on the next frame, because GPUI sets its own value after the appearance observers
    when Windows' setting changes. Checked: Dark on a light Windows, switching Dark ↔ Light at
    runtime, and Windows' own apps setting (`AppsUseLightTheme`, with an `ImmersiveColorSet`
    broadcast) flipped both ways while the app has a fixed Light or Dark theme. The window keeps its
    variant, active and inactive. A build without the fix, alongside, turned mid-grey each time.
  - **Tray / keep running in the background**: the icon, its "rustypad" tooltip, a click on it (opens
    a window) and its right-click menu (Open rustypad, New window, Settings, Exit) work. Closing the
    last window used to end the process anyway, because GPUI's default quit mode quits with the last
    window everywhere but macOS. rustypad now sets `QuitMode::Explicit` (`lib.rs`) and quits itself
    in `app::last_window_closed`. Checked: the process stays and the tray icon brings the window
    back. File › Exit quits, and so does closing the window with the option off.
  - **IFEO redirect**: Windows 11 has its own `notepad.exe` key for the Store Notepad, with
    `UseFilter = 1` and three subkeys (`0`, `1`, `2`) whose `FilterFullPath` is
    `C:\Windows\System32\notepad.exe`, `C:\Windows\SysWOW64\notepad.exe` or `C:\Windows\notepad.exe`
    (with `AppExecutionAliasRedirect = 1`). When a filter matches, Windows reads only that subkey,
    so the main key's `Debugger` alone was ignored. `rp_win::notepad` now also writes the
    `Debugger` value into each filter subkey whose path is a notepad.exe (removing it the same way,
    and leaving Windows' own values). `is_redirected` checks those subkeys when there are any. The
    subkey's `Debugger` wins over `AppExecutionAliasRedirect`. Checked: all three paths open the file
    in rustypad (a new tab in the running instance), and switching off restores Windows' Notepad and
    the key as Windows had it. Notepad from the Start menu (the packaged app, started directly) still
    opens the Store Notepad: no IFEO entry is involved there, as with Notepad++'s redirect.
