<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="crates/rp-app/assets/rustypad-wordmark.svg">
    <img src="crates/rp-app/assets/rustypad-wordmark-on-light.svg" height="96" alt="rustypad">
  </picture>
</p>

# rustypad

A fast, light Notepad replacement for Windows (and Linux), written in Rust — with the modern Notepad look,
syntax highlighting out of the box and the everyday developer features you reach for, and nothing
heavier: no compiler, no terminal, no debugger. It is the companion of
[rustyfiles](https://rustyfiles.com) and looks and works like it.

## Features

- **Notepad, modernised**: tabs in the title bar, File / Edit / View menu, status bar with
  position, characters, zoom, line ending and encoding; light and dark themes following Windows;
  Mica, Mica Alt, Acrylic or solid window material; accent colour.
- **Never lose text**: the open tabs and their unsaved text come back after a restart or a crash
  (as in Notepad), plus **Auto Save** like VS Code (after a delay, on focus change, on window change).
- **Syntax highlighting** for 150+ languages (syntect with bat's grammars), detected from the file
  name or the first line; Language menu and command palette to change it.
- **Developer features**: find and replace, go to line, duplicate / move / delete / join lines, toggle
  comment, sort, case conversion, trim whitespace, format / minify JSON, folding, bracket closing,
  smart indent, indentation detection, show whitespace, line numbers (wrap-aware, current line styled),
  change markers in the gutter, minimap, indent guides, live preview for Markdown, CSV/TSV and JSON
  (the Preview button on the toolbar).
- **Markdown preview**: GitHub-flavoured Markdown with highlighted code blocks, tables and task lists;
  GitHub alerts (`[!NOTE]`, `[!INFO]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]`, `[!CAUTION]`) with
  Obsidian-style custom titles (`> [!tip] My title`); footnotes with back links; YAML or TOML front
  matter shown as a table; pictures next to the file (relative paths, `file:` and `data:` URLs);
  links that open web pages in the browser, other files in a new tab and `#headings` in place. Opens
  `.md`, `.markdown`, `.mdown`, `.mkd`, `.mkdn`, `.mdx`, `.Rmd` and `.qmd` files.
- **Encodings**: UTF-8 (with or without BOM), UTF-16 LE/BE, and legacy code pages (Windows-125x,
  ISO-8859, Shift_JIS, GBK, Big5, …) detected automatically; CRLF / LF / CR kept per file.
- **Printing** (Ctrl+P) with a live preview: printer, copies, orientation, page ranges, colour,
  paper size, scale or fit to page width, several pages per sheet, margins, two-sided printing,
  header and footer, line numbers, the selection only — or Windows' own print dialog. Print to
  PDF or XPS asks where to save the file.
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

**Linux** (x64 and ARM64; Ubuntu 22.04, Debian 12, Fedora 36 or newer): download
`rustypad-linux-x64.AppImage` or `rustypad-linux-arm64.AppImage`, make it executable
(`chmod +x rustypad-linux-x64.AppImage`) and start it. It adds itself to the applications menu and
updates itself like the Windows version. The `rustypad-linux-<arch>.tar.gz` archives hold the
program alone, for those who would rather not use an AppImage; they do not update themselves.
Printing and spell checking are not available on Linux yet.

## Command line

```text
rustypad [--new-window] [--line N] [--column N] [--encoding LABEL] [FILE[:LINE[:COL]]]...
rustypad --settings
```

A running rustypad receives the files of a later launch, so `rustypad file.rs:40` from rustyfiles
(or anything else) opens in the existing window at once.

## Building

```bash
cargo build --release -p rp-app
```

On Linux the build needs `libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libvulkan-dev libfontconfig1-dev libfreetype-dev libxcb1-dev`.
See [CLAUDE.md](CLAUDE.md) for the layout of the code and the workflow.

## License

MIT. Built with [GPUI](https://www.gpui.rs) and [gpui-kit](https://gpui-kit.com),
[syntect](https://github.com/trishume/syntect), [Velopack](https://velopack.io),
[windows-rs](https://github.com/microsoft/windows-rs) and [Lucide](https://lucide.dev) icons.
The tray icon code is adapted from rustyfiles (MIT).
