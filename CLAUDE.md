# CLAUDE.md

Guidance for working on rustypad. Read it before changing anything. Everything about the Linux and
macOS ports (how Linux ships, what is left to build and to check, the macOS plan) is in
[PORTING.md](PORTING.md): read it too before changing platform code.

## What rustypad is

A Windows Notepad replacement in Rust that looks like the modern Notepad, adds syntax highlighting
and basic developer features out of the box, and stays a **pure, fast text editor**. It is the
companion of [rustyfiles](https://rustyfiles.com) (<https://github.com/gelenmedya/rustyfiles>) and
follows it for the look of its UI. Its code is rustypad's own ("Code of rustyfiles", below).

Goals, in order: **light** (fast start, responsive while running), **never lose text**, **feels like
Notepad and like rustyfiles**.

### Never add

- Compiling or running code, a terminal, debugging.
- Grammar or style checking, or a dictionary of our own: spelling uses the system's dictionaries only.
  Two exceptions are postponed until after 1.0.0, both opt-in: a small list of corrections for
  Autocorrect on Linux, and grammar checking with Harper ("Postponed until after 1.0.0", below).
  Until then the rule holds as it is.
- Anything that makes start-up slower without a strong reason (measure first).

### References

- Feature set: Windhawk's **Notepad Pro** mod (line-number gutter with change markers, minimap,
  syntax highlighting, indent guides, Markdown/CSV/JSON preview). Its source is
  `mods/notepad-pro.wh.cpp` in `ramensoftware/windhawk-mods` (windhawk.net is not reachable from
  the cloud sandbox; GitHub raw is).
- How the UI looks: rustyfiles (its look, not its code). Options that exist in both apps must look the same
  (icon, title, control; the descriptions are in rustypad's own words, the owner's choice, December 2026): language, date format, size format, startup, theme, background material,
  accent colour, tabs as wide as their names, animations, compact tab strip
  (rustyfiles calls it Compact window), keyboard shortcuts, start with Windows, run in background,
  updates, beta versions, export/import/edit settings, About (with its link to buy the developer a coffee,
  `rp_core::DONATE_URL`; the same account is in `.github/FUNDING.yml` and the README's badges).
- **Code of rustyfiles** (December 2026, the owner's wish): rustypad began with code, scripts and workflows adapted
  from rustyfiles, which is MIT only (© Özer Güzel) and so could not be offered under Apache-2.0. All of it has been
  written anew, and rustyfiles is no longer in THIRD_PARTY_NOTICES. Never copy or adapt anything from its repository
  again: look at the running app, not at its source. What both have in common now is what a comparison by
  tokens leaves: import lists, idioms of Rust and GPUI of a few lines, facts such as colours and sizes.

## Decisions made with the owner (keep them unless asked)

| Topic | Decision |
| --- | --- |
| Editor engine | gpui-component's code editor (`EditorState` / `Editor` from gpui-kit); extend it, don't write a new one |
| Highlighting | syntect + two-face (gpui-kit feature `syntect`), not tree-sitter |
| GPUI | latest upstream gpui-kit (1.2, official `gpui` 0.3.0), **not** rustyfiles' gpui-pre-windows fork. Windows open asynchronously: see "Windows open in a later task" below |
| UI languages | 21: en, pl-PL, de-DE, fr-FR, es-ES, it-IT, nl-NL, pt-BR, ru-RU, uk-UA, tr-TR, id-ID, vi-VN, th-TH, hi-IN, ja-JP, ko-KR, zh-CN, zh-TW, ar, he-IL (id, nl, vi, th and hi added in December 2026: the languages ibis Office has that rustypad had not) |
| Replacing Notepad | opt-in, both ways: per-user file associations (HKCU) **and** an IFEO `notepad.exe` redirect (elevated helper); both off by default |
| rustyfiles companion | same look & settings layout; CLI/single-instance hooks so rustyfiles can use rustypad as its editor; "Open containing folder" opens the folder in rustyfiles when it is installed, on Windows and Linux (`rustyfiles --select <file>`: a new tab, the file selected), else Explorer or the desktop's file manager; same Velopack/update/About setup. About has no link to rustyfiles (removed at the owner's request, January 2027). No "Match rustyfiles" option: rustypad never reads rustyfiles' settings (removed at the owner's request) |
| App icon | a notepad sheet with `</>` brackets. Since December 2026 in rustyfiles lite's colours: an ember sheet (`#ffa060→#c2410c`, `#ff7a2a→#b8380a`) with a cream `</>` (`#ffffff→#ffe7d1`), in the app's icon and the About page's wordmark. The original graphite one (rustyfiles' palette, `#4a4a4f→#1c1c1f`, `#ffd2a6→#ff6a1a`) is the source; to go back, `ICON_COLOURS = Colours::Graphite` in tools/make-icon |
| Wordmark | the icon beside the name, made like rustyfiles' (`tools/make_wordmark.py` there): its font (Bricolage Grotesque 96pt SemiBold), sizes and colours, "rusty" in ink and "pad" in ember. At the top of About, on the installer splash (placed as rustyfiles' splash; in the logo's place our own 3-D scene, the notepad as sheets of glass, or the flat graphite logo with `--splash-2d`). The README opens with a banner made the same way as the splash, the full width of the page |
| Defaults | system theme and language; the editor font is the first installed of `ui-monospace, Menlo, Monaco, 'Cascadia Mono', 'Segoe UI Mono', 'Roboto Mono', 'Oxygen Mono', 'Ubuntu Mono', 'Source Code Pro', 'Fira Mono', 'Droid Sans Mono', Consolas, 'Courier New', monospace` (the universal list, as a reference across systems); word wrap on; line numbers on; minimap off; preview of newly opened documents off (each tab then has its own switch); Auto Save off; recovery of unsaved text on; word count off (status bar, plain text and Markdown only); large icon buttons in the context menu off (small icon-only buttons); menu bar off (since December 2026: a menu button in the title bar, in the place of the app's icon, opens a short menu of File, Edit, View and Settings); Compact menus off on Windows, on elsewhere; highlight the current line on; matching brackets outlined |
| Home page | since December 2026 (the owner's request, after rustyfiles' Home and VS Code's Welcome): a tab shown instead of an empty untitled document at a start with nothing to open (first start, no saved tabs, no files given), and with View › Home page. Quick setup (a setting may be added there only when asked for), Start, Recent files. "Home page", below |
| Spelling | opt-in, off by default: Spell checking and Autocorrect (separate switches) with the system's own dictionaries — Windows' Spell Checking API (`ISpellChecker`) in `rp_win::spell`, nothing downloaded or shipped; the underlines from `Check`, Autocorrect from `ComprehensiveCheck` as Notepad's (the user's `default.acl`, the dictionary's built-in fixes and the corrections Windows is sure of: "recieve" → "receive", not "teh", which has several suggestions; a capital at the start is kept); prose and document formats (plain text, Markdown, LaTeX, HTML, reStructuredText, AsciiDoc, Org…) are checked throughout but for the code and markup in them (a Markdown code block is checked as code; LaTeX's commands and math and HTML's tags are not checked, HTML's text attributes such as `alt` and `title` are), programs, scripts and data files in their comments and documentation strings (Python's and Julia's docstrings, GraphQL's descriptions, Elixir's `@doc`, Clojure's and Lisp's), string literals only with Check strings in code (`spell_check_strings`, off by default; strings of two words or more, without escapes and placeholders) (`rp_core::spell`). Linux: the system's Hunspell dictionaries through `spellbook` (pure Rust, `rp_win::spell`'s `hunspell.rs`), added words in Enchant's personal list (`~/.config/enchant/<lang>.dic`, shared with GNOME's apps), no Autocorrect (no system list of corrections; PORTING.md). macOS: NSSpellChecker (planned) |
| Versions | below 1.0.0 until the owner decides otherwise (start: 0.1.0) |
| License | MIT OR Apache-2.0, at the user's option (since December 2026; MIT alone up to 0.8.1). Nothing in it is rustyfiles' any more ("Code of rustyfiles", above). The notices of all that ships are kept up to date: "Licenses and notices" |
| Platforms | Windows x64 + ARM64; Linux x64 + ARM64 released (betas from 0.6.0-beta.1, the first stable release 0.8.0, December 2026); macOS planned, so keep code portable. What is not ported yet is hidden, not shown disabled. Details: PORTING.md |

Ask the owner before any other major decision (new dependency of weight, changing a decision above,
removing a feature, changing file formats).

## Layout

