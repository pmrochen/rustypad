<p align="center">
  <img src="crates/rp-app/assets/rustypad-banner.png" width="100%" alt="rustypad">
</p>

<p align="center">
  <a href="https://github.com/sponsors/pmrochen"><img alt="Sponsor on GitHub" src="https://img.shields.io/badge/Sponsor-EA4AAA?style=flat-square&logo=githubsponsors&logoColor=white"></a>
  <a href="https://buymeacoffee.com/pmrochen"><img alt="Buy me a coffee" src="https://img.shields.io/badge/Buy_me_a_coffee-FFDD00?style=flat-square&logo=buymeacoffee&logoColor=black"></a>
</p>

# rustypad

A fast, light Notepad replacement for Windows (and Linux), written in Rust — with the modern Notepad look,
syntax highlighting out of the box and the everyday developer features you reach for, and nothing
heavier: no compiler, no terminal, no debugger.

## Features

- **Notepad, modernised**: tabs in the title bar, File / Edit / View menus behind a
  menu button or on a menu bar with a toolbar (Settings › Appearance › Menu bar), the system's window
  menu (Restore, Move, Size…) on the app's icon (a double-click there closes the window), with a
  right-click on the title bar and with Alt+Space, status bar with position, characters, zoom, line
  ending and encoding; light and dark themes following Windows; Mica, Mica Alt, Acrylic or solid
  window material; accent colour.
- **Never lose text**: the open tabs and their unsaved text come back after a restart or a crash
  (as in Notepad), plus **Auto Save** like VS Code (after a delay, on focus change, on window change).
- **Home page**: what opens when there is nothing else to show, as at the first start, and any time with
  View › Home page. It has *Quick setup*, eight settings to choose at the start (the × puts it away, *Settings ›
  Help and tips* brings it back), New file and Open file, and the recent files with their size and when you
  opened them (written as you choose: *Settings › General › Date format* and *Size format*). Show only those created in the last day, week or month, tick some to take them off the
  list, or clear it. It stays among your tabs after a restart, until you close it.
