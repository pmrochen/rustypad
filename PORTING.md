# PORTING.md

Everything about rustypad on systems other than Windows: the Linux port (betas from 0.6.0-beta.1,
released since 0.8.0, December 2026) and the planned macOS port. What is done, how it ships, what is
left to build, and what was never checked on a real machine. CLAUDE.md has the rest; read both before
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
  - File names: the release files a person downloads name the architecture as Linux does,
    `rustypad-linux-x86_64.*` and `rustypad-linux-aarch64.*` (since 0.8.1; up to
    0.8.0 `x64` and `arm64`). Velopack's channels and so its update files follow them since
    0.8.1 (not its betas): channels `linux-x86_64` and `linux-aarch64`, update packages
    `rustypad-<version>-linux-x86_64-full.nupkg` (and `-delta`), feeds `releases.linux-x86_64.json`
    and `assets.linux-x86_64.json`. Up to 0.8.1-beta.2 they were `linux-x64` and `linux-arm64`.
  - **Updates from the old channels stop there.** An AppImage follows the channel it was packed
    with, so copies of 0.6.0-beta.1 to 0.8.1-beta.2 keep asking for `releases.linux-x64.json` /
    `releases.linux-arm64.json`, which later releases do not publish: Velopack merges the feeds of
    every release, finds nothing newer than 0.8.1-beta.2 and says the copy is up to date. Their
    owners download the new AppImage once; it updates itself from then on. The owner accepted this
    (December 2026). Keeping them updating would take a bridge: for a while, each release also packed
    and uploaded under the old channels (same binary), and the app moving itself to the new channel
    with Velopack's `UpdateOptions::ExplicitChannel` when its own channel is an old one (not done).
  - `vpk pack -r linux-<x64|arm64> -c linux-<x86_64|aarch64>` (`-r` is .NET's runtime identifier,
    which has only the `x64`/`arm64` names) makes the AppImage with the update package and feed,
    with deltas from the previous release of the channel (`vpk download`; none for the first release
    of the new channels). vpk needs .NET 8 (`actions/setup-dotnet`) and `mksquashfs` (package
    `squashfs-tools`). vpk names the AppImage after the channel (`rustypad-linux-x86_64.AppImage`),
    which is the release name, so it is uploaded and attested as it is (up to 0.8.1-beta.2
    `linux-publish` renamed `rustypad-linux-x64.AppImage` in the release).
  - `rustypad-linux-<x86_64|aarch64>.tar.gz`: the binary, `rustypad.png`, `rustypad.svg`, the
    licenses and THIRD_PARTY_NOTICES.
  - `.deb` and `.rpm` (since 0.8.1), made by nfpm from `packaging/nfpm.yaml` through
    `scripts/linux_packages.sh` (which downloads nfpm, its version and checksums pinned there): `/usr/bin/rustypad`,
    the menu entry in `/usr/share/applications` (printed by rp-app's `desktop_entry` example: the
    same text and translations as the AppImage's own entry, without the MIME types), the icons in
    `/usr/share/icons/hicolor`, and the licenses with THIRD_PARTY_NOTICES (in `/usr/share/doc/rustypad`, the .rpm's in
    `/usr/share/licenses/rustypad`). The .deb depends on Debian's and Ubuntu's package
    names (glibc 2.35, fontconfig, xcb, xkbcommon, Vulkan, Wayland) and recommends a Vulkan driver
    and `cups-client`; the .rpm requires the libraries themselves (`libvulkan.so.1()(64bit)` …), so
    one file suits Fedora, openSUSE and the others. No install scripts: the distributions' triggers
    refresh the menu and icon caches. Checked in the sandbox (Ubuntu 24.04, December 2026): `apt
    install ./rustypad_….deb` pulled in the dependencies, the app started from `/usr/bin` and wrote
    no entry or icons of its own, Settings' "Open with" switch wrote the user's entry with the MIME
    types and removed it when switched off, and `apt remove` took the files away. The .rpm was read
    with `rpm -qip` / `--requires` / `-qlp`, not installed (no Fedora here).
  - Job `linux-publish` runs after the Windows job `release`, which makes the GitHub release, and merges both
    channels into it (`vpk upload github --merge`, `--pre` for a beta) and uploads the tarballs and
    packages; it fails if any of the eight Linux files or the two update feeds is missing.
- **A copy from a .deb or .rpm** (`rp_win::desktop::from_package`: the binary under `/usr`, not an
  AppImage) has the package's menu entry and icons. It writes no entry or icons of its own at start;
  Settings' "Open with" writes the user's entry (`~/.local/share/applications/rustypad.desktop`, the
  same name, so it stands in for the package's) with the MIME types, and switching it off removes
  that entry rather than writing one without them. "Remove rustypad from this computer" is not
  shown: the package manager removes it.
- **Updates**: only the AppImage updates itself (Velopack finds it through `$APPIMAGE`). Every other
  copy (.deb, .rpm, tar.gz, a build from source) gets `State::NotInstalled`, and About says "Only the
  AppImage updates itself: get updates for this copy from GitHub." with a Releases page button.
- **CI** (`.github/workflows/ci.yml`, job `linux`): x64 and ARM64 on Ubuntu 22.04: tests, a release
  build, and `scripts/smoke_linux.sh`. That script starts the binary under Xvfb with a file, waits up
  to 30 s for its window, takes a screenshot (in the job's artifact) and fails if the app ends at
  start-up or shows no window. It needs `xvfb xdotool imagemagick mesa-vulkan-drivers` (software
  Vulkan, as runners have no GPU). Since the packages came, the job also makes the .deb and .rpm,
  checks the menu entry with `desktop-file-validate`, installs the .deb with apt (so its dependencies
  must resolve on Ubuntu 22.04) and runs the start-up check on the installed `/usr/bin/rustypad`.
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
- The window's own menu (`Workspace::show_window_menu`: a press on the app's icon, and Alt+Space) is
  the window manager's, asked for with GPUI's `Window::show_window_menu`: `_GTK_SHOW_WINDOW_MENU` on
  X11, `xdg_toplevel.show_window_menu` on Wayland, where the place is counted from the window without
  its shadow. Desktops that use Alt+Space themselves (XFCE and GNOME for this same menu, KDE often for
  KRunner) never pass it on; elsewhere rustypad gets it. Checked on x86_64 (December 2026): XFCE's
  window manager (X11), which has the key itself (rustypad's own command was tried there with other
  keys and from the command palette), and KWin 5.27 (Wayland), both with the menu bar on and off.
  labwc 0.7.1 shows no menu for the request, neither for the right click on the title bar that GPUI's
  title bar has. Not checked on GNOME.
  A double-click on the icon closes the window. Once its menu is open the window manager takes every
  press, so the icon's menu waits 250 ms for the second one (`workspace::ICON_MENU_DELAY`). The title
  bar's close button goes through `Workspace::close_window` as well (`TitleBar::on_close_window`): up
  to 0.8.1 it removed the window without asking about unsaved text. The tabs' right-click menu keeps the
  press from the title bar, which put the window manager's menu over it. Checked with the same two.
- The X11 icon is `assets/rustypad.png` (`WindowOptions::icon`). Wayland takes it from the .desktop
  file of app id `rustypad` (phase 2), so a copy that writes no entry (a debug build without
  `RUSTYPAD_DESKTOP_ENTRY=1`) shows a generic icon there.
- The editor font is the first installed of the universal list (CLAUDE.md, Defaults); `monospace`
  resolves through `fc-match`.
- The accent colour and reduced motion come from the settings portal (`rp_win::system::watch_desktop`,
  ashpd on a thread of its own). XFCE has no Settings portal, so it stays light with the default
  accent.
- Hidden on Linux until ported: Autocorrect (see "Spell checking", below), window and menu
  materials (Mica, Mica Alt, Acrylic; Linux has no common equivalent), and the Notepad redirect
  (Windows only). Print and spelling were hidden too until they were ported (see "Printing" and
  "Spell checking"); Print and Export › PDF Document are hidden on macOS (`keymap::NOT_ON_MACOS`,
  `rp_win::print::AVAILABLE`), and so is Show window menu, as windows have no such menu there.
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
- **Open containing folder**: in rustyfiles when it is installed, as on Windows (`rustyfiles --select
  <file>`, which hands the file to a running rustyfiles: a new tab), whatever the default file manager
  is. It is looked for on the PATH (its .deb and .rpm put it in /usr/bin), then in the applications
  menu's entries, the only thing that names an AppImage (AppImageLauncher and Gear Lever write one;
  rustyfiles does itself when it is made the default file manager): an AppImage without an entry is
  not found. Without rustyfiles, or when it ends with an error within 10 s:
  `org.freedesktop.FileManager1.ShowItems` (the file selected; checked with Nemo), else the portal's
  OpenDirectory, else `xdg-open` on the folder (the chain was checked on a bus without the first two).
  Checked with rustyfiles 1.3.3 (sandbox, x86_64, X11 with Openbox; December 2026): from the .deb and
  from an AppImage with a menu entry, not running and (.deb) running, a path with spaces and "ż", rustyfiles
  staying open after rustypad quits, and the way back to the file manager. Not checked: Wayland, where
  rustyfiles 1.3.3 takes no activation token, so its running window may stay behind; the .rpm; aarch64.
- **Keep running in the background**: a StatusNotifierItem through ksni (a Linux-only dependency,
  accepted by the owner; its blocking API, on zbus' own runtime) on its own thread; its picture is the app's PNG
  as pixmaps. It waits for a watcher that is not there yet (`assume_sni_available`), so a panel
  starting after rustypad at sign-in still gets the icon (checked). Requests are coalesced: a window
  opening hides and shows the icon at once without restarting its service. Plain GNOME has no tray
  without the AppIndicator extension; the process stays all the same and a second launch opens a
  window. `rp_win::tray::notify` is a no-op off Windows (nothing calls it yet).

### After the first beta (December 2026)

- **HTML beside the text of a copy** (`rp_win::clipboard`). GPUI's clipboard offers only text, so HTML is offered beside it,
  by a thread that answers pastes until something else is copied (GPUI reads the clipboard on the UI
  thread, which must not wait for itself).
  - *X11*: a window of its own owns `CLIPBOARD`. No `INCR`: content over the server's largest request is
    refused.
  - *Wayland with a clipboard manager's protocol* (`ext-data-control-v1`, else `zwlr-data-control-v1`:
    KDE, Sway, Hyprland, COSMIC): on a connection of its own.
  - *GNOME* has neither: `wl_data_device` on GPUI's connection, as a guest like `activation.rs`. Setting
    the selection needs the serial of a recent event, which GPUI does not tell; the answer to a
    `wl_display.sync` carries the compositor's current one, and mutter only asks that it is not older
    than the last. A guest's queue must never be dropped: an event for an object whose queue is gone
    breaks the connection and ends the app (seen), so guests are kept and used again.
  - As with every copy on Linux, the content goes when rustypad ends, unless the desktop keeps it. On X11
    it is given to the clipboard manager first (`hand_over`, `SAVE_TARGETS`; managers ask for all forms at
    once, with `MULTIPLE`): checked with Xfce's `xfsettingsd`, which has the HTML and the text after
    rustypad has ended. It does not get GPUI's own copies (plain text): GPUI does not answer `MULTIPLE`.
  - Checked in the sandbox (x86_64): Xvfb with `xclip`, Sway 1.9 and mutter 46 (both headless) with
    `wl-paste`: the HTML and the text, HTML over HTML, an ordinary copy before and after it, pasting it
    in rustypad, copying in another program. Not checked: real desktops, KDE, `ext-data-control`, ARM64.
    Keys for mutter: `org.gnome.Mutter.RemoteDesktop`'s `NotifyKeyboardKeysym`; for Sway `wtype`, whose
    first key of a run is lost.
- **Raising the window on Wayland** (`rp_win::activation`). A compositor lets an app take the
  focus only with an XDG activation token from what the user clicked. A second launch reads
  `XDG_ACTIVATION_TOKEN` before GPUI starts and hands it to the running instance with its command
  line (`cli::Args::activation_token`, optional both ways, so copies of different versions still
  understand each other); the tray takes the token the panel sends with a click
  (ksni waits up to 20 ms for it, as KDE's comes after the click; kept for the app by
  `tray::take_activation_token`). The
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
- **An AppImage deleted by hand** (December 2026). Nothing of rustypad runs afterwards to clean up,
  and there is no package manager to do it. What is left, and what becomes of it:
  - the menu entry (`~/.local/share/applications/rustypad.desktop`, with Open with's MIME types):
    hidden by its `TryExec`, which names the AppImage; GIO (GNOME's menus and Open with) and KDE's
    KService skip an entry whose `TryExec` program is missing. The small file stays.
  - the sign-in entry (`$XDG_CONFIG_HOME/autostart/rustypad.desktop`): has a `TryExec` too since 0.8.0
    (written again at every start, so older entries get it then). Before, the desktop tried to start
    the missing file at every sign-in. Checked with systemd's
    `systemd-xdg-autostart-generator` (used by GNOME and KDE on systemd systems): with the file
    present it makes `app-rustypad@autostart.service`; without it, "not generating unit, could not
    find TryExec= binary". The Desktop Application Autostart Specification asks every
    implementation to do the same.
  - the icons (`~/.local/share/icons/hicolor/256x256/apps/rustypad.png`,
    `…/scalable/apps/rustypad.svg`): unused, tens of KB.
  - Velopack's downloads and the updater's copy (`/var/tmp/velopack/rustypad`, about 23 MB a
    package): systemd-tmpfiles' default deletes what is unused in `/var/tmp` for 30 days (Debian,
    Ubuntu, Fedora, Arch). Its log (`$TMPDIR/velopack_rustypad.log`) goes at the next reboot.
  - thumbnails of the AppImage file that Velopack's `AppRun` copies to `~/.cache/thumbnails`.
  - the settings, the session and the unsaved text (`~/.config/rustypad`,
    `~/.local/share/rustypad`), kept on purpose as by Settings' removal and Windows' uninstaller.
  Downloading rustypad again writes the menu entry and the icons for the new copy. The README's
  Install section lists the files for removing them by hand. Not done, on purpose: a watcher (a
  systemd path unit, say) that cleans up after a deletion would be one more thing installed and
  left behind, and not every system has systemd; a menu entry that cleans up when clicked would have
  to stay visible after the deletion. Those who manage AppImages with AppImageLauncher or Gear Lever
  get removal from them.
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
- **Suggestions** are not given with the check, here or on Windows (December 2026): spellbook takes
  10–450 ms for one word. The right-click menu asks for the one word it opens on
  (`spell::suggest`, off the UI thread) and opens when they come (`ctx_menu::open_editor_menu`):
  for the flagged words of README, CLAUDE.md and PORTING.md (95 KB, en-US, release build) 20 ms
  typically, 46 ms for 9 words in 10, 76 ms at most; French and Polish words can take up to about
  0.45 s. Suggestions are kept per dictionary (up to 4,096 words), so a menu opened again on a word
  opens at once. Until December 2026 the document asked for the 100 words nearest the cursor after
  every check, in the background (2.2 s at first); that is gone. Words over 32 characters get none.
- **No dictionary installed**: Settings shows the cards with a note on installing one ("Uses the
  Hunspell dictionaries installed on the system, and none is…"), as Windows shows "not available";
  the right-click menu has no Spell checking switch then.
- **Autocorrect is hidden on Linux** (owner's decision, December 2026; `rp_win::spell::AUTOCORRECT`).
  Windows' Autocorrect is the system's own corrections (ISpellChecker's `ComprehensiveCheck`, as in
  Notepad: the user's `default.acl`, the dictionary's built-in fixes and the corrections Windows is
  sure of). Linux has no such list and Hunspell has none (its `REP` table feeds
  suggestions, not corrections), so Autocorrect would need a list of rustypad's own, which goes
  against "no dictionary of our own". Postponed until after 1.0.0, with a small list as the suggestion:
  CLAUDE.md, "Postponed until after 1.0.0". The Spelling submenu (the right-click menu, and the status
  bar's spelling part) then has Spell checking and the dictionary's language. A setting `auto_correct = true` brought from Windows does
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
  1 ms. Texts over 512 KB
  (`rp_core::spell::MAX_BYTES`, the same on Windows) are not checked: a 1 MB file opened and typed
  in normally with no underlines. A check of 1 MB would take about 60 ms in English, so the limit
  could be raised on Linux if wanted.
- **Checked in the sandbox** (Xvfb, X11, December 2026): underlines in plain text, in a Rust file's
  comments and strings only (not identifiers; strings are left out since, comments only), `GPUI`, `it’s` and `well-known` not flagged;
  suggestions in the right-click menu and replacing with one; Add to dictionary (the word written to
  `~/.config/enchant/en_US.dic`, the underline gone; a word appended to that file by hand while
  running was accepted after the next edit); Ignore (gone for the run, back after a restart, as on
  Windows); switching dictionaries in Settings; Polish (ISO 8859-2 dictionary) and Russian, with
  their suggestions; a recovered unsaved file underlined after a restart; the list of dictionaries
  (de-DE, en-GB, en-US, fr-FR, pl-PL, ru-RU from Ubuntu's packages, the aliases folded); no
  Autocorrect in Settings (searching "autocorrect" finds nothing) or in the right-click menu; with
  no dictionary installed, the note in Settings and no switch in the menu. Since suggestions are
  asked for as the menu opens (December 2026): a misspelled word's suggestions in the menu, one
  typed a second earlier too, and replacing with one.

### Printing (December 2026)

File › Print… (Ctrl+P) on Linux is the same Print dialog as on Windows (`print_dialog.rs`, Firefox's
layout): the owner chose it over GTK's dialog. Its destinations are the CUPS printers, the default
one first, and "Save to PDF" (as Firefox's on Linux), which works without CUPS. File › Export › PDF
Document writes the same PDF from a small dialog of its own, always of the preview when the document
has one. Windows' export uses the same writer since December 2026 (CLAUDE.md, "PDF files"); only where the
fonts come from differs. "Print using the system dialog…" stays Windows only.

- **The pages as a PDF** (`rp_win::print::pdf`, with `pdf-writer` and `subsetter`, both new, approved
  by the owner). One PDF page per sheet, of the paper's size as it lies (a landscape sheet is a
  landscape page). The text is in the editor's font, found through fontconfig at the editor's weight
  (`print/fonts.rs`; the library GPUI already links), embedded as a subset (TrueType outlines as
  CIDFontType2, CFF as a bare CIDFontType0C). A character the font lacks comes from the first font
  in fontconfig's fallback order that has it (`FcFontSort` with the character), so CJK, Arabic and
  Hebrew print when such a font is installed. Each run is put in visual order with `unicode-bidi`
  (the paragraph's direction from its first strong character, as the preview) and shaped with
  `rustybuzz` (Arabic joining, ligatures, marks), and glyphs keep the font's own advances, as the
  preview draws them. A ToUnicode map makes the text selectable and searchable; the document's name
  is the PDF's title (shown by viewers, `DisplayDocTitle`); line numbers, header and footer are grey
  (`0.376`, Windows' `#606060`) in colour, black otherwise. A font that has no bold of its own (a
  static Regular found for weight 700, a fallback font without a Bold) gets a stroke when the
  editor's weight is 600 or more.
- **A printed preview** (December 2026; CLAUDE.md, "Print the preview") brings to the PDF several fonts
  (each asked of fontconfig by family, weight and slant; a font without an italic is slanted), colours,
  areas, lines and pictures (stored once each, grey when printing in black and white). When the layout
  measured another font than the one drawn (a variable font's bold, which GPUI measures as Regular; another
  fallback), the run is stretched to its place, so that it stays clear of the next one.
- **Links and the outline** (December 2026; `print/nav.rs`) are in every PDF of a Markdown preview, also in
  the one that goes to CUPS, where nothing shows of them.
- **Emoji** come from fontconfig's `emoji` family when it is a font of pictures (Noto Color Emoji with
  CBDT, Debian's and Ubuntu's): each is drawn as a picture, as a PDF cannot embed such a font. Skin tones
  and flags are right, also in plain text. A COLRv1 emoji font (Fedora's) is not read: its emoji come from
  another font that has them, or may be missing (not tried).
- **Variable fonts** (December 2026). Many Linux systems' monospace fonts are variable: Ubuntu Mono
  and Ubuntu Sans Mono on Ubuntu 24.04 (`fonts-ubuntu`; Ubuntu Mono is in the default font list),
  Cascadia Mono (`fonts-cascadia-code`, also in the list), Fedora's Noto Sans CJK
  (`google-noto-sans-cjk-vf-fonts`, `NotoSansCJK-VF.ttc`, CFF2 outlines, whose default instance is
  Thin; Zed issue 64123). Such a font is printed at the editor's weight, as CSS does: its `wght`
  axis is set to the weight, within the axis' range (300 in a font from 400 to 700 prints at 400),
  for shaping (`rustybuzz::Face::set_variations`), for the glyphs' widths (ttf-parser, which applies
  HVAR) and for the embedded font, an instance made by `subsetter::subset_with_variations` with its
  `variable-fonts` feature. A CFF2 font becomes TrueType outlines on the way (PDF has no variable
  fonts, and `subsetter` cannot write CFF2), embedded as CIDFontType2. At the axis' default the font
  is embedded as before, hinting and all. An instance is named after its weight
  (`CascadiaMono-wght700`), and its weight is part of the subset's tag. fontconfig's named instance
  (the upper 16 bits of `FC_INDEX`) is not needed and still dropped: the weight is set directly,
  which also covers weights without an instance (550).
  - *Before*: the default instance was printed at every weight, Bold with a stroke (Cascadia Mono's
    10 % too heavy, Ubuntu Mono's 8 % too light, letters not of the Bold design), Light as Regular;
    and a CFF2 font could not be printed at all, at any weight ("Couldn't print: couldn't embed a
    font: unsupported feature in font"), also when it was only the fallback for some characters, so
    Chinese and Japanese text could likely not be printed on a stock Fedora.
  - *Checked* (sandbox, Ubuntu 24.04): Cascadia Mono and Ubuntu Mono at 700 against a static Bold
    made from each with fontTools' instancer: the same ink (14.75 % against 14.76 %, 14.07 % against
    14.08 %), 92 and 0 pixels of 297,600 different at 300 dpi, against about 15,000 before; Cascadia
    Mono at 300 prints light (7.7 % ink against 11.5 % at 400); at 400 the PDF is the same as before.
    Source Code Pro's variable font (`SourceCodeVF-Upright.otf`, CFF2) and Noto Sans CJK JP's
    (`NotoSansCJKjp-VF.otf`, CFF2) print at 400 and 700, the text extractable, `qpdf --check` clean. A
    1 MB text takes as long as before (0.42–0.63 s in this sandbox, either way). Unit tests print the
    fonts `print/fixtures/make_test_fonts.py` makes (`test-variable.ttf`, `test-variable-cff2.otf`, a
    bar whose width is the weight's, made with fontTools, nobody else's font) and read the bar's width
    back from the embedded font at weights 100 to 1000; a static Regular at 700 still gets its stroke.
  - *Cost*: `subsetter`'s `variable-fonts` feature brings `write-fonts` 0.48 (new), `read-fonts` 0.39
    and `skrifa` 0.42 (a third version of each beside the ones GPUI uses; `kurbo` and `polycool` were
    in the build). The release binary (thin LTO, stripped) grows from 49.24 MB to 50.27 MB (+1.03 MB,
    2.1 %); about 30 s more compile work in release (`write-fonts` 15 s, `read-fonts` 9 s, `skrifa`
    6 s). Nothing at start-up: the code runs only when printing.
- **Known issue: the screen shows variable fonts at their default weight** (GPUI's Linux text
  system, not printing). With Font weight set to 700 in Settings, the editor and the print preview
  draw Cascadia Mono and Ubuntu Mono at Regular (a font with a Bold file of its own, DejaVu Sans
  Mono, is drawn bold; checked in the sandbox, December 2026), so the paper (now the real Bold) is
  bolder than the preview. `gpui_renderer_wgpu` 0.3.0 (`cosmic_text_system.rs`, `load_family` and
  the fallback lookup) loads every face with `get_font(id, cosmic_text::Weight::NORMAL)`, and fontdb
  lists a variable file as one face of weight 400; cosmic-text would set the `wght` axis to the weight
  it is given. Upstream: gpui issue 122 (Zed issue 64123 was closed as its duplicate), fixed by gpui
  PR 359 ("gpui_renderer_wgpu: Apply requested weight to variable and fallback fonts", merged 12
  December 2026: the font is loaded at the requested weight, clamped to its `wght` axis; fallback
  fonts too). Not in a release yet: crates.io has only `gpui_renderer_wgpu` 0.3.0 (December 2026).
  Updating to the gpui release that has it fixes the screen; check then that the preview and the
  paper agree (and that a proportional variable font wraps the same: the print layout measures with
  GPUI's widths, which would be the Regular's until then). On Windows and macOS, gpui 419 and 420
  track the same for DirectWrite and CoreText (named instances only).
- **CUPS without libcups** (`rp_win::print::cups`). Printers from `lpstat -e`, the default from
  `lpstat -d`; papers, two-sided printing and colour models from `lpoptions -p NAME -l`, which has the
  user's own defaults (`~/.cups/lpoptions`). The PPD, which CUPS serves at `/printers/NAME.ppd` (the
  file itself is root's only), adds each paper's size, printable area and name, and `ColorDevice`;
  it is read over HTTP from `CUPS_SERVER`, client.conf's ServerName or the local socket. Without it
  (a remote server that wants TLS, say), papers of known names get their sizes from a table and
  "Minimum" margins the defaults. Papers keep Windows' `DMPAPER_*` numbers (the settings' `paper`),
  others a number made from the name (`0x8000` up), the same at every start. The job goes through
  `lp -d NAME -t TITLE -n COPIES -o collate=true -o media=… -o sides=… -o print-color-mode=…` (and
  the PPD's own `ColorModel` choice when it has one) with a temporary PDF (mode 0600, removed after
  `lp`). Every tool runs in the C locale, off the UI thread, with a 15 s limit.
- **Margins**: "Minimum" is the PPD's printable area of the paper (`ImageableArea`), and 0 for Save to
  PDF. A landscape sheet is a landscape PDF page, which CUPS' pdftopdf turns onto the paper the way
  the PPD's `*LandscapeOrientation` says (libppd turns it into `landscape-orientation-requested-preferred`
  for libcupsfilters): counter-clockwise for `Plus90`, the page's top on the paper's left edge;
  clockwise for `Minus90` and for a PPD without the keyword (libppd's default, as in the PPDs CUPS
  makes for driverless printers). So the landscape margins are the paper's turned that way
  (`cups::landscape_margins`); only without a PPD does each side keep clear of both edges it could
  land on. Checked: the HP, generic PostScript and cups-pdf PPDs (`Plus90`), the same PPDs changed
  to `Minus90`, and the driverless queue each turned the page as their keyword says; with a PPD of a
  lopsided printable area on A4 (10 pt at the sides, 52 at the top, 60 at the bottom), `Plus90` and
  `Minus90`, a landscape page full of text printed with "Minimum" margins stayed inside it on the
  paper (measured on the output with `pdftotext -bbox`), where the other turn would have put text
  10 pt from the 60 pt edge.
- **Checked in the sandbox** (see "Testing in the cloud sandbox" for the set-up): four queues, a
  cups-pdf printer, an HP Color LaserJet CM3530 PPD and the generic PostScript PPD writing to files,
  and a driverless IPP Everywhere printer (`ippeveprinter`, queue made with `-m everywhere`). The app
  was driven under Xvfb: the printers listed with the default first, each printer's own papers (the
  IPP printer's five, the HP's with the borderless variants left out), a monochrome printer forcing
  "Black and white", "Minimum" margins from the PPD, a job on each queue, Save to PDF through the
  desktop's save dialog (xdg-desktop-portal-gtk), the error when a printer is deleted between
  choosing it and printing ("Couldn't print: lp: Error - The printer or class does not exist.", no
  crash), and only "Save to PDF" with cupsd stopped or `lpstat` missing. CUPS' log showed the options
  arriving (`media=A5`, `sides=two-sided-short-edge` turned into `Duplex=DuplexTumble`,
  `print-color-mode=monochrome` with `ColorModel=Gray`, two copies collated: 24 pages for 12 sheets).
  The PDFs were checked with `qpdf --check` (no errors), `pdfinfo` (page sizes A4, Letter, A5 and
  landscape, page count, title), `pdffonts` (embedded subsets with ToUnicode), `pdftotext` (Polish,
  Russian, Greek, Japanese, Chinese, Korean, Arabic and Hebrew text extracted; tabs; wrapped long
  lines) and renders: pages per sheet (6), page ranges ("2-3,5" gives those pages with their own page
  numbers), Fit to page width against Scale 150 %, an empty document (one page with header and
  footer). The preview and the PDF were compared side by side at 200 %: the same lines, wraps and
  right-to-left order. Also checked: a remote CUPS server (a second cupsd listening only on TCP,
  `CUPS_SERVER=127.0.0.1:6631`: its printers, its PPD over TCP, a job with its options); a network
  printer found over DNS-SD with no queue (the driverless printer with its queue deleted, listed by
  `lpstat -e`): `lpoptions` makes CUPS create a temporary queue, so its papers and margins come as for
  any other, and the job arrived. Through a remote server CUPS refuses to make such a queue ("Only local
  users can create a local printer"; plain `lp` fails the same way), and the error is shown. Save to PDF
  with the save dialogs of KDE's portal (X11) and of GNOME's (GNOME Shell 46, headless, Wayland).
  Unit tests: the CUPS parsers on real `lpstat`, `lpoptions` and PPD output
  (`print/fixtures`) and the PDF writer (pages, fonts, ToUnicode, fallbacks, right-to-left order).
- **Timings** (sandbox, `--profile fast`): a 1 MB text (240 pages): the dialog opens in about 0.2 s;
  Print places the sheets in 28 ms and makes the PDF (611 KB) in 0.4 s, both in the background; typing
  in the editor right after Print went on without a pause. Export to PDF of 4.7 MB of text (1,035 pages)
  takes about 2 s, of 23.6 MB (3,449 pages) about 13 s, with the pages counted in the status bar's ring
  (CLAUDE.md, `tasks.rs`); cancelled from there it stops within 0.2 s, and nothing is written. A page of mixed scripts takes
  about 25 ms.
- **What differs from Windows**: copies are CUPS' (`-n`, collated); Save to PDF writes one copy;
  Hebrew next to DejaVu Sans Mono comes out in FreeMono (fontconfig's monospace fallback), where
  GPUI's own fallback list (the preview, the editor) picks a sans font.
- **Possible later**: the desktop's own print dialog through the XDG print portal
  (`org.freedesktop.portal.Print`, which takes a PDF), as a link like Windows' "Print using the
  system dialog…"; Flatpak would need it, as `lp` is not reachable from its sandbox.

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

Printing: `apt-get install cups cups-client cups-bsd printer-driver-cups-pdf cups-ipp-utils
poppler-utils qpdf fonts-noto-cjk fonts-noto-core`, then `cupsd`, and queues with `lpadmin -p NAME -E
-v URI -m PPD` (`lpinfo -m` lists the PPDs): `cups-pdf:/` with `lsb/usr/cups-pdf/CUPS-PDF_opt.ppd`
(PDFs in `~/PDF`), and `file:///tmp/cups-out/NAME.out` with another PPD, which needs `FileDevice Yes`
in `/etc/cups/cups-files.conf` and an existing, writable file (cupsd cannot reach the session's
scratch folder). `ippeveprinter` needs Avahi (`dbus-daemon --system`, `avahi-daemon -D`) and an IPv6
listener, which this kernel lacks: an `LD_PRELOAD` shim that answers `socket(AF_INET6)` with an unused
Unix socket (and `bind`/`listen`/`setsockopt` on it with success) lets it start;
`ippeveprinter -2 -k -p 8631 -d DIR -f application/pdf,image/pwg-raster -n localhost NAME`, then
`lpadmin -p NAME -E -v ipp://localhost:8631/ipp/print -m everywhere`. `cupsctl --debug-logging` puts
each job's options in `/var/log/cups/error_log`. The save prompt needs xdg-desktop-portal with its GTK
backend on the session bus (`portals.conf` with `default=gtk`; `kde` with xdg-desktop-portal-kde
works under Xvfb too). GNOME's backend serves file dialogs only with GNOME Shell running: `gnome-shell
--headless --wayland --unsafe-mode --virtual-monitor 1600x1000` needs `xwayland`, and
`/run/systemd/seats` moved away while it runs (without it the shell uses a dummy login manager instead
of asking logind, which the sandbox has not). With `--unsafe-mode`, `org.gnome.Shell.Eval` drives it:
`Main.overview.hide()`, input through a Clutter virtual device
(`get_default_seat().create_virtual_device`, `notify_keyval`, `notify_absolute_motion`,
`notify_button`), and screenshots through `org.gnome.Shell.Screenshot.Screenshot`. A second cupsd for
a "remote" server: its own `cupsd.conf` (`Listen 127.0.0.1:6631`) and `cups-files.conf` (its own
ServerRoot, spool, cache, state and log folders), started with `cupsd -c … -s …`; do not copy
`/etc/cups`' `printers.conf*`, or it serves the local queues too.

### Saving files (January 2027)

`rp_win::files::save` puts a new file in the place of the old one (`rename`, after `fsync`), so that a full
disk or a crash leaves the old one whole. The new file gets the old one's owner, group and permissions. Where
that is not possible the old file is written in place, with room for it reserved first: a file with hard links,
with another owner, or with extended attributes other than SELinux's label. Symbolic links are followed. On
macOS every file is written in place so far.

### Yet to be built

- **The expression evaluator on Wayland** (`rp_win::hotkey`, December 2026). A shortcut that works in every app
  is a key grab on X11. A Wayland compositor lets no app have one, so there the page in Settings and the
  shortcut are hidden (`hotkey::available`: `WAYLAND_DISPLAY` or `XDG_SESSION_TYPE`). The way there is the XDG
  portal GlobalShortcuts (ashpd has it; GNOME 48, KDE and Hyprland offer it): the desktop asks the user in a
  window of its own and may choose other keys, so Settings would have to show the desktop's. The window
  could not choose its place either. On macOS it is hidden too (`RegisterEventHotKey` would do it).
- **Dates in the region's way of writing** on the Home page (when a recent file was opened, December 2026):
  on Linux in the locale's date format (LC_TIME), with 12 or 24 hours as the locale has them and without seconds
  (`rp_win::system`, `TimeFormat`); in the locale "C", and on macOS so far, as 2026-12-31 14:16.
- **Autocorrect on Linux**: postponed until after 1.0.0 (the owner's decision, December 2026). Hidden
  until then, as Linux has no system list of corrections (see "Spell checking"). The suggestion, a
  small list of unmistakable typos and the user's own entries, is in CLAUDE.md, "Postponed until
  after 1.0.0". If a desktop has a shared list by then, use that instead.
- Printing through the desktop's own print dialog (the XDG print portal, `org.freedesktop.portal.Print`),
  as a link like Windows' "Print using the system dialog…": possible later, not planned (see "Printing").
- AppStream metainfo (`metainfo.xml`) for GNOME Software and KDE Discover; it matters once distro or
  Flatpak packages exist.
- Other formats: .deb, .rpm, Flatpak/Flathub, AUR (later).
- Desktop notifications (`org.freedesktop.Notifications`) once something calls `tray::notify`
  (nothing does, on Windows either; left for later by the owner in December 2026).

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
  the token after the click, for which ksni 0.4 waits up to 20 ms), GNOME with the AppIndicator extension, the file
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
- Printing on real printers (checked with virtual ones only, "Printing"): paper actually coming out,
  two-sided printing, colour against black and white, the printable area of drivers that report it
  wrong, a remote CUPS server that requires TLS (the PPD is then not read: papers from the table,
  default margins), and CUPS 3 (not packaged for Ubuntu 24.04; it has no PPDs, so the same fallback
  applies, and its `lpoptions` was never seen). PAPPL printer applications are driverless IPP
  printers to CUPS 2, as the sandbox's `ippeveprinter`.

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
     in-window menu bar and the title bar's menu button (shown while the menu bar is off);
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
   - HTML on the clipboard: `NSPasteboard` with `public.html` beside the text (until then a copy is
     text only there, without the setting: `rp_win::clipboard::AVAILABLE`);
   - printing: the Linux path may serve as it is (macOS has CUPS and its `lp` tools), with the
     fonts found through Core Text instead of fontconfig; or macOS's own print system;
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