```
crates/rp-core   platform-independent logic, no GPUI: settings (TOML; settings_file.rs reads and writes the file
                 beside edits by hand), encodings, sessions and
                 recovery store, the order of overlapping saves (latest.rs), recent files' sizes and ages (recent.rs), how sizes and times are written (formats.rs), Auto Save rules, command/keymap table, language detection,
                 line operations, find/replace (regex, whole word), json.rs (JSON as it is written, for Format JSON and the preview), change-marker diff, CLI parsing, word count,
                 math expressions (calc.rs, on exmex),
                 spelling helpers (prose ranges: each language's comments, docstrings and strings in spell/code.rs, Markdown's, LaTeX's and HTML's prose in spell/md.rs, tex.rs and html.rs; words to skip), print layout (pages in mm, shared
                 by the preview and the printer: wrapping, header/footer, pages per sheet, ranges; in
                 print/rich.rs a printed preview: Markdown blocks, a CSV table, a JSON tree, given as `Doc`),
                 Markdown made ready for the preview (`markdown::prepare`: front matter as a table,
                 alerts with Obsidian titles, footnotes, heading anchors), the same as a web page
                 (`markdown::html`), HTML of the other documents and what all of it shares (html.rs, with
                 page.css, source.css and data.css), freedesktop entries
                 (desktop_entry: the menu entry with its MIME types, autostart)
crates/rp-win    Windows integration with the same API everywhere (stubs where not ported): tray,
                 file associations, Notepad (IFEO) redirect, start with Windows, accent/version (on
                 Linux the accent and reduced motion from the XDG settings portal), spell checking
                 (ISpellChecker on its own COM thread), HTML on the clipboard (clipboard.rs, for Copy and Cut:
                 GPUI's takes only text, pictures and files), whether rustypad runs inside another app's
                 package (package.rs), saving a file so that it is never half written (files.rs: a new file swapped
                 in with its attributes, permissions and streams kept, or written in place where that cannot be),
                 which processes of a program show a taskbar window (process.rs),
                 a window's own (system) menu (window_menu.rs), the menus' popup windows (no activation on click, rounded
                 corners, Mica / Mica Alt / Acrylic backdrop),
                 a shortcut that works in every app (hotkey.rs: RegisterHotKey, on X11 a key grab), a small window
                 over the other apps (quick_window.rs: its place, no taskbar, who has the keyboard),
                 printing (printers and their papers via winspool, GDI output, the system print dialog;
                 on Linux the pages as a PDF, sent to CUPS through its tools, print/cups.rs), PDF files
                 on both ("PDF files", below: print/pdf.rs, nav.rs, save.rs).
                 On Linux: the tray as a StatusNotifierItem (ksni), file types and start at sign-in
                 through the user's desktop entries (desktop.rs, which also removes an AppImage and
                 its traces), rustyfiles or the file manager over D-Bus (system.rs, `reveal`), raising a
                 window on Wayland with an XDG activation token (activation.rs), spell checking with the system's Hunspell
                 dictionaries (spell/hunspell.rs: spellbook, Enchant's personal word list)
crates/rp-app    the GPUI app (binary `rustypad`)
  src/lib.rs          start-up order: out of another app's package → elevated helper → Velopack hooks → single instance → GPUI
  src/other_packages.rs  a start from inside another app's package goes on outside it, and unsaved text left in a
                      package's storage comes back ("Started from inside another app's package", below)
  src/app.rs          windows, session saving, settings side effects, quit/background
  src/workspace.rs    a window: tab strip (rustyfiles' look), commands, file open/save, close logic. Files
                      opened together (`open_files`: one command line, drop or Open dialog) are read at the
                      same time and arrive in any order; `Batch` puts their tabs in the order asked for.
                      The Preview button (`preview_button`: an open eye while the preview is on, a crossed-out one
                      while it is off) is on each tab whose document can have a preview: always seen on the
                      active tab, on the others while the pointer is on them, as rustyfiles' Open in
                      terminal; its room is kept, and a tab too narrow for it (under 160 px) leaves it out. Tabs under 130 px keep no
                      room for a close button that is not seen either, so that 100 px wide ones show some of their names.
                      The switch is the tab's own (`Document::preview_on`, saved in the session), as are
                      View › Preview and its shortcut; `Settings::preview` is only what a newly opened document starts with
  src/document.rs     one document: EditorState + path/encoding/EOL/dirty, markers, recovery, reload, the
                      paler selection of an inactive window (`mark_inactive_selection`)
  src/later.rs        tabs of the last session that are read when they are first shown ("Restored tabs", below)
  src/editor_view.rs  editor + minimap + preview; minimap.rs, preview.rs
  src/minimap.rs      the minimap. Its marked part and its clicks are worked out in lines of the file
                      (`Geometry`), from the editor's rows, as a wrapped line is one line there. A press on
                      the marked part drags it (a click only puts the cursor there); elsewhere it jumps, as
                      in Notepad Pro. The editor's scroll position (`scroll_y_f64`) is 0 or negative
  src/scrollbar.rs    the editor's and the Markdown preview's scrollbars, shown whenever their text moves
  src/preview.rs      Markdown (gpui-base's TextView on a TextViewState; alerts as block surfaces;
                      pictures resolved next to the file, `data:` decoded here; links: web in the
                      browser, files as tabs, `#anchors` scrolled), CSV/TSV table, JSON tree. What a
                      preview shows is kept in `Document::preview` and made again only after an edit:
                      (a .csv file's separator is found from its first rows, `delimiter`: comma, semicolon or tab, the same for
                      printing and HTML; a table or tree cut at 50,000 rows says so under them)
                      at once up to 64 KB, else in the background once typing pauses (300 ms + 1 ms
                      per 2 KB; Notepad Pro's is 1 ms per 500 bytes), as the word count. Each view draws
                      only the rows in sight (the text view's list, `uniform_list`)
  src/find_bar.rs     find/replace bar (match case, whole word, regex), match highlights (10,000 around the current
                      one). A text over 256 KB is searched in the background; what is pressed meanwhile waits
                      for the matches (`Then`)
  src/formats.rs      files' sizes and times as Settings › General has them written (Date format, Size format):
                      use it wherever the app shows either. Why something failed with a file, in plain words
                      (`io_problem`, `problem`): use it in every message, not the system's text with its number
  src/control_signs.rs  form feed, vertical tab and next line (U+0085) in the editor as small signs (␌ ␋ ␤), which are
                      inlay hints: DirectWrite breaks the line at each, and the rest was drawn over its start
  src/print_dialog.rs the Print dialog (Ctrl+P), Firefox's layout in rustyfiles' look: preview left,
                      options right, the window dimmed (0.35, as rustyfiles' prompts); a text over 256 KB is laid
                      out in the background, until other pages are wanted (`Wanted`), and Print waits; printers that save
                      a file (PDF, XPS, and Linux's "Save to PDF"; on Windows the file is first tried for writing,
                      as the driver asks for another one in its own window instead of failing) get the app's own save prompt, then print
                      in the background. File › Export › PDF Document (`export_pdf`, the command `ExportPdf`,
                      no default key) opens the same `PrintDialog` as a small options dialog (`export`,
                      `render_export`: no preview, the window dimmed), and OK makes the pages on
                      `rp_win::print::SAVE_TO_PDF`, the app's own writer on Windows and Linux ("PDF files",
                      below). Its choices are its own (`Settings::export_pdf`, saved at OK; never the Print
                      dialog's, the owner's choice, December 2026); not asked: every page, one to a sheet, in
                      colour. It always exports the preview when the document has one, whether the tab
                      shows it or not, and waits for its pages. Nothing is left out: a JSON tree has every
                      node open and its long values whole, and data over the preview's 50,000 rows or
                      nodes is exported as text. Once the file is chosen everything runs in the background
                      (layout, drawing, writing) and the ring counts the pages. Microsoft Print to PDF, one
                      of the Print dialog's printers on Windows (the export used it up to 0.8.1), takes
                      the pages at once and makes the PDF from them inside `EndDoc` (1,100 pages: 5 s, then
                      199 s, one core busy in Windows' `printfilterpipelinesvc`), so for a job that writes a
                      file the count is the spooler's `PagesPrinted`, asked for from another thread
                      (`rp_win::print`, `end_file`), which also deletes the job from the queue when it is
                      cancelled. There the file is written beside the one asked for (`.name.pdf.<pid>-<n>.tmp`)
                      and put in its place at the end, because the driver empties its file at the start
  src/export.rs       File › Export: what its formats share (the question for the file, the extension, the
                      messages), and HTML of every document (`export_html`, the command `ExportHtml`), made by
                      `HtmlSource` from plain data, without a window. No
                      default key. The HTML that Copy and Cut add in the editor (`copy`). See "Export
                      to HTML", below
  src/print_pages.rs  what the Print dialog, the PDF export and the export from the command line share, all
                      without a window: the pages' fonts and set-up (`Type`), measuring, drawing the sheets
  src/cli_export.rs   `rustypad --export pdf|html FILE...` (parsed by `rp_core::cli::parse_export`), run first
                      thing in `main`, before Velopack's update and the single instance. "Export from the
                      command line", below
  src/tasks.rs        work in the background and its progress ring in the status bar (before the indentation),
                      with what it is and how far in the tooltip. For anything that takes a while: `begin`
                      gives a `Progress` that the worker counts on (`done(n, total)`) or names a stage of
                      (`stage`: the ring turns); the task ends when the last `Progress` is dropped. The ring
                      comes after 0.4 s. Used by the PDF and HTML exports and by printing. A press on
                      the ring opens a menu with each task's title and Cancel (`menu_items`), as does for all of
                      them the command `CancelTasks` ("Cancel background work", no default key). That sets a
                      flag: a worker must look at `Progress::cancelled` between its steps and leave things as
                      they were; the ring says "Cancelling…" until its `Progress` is dropped. The app does not
                      end under a task: with its last window closed, or after Exit, the process stays without a
                      window until the work is done (`app::quit_when_done`), and Restart and update waits for it
  src/print_preview.rs what the preview shows made ready for printing ("Print the preview", below): the
                      document into `rich::Doc` (Markdown by the preview's own parser, code by its highlighter),
                      its pictures read, the fonts measured, all without a window, so also in the background
  src/question.rs     the app's questions (`ask`: a title, a message, answers), on gpui-component's `AlertDialog`
                      with our own row of buttons: the keyboard starts on the main answer (Cancel, when a file would
                      be replaced), arrows as well as Tab, no answer from a held Enter. The dialog takes only plain
                      text as its title, for its name to screen readers, so the title has gpui-component's size, as Go to
                      line's. How much dialogs dim the window: `overlay` in `theme::apply`
  src/spelling.rs     dictionary choice, wavy underlines, the spelling actions (suggestions are in ctx_menu:
                      the check gives none, they are asked for the word the right-click menu opens on),
                      and the Spelling submenu's items (`menu_items`: Spell checking, Autocorrect on Windows,
                      then the dictionary's language under a heading, inline to keep it one level
                      of submenus), shared by the editor's right-click menu and the status bar's spelling part
                      (at its far right: the dictionary's tag, "en-US", with the red wavy underline of misspelled
                      words while spell checking is on; shown once the dictionaries are read in the background, `loaded_languages`)
  src/calc.rs         math expressions in the editor: the result of a line that starts with `=` (Enter puts
                      it in place) and that of a selection, shown over the text, and the command
                      `EvaluateExpression` (Alt+=). "Math expressions", below
  src/home.rs         the Home page: Quick setup, Start, Recent files. "Home page", below
  src/evaluator.rs    the expression evaluator: a small window over any app (Ctrl+Alt+=). "Expression evaluator", below
  src/controls.rs     the small controls that rustypad draws itself, for every page, bar and dialog: `Look` (centred, framed,
                      raised, quiet…), `Act` (what a press does and what screen readers are told), icon buttons, the
                      switch, the tick box, and `modal`, the dimmed layer that a dialog drawn in the window lies on.
                      Use these for a new control before writing another
  src/menu_metrics.rs the menus' and the menu bar's sizes in one place: `LARGE` (rustyfiles' sizes) and
                      `COMPACT` (Appearance › Compact menus, `compact_menus`: bar 32 whatever Compact tab strip,
                      toolbar buttons 28 × 26, rows 26 with padding 8 (`row_spacing`, the gap between two rows: 4 large, 2 compact; `pair_gap`, between Undo and Redo side by side: 5 large, 4 compact), separators 6 + 1 + 6, panel padding 6,
                      Obsidian's look), and `NAMED_BUTTONS` (the right-click menu's large buttons with names).
                      Change a size there, not in the drawing code. The buttons on top of the right-click
                      menu have their own gaps above and below (`quick_top`, `quick_bottom`); the other
                      menus 1 px more padding at the top than elsewhere (`pad_top`). With small buttons the
                      right-click menu is as wide as its buttons, wider only for a row's text (up to `menu_w`).
                      The lists of a few rows are as wide as their longest row's text (`ctx_menu::fit_w`, with
                      the scrollbar's room when the list scrolls): Spelling (right-click menu, status bar),
                      Language and Line ending (View menu, status bar), Indentation (status bar), the tab's
                      right-click menu; a submenu
                      made with `Fit::Text`, a first level with `ContextMenu::fit_to_text`
                      (the menu button's short menu too). File › Recent (`Fit::Paths`) is as wide as its
                      longest path up to 500 px (`PATHS_MAX_W`); a longer path is shortened in its middle, so
                      that the file's name shows (`rp_core::paths::shorten_path`), whole for screen readers.
                      Check strings in code is in Settings only, not in the Spelling menus
                      Compact menus on turns Large icon buttons in the context menu off and grays it out
  src/ctx_menu.rs     the app's menus, like rustyfiles' modern menu (its sizes): the editor's right-click
                      menu (a row of buttons on top whose look is the setting Appearance › Large icon buttons in
                      the context menu, `large_context_menu_buttons`, read when the menu opens (`ctx_menu::QuickLook`).
                      Off, the default: small icon-only buttons with Undo and Redo among them. On: each button with
                      its name, and Undo and Redo on a row of their own, side by side when both names fit in the UI's
                      language, else one above the other. The 0.7 betas' `compact_context_menu = false` is read as
                      large buttons on (`Settings::sanitized`) and not written back. Pointing at the buttons takes
                      the highlight off the rows (`hover_quick`). Both looks leave a separator's gap under the buttons' line;
                      with names, `ctx_menu::WIDEN_TO_FIT`, on since
                      December 2026, widens the menu when a name would be cut short, every button as wide as the
                      longest name, up to 600 px; `false` keeps 300 px and ends long names in "…"), the menu bar's File/Edit/View,
                      the status bar's lists and the tab's right-click menu (icon rows, submenus, ticks,
                      scrolling, keys), up to three levels deep (`LEVELS`: the menu button's menu, File, Recent). On
                      Windows each level is a popup window (`MenuLevel`, material from Popup menu
                      material via rp_win::popup); elsewhere drawn in the window. RUSTYPAD_POPUP_MENUS=0/1
                      overrides (1 runs the popup path on Linux too)
                      Screen readers see the menus through `a11y_tree`: invisible menu / menu item nodes in
                      the main window (which keeps the focus), the highlighted row as the focused item
  src/menus.rs        Notepad menu bar (menus open on hover once one is open) and the items of its menus;
                      with Appearance › Menu bar off (the default), the menu button (`menu_button`, three
                      bars) in the title bar where the app's icon is otherwise, whose short menu holds File,
                      Edit and View as submenus and Settings, as wide as its text (`APP_MENU`). The toolbar
                      is on the menu bar, so its switches in Settings are grayed out then (they keep their
                      state). Also rustyfiles-style toolbar buttons, the lists shared with the status bar, tab context
                      menu; status_bar.rs; palette.rs (Ctrl+Shift+P). An item that would do nothing now is
                      grayed out (`DocState`, read when a menu opens); long lists (Language, Encoding) have
                      section headings (`Item::Label`, sections from rp_core::language / encoding)
  src/settings_view.rs  the Settings page (cards, rustyfiles style) incl. keyboard shortcut editor; shown in a
                      pop-up over the dimmed window (as the Print dialog: close X, Escape) since December
                      2026, or as a tab with `settings_view::AS_POPUP = false`
  src/settings.rs     settings global: get / update (saves + applies) / update_quiet
  src/theme.rs        Palette (rustyfiles' Fluent values), backdrop, gpui-component theme sync
  src/i18n.rs         t!() / tf(), locale loading, RTL
  src/installer.rs    Velopack: hooks, periodic checks, restart to update
  src/update_splash.rs  the window shown while an update is applied on Windows (Restart and update, and
                      a downloaded update at the next start): the
                      installer's splash.png with a running orange bar, from a copy of the exe in the
                      temporary folder (`--update-splash`), while Velopack applies the update silently
                      (its own `Update.exe apply` shows a plain progress box; its splash picture is only
                      for installing). It closes when the updated rustypad has a taskbar window
                      (`rp_win::process::with_task_windows`), after two minutes, or at a click
  src/single_instance.rs, background.rs, actions.rs, assets.rs
  locales/            <code>.json ({"English": "translation"}), _source.json (all keys)
  assets/             rustypad-graphite.svg (+ -small.svg), the logo's source; generated from it
                      rustypad.svg (+ -small.svg) in the icon's colours, .ico/.png/splash.png, the wordmark
                      (rustypad-wordmark.svg for dark backgrounds, -on-light.svg; About) and the
                      README's banner (rustypad-banner.png; not built into the app)
vendor/          temporary patched copies of crates.io crates (velopack, accesskit_windows, markdown,
                 gpui-component, gpui-base), see each
                 VENDORED.md and "Vendored crates" below
tools/make-icon  colours the graphite logo (`ICON_COLOURS`: ember, rustyfiles lite's colours, or graphite) into
                 rustypad.svg and rustypad-small.svg, renders those into rustypad.ico and rustypad.png, makes
                 splash.png and the README's banner
                 (rustypad-banner.png: the splash made 1280 × 300, drawn at 2×, the logo 1.25 and the name
                 1.9 times as big, rounded corners; its 3-D scene is a render of its own), and writes the wordmark
                 (the logo beside the name, as rustyfiles': Bricolage Grotesque 96pt SemiBold as outlines,
                 "rusty" #f2f0ec / #1b1a1f, "pad" #ff6a1a; the splash's name in Bold and one colour, on a
                 background of dim Rust code (from rp_core::text_ops, in Cascadia Mono) with sparkling
                 letters instead of rustyfiles' dots and ribbon (`-- --splash-falling`: the letters as
                 sparks that have dropped down, tails dissolving upward); the fonts are in tools/make-icon/fonts,
                 OFL). In the logo's place the splash has the 3-D scene in
                 tools/make-icon/splash (`put_scene`); `cargo run -p make-icon -- --splash-2d` puts the flat logo instead
                 (its `</>` glowing as rustyfiles' bolt). The choice is not remembered: a run without the
                 flag puts the 3-D scene back, so to keep the flat splash, pass the flag every time
tools/splash3d   the splash's and the banner's 3-D scene (since December 2026 our own, the owner's choice of six
                 concepts, instead of one adapted from rustyfiles): the notepad as three sheets of glass, the
                 `</>` glowing on the first, lines of code on the second. render.py makes it in Blender (the Python
                 package `bpy`, on the processor; its glow and how it lights the code behind are worked out
                 there too) and writes two pictures of each into tools/make-icon/splash: the scene's light, and
                 how much of the background shows. It has its own shapes and does not read the logo's SVG. The
                 commands are under "Commands"; `--draft` is quick. Blender is GPL, but only
                 this tool uses it and nothing of it ships. Its place and size are in both render.py
                 (`PICTURES`) and make-icon (`SPLASH`, `BANNER`): change them together
tools/make-notices  writes THIRD_PARTY_NOTICES (see "Licenses and notices"): the crates' notices from Cargo.lock and
                 their sources, the rest from its notices.toml and texts/
scripts/         i18n_source.py, i18n_check.py, i18n_merge.py; smoke_linux.sh (CI's start-up check on Linux);
                 linux_packages.sh (the .deb and .rpm, for release.yml and CI); release_notes.py (puts
                 a tag's notes on its published GitHub release, keeping the VirusTotal links); read_tag.sh (release.yml:
                 the version and whether it is a beta, from the tag); virustotal.py (all that virustotal.yml does);
                 check_signatures.ps1 (release.yml and sign-test.yml: every Windows program in the
                 packages is signed and timestamped)
.github/release-notes/  each release's notes, <tag>.md, written for it (see "Release workflow")
LICENSE_MIT, LICENSE_APACHE, THIRD_PARTY_NOTICES  in every package, beside the program
packaging/       copyright (the .deb's) and nfpm.yaml: the Linux .deb and .rpm (release.yml; the menu entry from
                 crates/rp-app/examples/desktop_entry.rs; PORTING.md, "How it ships")
PORTING.md       the Linux and macOS ports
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
cargo run -p make-notices                   # after any change to Cargo.lock or to what ships (THIRD_PARTY_NOTICES); -- --check is CI's
cargo run -p make-icon                      # after editing assets/rustypad-graphite*.svg (icon, wordmark, splash, banner)
cargo run -p make-icon -- --splash-2d       # the same, with the flat logo on the splash instead of the 3-D scene
cd tools/splash3d && python3.13 -m venv .venv && .venv/bin/pip install -r requirements.txt   # once: Blender as a Python package (430 MB)
tools/splash3d/.venv/bin/python tools/splash3d/render.py   # redraw the 3-D scene (about a minute), then make-icon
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
  translations to every locale (all 20 are expected to stay at 100%; `i18n_check.py --strict`).
  Placeholders must match exactly. Product names (rustypad, rustyfiles, JSON, Mica, Windows) stay.
- **Settings**: add the field to `rp_core::settings::Settings` with a default (the struct is
  `#[serde(default)]`, unknown/bad keys are dropped by `parse_lenient`); change it only through
  `crate::settings::update` (saves and applies; side effects are deferred, so it is safe inside
  handlers) or `update_quiet` (remembered state such as zoom, window place, recent files). Add its
  card to the right page in `settings_view.rs` with an icon and a one-line description. If
  rustyfiles has the same option, use its title and icon, but write the description yourself.
- **Commands and shortcuts**: add the command to `rp_core::keymap::COMMANDS` (action name, label,
  group, default keys with `secondary-` for Ctrl/Cmd), the action to `actions.rs`, the handler to
  `Workspace::render`, and a menu item if it belongs in a menu. The Actions page, the command
  palette and menu shortcut hints pick it up automatically. Default keys must not conflict
  (a test checks it). While the Print dialog, the PDF export, Settings, the command palette or one of
  the app's menus is open, only the keys of `rp_core::keymap::IN_DIALOGS` work (the text boxes' own, Full
  screen, the window menu): they are drawn inside the workspace, whose commands would change the document
  under them. The workspace then has the key context `Covered` (`Workspace::covered`), which the other
  bindings exclude (`actions::bind_keys`); a new pop-up drawn there belongs in `covered`. What a menu's row
  or the palette runs is sent as an action, not by its keys, so it works. A menu closes when a tab is
  activated or Settings opens from outside (`Workspace::leave_menu`), as the keyboard goes there.
  After a change of shortcuts the whole keymap is made again (`actions::bind_keys`): gpui-kit's
  bindings as they were at start-up, then `rp_core::keymap::bindings`. So whatever binds keys of its
  own must do it before the first `bind_keys`, or its keys go with the next change.
- **Settings with the keyboard** (December 2026): every control is a stop for Tab that Enter and Space press, with a
  frame in the accent colour, and scrolled into sight (gpui-kit's own scrolling to the focus does not know the page).
  A new control drawn here goes through `settings_view::stop`, which makes its keyboard handle itself, or, where a
  `Window` is at hand, `stop_focus` and `tab_stop` (the list of pages, the Actions page); the cards' builders
  (`switch`, `button`, `number`, `list`, `Face::link`, `Face::expander`) do it already. `Frame::Around` is for what
  has the accent colour itself (a switch that is on). A number is one stop: the arrows, + and - change it. Page Up and Page Down
  scroll the page. When a press takes the control away, the keyboard must go somewhere: Restore all gives it to the
  first command, and the update card's button and what stands in for it share one key (`Frame::Hidden`). A list's field
  is the focused element for screen readers, its button having no node. The close button is no stop (Escape closes).
  Checked on Linux (x86_64) in English and Arabic, and on Windows 11 (x64, 150 %, posted input and UI Automation, beside
  main), Light and Dark on both. Not checked: Narrator and NVDA by ear, a real keyboard on Windows, other scalings, ARM64.
  Gaps, older than this: a screen reader's Expand does nothing on a list scrolled out of sight (`press` clicks where it
  is drawn), and the box of My own color… is named by its example, "#F7630C".
- **Indentation** of a document: detected from the file (Detect indentation), else the Tab size /
  Insert spaces settings; the status bar shows it and can change it for one tab
  (`Document::set_indentation`). The editor's own search panel is off (`searchable(false)`): find
  and replace is rustypad's `find_bar.rs` on top of `rp_core::find`.
- **Never lose text**: a document is saved through `Workspace::save_doc`, whose task tells whether it is in its
  file; close a tab or a window only after that said yes. It asks before another program's changes are replaced
  (`Document::changed_on_disk`, looked at right before writing). `session.json` is only the list of tabs: when it
  is damaged, gone or older than a recovery copy, `Session::recover` gives the copies their tabs back (and keeps
  the damaged file as `session.damaged.json`). A start on the Home page still brings back unsaved text.
- **Restored tabs** (January 2027, `later.rs`): a tab without unsaved text comes back as `TabKind::Later`, its entry in
  the session, and becomes a document when it is first shown. Until then it is no `Document`, so `active_doc` has none
  and nothing can be saved over its file: what looks at all tabs must think of both (`Tab::path`, `Tab::id`). Six files
  of 31 MB: the window answers after 0.4 s instead of 0.85 s, with 246 MB of memory instead of 598 MB. Files that no longer exist are
  left out at the start (`rp_core::paths::gone`, which waits 50 ms at most); one whose drive is away, or that cannot be
  read, keeps its tab, which says why and has Try again. Tabs with unsaved text are read at the start, as before.
- **The encoding of a large file** (over 512 KB) is guessed from parts of it (`encoding::telling_parts`: words with letters
  beyond ASCII, from 32 places), as chardetng takes 30 ms for each megabyte. To compare that with the whole for a folder of
  texts: `RP_TEXTS=folder cargo test --profile fast -p rp-core recognise -- --ignored --nocapture`.
- **settings.toml is also the person's** (January 2027, `rp_core::settings_file`): a line that cannot be read costs
  only itself, not the file. rustypad says which lines were left out and keeps the file as
  `settings.damaged.toml`. Before each write, and when a window is activated, it looks whether the file was edited
  meanwhile, takes those changes over (`Settings::edited`) and writes only its own beside them. Saving the file in
  a tab of rustypad goes the same way (`settings::write_edited`).
- **A save changes only what was edited** (January 2027, `Workspace::ask_then_write`): a file with bytes that are no
  text in its encoding (`Document::lossy`; damaged UTF-8 stays UTF-8) or a program with mixed line endings is saved only
  after a question, and so is a text with letters that the chosen encoding does not have (they would become codes such
  as `&#28450;`; the main answer is Save as UTF-8). Auto Save leaves such a file alone and says so once. Mixed line
  endings of a text are only mentioned, at the first edit. Another encoding or line ending chosen for a file is an
  unsaved change, for the next start too (`TabSession::file_encoding`). GB18030 is used for what chardetng calls GBK,
  as GBK lacks the rarer characters; not when the file has GBK's one-byte euro sign.
- **A save is written in the background** (January 2027, `Document::save_to`), so its document is unsaved until the
  file is there, and what is typed meanwhile is unsaved after it. While `Document::saving` is set, the next save,
  closing the tab or the window and quitting wait for it. A `tasks::Progress` keeps the process until then.
- **Never block the UI thread** with file or network I/O: use `cx.background_spawn` /
  `cx.spawn_in(window, …)` and come back with `update_in`.
- **Overlapping saves** (`rp_core::latest`): the session, the recovery copies and the settings are written
  both in the background and at once (a closing window, quitting). Take a `Turn` in the same step as the
  content is read from the app's state and pass it on with it: a write older than what the file holds then does
  nothing. Mark a recovery copy as written only once it is on the disk (`Document::backup_written`), as a
  process that ends does not wait for its background writes. Until December 2026 quitting in that moment
  lost the unsaved text. To try it: an `LD_PRELOAD` library that delays the background threads' `open64`.
- **Re-entrancy**: never update the entity or window you are inside of (GPUI panics, or a window
  update silently fails). Defer with `cx.defer` when a change fans out to all windows. Reading
  counts too: anything that walks `app::workspaces(cx)` (saving the session, `next_untitled`)
  must not run inside a workspace's update. With `panic = "abort"` such a panic is a crash that
  Windows takes seconds to tear down, which looks like a slow close rather than a crash.
- **Windows open in a later task** (gpui 0.3.0): `crate::open_window` returns an id, and the window
  is made after the call returns. Until then it is in `app::state(cx).opening`: its restored tabs are
  saved with the session (`collect_session`; a save must never drop their recovery copies), launches
  and the tray send their files, the Settings request and the activation token there
  (`crate::Target::Opening`, delivered in `window_ready`), and it counts for placement, "is this the
  last window" and quitting. The workspace is registered in the same update as it leaves `opening`.
  A window that fails to open keeps its tabs in the saved session. Never keep a `WindowHandle` or
  workspace you just asked for: it does not exist yet.
- **No window, process still there** (Keep running in the background, or work finishing after the last
  window closed): the session was saved as the window closed. Nothing may save it again until a window is
  open (a session without windows deletes the recovery copies: `app::session_dirty` checks), and whatever
  opens a window then brings the saved session back first (`restore_session`, `open_from_tray`), as a
  start does. Both lost unsaved text until December 2026.
- **Look**: colours come from `theme::Palette` (rustyfiles' values); radius 8 / 6; cards on
  `p.hover` with `p.border`; Lucide icons via `gpui_kit::assets::IconName` — a new icon must be
  added to `icon_assets!` in `assets.rs` (only listed icons are embedded).
  An SVG shown in colour with `img(…)` is drawn by GPUI at twice the file's own size and then shrunk
  without averaging, so a large file shown small is jagged: give it the size it is shown at
  (`assets::app_icon_path` for the title bar's icon, in screen pixels; `assets::sized`). That icon stands
  where the menu button is while the menu bar is off, level with the tabs and in the middle between the
  window's edge and the first tab; the menu button (28 px) has 9 px free on its left and right.
  Centre a part by the layout (`items_center`), not by a distance from the edge: that is a pixel off at 150 %
  (try on Linux with `GPUI_X11_SCALE_FACTOR=1.5`).
  The minimise, maximise and close buttons are 45 px wide (`workspace::WINDOW_BUTTON_W`, with an option
  added to `vendor/gpui-component`; its own are 34).
  The gap above the tabs is 10 px, 3 px in the compact tab strip. While the menu bar is off, the one under
  them is 1 px less, as big with the divider under it (the title bar is then 47 px tall instead of 41,
  33 instead of 34 in the compact tab strip): `workspace::tab_strip`.
  A line in the dividers' colour, as the status bar's, stands between the document and the bar above it
  (the menu bar, or the tabs while that is off). Its pixel is the document's, so the bars' heights and
  the gaps around the tabs stay as they are (`Workspace::render`; the owner's choice, December 2026).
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
  count, warnings) is a live region (`set_live(Live::Polite)` the same way); a message in the window's
  corner goes through `workspace::notice`, which says it once from the window's own live region. A place in a
  list ("3 of 12"): AccessKit counts places from 0 and takes the count from the list, not from its row, so
  `aria_position_in_set(i)` on the row and `aria_size_of_set` on the list. In Settings a control is
  named by its card: build cards with `card!` / `card_with_notes!` / `expander!` / `sub_row!`, or
  `named(title, desc, || control)` for a control made earlier.

## Licenses and notices

rustypad is MIT OR Apache-2.0 (LICENSE_MIT, LICENSE_APACHE). `THIRD_PARTY_NOTICES` holds the licenses and copyright
notices of everything else that is in the packages, and ships in all of them. **Keep it current** (the owner's
standing rule): every change to what ships comes with its notice in the same commit.

- *Dependencies*: after any change to `Cargo.lock`, run `cargo run -p make-notices` and commit the file. CI
  (Linux x64) and the release workflow fail when it is out of date.
- *A crate under a license not in `allowed`* (tools/make-notices/notices.toml) ends the run with an error. Ask the
  owner before adding one; GPL, AGPL and LGPL crates must not come in. A crate that has files of others deeper
  inside (as freetype-sys has FreeType) needs an entry under `[crates.…]`: cargo's metadata does not show it.
- *Anything else that ships* (a font, picture, icon set, dictionary, code copied or adapted from another
  project): a `[[part]]` in notices.toml, and in the source file's header where it is from, its license and
  copyright. Add it to Settings › About › Third-party libraries when it is a notable one.
- *Velopack*: after changing `VPK_VERSION`, list the crates in its new programs with `cargo run -p make-notices --
  --velopack VERSION Update.exe rustypad.exe UpdateNix` (from the portable zip, its `rustypad.exe` the one outside
  `current`, and from an AppImage unpacked with `--appimage-extract`; needs curl and tar). The check fails until
  that is done. Only crates that leave their source's path in the program are found. Look at the AppImage's
  `--appimage-help` too: it names the parts of its runtime, which are written by hand in notices.toml.
- FreeType is compiled into the released Linux program, as Ubuntu 22.04's is older than freetype-sys asks for.
  Its license wants a credit in the documentation: the notices have it.

## Release workflow

1. Bump `version` in the root `Cargo.toml` (`[workspace.package]`, stays `0.x.y` for now).
2. Write the release notes in `.github/release-notes/<tag>.md` (`v0.8.0.md`, `v0.8.1-beta.1.md`), in
   the same commit. They are written for each release, not GitHub's generated list of pull
   requests: for the people who use rustypad, not for its developers. The layout (see the files there):
   a beta starts with a `> **Beta.**` line (who gets it: Settings › About › Take beta versions too;
   everyone else stays on the last release); one bold sentence that sums up the release; then
   `### New`, `### Fixed` (each item a bold first sentence saying what the person sees, then what it
   does or why, plain sentences, no code names unless the person types them), and as needed
   `### Linux` / `### Windows` (for what only one system gets, or "Nothing new for Windows in this
   beta"), a section for those coming from a beta whose settings changed, `### Known issues`,
   `### Not checked yet` (honestly: what was tried, where and on which architecture, and what was not),
   `### Downloads` (which file is which, with this release's names), and `### Thanks` when someone
   else contributed. A stable release after betas sums up everything since the last stable one. No
   VirusTotal part: `virustotal.py` adds it after the notes. Release builds stop at once if the file
   is missing (`release.yml`'s job `tag`), so the tag must be pushed after the commit with the notes.
   vpk takes the file with `--releaseNotes`: it becomes the GitHub release's text and is stored in
   the update packages. To change the notes of a published release, edit the file and run
   `python3 scripts/release_notes.py <tag>` (or `--all`; it keeps the VirusTotal links, `--dry-run`
   shows the text). It needs `gh` signed in with write access, so the owner runs it on their own
   machine: Claude's cloud sessions are not allowed to edit releases.
3. Commit, then tag `vX.Y.Z` (a hyphen, e.g. `v0.2.0-beta.1`, makes a beta = GitHub pre-release).
4. Pushing the tag runs `.github/workflows/release.yml`: builds x64 and ARM64, packs with Velopack
   (`vpk`, version pinned to the `velopack` crate), publishes Setup.exe, the portable zip and the
   update packages to the GitHub release. Each architecture is its own Velopack channel (`win-x64`,
   `win-arm64`; x64 was the unnamed `win` channel up to 0.3.0, whose copies don't see later releases).
   Linux x86_64 and aarch64 are built in the same run (AppImages, tar.gz archives, .deb and .rpm)
   and added to the release after the Windows job has made it, on the channels `linux-x86_64` and
   `linux-aarch64` (`linux-x64` / `linux-arm64` up to 0.8.1-beta.2, whose AppImages don't see later
   releases): see PORTING.md. Every file built (not the
   `releases.*.json` feeds) gets a build provenance attestation (`actions/attest`, before it is
   published; `gh attestation verify <file> --repo pmrochen/rustypad`). Then `virustotal.yml` (all in
   `scripts/virustotal.py`) looks the installers, portable zips, AppImages, archives, .deb and .rpm up on VirusTotal by
   the SHA-256 that GitHub lists, sends it those that it does not know, adds the
   report links to the end of the release notes (after `<!-- virustotal -->`: keep that part when
   editing the notes) and shows the x64 installer's report under Deployments › VirusTotal. It needs
   the `VT_API_KEY` secret (without it the job does nothing) and can be run by hand for an older tag.
   **Code signing** (Windows, from December 2026): the owner's Certum Open Source Code Signing
   certificate in the cloud (SimplySign, RSA 3072, issued to "Open Source Developer Paweł Mrocheń",
   renewed yearly). Job `build-windows` builds both programs with no secrets and read-only access; job
   `release` (GitHub environment `code-signing`, secrets `CERTUM_USERNAME` and `CERTUM_TOTP_SECRET`, the
   Base32 secret of the SimplySign app's QR code) logs Certum's SimplySign Desktop in on the runner
   with `jay0lee/certum-cloud-code-sign` (its code reviewed, pinned to a commit: update it only after
   reading the new code, as it gets the secret), and `vpk pack --signTemplate` signs every program it
   packs and both Setup.exe files with the SDK's x64 signtool, timestamped by `time.certum.pl`;
   `scripts/check_signatures.ps1` then stops the release if any program is unsigned. The attestations
   come after signing. Without the secrets the release is made unsigned, with a warning. Signing
   jobs share the concurrency group `certum-signing`, because overlapping SimplySign logins fail and
   repeated failures can lock the account. `sign-test.yml` (run by hand) signs an x64 build the same
   way without publishing anything and keeps the signed Setup.exe and zip as its artifact.
5. Installed copies check 30 s after start and every 2 h, download in the background, and apply at
   the next start or via About › Restart and update. On Windows both show rustypad's own splash window
   (`update_splash.rs`) while Velopack applies the update silently, instead of Velopack's progress
   box: at start-up `installer::startup` applies a waiting update itself (`apply_waiting_update`,
   after a look at the package folder's file names, so an ordinary start opens no package), and
   leaves it to Velopack, with its box, only when the window could not start. Not inside another app's package (see Known gaps).

CI (`.github/workflows/ci.yml`) runs on pushes to main and PRs: fmt, clippy, tests and the
translation check on Windows, release builds for x64 and ARM64, and on Linux x64 and ARM64 tests, a
release build and a start-up check (PORTING.md).

## Known gaps / next steps

- **Menus as popup windows** (December 2026, PR 15), on upstream GPUI: upstream's
  `WindowKind::PopUp` windows (no native anchored popups on Windows), one per level, made by
  `ctx_menu::sync_popups` outside the menu's updates. GPUI makes them in a later task: a level on its
  way counts as present (`Popups::opening`), and one that arrives after its menu closed or moved on is
  removed at once; closing the menu cancels those still on their way. `rp_win::popup`
  subclasses each to answer `WM_MOUSEACTIVATE` with `MA_NOACTIVATE` (GPUI answers `MA_ACTIVATE`, which
  would take the focus and the active look from the main window), sets rounded corners (Windows has
  three: `menu_metrics`' `panel_radius` under 2 gives square ones, under 6 small, about 4 px, else
  normal, about 8 px; `rp_win::popup::Corners::for_radius`), the
  thin frame Windows draws along them (gpui 0.3.0 hides it on every popup, `DWMWA_BORDER_COLOR` = none;
  without it the corners did not show either, December 2026). Its look is `ctx_menu::DIVIDER_FRAME`:
  `false` (the default, the owner's choice of 24 December 2026) the system's own colour, a darker
  see-through grey, and the in-window menus' `border_1` in `p.border`; `true` (PR 59) a lighter frame
  in the dividers' colour laid over the menu's background (`theme::menu_frame`; on Acrylic over the
  flat colour Windows gives an inactive window's Acrylic, #D3D3D3 / #545454, as the menus' windows
  are never active; the in-window menus' `border_1` in `p.divider`). A frame drawn by the menu inside the window cannot reach its edges:
  GPUI's popup has a strip of 1 px (at 100 %) on the left, right and bottom outside its client area,
  which the material fills. And the
  backdrop (GPUI is asked for Mica so it draws a transparent background). The main window keeps the
  keyboard and the click-away; another app taking the focus closes the menu. Levels keep to the
  display's work area (`window.bounds().origin` is the client area's screen origin). Upstream issue
  to watch: a second monitor of another DPI (such windows are placed wrong: zed PR 65002 is open). The
  1 px system border that upstream removed (zed PR 66680, in gpui 0.3.0) is the menus' frame, given back
  by `rp_win::popup::prepare`. The in-window menus remain
  (elsewhere than Windows, and with `RUSTYPAD_POPUP_MENUS=0`); the default is in `ctx_menu::popup_menus`.
- Per-document right-to-left reading order (Notepad's Ctrl+Right Shift) is not available: the
  editor aligns RTL paragraphs automatically, and the UI mirrors for Arabic and Hebrew (on Linux, long
  wrapped lines are misplaced: PORTING.md). On Windows with gpui 0.3.0 (December 2026) the editor
  shows Arabic and Hebrew right: letters joined, words and wrapped lines in order (with gpui-pre
  0.3.14 the letters were disconnected and the words reversed); but a short RTL line sits at the
  left edge, not the right.
- Printing (`print_dialog.rs`) was checked on Windows (December 2026) with Microsoft Print to PDF,
  a Brother colour laser (IPP class driver) and "Print using the system dialog…", which Windows 11
  shows as its modern print dialog. Text prints at the editor's font size (pixels × 0.75 pt) with
  the editor's Line spacing setting (Settings › Editor, in percent: 150 % by default, gpui-component's
  `EDITOR_LINE_HEIGHT`; a button sets Notepad's 130 %), or the font's own line height if taller.
  "Fit to page width" (the default, as in Firefox) shrinks the text so the longest line fits, down
  to half size, then wraps; "Scale" keeps the size and wraps. The header and footer keep the
  editor's size × 0.85 whatever the scale. Two-sided printing on paper is not checked yet. Printing
  on Linux (CUPS and Save to PDF, December 2026; not on macOS yet): PORTING.md, "Printing".
- **Started from inside another app's package** (Windows; January 2027, `other_packages.rs` in rp-app and rp-core,
  `rp_win::package`). A program inside an MSIX package (the Claude desktop app) can start rustypad inside that
  package. Windows then turns new files under `%LOCALAPPDATA%` and `%APPDATA%` to `%LOCALAPPDATA%\Packages\<package>\
  LocalCache\Local` and `…\Roaming`, which only that package sees and which go with that app. Up to 0.9.0-beta.2 the
  session, the recovery copies and the settings of such a run ended up there, missing at the next ordinary start.
  - *Leaving* (`leave`): first thing in `main`, before the log file is opened, rustypad starts itself again outside
    (`PROC_THREAD_ATTRIBUTE_DESKTOP_APP_POLICY`, breakaway on) with the same command line, folder and environment, and
    ends. So its process id is another one than the launch's, and a program that waits for the launch goes on at once.
    The helpers, `--export` and Velopack's hooks stay, as somebody waits for them and they keep no session.
    `RUSTYPAD_PACKAGE_STARTS` counts the tries; after two it stays in the package and says so in the log. Set it to 2 to
    keep a test copy in the package.
  - *Text from before* (`bring_back`): with the first window there, `Packages\*\LocalCache\Local\rustypad` is looked
    through in the background. Each unsaved text gets a new tab at the end, and a notice says so. A file that is open
    already is not opened twice: its text comes as an untitled tab. Settings and tabs without unsaved text are left.
  - *Never change or delete anything in the packages' folders.* What has come back is noted in
    `%LOCALAPPDATA%\rustypad\other-packages.json` by time and size, only once this copy's own session and recovery
    store have it, so a text comes back once, and again only when it has changed there.
  - To try it on any system: `<RUSTYPAD_CONFIG_DIR>/Packages/x/LocalCache/Local/rustypad` with `session.json` and
    `backup/1.txt` (`rp_core::paths::packages_dir`).
  - *When Windows redirects*: in a test with a dummy folder, files were redirected when the package's storage already had
    a folder of that name, and not when only the real one existed. A child process stays in the package
    only if its parent's process tree prevents breakaway; by default it leaves.
  - *Checked* on Windows 11 (build 26300, x64, debug build, 1 January 2027) with `Invoke-CommandInDesktopPackage
    -PreventBreakaway` and the Claude package, which keeps a start in there: one new process is enough, the first one ends
    after 40 ms; Polish and relative paths, a second launch, `--export`'s exit codes, an untitled text back once. The
    search takes about 65 ms for 149 packages, in the background. Edited files and open ones on Linux only. Not checked:
    files that Windows really redirected, a start by the Claude app itself, whether the window comes to the
    front, a release build, ARM64, Narrator and NVDA.
  - *Updates*: inside a package none is checked for, downloaded or
    applied (`installer::applies_at_start`, `State::InOtherApp`), because it could delete the installed
    `current` and put the new one in the package's folder (rustyfiles issue 2022).
- **Vendored crates (temporary)**: `vendor/` holds patched copies of five crates.io crates, used
  through the workspace's `[patch.crates-io]` and excluded from the workspace. Each stays only until
  its fix is released upstream; its `VENDORED.md` says what changed and when to drop it. Changes are
  marked with `rustypad` comments. When a copy can go, delete its folder and its `[patch.crates-io]`
  line. Cargo warns that a patch is unused once the dependency moves to another version.
  - *Updating the other dependencies*: a plain `cargo update` also moves gpui-kit past the vendored
    gpui-component as soon as a newer one is out (the copy then goes unused, with only a warning), and ureq
    to 3.6, whose TLS comes from aws-lc-rs instead of ring: a new C build with CMake. ureq is held at 3.5.2
    in `Cargo.lock`: put it back with `cargo update ureq --precise 3.5.2`, or name the crates to update.
  - *Held back on purpose* (December 2026), because GPUI 0.3.0 and its crates use the older one and a newer
    one would be built beside it: windows 0.62 with windows-registry 0.6, dirs 6 (7 changes nothing rustypad
    uses), ashpd 0.13, x11rb 0.13. They go up with GPUI. similar 2 goes up with gpui-component: 3 is up to 30
    times faster on heavily changed files, but adds 0.8 MB to the program (`fast` build), for the change markers only.
  - `vendor/velopack` (1.2.161): update checks trust the Windows
    certificate store (ureq's platform verifier), so they work behind proxies and company networks
    that add their own root certificate. A delta's download progress is
    passed on instead of 0 % until it arrives. On Linux, UpdateNix runs from a copy outside the
    AppImage's mount, so that the old version's mount can go (PORTING.md, "Self-update"). Moving to a newer Velopack means vendoring it again
    with the same changes, keeping `VPK_VERSION` in `release.yml` in step.
  - `vendor/accesskit_windows` (0.34.0, through `gpui_platform_windows` 0.3.0, which asks for `^0.34`), two changes. 1)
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
    fixes and GPUI uses them; if GPUI moves to another `accesskit_windows` first (gpui-pre >= 0.3.15
    took ^0.35.2, official gpui 0.3.0 still takes ^0.34), vendor that version with the same changes;
    the same changes apply to 0.35.3 without conflicts (checked December 2026). Dropping
    it with only the panic fixed upstream loses the shortcuts in UIA (screen readers no longer say
    them) unless they go back into the descriptions.
  - `vendor/markdown` (markdown-rs 1.0.0, through gpui-base, the Markdown preview): `EditMap::add`
    looks up the edit already at a place in a `BTreeMap` instead of scanning all edits, which made a
    document with many table cells parse in quadratic time (2 MB: 21 s, now 1 s; see "Preview
    timings"). markdown-rs' own tests of the 1.0.0 tag (the 41 files without MDX/serde, 2,186
    assertions with the CommonMark spec) pass on it, unchanged. They are not packaged with the
    crate: fetch them one by one from raw.githubusercontent.com (codeload and api.github.com are
    refused by the sandbox's network), keep them unmodified in their own folder and build them from
    a separate crate of your own that names each file in a `[[test]]` with `path`, with
    `pretty_assertions = "1"` as upstream; run the same against crates.io's `markdown = "=1.0.0"`
    for a baseline. The copy goes once markdown-rs releases a fix (issue 113; PR 197 is the same
    change, PR 233 another) and gpui-base uses that release.
  - `vendor/gpui-component` (1.2.0, through gpui-kit, the editor), five changes. 1) In
    `src/theme/mono_font.rs` (December 2026): at
    `init` gpui-component checks that its default monospace family (Consolas on Windows) is installed
    by comparing it with a family that cannot exist, and on Windows each family that fails to load
    reloads the system font collection (`gpui_platform_windows` 0.3.0), four times for that one with
    GPUI's fallbacks: 71 ms of every start-up, which made 1.0 start slower than 0.11. A family that
    resolved to itself now counts as installed without that lookup. Start-up until the window is on
    screen (release builds, a new profile, median of 15): 278 ms with gpui-kit 0.11, 312 ms with 1.0,
    235 ms with the change. 2) In `src/title_bar.rs`: `TitleBar::window_control_width`, for the 45 px wide
    window buttons; without the copy rustypad would draw the three itself (`window_controls(false)`).
    3) Its `highlight_code` is public, for the code blocks of the printed preview and of the HTML export,
    without which they are in one colour. 4) Its syntect highlighter tells the editor which text is a string or
    a comment (`syntax_contexts`), so that matching brackets passes over the brackets in it. 5) `highlight_code` parses a large
    text in several threads (`parse_in_parts`), the result being that of one pass. The copy goes once
    gpui-kit has fixed the font check; moving to another gpui-kit before that means vendoring that version again
    with the five changes. Up to 1.1.0 there
    was another, one background highlighting pass at a time; 1.2.0 highlights only what an edit changed
    ("After the move to gpui-kit 1.2").
  - `vendor/gpui-base` (1.2.0, through gpui-kit, the editor), three changes. 1) Word wrap no longer freezes the
    window after a large edit (a paste, Sort lines, another letter case) or with a line of several megabytes (a minified
    file). An edit wraps its first 64 KB, the lines after that wait for the next frames as after a new width, and a
    line of 64 KB or more is wrapped in pieces (`text_wrapper/long_lines.rs`). Until then their rows are estimated, as
    under "Wrapping over frames" below. Opening a line of 3.4 MB froze the window for 420 ms, now 10 ms; sorting
    250,000 lines 2.6 s, now 0.66 s (Windows, `fast`; more in its `VENDORED.md`). 2) A selection stays in sight, paler, in a
    window that is not active: in the editor, the small boxes and the Markdown preview. 3) `EditorState::can_undo` and
    `can_redo`, for the menus and the toolbar. Without the copy, give `DocState` and the toolbar another answer for these
    two (it does not build otherwise), and the editor its paler selection (commit `6027f63` has it as a decoration).
- Testing the UI on Windows from a script: when the desktop is locked, SendInput and screen capture
  are refused, but UI Automation still works. The app exposes its tree (title-bar Close, menu bar,
  menu items, the editor); the app's questions (`question.rs`, drawn in the window) and the Print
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
  Narrator or NVDA): gaps left are in gpui-component. Up to 0.11 its `Dialog` passed no name to the
  base dialog, so Go to line was an unnamed dialog (its box is named); 1.0 names a dialog by a
  plain-text `title`: Go to line is now a dialog named "Go to line" (checked with a UIA client,
  December 2026);
  the items of its dropdown menus (Settings' lists) have no Invoke (the keyboard works), and their places no count,
  as it is set on the item (`menu_item.rs`; "1" instead of "1 of 3", January 2027); a Settings
  list opens for a screen reader by `settings_view::press`, a click where the button is drawn, as
  GPUI does for a Click without a handler. The command palette keeps the keyboard in its box, so the
  chosen entry is announced through a live region rather than as the focus. A question (`question.rs`)
  is a dialog named by its title and described by its message; its buttons take the keyboard one by one. The Print dialog keeps the keyboard on itself too: its
  fields are combo boxes (Expand opens their lists, which take the focus), the page shown in the
  preview is a live region. Tab stays in it, in the PDF export's, Settings, the command palette and the app's menus and lists, as
  each is a focus trap (gpui-base's `focus_trap`): without one, Tab went on to the editor under the
  dialog and the next one typed into the document. In the Print dialog Tab goes only between the text boxes,
  as its other controls take no focus. Static text (a card's
  words, About) is heard through the controls' names and descriptions, not as text of its own.
- **Known issue on Linux: the editor and the print preview draw a variable font at its default
  weight** (Cascadia Mono and Ubuntu Mono with Font weight 700 look Regular), while printing uses the
  real weight. GPUI's `gpui_renderer_wgpu` 0.3.0 loads every face at Normal; fixed upstream in gpui
  PR 359 (issue 122, merged 12 December 2026), not released yet: update GPUI when it is (PORTING.md,
  "Printing").
- **Linux and macOS ports**: what is done, how Linux ships, what is left to build and to check on
  real machines, and the macOS plan are in PORTING.md.
- **JSON** (January 2027, `rp_core::json`): serde_json only tells whether a text is JSON. Its `Value` sorts keys,
  drops equal ones and rounds numbers, so Format JSON (`format`) moves white space and nothing else, and the preview,
  the printed tree and the exported one are made from a `Value` of our own, which keeps everything as written. A
  child's path has its key escaped as in a JSON Pointer (`Child::step`).
- Minimap blocks are monochrome (comments tinted), not syntax-coloured.
- **Selection in an inactive window** (December 2026; January 2027 in the small boxes and the Markdown preview too): at
  half strength everywhere, from the vendored gpui-base (`selection_color`), which paints none otherwise. Without the
  copy it is gone from the editor as well.
- A **debug build** ends when a Markdown preview opens (seen with one test file, December 2026): GPUI
  asserts that no two accessibility nodes share an id, and a release build leaves the second one out.
  The duplicate node is not looked into yet.
- **Undo, Redo, Fold all and Unfold all** are grayed out when they would do nothing (`DocState`, the toolbar): the first
  two ask the vendored gpui-base (`can_undo`, `can_redo`), the others `display_map().folded_ranges()`. Folded blocks come
  back with the session (`TabSession::folds`) unless the file changed meanwhile; in a text over 64 KB the highlighter finds
  what can be folded only after the text shows, so the text at the top is put back once more (`Document::settle_folds`).
- **Preview timings** (December 2026, Linux sandbox, `--profile fast`, software rendering; a desktop
  is likely faster). Time from a keystroke to the frame that shows it, with the preview off: 2–7 ms.
  - Before: the Markdown view was not virtualised and was laid out in full every frame (35 ms at
    50 KB, 190 ms at 200 KB, 490 ms at 500 KB, 910 ms at 1 MB). The CSV table (2,000 rows) and the
    JSON tree (5,000 nodes) were parsed and built again every frame: 100–120 ms for CSV from 200 KB
    to 2 MB, 61 ms for JSON at 200 KB, 168 ms at 1 MB (up to 640 ms).
  - Now (kept per document, parsed only after an edit, rows drawn only in sight): 3–8 ms for
    Markdown up to 2 MB, 4–10 ms for CSV up to 2 MB, 4 ms (200 KB) and 17 ms (1.6 MB) for JSON. The
    table and the tree show up to 50,000 rows / nodes.
  - Refresh: up to 64 KB at once; a larger text once typing pauses for 300 ms + 1 ms per 2 KB (0.4 s
    at 200 KB, 0.55 s at 500 KB, 0.8 s at 1 MB, 1.3 s at 2 MB), about as long as the Markdown parse
    after it now takes. Notepad Pro's 1 ms per 500 bytes (0.7 s, 1.3 s, 2.3 s, 4.5 s) was used
    while markdown-rs parsed slowly. After a burst of typing (with the vendored `markdown`), the last
    edit shows after 0.5 s at 200 KB (0.8 s with Notepad Pro's delay), 0.9 s at 500 KB (1.7 s),
    1.6 s at 1 MB (2.9 s), and 9.6 s at 2 MB (10.5 s) with syntax highlighting on, 2.6 s with it off
    (before the vendored gpui-component; with it, 1.4 s at 1 MB and 2.8 s at 2 MB).
  - *The editor's highlighting no longer slows the preview on large files.* Up to gpui-kit 1.1 each pause in
    typing started a parse of the whole text (8.5 s for 1 MB of Markdown), and the preview waited behind them;
    since 1.2 only what an edit changed is parsed ("After the move to gpui-kit 1.2").
  - Markdown parsing grows faster than the text: first parse 0.1–0.6 s up to 500 KB, 3–4 s at 1 MB,
    21–25 s at 2 MB (with or without code blocks; `rp_core::markdown::prepare` adds 14 ms at 2 MB).
    Nearly all of it was the `markdown` crate's (markdown-rs 1.0.0) `to_mdast`, not gpui-base's own
    work, and only with GitHub tables on: each table cell adds edits to one `EditMap` for the whole
    document, and `EditMap::add` (`src/util/edit_map.rs`, `add_impl`) scanned all earlier edits for
    one at the same place, so the time grew with the square of the number of table cells. The
    vendored copy (`vendor/markdown`) looks the place up in a `BTreeMap`: `to_mdast` alone takes
    0.47 s at 1 MB and 0.94 s at 2 MB instead of 3–5 s and 21 s, with the same syntax trees.
    Upstream: markdown-rs issue 113 (open), the same fix in PR 197 (open, not reviewed; alternatives
    PR 217, PR 233, issue 227); main still scans (December 2026). In the app with the vendored copy:
    first parse 0.1 s (200 KB), 0.2 s (500 KB), 0.5 s (1 MB), 1.3 s (2 MB) instead of 0.1–0.6 s,
    3.8 s and 24.6 s; a burst's last edit shows after 0.8 s, 1.7 s, 2.9 s and 10.5 s (5.8 s and 33 s
    before at 1 and 2 MB), now mostly the refresh delay. gpui-base finishes a parse it has started even when a newer text comes, then
    throws the result away; so a newer text waits until the running parse lands (`MdView::parsed`),
    which shows that result instead of nothing (editing 1 MB in bursts with 3 s pauses: 4 updates
    instead of 3, the last 6.4 s after the last edit instead of 7.5 s).
  - With syntax highlighting on, the editor's re-highlighting keeps the UI thread busy enough that a
    finished Markdown parse is shown only when typing pauses, even at 50 KB (with highlighting off,
    each edit shows about 25–30 ms after it).
  - The preview's limit is 2 MiB (`preview::MAX_BYTES`; Notepad Pro's is 300,000 characters).
- Markdown preview details: Obsidian's fold sign (`[!tip]-`) is accepted but the alert is always shown
  open; a link to another file's `#heading` opens the file without scrolling to the heading; copying a
  selection from the preview copies the rendered text (footnote numbers, the front matter table).
- **Print the preview** (December 2026): the Print dialog of a document that has a preview has the switch
  "Print the preview" under the destination. It starts as the tab's preview is (`Document::preview_on`),
  is not remembered, and changes the pages on the left at once. On: the pages show what the preview shows.
  - *Layout*: `rp_core::print::rich` cuts the blocks into strips that are never split (a line, a table's
    row) and fills pages with them. Headings stay with what follows, no line of a paragraph is alone at a
    page's edge, a table's head comes again on every page. The sizes and gaps are gpui-base's (`text/node.rs`,
    `text/style.rs`) and `preview.rs`'s, a pixel being 1/96 inch: change them in both places.
  - *Pages are lists of `print::Item`* (text, filled areas, frames, lines, pictures) for the dialog, GDI
    and the PDF; `Text::font` counts in the job's list of fonts (`rich::faces`, 0 the editor's).
  - *Unlike the screen*: always the light theme's colours (paper is white), hairlines darker; what the
    screen scrolls or cuts wraps (code, table cells, long JSON values). "Fit to page width" shrinks only a
    CSV table, down to half size; columns that do not fit then go on on further pages. "Scale" scales all.
    Black and white prints text black and the rest grey. Line numbers and "Print selection only" are
    grayed out. "Current page" is the cursor's block; a JSON tree has none.
  - *Fonts*: the preview's text in the UI's font, on Windows Segoe UI (GDI cannot print Segoe UI Variable
    at every weight; its semibold is GDI's family "Segoe UI Semibold").
  - *Windows, `rp_win::print::dwrite`* (plain text too): letters the font does not have (Chinese, symbols)
    come from the font DirectWrite chooses, as on the screen, not from GDI's linked fonts, which mixed two
    in one sentence; emoji are drawn in colour by Direct2D as small pictures (GDI prints outlines). Not
    for right-to-left text, and an emoji among Arabic or Hebrew letters stays an outline.
  - *Widths* (plain text too): letters drawn in groups (Thai, the scripts of India, joined emoji) are
    measured a group at a time (`rich::stretches`, `Measured::stretch`). The sum of their characters'
    widths is wrong, and on Windows a glyph's place has its own shift in it.
  - Right-to-left lines: GDI and DirectWrite lay out a piece of text from the left, so `rich::draw_segment`
    puts the signs at the ends of Arabic and Hebrew words into items of their own.
  - A text over 64 KB, and Markdown with pictures, is made ready in the background: "Preparing the
    pages…", Print waits. When there is no preview (over 2 MiB, not valid JSON, empty) the switch is off and
    grayed out with the reason, and the text prints.
  - In black and white the dialog's pages still show emoji in colour (GPUI draws them); paper does not.
  - *Not done*: web pictures show their description, as in the preview.
- **PDF files** (December 2026): `rp_win::print::pdf` writes them on Windows too, for File › Export and
  Linux's "Save to PDF" and CUPS. Up to 0.8.1 Windows' export went through Microsoft Print to PDF, which can have
  neither links nor an outline and made about 5.5 pages a second. The Print dialog on Windows still
  prints to that printer through GDI when it is chosen, without links.
  - *Links and headings* are `print::Item`s that are not seen (`Link`, `Place`, `Heading`), so they move with
    the pages' items (pages per sheet, scale); the dialog and GDI pass over them. `print_preview.rs` finds a
    link's target (`Markdown::link`: `#id` as the preview's `scroll_to` does, reference links by their
    definitions), `rich.rs` its area on each line and the places, `print/nav.rs` writes them. A link whose
    place is not among the printed pages is left out.
  - *Addresses* (`print::uri`): scripts and `data:` are left out; a link to another file stays as written, so
    it is looked for from the PDF's folder, in viewers that follow such links.
  - *The outline* shows the first two levels at once. Only Markdown previews have one.
  - *Fonts on Windows* come from DirectWrite (`print/dwrite.rs`, `System`): the family's file at its weight,
    and for each letter it does not have the font the screen would take. Emoji (Segoe UI Emoji, coloured layers,
    which a PDF cannot embed) are drawn by Direct2D as pictures that name their characters.
  - *Which signs are emoji* (⚠️, ✔, ❤️ and the other older ones too): on Windows what DirectWrite shows in colour,
    as the editor; on Linux Unicode's rules (`pdf::emoji_ranges`).
  - *Text to copy and search*: each glyph is mapped to its characters (ToUnicode); where that is not enough
    (Hindi's vowels, marks over Latin letters) the text is written beside the glyphs (ActualText). Read back
    with poppler, PDFium (Chrome) and MuPDF, which differ: change this only with all three. Known gaps: Hebrew
    and Arabic *with vowel signs* come out with the signs beside the wrong letter in some readers, PDFium
    puts a space into some Hindi words, and Persian's zero-width joiners are left out.
- **Export to HTML** (December 2026). Every document has a page (`HtmlSource::page` in export.rs), nothing is
  refused. *Markdown*: `rp_core::markdown::html`
  parses `prepare`'s text with the preview's own `markdown` crate and writes the page itself from the syntax
  tree, because the crate's `to_html` has no heading ids, alerts or coloured code. The page is one file: its CSS inside
  (`page.css`: GitHub's colours, light and dark by the browser's setting, a print style), code as classes
  with the colours of both themes, pictures from the disk as `data:` URLs (only files that are pictures by
  their content, up to 32 MB each; `<img>` and `<source>` in the document's HTML too), web pictures by
  their address. Links to other files stay as written, so they work from the document's folder.
  - *Safety*: the document's HTML is kept, but the page's Content-Security-Policy forbids scripts (tags,
    `onclick`, `javascript:`), and GFM's filtered tags and `<base>`, `<meta>`, `<link>`, `<object>`… are shown as text.
  - *Code and plain text* (`rp_core::html::source_page`): the highlighter's classes; no colours in a text over
    the Large files setting. Line numbers as the editor's setting (never in plain text), each line an element
    whose number the style sheet draws, so that it is not copied. Long lines wrap.
  - *CSV and TSV* (`table_page`): all rows, not only the preview's 50,000. *JSON* (`tree_page`): `<details>`
    elements, open as the preview's nodes are; one that is not valid is exported as code.
  - *Large pages* (Chromium, this sandbox): 1 MB of Rust shows after 1.4 s, 100,000 rows after 4 s, 3.7 MB of
    JSON after 5 s. Never put `dir="auto"` on the body: Chromium looks for the first letter again with each
    element it reads, which took over 30 s for that table (`html::direction` writes `ltr` or `rtl`).
  - *Time to make one* (Windows 11 x64, `--profile fast`, January 2027): 2 MB of Rust 3 s (9 s before its colours were
    worked out in several threads, the page the same to the byte).
  - *Colours*: each theme's rules are in a media query of their own. A name with a colour in the light theme
    only (`variable`) otherwise keeps it in the dark one, nearly black.
  - **Copy and Cut** (`export::copy`, before the editor's own, which put only text on the clipboard) add the
    selection as HTML: Markdown, CSV and TSV always, code with the setting Copy code with colors
    (`copy_code_colors`, off by default), plain text never. The owner's choice (December 2026), instead of
    a separate command Copy as HTML, which was never released.
    - *When*: Copy waits up to 40 ms for the HTML, so that the clipboard is set once. If it takes longer, the
      text is there at once and the HTML is added when it is ready, unless something else was copied. Over
      2 MB, and in a file over the Large files setting, only the text is copied.
    - *Looks* (`HtmlSource::fragment`) are on the elements, always the light theme's, as mail programs drop
      style sheets. Code is highlighted from the document's start, so that a selection inside a comment is
      coloured right. A piece of one line has no element of its own line, to be pasted within a sentence.
      CSV is a table, JSON coloured code (a tree cannot be pasted). Local pictures go in as `data:` URLs.
    - *Text only*, although the document is Markdown or CSV: a word without formatting, a part of one cell,
      and what would show nothing (a comment, a link's definition). HTML would only bring the target
      program's default font, or paste nothing.
    - *Markdown* (`markdown::html::parts`): a selection inside code is code, not Markdown (`__init__` would
      turn bold). It finds reference links defined elsewhere in the document; links inside the document and
      to other files are left as text; `on…` attributes and `javascript:` addresses are taken out (no page's
      policy protects the place it is pasted into).
  - *The clipboard* (`rp_win::clipboard`): "HTML Format" and text on Windows; on Linux see PORTING.md. On X11
    HTML over the server's largest request (16 MB) is left out.
  - *Checked* (24 December 2026): pasted into LibreOffice Writer on Linux (x86_64) and into an editable page in
    Edge on Windows 11 (x64), the clipboard's bytes read back on both. Not checked: Word, Excel and Outlook,
    ARM64, and on Windows the code, CSV and JSON pages through the save dialog (made without it, they are right).
- **Export from the command line** (December 2026): `rustypad --export pdf|html [--output FILE|FOLDER]
  [--force] [--encoding LABEL] FILE...` makes the files File › Export makes.
  - It is a process of its own without a window: GPUI's app is never started, so it needs no display and no
    graphics card. Only GPUI's text system is taken from the platform (`cli_export::Pages`); on Windows
    from the windowed platform, whose construction opens nothing, because the headless one measures no text.
    So keep the export code callable without a `Window`, an `App` or a `Document`: `HtmlSource`,
    `print_preview::Content::whole`, `print_pages`.
  - An existing file is replaced only with `--force` (most names are made up, not typed: `index.js` would take
    the place of `index.html`), and never the document itself. An unknown option is an error there, while
    opening files only logs it. Wrong options are explained in English, the rest in the UI's language.
  - The PDF options are those last chosen in the export's dialog; there are no options for them.
  - rustypad.exe is a program with windows, so on Windows it writes to the console it was started from
    (`rp_win::system::attach_console`), and PowerShell does not wait for it unless
    its output is piped (README); a batch file waits. It fills in `*` and `?` itself there
    (`cli::expand_wildcards`), as neither cmd nor PowerShell does.
  - Checked on Windows 11 x64 (24 December 2026, Windows PowerShell 5.1 and cmd): output, exit codes,
    redirection, a console of its own, Polish file names, wildcards, the pages' look with emoji, the links and
    outline in the PDF. Not checked: PowerShell 7, ARM64.
- **Math expressions** (December 2026, PR 91): `rp_core::calc`
  on the crate exmex (its only dependencies, regex and smallvec, were in the tree; +0.15 MB in a `fast` build).
  - *Never give exmex a text that is not known to be an expression*: its parser can panic (`2+{`), which ends the
    app. `normalize` reads the text itself and writes exmex a plain one: functions of several arguments as nested
    operators, a space after each number, nothing implied. A new spelling or function goes there (`function`) and,
    when it is a new calculation, into `Operators`. `no_text_makes_it_panic` tries random texts.
  - *Rules*: Excel's (`log` is decimal, `%` after a number, the remainder with the divisor's sign), but
    `atan2(y; x)` has the programming languages' order. Powers have a setting (`power_rules`, the owner's
    wish): Excel's (the default: `-2^2` is 4, `2^3^2` is 64), which are exmex's own, or programming languages'
    (-4 and 512), for which `normalize` writes parentheses around each power (`powers_open`).
  - *A line that starts with `=`* (`evaluate_lines`, on by default): its result shows without a pause exactly
    when Enter would put it in place (`line_to_resolve` decides both), so also for `=42`. Escape hides it and
    leaves Enter to the editor until the text changes, on every line (`Offer::dismissed`). A click puts the
    result in place without the new line that Enter starts. Undo brings such a line back with the cursor at its
    end, not selected (the owner's choice; since January 2027 as every edit made by rustypad, `Document::apply_edit`), so that a second Enter
    evaluates it again instead of deleting it; so it does a line evaluated by the command.
  - *`1,500`* is 1.5 or 1500: as another number of the expression tells (`1,500+2,5`, `1,500*2.5`), else by the
    system's decimal separator (`rp_win::system::decimal_comma`; the owner's choice). On Windows that is the
    regional format, not the display language `sys_locale` gives. `1.500` is always 1.5.
  - *Over a selection* no key is taken from the editor but Escape (Tab was, in the first version; the owner
    did not want it): the result names the command's shortcut, or none when it has none. Offered only when
    something is calculated, and not for what looks like a date, a post code or a telephone number
    (`Outcome::worth_offering`).
  - *Checked on Windows 11* (build 26300, x64, 150 %, Polish layout, 30 December 2026; posted messages, UI
    Automation, and real keys for Alt+=, dead keys and the emoji panel): all of the above (`1,500` with a Polish
    regional format and an English display language), both settings after a restart, the result's place, Light
    and Dark. Not checked: undo after the command on a line (Linux only), a regional format with a decimal
    point, Narrator and NVDA by ear (the result is a live region, announced again at each key that gives one,
    which may be a lot), ARM64, right-to-left text, East Asian input methods.
- **Expression evaluator** (December 2026): `evaluator.rs` on `rp_core::calc`, `rp_win::hotkey` and
  `rp_win::quick_window`. Its page in Settings has a switch (`evaluator`, on by default), the shortcut
  (`evaluator_shortcut`) and Rules for powers, the editor's own setting shown a second time (`power_rules_card`).
  - *Its window is not one of rustypad's*: it is no reason for the process to stay or to save a session. Ask
    `app::no_windows`, never `cx.windows().is_empty()`.
  - *The shortcut* (`rp_core::keymap::global_keys`) needs Ctrl, Alt or the Windows key, or is an F key. When
    another app has it, a note under its card says so (`hotkey::Event::Works`). While Settings waits for new
    keys the system still keeps the present ones from every window, so `evaluator_keys_kept` takes them.
    A refused shortcut is tried again every 10 s, as the other app may have ended. AltGr counts as Ctrl+Alt
    on Windows, so AltGr+= opens it too.
  - *It closes when it loses the keyboard*, asked of the system (`quick_window::has_keyboard`), as GPUI is also told so
    when a desktop only borrows the keyboard. Enter, Esc and the × give the keyboard back to the app before.
  - *Text from the clipboard* (`calc::only_line`) is any one line with a result, a plain number too, and is
    selected, so that typing takes its place. Enter without a result does nothing.
  - *Look*: the result is in the accent colour, and Copy is an icon in one column with the × (the owner's choices).
  - *Screen readers on Windows*: `quick_window::tell_active` says once more that the window is in front, without which UI
    Automation named the window as focused, not the box. Then Grammarly sees the box as well and puts its button
    beside its right end, for which there is room (`CLOSE_ROOM`), as it covered the ×.
  - *Where*: the lower middle of the screen that has the pointer. On Windows a second monitor of another DPI is
    likely wrong (as the menus' windows). With X11 and a compositor that knows `_GTK_FRAME_EXTENTS` (xfwm4, Mutter,
    KWin) it has round corners and a shadow of its own, otherwise square ones. Wayland and macOS: hidden (PORTING.md).
  - *Checked* on Linux (x86_64, X11 in the sandbox, with xfwm4 and openbox) and Windows 11 (build 26300, x64, 150 %,
    one monitor, Polish layout, real keys and UI Automation, 31 December 2026): all of this, Light and Dark, in the
    background with unsaved text, a shortcut another app has; Arabic on Linux only. On Windows the window is there
    20 ms after the key and drawn after 40 to 60 ms (debug build); once its first frame had only the frame and the
    shadow. Not checked: a second monitor, other scalings, ARM64, other
    keyboard layouts, Narrator and NVDA, real Linux desktops.
- **Home page** (December 2026): a tab (`TabKind::Home`, one a window) drawn by `home.rs` from `Workspace::home`,
  a plain struct, as an entity would be read inside the workspace's own update.
  - *When* (`lib.rs`, `WindowInit::Home`): a start, a later launch or the tray's Open without files and without saved
    tabs, and always with Startup settings on "Open the Home page" (`newtab` in the settings file, as when it opened an
    empty document). `--new-window`, File › New window and the tray's New window still open an empty document,
    and a file given opens without Home. The session keeps Home with its place among the tabs (`TabSession::home`).
    rustypad up to 0.9 leaves such a tab out.
  - *Quick setup* (`setups`): the switches change the same settings as Settings does. Two stand for more than one:
    Auto Save (on: after a delay) and Start with Windows (`Settings::set_always_running`: also Keep running in the
    background, the owner's meaning). "3 / 8" counts those switched on, and the theme when it is not the system's. The
    × is `Settings::quick_setup`; Settings › Help and tips shows it again (`crate::ShowQuickSetup`).
  - *Recent files*: when each was opened is in `Settings::recent_opened`, beside `recent_files`, so that older
    versions still read the list; a file opened before has "—". Sizes and creation times are read in the background,
    one file after the other, as a drive may be away. A file without a creation time is in no filter but All; one that
    is gone is dimmed.
  - *Date format and Size format* (Settings › General, the owner's request; rustyfiles' titles and choices, its page
    Language and region). The defaults are Application (up to a day by age: "Just now", "5 min ago", "3 h ago"; then
    the system's format, `rp_win::system::short_date_time`) and Binary, IEC names. An age changes by itself, so the page
    draws itself again when the next one does (`wind_clock`), and never otherwise. Arabic and Hebrew texts with "1 KB ="
    in them have a left-to-right mark before the 1. Checked on Linux (x86_64; Polish and American dates) and Windows 11
    (x64, 150 %, Polish dates, posted input and UI Automation), Light and Dark, no text cut in any of the 21 languages.
    In Arabic and Hebrew on Windows the words of the date's description and of the size's value are out of order,
    likely GPUI's (right-to-left texts with other letters or numbers in them; "Known issue: a long right-to-left
    paragraph"), not traced. Not checked: a 12-hour regional format on Windows, ARM64, Narrator and NVDA.
  - *Controls* are Settings' (`stop`, `sw`, `theme_field`), which scroll the page they are on into sight: a page of its
    own wraps its making in `settings_view::in_page(scroll, …)`.
  - *Start-up* (Linux sandbox, `--profile fast`, median of 10): drawn 291 ms after the start with six recent
    files, an empty document after 280 ms, the difference within the runs' spread.
  - An element takes `hover` and `active` only once: GPUI's debug assertion ends the app at the second one.
  - A recent file that is gone opens as an empty tab with its name, as from File › Recent.
  - *Checked* on Linux (x86_64, X11 in the sandbox) and Windows 11 (build 26300, x64, 150 %, Polish regional format,
    posted input and UI Automation on a hidden desktop), debug builds, 31 December 2026: each switch, the recent files'
    ticks, filter and removal, the ways to start, the session, the keyboard alone, Light and Dark, 480 px wide; Arabic on
    Linux only, Mica, Solid and the tray (its message) on Windows only. Not checked: a real sign-in with Start with
    Windows on, Narrator and NVDA, other scalings, ARM64, a real Linux desktop.
- **Postponed until after 1.0.0** (the owner's decision, 25 December 2026). Do not start on either
  before 1.0.0 is out, and ask the owner before starting then:
  - **Autocorrect on Linux.** Nothing technical is in the way: noticing a finished word and replacing
    it is shared code, only `rp_win::spell::auto_correction` has nothing to answer with there. Windows
    says which corrections it is sure of; Linux has no such list, and Hunspell gives suggestions only.
    Taking the first suggestion is too risky: with Harper's it put in a wrong word for 18–54 % of
    misspellings (docs/harper-plan-notes.md, Appendix A). The suggestion to build then:
    - a small list of our own with unmistakable typos only, for English and Polish;
    - people can add their own entries; the other languages start with only those;
    - each entry is checked against the installed dictionary, so that a correctly spelled word is never
      changed;
    - off by default, as on Windows.
  - **Grammar checking with Harper** (English only, off by default). The plan, with the owner's
    decisions, the measurements and the open questions, is in docs/harper-plan-notes.md.
- **Possible future enhancements** (not done; ask the owner first):
  - Task-list checkboxes in the Markdown preview that tick `[ ]` / `[x]` in the source (gpui-base's
    `on_task_toggle`), as an edit of the document that Undo can take back.
  - Web pictures and badges (`https://` images) in the Markdown preview. They need an HTTP client in
    the app (a new dependency of weight) and requests to other servers when a file is opened, which
    matters for privacy; if added, opt-in and off by default. Today only local and `data:` pictures show.
  - The tray icon's menu on Windows in the look of the in-app menus (rows, icons, corners, material, Compact
    menus), in rustypad's theme instead of Windows' app mode (the owner's idea, December 2026, left for
    later). `ctx_menu` relies on a rustypad window for the keyboard, the click elsewhere that closes it and
    screen readers, and in the background there is none: the menu needs a window of its own for these, opened
    above the icon at its monitor's scaling. Measure first how long it takes to show with no window open.
    Not on Linux: the desktop's panel draws the menu there.
- Checked on Windows by the owner (December 2026): spell checking (including the underlines of a
  recovered unsaved file after a restart), Autocorrect (with an entry added to the system's
  `default.acl`), and Velopack updates (0.1.0 → 0.2.0, and ARM64 0.3.0 → 0.4.0 with the vendored
  Velopack and a delta package). Still to check on a real Windows machine: an x64 update on the
  `win-x64` channel (first possible from 0.4.0 to the next release) and the file associations.
- Autocorrect with `ComprehensiveCheck` and the batched underlines (`check_ranges`), checked on
  Windows 11 (build 26300, 18 December 2026; debug build, en-US and pl-PL dictionaries, nothing in
  `default.acl`), typing with SendInput: `teh recieve adn becuase thier seperate accross ` gives
  `teh receive adn because their separate across `, as Notepad does; one Ctrl+Z after a correction
  brings the typed word back (selected then; since January 2027 the cursor is where it was); "Recieve" and "Thier" at the start of a line become "Receive" and
  "Their" (Windows is sure only of the word in small letters, so `Service::replacement` asks again
  with a small first letter, only for a word Windows flags, so "Paris" stays); in pl-PL "wogóle" becomes "w ogóle" and "Wogóle" "W ogóle"; a
  paragraph with nine typos typed at 21 to 1,400 characters a second is corrected in order, and is
  right 0–41 ms after the last key. Underlines: prose and the comments of a Markdown code block and
  of a .rs file are underlined, a misspelled two-word string only with "Check strings in code" on.
  The Windows-only test `windows_corrects_what_it_is_sure_of` (rp-win) passes with en-US installed.
- Suggestions asked for when the menu opens, checked on Windows 11 (build 26300.10253, 18 December
  2026; release build, en-US, driven with SendInput). The spelling check no longer asks
  `ISpellChecker::Suggest` for every flagged word after each pause in typing (7–11 ms a word: 8.3 s
  over README, CLAUDE.md and PORTING.md); the right-click menu asks for the word it opens on, off the
  UI thread, and opens when they come (`ctx_menu::open_editor_menu`; the last 256 words' are kept in
  `rp_win::spell`). Measured: the check of those three files in one file (96 KB, about 490 flagged
  words) takes 132–152 ms (12 checks, at opening and after pauses in typing) instead of about 8 s. A
  right-click on a misspelled word shows Windows' suggestions ("mispeled": misspelled, misplead;
  "computr": computer, compute, comport, compart) and picking one replaces the word; a word typed
  half a second earlier (right-clicked as soon as its underline came) has them too, and so do the
  typos of a recovered unsaved tab after a restart (a new process, nothing kept); "Qwzxv" shows "No
  suggestions". From the click to the menu's window on screen: 31–60 ms on a misspelled word, asked
  for the first time or again, and 34–52 ms on a word spelled right (no suggestions asked for), so
  the wait for them is lost in opening the window. A word with an entry in the user's list
  (`computr|computer` added to `%APPDATA%\Microsoft\Spelling\en-US\default.acl` with
  `ISpellChecker::AutoCorrect`, then the file put back): the check gives the correction, the menu
  shows only "computer" (not Windows' four suggestions) and picking it replaces the word; with
  Autocorrect on, "computr" and "Computr" become "computer" and "Computer" as they are typed. The
  file is UTF-16 with a byte-order mark, one `wrong|right` line per entry. A checker made before the
  entry was added did not see it (in a test program); rustypad keeps its checker, so it likely needs
  a restart to see a new entry (not tried).
- The editor's menu from the keyboard (December 2026): Shift+F10 and the context-menu key (GPUI calls
  it `menu`: `VK_APPS` on Windows, the `Menu` keysym on Linux) are the command `ShowContextMenu`
  ("Show context menu", Edit group, so the keys can be changed on the Actions page and it is in the
  command palette). It opens the menu only while the editor has the keyboard (in the find bar,
  Settings or a question the keys are passed on), under the caret's line at its x
  (`ctx_menu::open_editor_menu_at_caret`: gpui-base's public `EditorState::range_to_bounds` for an
  empty range at the cursor, the place of the last paint in window coordinates), going above that
  line when there is no room below; a caret scrolled out of sight opens it at the top left of the
  editor's visible area. Its first row is highlighted (Enter picks a spelling suggestion at once,
  screen readers hear it as the focus). Checked on Windows 11 (build 26300, 18 December 2026, debug
  build, en-US, SendInput and UI Automation, the pointer in a far corner): Shift+F10 on "mispeled"
  opens the menu at the caret with "misspelled" and "misplead", the first highlighted and UIA's
  focused element (a menu item in the main window's tree); Enter replaces the word and the editor has
  the focus again; the context-menu key on "computr" shows its four suggestions at the caret; Escape
  closes the menu and typing goes on in the editor; a caret on a line near the screen's bottom gets
  the menu above the line; a caret scrolled away gets it at the editor's top left; Shift+F10 in the
  find bar opens nothing (since gpui-kit 1.2 the box's own menu); "Show context menu" from the command palette opens it at the caret; the
  right click still opens it at the pointer. Not run on Linux (the key names were read from GPUI's
  Linux code, not tried).
- The window's own menu (December 2026, PR 72): a press on the app's icon (there while the menu bar is
  on) and Alt+Space (the command `ShowWindowMenu`, with the menu bar on or off) open the system's
  (`Workspace::show_window_menu`; on Windows `rp_win::window_menu`, on Linux the window manager's:
  PORTING.md). Checked on Windows 11 (build 26300, x64, 150 %, real keys and clicks, posted messages
  and a UIA client): its place under the icon, also in Arabic, which items are grayed out, each item,
  closing it, Alt+Space in the editor, the find bar, Settings and over rustypad's menus, typing after
  it. Its colours follow Windows' app mode, not rustypad's theme. Not checked: dark Windows, a second
  monitor, full screen (it is not opened there), Narrator and NVDA.
  A right click on the title bar opens it at the pointer (the tabs have their own menu): on Windows
  rustypad opens it itself (`title-strip` in `Workspace::render_titlebar`), as Windows does so only for
  a title bar it draws; on Linux gpui-component's title bar asks for it. A double-click on the app's
  icon closes the window as its close button does. On Windows the menu is open by the second press and
  takes it, so `rp_win::window_menu` looks for it with a message hook (`WH_MSGFILTER`) while the menu
  shows; on Linux the menu waits for it (PORTING.md). A press on the title bar leaves the keyboard where
  it is (the wrapper around `render_titlebar`).
- **Known issue: a long right-to-left paragraph in the Markdown preview shows its lines out of
  order** (Windows and Linux). Checked on Windows 11 with gpui-kit 1.0 (December 2026): headings,
  list items, alerts' titles and other short Arabic and Hebrew lines are right (letters joined, words
  in order), and so are the CSV table's cells and the JSON tree's values; but a paragraph that wraps
  puts its lines in the wrong order (its first words on its fifth line, next to its last ones), as
  if the whole paragraph were reordered for display before it was broken into lines. With gpui-kit
  0.11 on Windows all of it was unreadable (letters disconnected, words reversed), in the preview
  and the editor alike. On Linux (gpui-base 0.11) the same wrapped paragraphs broke up.
  - *Cause* (found December 2026, in gpui 0.3.0, not in rustypad or gpui-base): a plain paragraph
    goes through gpui-base's `Inline` to GPUI's `StyledText` and `shape_text`.
    `LineLayoutCache::layout_wrapped_line` (`text_system/line_layout.rs`) lays the whole paragraph
    out as one line, then `compute_wrap_boundaries` picks the breaks by walking the glyphs in the
    order the platform returns them, measuring each row as the rise in x; `paint_line` starts a row
    at each break in the same order. That works only for left-to-right text. On Windows DirectWrite
    returns the glyphs left to right on screen (an RTL paragraph's last word first), so the rows are
    cut from the paragraph's end: a 12-word Hebrew paragraph at 150 px reads 12 | 11 10 | 9–6 | 5–3 |
    2 1. On Linux cosmic-text returns them in reading order with x falling, so every row after the
    first glyph measures negative and the paragraph is cut once, after its first glyph (checked with
    GPUI's own Linux text system). The editor is right because gpui-base's editor picks breaks in
    reading order (`display_map/text_wrapper.rs`) and shapes each row on its own. Headings, list
    items and table cells are right only because they are short enough not to wrap.
  - *Upstream* (checked 19 December 2026): zed-industries/gpui issue 438 ("Wrapped RTL paragraphs
    put their lines in reverse order", the same cause), open, a sub-issue of the RTL tracking issue
    262. Two PRs for it (453, 479) were closed unmerged on 14 December: PR 519 (merged) rewrote the
    text rows, and the maintainer said they would likely look into a follow-up. Merged so far, none
    released (gpui is still 0.3.0): PR 484 (Linux returns RTL glyphs left to right, as the other
    platforms; issue 474) and PR 429 (Windows lays out an RTL paragraph with a right-to-left base
    direction). GPUI's main still picks breaks in visual order. zed's PR 67197 (the same fix in
    zed's tree) is open.
  - *Decision (owner, December 2026)*: wait for the fix in GPUI. It reaches rustypad once a gpui
    release has it and gpui-kit moves to that release; check the preview then.
  - *If it cannot wait*, two ways, each a new vendored crate (ask the owner): 1) vendor gpui-base
    and make `Inline` (`text/inline.rs`) split a paragraph into rows itself, breaks in reading
    order with GPUI's `LineWrapper`, each row shaped on its own, as gpui-base's editor and its
    `InlineFlow` do. 2) vendor gpui and fix `compute_wrap_boundaries` and the
    rows it gives `paint_line` (as PRs 453 and 479 did), which fixes every wrapped `StyledText` but
    is a large crate to carry, and on Linux needs PR 484 too.
- **Checked after the move to gpui-kit 1.0** (Windows 11 build 26300, 18 December 2026, release
  builds of gpui-kit 0.11 (`ab33d41`) and 1.0 (`68c7131`) side by side, each with its own
  `RUSTYPAD_CONFIG_DIR`, driven through UI Automation and posted messages):
  - *Printing*: the same 6-page preview and the same 6 pages printed to Microsoft Print to PDF from
    a 17,000-character Rust file; the PDFs rendered (`Windows.Data.Pdf`) differ only in the
    header's time.
  - *Previews*: Markdown (alert, table, code block, nested list), CSV and JSON look the same as
    before, but for right-to-left text (above). The CSV table cuts a header wider than its column's
    cells ("name" over "Anna" shows "na…"), as before.
  - *Large files* (CLAUDE.md repeated; time until the process is idle again, its CPU time):
    opening 1 MB of Rust 2.6 s (2.4 s CPU) instead of 20 s (7.6 s), 1 MB of Markdown 1.5 s instead
    of 7.6–12 s; the preview of 1 MB on in 0.5 s, of 1.95 MB in 0.8 s instead of 28–46 s; one typed
    character in 1.95 MB of Markdown with the preview on 2.3 s instead of 80–95 s. Memory with 1 MB
    of Rust open: 166 MB instead of 200–231 MB. Both show colours at the end of 1 MB of Rust 3 s
    after start. The preview's limit is 2 MiB, so a test file of "2 MB" must stay under 2,097,152
    bytes.
  - *Idle*: a window left alone uses 40–80 ms of CPU a second in both builds, also with a small file
    and the preview off (likely the caret's blinking redraws); not a regression, worth a look for
    "light".
  - *IME*: no East Asian input method was installed. The emoji panel (Win+.), which inserts
    through the Text Services Framework like an IME, put "😊" in the right place in both builds
    (a surrogate pair, the status bar counting one character). A real IME's composition and
    candidate window is still to check.
  - *Screen readers* (a UI Automation event recorder, not by ear): both builds raise the same
    events: focus on each menu item as the arrow keys move, the find bar's count ("1 of 66", "2 of
    66") and the palette's chosen entry ("File: Save, Ctrl+S") as live regions, focus on the
    question's Save button, the editor's focus back after Escape.
  - *Not checked*: "Restart and update" (updates come only from GitHub releases, nothing newer
    than 0.7.1 is published, and a copy with its own settings folder does not check; check it at
    the beta: install 0.7.1, publish the beta, update with unsaved text open), Narrator and NVDA
    by ear, Windows ARM64 (CI builds it), Linux on real machines.
- **After the move to gpui-kit 1.1** (December 2026; still GPUI 0.3.0, so what waits for a GPUI release
  above still waits):
  - *Wrapping over frames*: gpui-base wraps the lines on screen first and the rest over the next frames
    (4 ms a frame), their rows estimated from their length until then. On Linux (sandbox, x86_64,
    software rendering, `--profile fast`), 5 MB of long paragraphs is on screen 0.3 s after start instead
    of 12.7 s, a letter typed after a resize shows after 0.4 s instead of 10.7 s, and memory is 186 MB
    instead of 1.4 GB; the wrapping in the background took about 20 s for 1 MB and 90 s for 5 MB.
  - *Positions in pixels are therefore not to be trusted in a large wrapped text*: the session keeps the
    text at the top of the editor (`TabSession::top`: line, column, part of a row) beside `scroll_y`,
    and `Document::settle_top` puts it back after the first layouts. Go to line and Find look again after
    the layout (`Document::keep_cursor_in_view`), which could leave the row just outside the view.
    A session saved by 0.8.1 or older has only the pixels: in a text that is still being wrapped the
    cursor's line is shown instead, once (`Document::settle_old_scroll`).
  - *Editor colours*: the syntect build now reads the stock theme's `editor.*` colours; `theme::apply`
    clears them, so that the editor keeps to the palette.
  - *Keys*: Shift+Delete cuts (1.0 deleted without the clipboard), Ctrl+Insert copies, Shift+Insert
    pastes. Indenting several lines leaves empty ones alone; Shift+Tab also takes away a tab character
    in a file indented with spaces. Centred pictures (`<p align="center">`) are centred in the preview.
  - *Checked on Windows 11* (x64, 22 December 2026, release builds of 1.0 (`ebed30f`) and 1.1 (`843ea1d`)
    side by side, keys and clicks as posted messages, pictures of the window itself): 5 MB of Polish
    text in Segoe UI shows after 0.35 s instead of 6.3 s, the longest freeze while resizing is 11 ms
    instead of 7.8 s, memory 118 MB instead of 919 MB, the wrapping in the background about 13 s; in
    Cascadia Mono 0.35 s instead of 1.17 s and about 2 s. Restored position, Go to line and Find while
    wrapping, the keys above, undo, unsaved text after the process was ended, Light and Dark: right. In
    Arabic and Hebrew a click puts the caret at the letter (1.0: one letter off). Start-up 227 ms
    instead of 230 ms (median of 15). Not checked: Mica and Acrylic, every Settings page, Windows
    ARM64, Narrator and NVDA.
- **After the move to gpui-kit 1.2** (30 December 2026; still GPUI 0.3.0, so what waits for a GPUI release above
  still waits):
  - *Highlighting* keeps the parser's state every 16 lines (gpui-kit PR 5225): an edit is parsed from there to the
    line where the state is the same again, for up to 4 ms at once and the rest in short steps in the
    background. Linux (sandbox, x86_64, `--profile fast`), beside the build of `8e7e217` with 1.1: a heading typed at
    the top of 1 MB of Markdown has its colour with the keystroke instead of after 1.5 s; typing five words there with
    the preview on takes 1.7 s of processor time instead of 4.5 s. Opening takes as long as before, and the last edit
    shows in the preview as soon as before (1 s). So the plan for a highlighter of our own is dropped.
  - *Matching brackets*: the bracket at the cursor and its partner are outlined (gpui-base's `match_brackets`, up to
    100,000 bytes away), on by default, with the switch Outline matching brackets in Settings › Editor (`match_brackets`;
    the owner's choice, December 2026). Not in plain text, for which gpui-component defines no brackets; in JSON only `{}`
    and `[]`. Brackets in strings and comments do not count, for which the vendored highlighter tells them from code
    (`syntax_contexts`); but `{}` in a Rust format string gets a box, as the highlighter takes it for a placeholder.
    Checked on Linux (x86_64) and Windows 11 (x64, 150 %, posted input), Light and Dark. Not checked: a real mouse and
    keyboard, other scalings, ARM64, Narrator and NVDA.
  - *Keys*: gpui-kit now has its own Shift+F10 (the text boxes' menu: in the find bar and the Settings search it opens
    Cut, Copy, Paste, Select All) and Ctrl+Shift+Z (Redo). In the editor rustypad's commands still answer both.
  - *The preview* shows the bullet of an empty list item, as the printed preview did.
  - *Checked* there with the same keys sent to both builds, Light and Dark, 20 pictures each: the previews, moving
    lines, comments, undo and redo, the menus, find, Go to line, a question, the palette and Settings are the same to
    the pixel but for the last two points. Not checked: ARM64 but for CI's builds and tests, Wayland,
    screen readers.
  - *Checked on Windows 11* (x64, 30 December 2026, CI's builds of 1.1 (`219b84f`) and 1.2 (`e4caa75`) side by side,
    mostly posted messages and UI Automation on a hidden desktop): files, encodings, session and unsaved text, the
    look and every window material, keys, menus, dialogs, previews, Settings, UIA names and focus events are the same.
    One line typed at the top of 1 MB: 78 ms of processor time in Markdown (1.1: 1,157 ms), 125 ms in Rust (2,234 ms).
    Start-up and memory as before. A list in Settings now opens with the current choice highlighted. Not checked:
    Shift+Delete, Ctrl+Insert, Shift+Insert, the tray, paper, updating, ARM64, Narrator and NVDA.
  - *Scrollbars*: gpui-base now shows them only for the wheel, touch and the bar itself (gpui-kit PR 4957), and in the
    Markdown preview not even for the wheel. `scrollbar.rs` brings back what 1.1 did in both. gpui-kit PR 5287 (merged 29
    December 2026, not released yet) repairs the wheel in the preview: `over_text_view` can go with it. Checked on Linux
    (x86_64) and Windows 11 (x64, posted input): as 1.1 with the keys, typing, Find, the wheel, dragging and an
    `#anchor` link, Dark, Arabic and word wrap off. The bar comes at once after the keyboard, where 1.1 faded it in.
    Not checked: Windows' "Always show scrollbars", ARM64.
- Checked on Windows 11 (build 26300, December 2026) with a debug build:
  - **Window material**: Mica, Mica Alt, Acrylic and Solid all show and switch at runtime, active and
    inactive, in the Light and Dark themes. GPUI sets the material's light/dark variant
    (`DWMWA_USE_IMMERSIVE_DARK_MODE`) from Windows' own setting only (`configure_dwm_dark_mode` in
    gpui-pre-windows, still in `gpui_platform_windows` 0.3.0), which gave a mid-grey window for the Dark theme on a light Windows.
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
    The rewritten icon (PR 97) was checked on Windows 11 (build 26300, x64, 150 %, one monitor, debug build,
    29 December 2026) with real clicks and keys: click, double-click, each menu entry, Win+B with Enter,
    Shift+F10 and the context-menu key, unsaved text back, `TaskbarCreated` posted to its window. Not
    checked: the menu in dark Windows, a real restart of Explorer, other scalings, a second monitor, an icon
    outside the overflow flyout, notifications (nothing sends one yet), Narrator and NVDA, ARM64.
    The menu follows a new UI language, and New window, Settings, a click and Enter open a window that has the
    keyboard (`crate::take_keyboard`; same machine and day). So does a double-click: its second click gives the
    keyboard back to the overflow flyout, so it is a request of its own (`tray::Request::Raise`) that brings the
    window to the front again and never opens one. The icon is not removed and added again when a window opens
    (`window_ready`). Checked there on 30 December 2026 by typing after each, with the menu bar on: double-clicks
    of 100 to 470 ms with no window open (12 of 12; before, 0 of 11) and with one open (8 of 8), single clicks,
    Enter, New window, Settings, and Alt+F4 right after a double-click (the icon stays).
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