- **Syntax highlighting** for 150+ languages (syntect with bat's grammars), detected from the file
  name or the first line; Language menu and command palette to change it.
- **Developer features**: find and replace, go to line, duplicate / move / delete / join lines, toggle
  comment, sort, case conversion, trim whitespace, format / minify JSON, folding, bracket closing,
  smart indent, indentation detection, show whitespace, line numbers (wrap-aware, current line styled),
  change markers in the gutter, minimap, indent guides, an outline around matching brackets, live preview
  for Markdown, CSV/TSV (commas, semicolons or tabs) and JSON (View › Preview, or the eye button on the tab, crossed out while the
  preview is off). Each tab has its own
  switch; Settings › Editor says whether newly opened documents start with it (off by default).
- **Math expressions**: type `=2+2` and the result shows as you type; press Enter, and the line becomes
  `4` (Esc hides the result, and Enter then leaves the line as it is, as Shift+Enter always does). Select
  an expression such as `sin(PI)^2` or `(12,5+7,5)*3` and its result shows over it, to put in its place
  with a click or Alt+=. Alt+= also evaluates the line without a selection, or several selected lines one
  by one.
  - *What it knows*: `+ - * / ^ %`, `5!`, `50%`, `√`, `²`, `2pi`, `sin`, `sqrt`, `ln`, `log`, `round`,
    `min`, `max`, `sum`, `average` and others, in small or capital letters. Arguments are separated by `,`
    or `;`, and a decimal comma works as well as a point. A number that can be read two ways, such as
    `1,500`, follows your system's decimal separator.
  - *Its rules are Excel's*: `-2^2` is 4, `2^3^2` is 64, `log(100)` is 2. For powers you can choose those of
    most programming languages instead (-4 and 512). Whole numbers are exact up to 38 digits, others are
    rounded to 15.
  - *Settings › Editor › Math expressions* has the switch for lines that start with `=` and the rules for
    powers.
- **Expression evaluator**: press Ctrl+Alt+= in any app, or on the desktop, while rustypad is open or runs
  in the background, and a small window opens to calculate in. What it knows and its rules are those above.
  An expression on the clipboard is in its box already. The result shows as you type: Enter copies it and
  closes the window, the copy button only copies it; Esc, the × and a click elsewhere close the window without copying.
  Settings › Expression evaluator switches it off and changes the shortcut. On Linux it needs an X11
  session: Wayland does not let apps have such a shortcut.
- **Markdown preview**: GitHub-flavoured Markdown with highlighted code blocks, tables and task lists;
  GitHub alerts (`[!NOTE]`, `[!INFO]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]`, `[!CAUTION]`) with
  Obsidian-style custom titles (`> [!tip] My title`); footnotes with back links; YAML or TOML front
  matter shown as a table; pictures next to the file (relative paths, `file:` and `data:` URLs);
  links that open web pages in the browser, other files in a new tab and `#headings` in place. Opens
  `.md`, `.markdown`, `.mdown`, `.mkd`, `.mkdn`, `.mdx`, `.Rmd` and `.qmd` files.
- **Encodings**: UTF-8 (with or without BOM), UTF-16 and UTF-32 LE/BE, and legacy code pages (Windows-125x,
  ISO-8859, Shift_JIS, GBK, Big5, …) detected automatically; CRLF / LF / CR kept per file.
- **Printing** (Ctrl+P) with a live preview: printer, copies, orientation, page ranges, colour,
  paper size, scale or fit to page width, several pages per sheet, margins, two-sided printing,
  header and footer, line numbers, the selection only — or Windows' own print dialog. Print to
  PDF or XPS asks where to save the file.
- **Print the preview**: a Markdown, CSV, TSV or JSON document prints as its text or as its preview
  shows it, with a switch in the Print dialog that starts as the tab's preview is, on or off. Markdown
  comes out formatted, with its tables, alerts, pictures and coloured code; a CSV as a table with its
  head on every page; a JSON as the tree with the nodes you opened.
- **Export to PDF** (File › Export › PDF Document) without opening the Print dialog: a small dialog
  asks for the paper size, orientation, margins, scale, headers and footers and line numbers, and
  remembers them for the next export, apart from the Print dialog's. A Markdown, CSV, TSV or JSON
  document is exported as its preview shows it, even while the tab's preview is off, a JSON with every
  node open; others as text.
- **PDFs that are easy to read on a screen**: in a PDF made from Markdown the links can be clicked, to web
  pages and to headings and footnotes of the document itself, and its headings are the outline (the
  bookmarks beside the pages in a PDF viewer). The text can be searched and copied. rustypad writes the file
  itself, on Windows too, so no PDF printer has to be installed.
- **Long exports in the background**: a long document is written while you type on. A small ring
  in the status bar fills up, and pointing at it shows which page it is at. A click on it cancels the
  export and leaves an older PDF of that name as it was. A window closed meanwhile does not stop the
  export.
- **Export to HTML** (File › Export › HTML Document): any document as one web page that holds
  everything it needs, follows the browser's light or dark theme and runs no scripts.
  - *Markdown* is formatted as in the preview, with its alerts, footnotes, tables, coloured code and the
    pictures from your disk.
  - *Code* keeps its syntax colours, with line numbers when the editor shows them. The numbers are
    neither selected nor copied with the code.
  - *CSV and TSV* become a table whose head stays in sight, *JSON* a tree whose nodes open and close with
    a click.
- **Copy with formatting**: what you copy from Markdown pastes into an email, a word processor or a
  spreadsheet with its headings, tables and links, and CSV pastes as a table. A plain text editor still
  gets the text as you wrote it. Turn on *Copy code with colors* (Settings › Editor) and code pastes with
  its syntax colours too.
- **Export from a script**: `rustypad --export pdf notes.md` makes the same PDF and HTML files without
  opening a window ([Command line](#exporting-from-a-script)).
- **Fully customisable keyboard shortcuts** (Settings › Actions).
- **Screen-reader ready**: every part of the window is exposed to UI Automation. This covers the
  tabs, menus, toolbar, editor, find bar, command palette, status bar, dialogs, the Print dialog and
  Settings. Screen readers such as Narrator and NVDA get each control's name, value and state and
  its keyboard shortcut, and can use the controls.
- **Stays out of the way**: one instance per user (later launches hand their files over), optional
  background mode in the notification area for instant windows, start with Windows.
- **Replaces Notepad if you want**: register for text and code files (per user), or redirect
  `notepad.exe` itself (needs administrator rights; switch it off at any time).
- **Updates itself** from GitHub Releases with Velopack (betas are opt-in).
- **21 languages**: English, Polski, Deutsch, Français, Español, Italiano, Nederlands,
  Português (Brasil), Русский, Українська, Türkçe, Bahasa Indonesia, Tiếng Việt, ไทย, हिन्दी, 日本語,
  한국어, 简体中文, 繁體中文, العربية, עברית — the right-to-left ones mirror the interface.

## Install

**Windows:** download `rustypad-win-x64-Setup.exe` (x64) or `rustypad-win-arm64-Setup.exe` (ARM64)
from the [releases](https://github.com/pmrochen/rustypad/releases), or the portable zip.

From 0.9.0, the Windows installers and programs are signed with a code signing certificate issued
to Paweł Mrocheń (Certum's Open Source Code Signing), so Windows shows that name as the publisher.

From 0.8.0, each release's files are scanned on
[VirusTotal](https://www.virustotal.com) (the reports are linked at the end of its notes) and carry
GitHub's build provenance: `gh attestation verify <file> --repo pmrochen/rustypad` shows that a file
was built by this repository's release workflow.

**Linux** (x86_64 and aarch64; Ubuntu 22.04, Debian 12, Fedora 36 or newer). The files are named
after the architecture, `x86_64` or `aarch64` (up to 0.8.0: `x64` and `arm64`; the .deb and .rpm come
from 0.8.1 on):

- `rustypad-linux-x86_64.AppImage`: make it executable (`chmod +x rustypad-linux-x86_64.AppImage`)
  and start it. It adds itself to the applications menu and updates itself like the Windows version.
  An AppImage of 0.8.1-beta.2 or earlier does not see releases after it (their update files were
  renamed): download the new AppImage once, and it updates itself from then on.
- `rustypad-linux-x86_64.deb` (Debian, Ubuntu, Mint) and `rustypad-linux-x86_64.rpm` (Fedora,
  openSUSE): install it with the system's package manager, e.g.
  `sudo apt install ./rustypad-linux-x86_64.deb` or `sudo dnf install ./rustypad-linux-x86_64.rpm`.
  It does not update itself: install the next release's package over it. Remove it as any other
  package (`sudo apt remove rustypad`, `sudo dnf remove rustypad`).
- `rustypad-linux-x86_64.tar.gz`: the program alone, for those who would rather not use an AppImage
  or a package; it does not update itself.

Spell checking (with the system's Hunspell dictionaries) and printing (CUPS printers and Save to
PDF) came to Linux with 0.8.0; Autocorrect is Windows only.

To remove the AppImage, use Settings › Files and saving › Remove rustypad from this computer: it
deletes the AppImage, its menu entry, Open with, the start at sign-in and downloaded updates, and
keeps your settings and unsaved text. If you deleted the AppImage file yourself, the menu entries
hide themselves; these files are left, and you can delete them:

```text
~/.local/share/applications/rustypad.desktop
~/.config/autostart/rustypad.desktop
~/.local/share/icons/hicolor/256x256/apps/rustypad.png
~/.local/share/icons/hicolor/scalable/apps/rustypad.svg
/var/tmp/velopack/rustypad
```

Your settings, tabs and unsaved text are in `~/.config/rustypad` and `~/.local/share/rustypad`.

## Command line

```text
rustypad [--new-window] [--line N] [--column N] [--encoding LABEL] [FILE[:LINE[:COL]]]...
rustypad --settings
rustypad --export pdf|html [--output FILE|FOLDER] [--force] [--encoding LABEL] FILE...
```

A running rustypad receives the files of a later launch, so `rustypad file.rs:40` from rustyfiles
(or anything else) opens in the existing window at once.

The other way round, Open containing folder shows the file in rustyfiles when it is installed, on
Windows and on Linux (there an AppImage of rustyfiles has to be in the applications menu), else in the
system's file manager.

### Exporting from a script

`--export` makes the same PDF or HTML files as File › Export, without opening a window, and ends:

```bash
rustypad --export pdf notes.md                       # writes notes.pdf beside it
rustypad --export html *.md data.json -o site/       # each file as a page in the folder site
rustypad --export pdf report.md -o out.pdf --force   # replaces an out.pdf that is there
```

- A Markdown, CSV, TSV or JSON document is exported as its preview shows it, anything else as text or
  code. A PDF has the paper size, margins and other options you last chose in the export's dialog, and
  the editor's font.
- An existing file stays unless you add `--force`, and the document itself is never replaced. The
  folder for `--output` is made if it is missing (end its name with a slash then).
- Each file written is printed as a line, problems go to the error output. The exit code is 0 when all
  files were exported, 1 when some were not, 2 when the options are wrong.
- It works while rustypad is open, and on Linux also without a desktop, for example on a server.
- On Windows the program is `%LOCALAPPDATA%\rustypad\current\rustypad.exe`. A batch file waits for it.
  PowerShell does so, and sets `$LASTEXITCODE`, only when the output goes on to another command:

  ```powershell
  $rustypad = "$env:LOCALAPPDATA\rustypad\current\rustypad.exe"
  & $rustypad --export pdf *.md | Out-Host
  if ($LASTEXITCODE) { "Something was not exported" }
  ```

  The printed names are in UTF-8: set `[Console]::OutputEncoding = [Text.Encoding]::UTF8` before you
  read names with other letters than English ones into a variable.

## Building

```bash
cargo build --release -p rp-app
```

On Linux the build needs `libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libvulkan-dev libfontconfig1-dev libfreetype-dev libxcb1-dev`.
See [CLAUDE.md](CLAUDE.md) for the layout of the code and the workflow.

## License

rustypad is licensed under either of

- the Apache License, Version 2.0 ([LICENSE_APACHE](LICENSE_APACHE) or <http://www.apache.org/licenses/LICENSE-2.0>)
- the MIT license ([LICENSE_MIT](LICENSE_MIT) or <http://opensource.org/licenses/MIT>)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in rustypad by
you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or
conditions.

The licenses and notices of everything else
that ships with rustypad are in [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES), which is in every download too.

Built with [GPUI](https://www.gpui.rs) and [gpui-kit](https://gpui-kit.com),
[syntect](https://github.com/trishume/syntect), [Velopack](https://velopack.io),
[windows-rs](https://github.com/microsoft/windows-rs) and [Lucide](https://lucide.dev) icons.
