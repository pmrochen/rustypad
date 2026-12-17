# PORTING.md

Everything about rustypad on systems other than Windows: the Linux port (shipping as a beta since
0.6.0-beta.1, December 2026) and the planned macOS port. What is done, how it ships, what is left to
build, and what was never checked on a real machine. CLAUDE.md has the rest; read both before
changing platform code.

## Rules for portable code

- `rp-core` never depends on GPUI or an operating system. `rp-win` has the same API everywhere: each
  function compiles on every system (`cfg` inside the function, a stub where nothing is ported), so
  callers need no `cfg`. Platform UI code in `rp-app` uses `cfg!(windows)` / `cfg!(target_os = …)`
  checks rather than separate files where possible.
- What is not ported yet is **hidden** on that system, not shown disabled (owner's decision).
- Linux code in `rp-win` is under `cfg(all(unix, not(target_os = "macos")))`, so macOS gets the
  stubs and must be ported separately.
- `cargo check -p rp-app --target x86_64-pc-windows-gnu` checks the Windows code from Linux. Linux
  builds and tests run in CI and in the cloud sandbox. macOS cannot be checked from Linux (see
  "macOS", below).

## Linux

### How it ships (phase 3, December 2026)

- **Release** (`.github/workflows/release.yml`, job `linux`): x64 on `ubuntu-22.04`, ARM64 on
  `ubuntu-22.04-arm` (GitHub's free ARM runners, for public repositories). Ubuntu 22.04 is the oldest
  base: its glibc 2.35 runs on Ubuntu 22.04+, Debian 12+, Fedora 36+ and current Arch, openSUSE and
  Mint.
  - `vpk pack -r linux-<arch> -c linux-<arch>` makes `rustypad-linux-<arch>.AppImage` with the update
    package and feed (`releases.linux-<arch>.json`), with deltas from the previous release
    (`vpk download`). vpk needs .NET 8 (`actions/setup-dotnet`) and `mksquashfs` (package
    `squashfs-tools`).
  - `rustypad-linux-<arch>.tar.gz`: the binary, `rustypad.png`, `rustypad.svg` and the licence.
  - Job `linux-publish` runs after the Windows job, which makes the GitHub release, and merges both
    channels into it (`vpk upload github --merge`, `--pre` for a beta) and uploads the tarballs.
- **Updates**: only the AppImage updates itself (Velopack finds it through `$APPIMAGE`). Every other
  copy (tar.gz, a build from source) gets `State::NotInstalled`, and About says "Only the AppImage
  updates itself: get updates for this copy from GitHub." with a Releases page button.
- **CI** (`.github/workflows/ci.yml`, job `linux`): x64 and ARM64 on Ubuntu 22.04: tests, a release
  build, and `scripts/smoke_linux.sh`. That script starts the binary under Xvfb with a file, waits up
  to 30 s for its window, takes a screenshot (in the job's artifact) and fails if the app ends at
  start-up or shows no window. It needs `xvfb xdotool imagemagick mesa-vulkan-drivers` (software
  Vulkan, as runners have no GPU).
- **First release**: 0.6.0-beta.1 (December 2026). The published x64 AppImage was run in the
  sandbox: it starts, About shows "0.6.0-beta.1 · 91809ff", "Check for updates" reads the real
  `linux-x64` feed, and the menu entry it writes points at the AppImage file.

### Phase 1: the app on Linux (December 2026)

Checked in the cloud sandbox on GNOME (Wayland, headless gnome-shell), KDE Plasma (X11, and Wayland
nested in Xvfb), XFCE and Cinnamon: one copy, files handed over, session restored, dark theme from
the settings portal, live switches.

- The window decorates itself (`WindowDecorations::Client`): rustypad's tab strip is the title bar,
  with gpui-component's buttons in the desktop's button layout and its resize edges and shadow
  (`window_border`, in gpui-component's Root). GPUI falls back to the window manager's title bar on
  X11 without a compositor; then `workspace::title_strip_w` keeps no room for buttons.
- The X11 icon is `assets/rustypad.png` (`WindowOptions::icon`). Wayland takes it from the .desktop
  file of app id `rustypad` (phase 2), so a copy that writes no entry (a debug build without
  `RUSTYPAD_DESKTOP_ENTRY=1`) shows a generic icon there.
- The editor font is the first installed of the universal list (CLAUDE.md, Defaults); `monospace`
  resolves through `fc-match`.
- The accent colour and reduced motion come from the settings portal (`rp_win::system::watch_desktop`,
  ashpd on a thread of its own). XFCE has no Settings portal, so it stays light with the default
  accent.
- Hidden on Linux until ported: Print (`keymap::WINDOWS_ONLY`, `rp_win::print::AVAILABLE`; the
  dialog would show its preview but has no printers, the `rp_win::print` stubs), Autocorrect (see
  "Spell checking", below), window and menu materials (Mica, Mica Alt, Acrylic; Linux has no common
  equivalent), and the Notepad redirect (Windows only).
- Menus are drawn inside the window (the popup-window menus are Windows only,
  `ctx_menu::popup_menus`), so a long menu in a small window scrolls instead of reaching past the
  window's edge.

### Phase 2: desktop integration (December 2026)

Checked on KDE (X11), Cinnamon and the XFCE panel.

- **Menu entry**: `rp_win::desktop` writes `~/.local/share/applications/rustypad.desktop` (text from
  `rp_core::desktop_entry`; Comment and the New window action in all the app's languages) and the icon
  in hicolor (256 px PNG and SVG), on a thread at start. It does this from an AppImage or a release
  build, or with `RUSTYPAD_DESKTOP_ENTRY=1`; debug builds leave the user's menu alone, and
  `RUSTYPAD_DESKTOP_ENTRY=0` turns it off for a release build too (`scripts/smoke_linux.sh` uses it).
  Exec is `$APPIMAGE` when set (the binary sits in the image's mount, gone after it quits).
  `desktop-file-validate` passes. `TryExec` hides the entry once the program is gone.
- **Open with**: Settings › Files and saving › Desktop adds or removes the entry's `MimeType` line
  and runs `update-desktop-database`; the file manager then offers to make rustypad the default.
- **Open rustypad when you sign in**: `$XDG_CONFIG_HOME/autostart/rustypad.desktop`, Exec with
  `--background` (it waits with its tray icon, as at Windows' start).
- **Open containing folder**: `org.freedesktop.FileManager1.ShowItems` (the file selected; checked
  with Nemo), else the portal's OpenDirectory, else `xdg-open` on the folder (the chain was checked
  on a bus without the first two).
- **Keep running in the background**: a StatusNotifierItem through ksni (a Linux-only dependency,
  accepted by the owner; async-io and blocking API) on its own thread; its picture is the app's PNG
  as pixmaps. It waits for a watcher that is not there yet (`assume_sni_available`), so a panel
  starting after rustypad at sign-in still gets the icon (checked). Requests are coalesced: a window
  opening hides and shows the icon at once without restarting its service. Plain GNOME has no tray
  without the AppIndicator extension; the process stays all the same and a second launch opens a
  window. `rp_win::tray::notify` is a no-op off Windows (nothing calls it yet).

### After the first beta (December 2026)

- **Raising the window on Wayland** (`rp_win::activation`). A compositor lets an app take the
  focus only with an XDG activation token from what the user clicked. A second launch reads
  `XDG_ACTIVATION_TOKEN` before GPUI starts and hands it to the running instance with its command
  line (`cli::Args::activation_token`, optional both ways, so copies of different versions still
  understand each other); the tray takes the token the panel sends with a click
  (`ksni::current_xdg_activation_token`, kept for the app by `tray::take_activation_token`). The
  running instance passes it to `xdg_activation_v1` on GPUI's own connection: a guest
  `wayland-client` connection on GPUI's `wl_display` (from the window's raw handles) with its own
  event queue, made once and kept. `wayland-client` and `wayland-protocols` are direct Linux
  dependencies at the versions and features GPUI already uses (libwayland loaded at run time), so
  nothing new is built. GNOME 46 ignores a token for a window not shown yet ("not showing, not
  focusing after all" in mutter's log), which is what GPUI does with its own token for its first
  window, so a new window is activated after it has drawn twice (`activate_with_token`); the first
  start re-uses its own token the same way. X11 needs none of this (`_NET_ACTIVE_WINDOW`).
  Checked on GNOME Shell 46 (headless, Wayland) with launches made by the shell itself
  (`Gio.DesktopAppInfo.launch` with the shell's launch context, through `--unsafe-mode`'s `Eval`;
  `global.get_current_time()` is 0 there, so the context needs
  `global.display.get_current_time_roundtrip()`) while another app had the focus: a second launch
  with a file, one that opens a new window, a fresh start, a tray click with the window behind and
  one with the window closed (the panel's `ProvideXdgActivationToken` and `Activate` sent with
  `gdbus`, the token from the shell's launch context). Each took the focus with its token and left
  it where it was without one.
- **Removing an AppImage** (`rp_win::desktop::remove_appimage`). An AppImage has no uninstaller.
  Settings › Files and saving › Desktop has "Remove rustypad from this computer" when rustypad runs
  from an AppImage (`$APPIMAGE`); it asks first (the AppImage's path in the question), then deletes,
  off the UI thread: the start at sign-in, the menu entry (and so Open with; the folder's MIME
  cache is rebuilt), the icons (and the icon cache, where there is one), Velopack's downloads
  (`/var/tmp/velopack/rustypad`) and log (`$TMPDIR/velopack_rustypad.log`), and the AppImage itself.
  Then rustypad quits as at any exit (the session saved). The settings, the session and the copies
  of unsaved text stay, as on Windows. Checked with a copy of the binary as `$APPIMAGE` on X11:
  only the rebuilt, empty `mimeinfo.cache` was left. A default the user set for a file type in
  `mimeapps.list` stays there, naming an entry that is gone, which the desktops skip. A tar.gz copy
  has no such button: its menu entry hides itself (`TryExec`) once the folder is deleted.
- **Self-update** (checked in the sandbox, December 2026). The released 0.6.0-beta.1 AppImage updated
  itself to 0.7.0-beta.1 through About ("Check for updates", the full package, as a first update has
  no base for a delta; "Restart and update"): UpdateNix replaced the AppImage in place and started
  it again. A copy marked 0.6.9 also found and downloaded 0.7.0-beta.1 by itself, 30 s after start
  (no copy with `RUSTYPAD_CONFIG_DIR` set checks: `installer::spawn_checks`), and one with a
  package in Velopack's folder applied it at start-up. UpdateNix logs "Failed to show progress
  dialog: NoBackendAvailable" where no dialog tool is installed; the update goes on.
  The update left the old version's AppImage runtime and mount behind for as long as the new
  version ran (and one more after each update). The AppImage runtime serves its mount until no
  process holds the read end of a keepalive pipe it gives the app (the app also gets a handle on the
  mount, fd 1023). Both were inherited by every process the app started; UpdateNix, which runs from
  inside the mount, kept the mount alive with them while it worked, then passed them on to the new
  version and its runtime. And UpdateNix works in its own folder, `<mount>/usr/bin`, which the new
  version inherited as its working folder. Now `rp_win::desktop::release_appimage_mounts`, first
  thing at start-up, marks inherited descriptors close-on-exec (rustypad hands none to the programs
  it starts) and moves a restarted app (`VELOPACK_RESTART`) or one working in another AppImage's
  mount to the home folder; the vendored Velopack runs a copy of UpdateNix (with its `sq.version`)
  from `/var/tmp/velopack/rustypad/updater/usr/bin`, outside the mount, which "Remove rustypad"
  deletes with the rest of that folder. Checked with test AppImages: updates at start-up and through
  "Restart and update" leave one runtime and one mount, the app in the home folder. An update from
  0.7.0 or earlier to a fixed version still leaves the old runtime until that run quits (the old
  updater passed its pipe on to the new runtime), once.

### Spell checking (December 2026)

- **Dictionaries**: the system's Hunspell dictionaries, read by `spellbook` 0.4 (Helix's pure-Rust
  Hunspell reader, approved by the owner; no libhunspell or Enchant, nothing downloaded or shipped).
  `rp_win::spell` keeps one API (`spell/hunspell.rs` behind it on Linux). It was the only crate added
  to the build (its `hashbrown` and `foldhash` were already in it).
- **Where they are found** (`hunspell::search_dirs`, in this order, the first of a language wins):
  `$DICPATH` (colon-separated), `$XDG_DATA_HOME/hunspell` (`~/.local/share/hunspell`), `hunspell` in
  each of `$XDG_DATA_DIRS` (`/usr/local/share`, `/usr/share`), `/usr/share/hunspell`,
  `/usr/share/myspell`, `/usr/share/myspell/dicts`. A `.dic` counts only with its `.aff` beside it.
  Names that lead to the same file are one dictionary (Debian links `de_BE` and `de_LU` to `de_DE`,
  `fr_FR` and five more to `fr`, and `myspell/dicts` to `hunspell`): the real file's name is kept, or
  its main region's for a name with none (`fr` is listed as `fr-FR`). File names become the tags
  Windows gives (`en_US` → `en-US`, `sr_Latn_RS` → `sr-Latn-RS`); a variant after the region is
  dropped (`de_DE_frami` → `de-DE`; the plain name wins if both exist). The list is read once, when
  Settings or the first check asks for it (a few folder listings). The dictionary choice and "Same
  as the app" work as on Windows (`spelling::pick`).
- **Character sets**: the `.aff`'s `SET` line (`ISO8859-2` for Debian's Polish, `KOI8-R`,
  `microsoft-cp1251`) is decoded with `encoding_rs` (already in the build); spellbook reads UTF-8
  only. A dictionary in a set `encoding_rs` lacks (`ISCII-DEVANAGARI`) is listed but checks nothing
  (a warning in the log).
- **Loading**: when a text is first checked in that language, on the background thread of the
  check (never at start-up, never on the UI thread); at most two stay loaded.
- **Words added** (Add to dictionary): appended to Enchant's personal word list,
  `$XDG_CONFIG_HOME/enchant/<lang>.dic` (`~/.config/enchant/en_US.dic`: one word a line, the tag in
  Enchant's form), which GNOME's apps (gedit, GNOME Text Editor, Evolution) also read and write. It
  is read when a dictionary loads and again when its file changes (looked at every 2 s at most), so
  a word added in another app counts in rustypad too. As in Hunspell, a word added in lower case
  also allows it capitalised and in capitals. Enchant's exclusion list (`<lang>.exc`) is not read.
- **Ignore** lasts until rustypad quits, for that language, as `ISpellChecker::Ignore` on Windows.
- **Words**: letters and digits, with `'`, `’` and `-` inside a word (`don't`, `well-known`: the
  dictionary's `BREAK` rules check the parts); words with digits and words over 64 characters are
  not checked; `’` is also tried as `'` for dictionaries that list only the straight one.
  `rp_core::spell` decides what is prose and which flagged words to leave alone, as on Windows.
- **Suggestions** are not given with the check (`SUGGESTIONS_WITH_CHECK` is false): spellbook takes
  10–450 ms for one word. After the underlines are shown, the document asks for them one word at a
  time (`spell::suggest`), the words nearest the cursor first, at most 100 distinct words a check
  (`document::SUGGESTED_WORDS`); the next edit drops the job between two words. Suggestions are
  kept per dictionary (up to 4,096 words), so later checks find them at once. A word still waiting
  shows only Add to dictionary and Ignore in the right-click menu, not "No suggestions". Words over
  32 characters get none.
- **No dictionary installed**: Settings shows the cards with a note on installing one ("Uses the
  Hunspell dictionaries installed on the system, and none is…"), as Windows shows "not available";
  the right-click menu has no Spell checking switch then.
- **Autocorrect is hidden on Linux** (owner's decision, December 2026; `rp_win::spell::AUTOCORRECT`).
  Windows' Autocorrect is the system's own list of corrections (ISpellChecker reads it, with the
  user's `default.acl`). Linux has no such list and Hunspell has none (its `REP` table feeds
  suggestions, not corrections), so Autocorrect would need a list of rustypad's own, which goes
  against "no dictionary of our own". The right-click menu's Spelling submenu then has Spell checking
  only (kept as a submenu for the dictionary's language, to come). A setting `auto_correct = true` brought from Windows does
  nothing (`spell::auto_correction` returns `None`).
- **Timings** (sandbox, `--profile fast` for the app, release build for spellbook alone, one thread):

  | | en-US | en-GB | de-DE | fr-FR | pl-PL | ru-RU |
  | --- | --- | --- | --- | --- | --- | --- |
  | Load (.aff + .dic) | 16 ms | 24 ms | 19 ms | 32 ms | 141 ms (ISO 8859-2) | 58 ms |
  | Memory of a test process after loading (2 MB without) | 7 MB | 7 MB | 7 MB | 8 MB | 22 MB | 16 MB |
  | Check of 80,000 words (0.7–1.7 MB) | 9 ms | 12 ms | 213 ms | 165 ms | 68 ms | 42 ms |
  | Suggestions, 50 misspelled words | 1.0 s | 1.3 s | 1.6 s | 10.4 s | 7.9 s | 4.1 s |
  | Slowest single word | 39 ms | 59 ms | 118 ms | 458 ms | 404 ms | 119 ms |

  In the app (en-US, 3 % of the words misspelled): a 100 KB text is checked in 20 ms (279 words
  flagged), 492 KB in 12–29 ms (1,476 flagged); setting the underlines on the UI thread took under
  1 ms; the first suggestions for 100 words took 2.2 s in the background, later passes 32–45 ms (kept).
  Typing during a suggestion pass stayed as fast as without one. Texts over 512 KB
  (`rp_core::spell::MAX_BYTES`, the same on Windows) are not checked: a 1 MB file opened and typed
  in normally with no underlines. A check of 1 MB would take about 60 ms in English, so the limit
  could be raised on Linux if wanted.
- **Checked in the sandbox** (Xvfb, X11, December 2026): underlines in plain text, in a Rust file's
  comments and strings only (not identifiers), `GPUI`, `it’s` and `well-known` not flagged;
  suggestions in the right-click menu and replacing with one; Add to dictionary (the word written to
  `~/.config/enchant/en_US.dic`, the underline gone; a word appended to that file by hand while
  running was accepted after the next edit); Ignore (gone for the run, back after a restart, as on
  Windows); switching dictionaries in Settings; Polish (ISO 8859-2 dictionary) and Russian, with
  their suggestions; a recovered unsaved file underlined after a restart; the list of dictionaries
  (de-DE, en-GB, en-US, fr-FR, pl-PL, ru-RU from Ubuntu's packages, the aliases folded); no
  Autocorrect in Settings (searching "autocorrect" finds nothing) or in the right-click menu; with
  no dictionary installed, the note in Settings and no switch in the menu. Windows' code is
  unchanged in behaviour (it gives suggestions with the check as before); it was compiled and
  linted for `x86_64-pc-windows-gnu`, not run.

### Testing in the cloud sandbox

The sandbox is an Ubuntu 24.04 container without a display. Each desktop ran on its own Xvfb with
its own D-Bus session (`dbus-launch`), `XDG_CONFIG_HOME` / `XDG_DATA_HOME` and
`RUSTYPAD_CONFIG_DIR` in scratch folders: GNOME as a headless gnome-shell (Wayland), KDE as
`kwin_x11 --replace` (Plasma's panel was not installed), XFCE as `xfce4-panel`, Cinnamon as
`cinnamon --replace` with `xapp-sn-watcher` for the tray, and Nemo for FileManager1. Driven with
`xdotool`, screenshots with `import -window root`. An AppImage runs without FUSE with
`APPIMAGE_EXTRACT_AND_RUN=1`; the sandbox also has `/dev/fuse`, so AppImages run mounted as on a
desktop. Test AppImages for updates: `--appimage-extract` a release, change the binary and the
version in `usr/bin/sq.version`, pack it again with appimagetool; a package for a start-up update is
the release's `.nupkg` (a zip) with `lib/app/rustypad.AppImage` replaced, put in
`/var/tmp/velopack/rustypad/packages`. Packages installed with apt are gone after a container restart.

### Yet to be built

- To consider later: **Autocorrect on Linux**. Hidden, as Linux has no system list of corrections
  (see "Spell checking"); it would need a list of rustypad's own, against "no dictionary of our
  own". Revisit if a desktop gains a shared list (or the owner decides otherwise).
- Printing: no Linux printing yet (CUPS, or a GTK/portal print dialog, is to be decided).
- AppStream metainfo (`metainfo.xml`) for GNOME Software and KDE Discover; it matters once distro or
  Flatpak packages exist.
- Other formats: .deb, .rpm, Flatpak/Flathub, AUR (later).
- Desktop notifications (`org.freedesktop.Notifications`) once something calls `tray::notify`
  (nothing does, on Windows either; left for later by the owner in December 2026).
- An AppImage deleted by hand, not through Settings, still leaves its traces (the entry is hidden
  through `TryExec`); nothing of rustypad runs then to clean up.
- "Open containing folder" in rustyfiles once rustyfiles has a Linux build (as on Windows).

### To check on a real Linux machine

Everything so far ran in the sandbox: virtual displays and software rendering only.

- **Graphics on real hardware.** GPUI needs Vulkan. Unknown: whether it falls back to anything on
  machines without good Vulkan (VMs, older Intel graphics, a Raspberry Pi), or whether rustypad
  should then show an error.
- Input methods (IBus, Fcitx) for Japanese, Chinese and Korean; drag and drop from file managers; the
  X11 and Wayland clipboards; fractional scaling.
- Screen readers (Orca): all accessibility work was checked through Windows' UI Automation only.
- The AppImage on a fresh Ubuntu: some systems need `libfuse2` for AppImages; not checked for
  Velopack's.
- The ARM64 AppImage: built and published, never run.
- A Linux self-update on a desktop (checked in the sandbox only, see "Self-update").
- The tray in KDE Plasma's own panel and in GNOME with the AppIndicator extension (checked in
  Cinnamon and the XFCE panel only).
- AppImageLauncher, if installed, may add a second menu entry beside rustypad's own.
- Raising the window on Wayland with real launchers and panels: KDE Plasma (KWin; its tray sends
  the token after the click, which ksni may miss), GNOME with the AppIndicator extension, the file
  manager's "Open with", and GNOME versions after 46 (which may activate a window before it shows).
- "Remove rustypad from this computer" from a real AppImage (FUSE-mounted): the running copy goes
  on from its mount until it quits.
- Long wrapped Arabic and Hebrew lines are misplaced by GPUI's Linux text backend, in the editor and
  in the Markdown preview (short lines are right); the fix is upstream.
- Spell checking: dictionaries in other places (Fedora's and Arch's packages use
  `/usr/share/hunspell` too; NixOS and Flatpak put them elsewhere, which `$DICPATH` and
  `$XDG_DATA_DIRS` should cover; Snap's confinement may hide them), dictionaries in character sets
  other than UTF-8 and ISO 8859-2, KDE users (KDE's Sonnet keeps its own word list in
  `~/.config/KDE/Sonnet.conf`, not shared with rustypad), words added in GNOME Text Editor showing in
  rustypad and the other way round, and suggestion times on slower machines.
- When it is stable: CLAUDE.md's Platforms row can say Linux is released, not in progress.

## macOS (planned)

### How rustyfiles does it (December 2026)

rustyfiles' Mac version is not a port of its GPUI app. It is a separate native Swift/AppKit app
(`macos/`, about 25,000 lines of Swift, macOS 26 or later) that reuses only the shared Rust crates
(`rf-core`, `rf-archive`, `rf-nearby`) through a bridge crate, `crates/rf-mac`, made with UniFFI and
kept outside the Windows workspace. It is built and released by hand on the maintainer's Mac
(`macos/tools/release.sh`): one universal app (Apple silicon and Intel, joined with `lipo`), Velopack
on channel `osx` (the same vpk 1.2.161), signed with a Developer ID and notarized, wrapped in a DMG,
uploaded to the GitHub release after the Windows workflow has made it. No Mac job in its CI.

### Recommended for rustypad: port the GPUI app (not decided yet)

GPUI was written for the Mac first (Zed), and its macOS backend (`gpui-pre-macos`, Metal) is already
in the lockfile. Porting the same app keeps the code, settings and translations shared, as on Linux,
and is far less work than a second app. The trade-off: rustypad on a Mac would look like rustypad,
not like a native AppKit app. CLAUDE.md asks for options to look like rustyfiles', and on a Mac
rustyfiles looks native, so that rule cannot hold there. The owner decides between the two.

### Work for a GPUI port

1. **Build on a Mac.** Not possible from Linux: `cargo check --target aarch64-apple-darwin` stops at
   `ring` (velopack → ureq → rustls → ring), whose C code needs Apple's SDK headers
   (`TargetConditionals.h`, `assert.h`). The first step is a `macos-latest` CI job: build, tests,
   start the app, screenshot. It shows what breaks before any Mac-specific work.
2. **Mac conventions**:
   - the system menu bar (an app menu with About, Settings… ⌘, and Quit ⌘Q) instead of the
     in-window menu bar;
   - the traffic-light window buttons beside the tab strip;
   - shortcuts are already written with `secondary-`, so they map to ⌘;
   - files opened from Finder, Open With and the Dock icon reach the running app (GPUI's open-URL
     events, and file types in the Info.plist); check how that sits with `single_instance.rs`;
   - the app staying open with no windows, the Mac's own form of "keep running in the background":
     rustypad sets `QuitMode::Explicit` and quits in `app::last_window_closed`, which must not
     quit on macOS.
3. **Mac versions of what `rp_win` stubs on macOS today** (`startup` and `assoc` bail; the startup
   and background cards are hidden on macOS):
   - file types: the app's Info.plist (`CFBundleDocumentTypes`);
   - start at login: `SMAppService`;
   - "Open containing folder": Finder with the file selected (`NSWorkspace`
     `activateFileViewerSelectingURLs`, or `open -R`), or rustyfiles' Mac app when installed;
   - accent colour and dark mode from the system;
   - spell checking: NSSpellChecker (CLAUDE.md, Spelling);
   - printing: macOS's print system, or the existing Print dialog;
   - window vibrancy in place of Mica;
   - the editor font: `ui-monospace` resolves to SF Mono there, `monospace` to Menlo.
4. **Accessibility**: VoiceOver; GPUI's accessibility support on macOS is to be confirmed first.
5. **Packaging**: an `.app` bundle with an `.icns` icon (`make-icon` would make it); Velopack on an
   `osx` channel (or `osx-arm64` / `osx-x64`, as Windows and Linux are per architecture) plus a DMG;
   signing and notarization. Without them macOS refuses to open the app until the user overrides it
   in System Settings.

### Building without a Mac

The owner has no Mac (December 2026) but can register as an Apple Developer. That is enough to
build, sign and release; only hands-on checking needs a Mac.

- GitHub's macOS runners are real Macs: they build and test on Apple silicon (`macos-15`; Intel is a
  cross-compile there), can start the app and take screenshots (they have a logged-in desktop; the
  Linux start-up check can be repeated there; driving the UI by script is fiddlier because of macOS'
  privacy permissions), pack with vpk (which packs Mac apps only on a Mac), sign, notarize, and check
  the result with `spctl` and `stapler`, as Gatekeeper does.
- The Apple Developer setup needs no Mac either: register (99 USD a year); make a certificate request
  with `openssl`, upload it, download the "Developer ID Application" certificate; convert it to
  `.p12` with `openssl`; create an App Store Connect API key for notarization; store the `.p12`, its
  password and the key as GitHub secrets for the release job.
- What CI cannot check: how it feels (trackpad scrolling and gestures, Retina and other displays,
  Finder integration, VoiceOver by ear), and an update between two releases on a real Mac. The
  sandbox cannot download Actions artifacts (GitHub's artifact storage host is not allowed by its
  network), so CI screenshots are looked at in the Actions run, unless that host is allowed.
- So the first Mac builds would ship unseen: release them as betas, say so in the notes, and rely on
  Mac users' issues. Cheaper hands-on checks than buying a Mac: a Mac-owning tester on the beta
  channel, or a cloud Mac rented by the hour (Scaleway, AWS, MacStadium) for a day of checks.

### Suggested order

1. A CI job that builds rustypad on macOS and starts it, with a screenshot (needs nothing from the
   owner).
2. The Mac conventions and packaging: the system menu bar, files opened from Finder, Info.plist,
   icon, DMG; unsigned in CI.
3. Signing and notarization once the Apple Developer account exists, then a beta release.

### Open questions for the owner

- GPUI port or a native Swift app like rustyfiles'.
- The oldest macOS to support: rustyfiles needs 26; GPUI runs on much older versions.
- Apple Developer registration (needed for signing and notarization).
