# Grammar checking with Harper: plan

**Postponed until after 1.0.0** (the owner's decision, 25 December 2026): do not start on it before
1.0.0 is out. Versions, sizes and timings below are of December 2026; check them again then.

Status: final draft, 17 December 2026. Nothing is implemented yet. Everything below comes from the
discussion with the owner and from measurements on the owner's Windows 11 machine (build 26300).

[Harper](https://github.com/automattic/harper) (`harper-core`, Apache-2.0) is a grammar checker
written in Rust that runs offline, in-process. This plan adds it to rustypad as an opt-in **Grammar
checking** feature for English, next to the existing spell checking with the system's dictionaries.

Related documents in this folder (separate from this plan; each can be done on its own):

- `autocorrect-comprehensive-check.md`: Autocorrect should use Windows' `ComprehensiveCheck`, as
  Notepad does. Today it does nothing in English unless the user has their own list.
- `spelling-suggestions-on-demand.md`: spelling should ask for suggestions only when the menu
  opens. Today a recheck of a technical document costs about 8 s of CPU after every pause in typing.

## 0. Before anything: the owner's go-ahead

CLAUDE.md's "Never add" list says: "Grammar or style checking, or a dictionary of our own:
spelling uses the system's dictionaries only." Harper is both. The owner has to lift that rule
before any work starts, and CLAUDE.md must change with the first commit:

- **"Never add":** allow opt-in grammar checking with Harper (English only, off by default). Keep
  "no dictionary of our own" for spelling, except Harper's as the fallback (decision 1 below).
- **"Decisions made with the owner":** a row for Grammar checking summarising section 1.
- **"Layout":** the new crate and module (section 5).
- **"Known gaps":** what is left open (section 10).

Adding Harper is also "a new dependency of weight" (section 7), which the owner approves with this plan.

## 1. Decided by the owner

| # | Topic | Decision |
| --- | --- | --- |
| 1 | Loading | Harper is loaded lazily, only when grammar checking is actually needed: no start-up cost. |
| 2 | Prefer system spellchecker | A setting in the grammar settings, **on by default**. On: spelling comes from the system checker (ISpellChecker / Hunspell / NSSpellChecker) and Harper's SpellCheck rule is off, so no word is flagged twice. Off: Harper's SpellCheck does the English spelling instead. |
| 3 | Fallback | Whatever that setting says: when grammar checking is on and the system has no English dictionary, Harper's SpellCheck is used. |
| 4 | Spell checking switch | The existing "Spell checking" switch turns off all spelling. With it off, Harper's SpellCheck doesn't run either, not when preferred and not as the fallback. |
| 5 | Which dictionary counts | Any English system dictionary (any `en-*`), even if it doesn't match Harper's dialect. Harper's spelling is the fallback only when there is no English dictionary at all. |
| 6 | Non-English documents | System spelling only; Harper doesn't check them at all. |
| 7 | One personal dictionary | When Harper does the spelling, it also reads the user's system dictionary (Windows: `%AppData%\Microsoft\Spelling\<lang>\default.dic`), and "Add to dictionary" keeps writing there, so it works the same with either checker. |
| 8 | Underline colours | The Obsidian plugin's colours by kind of problem. A colour below 3:1 contrast is adjusted, only in the theme where it fails. System spelling keeps rustypad's red. Table in Appendix B. |
| 9 | Size limit | 512 KB, the same as spelling (`rp_core::spell::MAX_BYTES`). A larger document isn't checked for grammar. |

## 2. Proposed, to be confirmed by the owner

These come from the analysis of Harper's Obsidian plugin (Appendix D) and from the measurements.
The owner hasn't confirmed them one by one yet.

1. **Grammar checking is off by default** (opt-in, as spelling is).
2. **No thesaurus:** `harper-core` with `default-features = false, features = ["concurrent"]`.
   The thesaurus is only for synonym suggestions and adds 4.4 MB to the exe (section 7).
3. **The dialect comes from the spelling language**, with no setting of its own:
   - en-US is American, en-GB British, en-AU Australian, en-CA Canadian, en-IN Indian;
   - any other `en-*` is American. This machine has en-LR and en-PH, for example.
4. **Rules by category:** On/Off for each of Harper's 16 categories in an expander, plus "Reset to
   defaults". No 971-row rule list in Settings: single rules are turned off from the editor's
   right-click menu ("Don't check for this").
5. **Perhaps the Oxford comma choice** (Oxford comma / No Oxford comma) inside the Punctuation
   category. It is the only one-of-several rule choice that matters.
6. **Autocorrect stays with Windows**; Harper is never used to change text without asking.
   Harper's first suggestion would put a wrong word in for 18–54 % of misspellings, and even its
   most careful rule reverses meanings ("undutiful" → "dutiful"). See Appendix A.
7. **Not taken from the plugin:**
   - "Use Web Worker" and "Delay": rustypad always checks on its own thread, after typing pauses.
   - "Use Web-Style Lints": no setting for the underline look.
   - "Mask": a regular expression is power-user detail, and rustypad already checks only prose.
   - "Ignored Files": globs make no sense in an editor.
   - The suggestions sidebar: a panel beyond a pure text editor; next/previous covers it.
   - "Toggle All Rules": the main switch does it.
   - Harper's own personal-dictionary list: decision 7 uses the system's.
8. **Perhaps later:** a per-tab "Don't check this document" in the tab's menu or the status bar.

## 3. What the user sees

### Settings (Editor page, Spelling section)

Following CLAUDE.md's Settings conventions: `card!` / `expander!`, an icon and a one-line
description each, wording in `t!()` and translated into all 21 languages.

- **Grammar checking** (switch, off). Proposed description: "Underlines grammar, word choice and
  style problems in English text, with Harper. Nothing leaves your computer."
  - **Prefer system spellchecker** (switch, on; a sub-row). Proposed description: "Spelling uses
    Windows' dictionaries. Off: Harper checks English spelling."
  - **Rule categories:** an expander with the 16 categories, each On/Off, with Harper's description
    as the row's description, plus "Reset to defaults".
  - **Forget ignored suggestions** (button).
- **The Autocorrect card's description is wrong today:** it promises "teh → the", which Windows
  doesn't do even through `ComprehensiveCheck`. It is fixed in `autocorrect-comprehensive-check.md`.

### In the editor

- **Underlines:** wavy, 1 px, in the colour of the problem's kind (Appendix B), drawn like
  `spelling::underline`. Spelling stays rustypad's red.
- **A problem with no width** (something missing between two characters): a small mark there, or
  an underline over the next character.
- **Right-click on an underlined problem:**
  - the kind's name ("Grammar", "Word choice") at the top, in the kind's colour;
  - Harper's message;
  - the suggestions, which replace, insert or delete through `Document::apply_edit` so Undo takes
    them back;
  - "Ignore" (this occurrence);
  - "Don't check for this" (turns the rule off);
  - when Harper does the spelling, "Add to dictionary".

  Both spelling and grammar rows show when a word has both.
- **Commands:** "Next suggestion" / "Previous suggestion", going through spelling and grammar
  problems alike. Proposed keys: F8 / Shift+F8 (VS Code's next/previous problem; free in rustypad's
  keymap).
  - Add them to `rp_core::keymap::COMMANDS`, `actions.rs` and `Workspace::render`, and to the Edit
    menu if they belong there.
  - The keymap test checks for conflicts.
  - Also "Toggle grammar checking" in the command palette.
- **Status bar:** nothing new.

### Screen readers (CLAUDE.md: a control isn't finished until a screen reader can use it)

- **Menu rows:** the kind's name is in the menu row's accessible name or description, so the kind
  is never given by colour alone. Harper's message is read with the suggestion.
- **Next/previous suggestion:** moves the caret and selects the problem. The problem's message is
  announced through a live region, as the find bar's count is.
- **Settings:** the switches, the category rows and the button are named by their cards
  (`card!` / `sub_row!` / `named`).
- **Still to do for the whole app:** the checks by ear with Narrator and NVDA (CLAUDE.md, Known
  gaps) include grammar.

## 4. Language and text

- **Which documents:** grammar checking runs only when the resolved spelling language
  (`spelling::resolve`) is English (`en-*`) (decision 6).
  - Option: Harper's `IsolateEnglish` parser skips non-English sentences in mixed text. Not measured.
- **Which parts:** the same as spelling (`rp_core::spell::prose_ranges`).
  - Plain text and LaTeX: whole, with Harper's plain English parser.
  - Markdown: with Harper's Markdown parser, which skips code.
  - Code: comments and strings only, with the plain English parser.
- **Flags left alone:** the same skip rule as spelling (`rp_core::spell::ignorable`: capitals,
  camelCase, URLs, paths), where Harper's flag is on a single word.
- **Harper's messages are in English only.** rustypad has 21 UI languages. Since the text being
  checked is English, the messages stay in English.
  - Translated with `t!()`: the 16 category names and descriptions, the 21 kind names in the menu,
    and rustypad's own words ("Ignore", "Don't check for this").
  - An unknown category or kind (a newer Harper) shows Harper's English name.

## 5. How it is built

### Code layout

- **New crate `crates/rp-grammar`:** the Harper wrapper, with no GPUI and no Windows, so it is
  portable and testable. It keeps `harper-core` out of `rp-core`, whose tests stay fast.
  - **Where Harper runs:** depends on open question 3. Either Harper's own thread in rustypad's
    process, like `rp_win::spell`, or a helper process. In both, the dictionary and rule set are
    built on the first request (lazy, decision 1), and requests are queued. The crate's interface
    (paragraphs and settings in, results out) is the same either way, so the choice stays inside
    the crate.
  - **The paragraph cache:** results per paragraph, keyed by a hash of its text and the settings in
    force.
  - **Settings mapping:** from rustypad's settings to Harper's config (dialect, category and rule
    overrides, SpellCheck on/off per decisions 2–5).
  - **The structured config:** Harper's categories and rule names for the Settings page. Harper
    keeps them in its `default_config.json`.
  - **Results:** problems as byte ranges with kind, message, suggestions and rule name. Harper
    counts in characters, so convert as `rp_win::spell` does for UTF-16.
- **`crates/rp-app/src/grammar.rs`:** like `spelling.rs`, it holds:
  - the underline styles and colours (Appendix B);
  - the menu rows;
  - the next/previous commands;
  - scheduling from `Document` (`recheck_grammar` beside `recheck_spelling`).
- **`rp-win`:** reading the user's dictionary for Harper (decision 7).
  - On Windows, `default.dic` is UTF-16 with a BOM, one word per line.
  - On Linux and macOS it is a stub for now: Hunspell's and NSSpellChecker's user dictionaries
    come with those ports.

### Checking text (from Appendix C)

1. **Paragraph by paragraph, never the whole text.**
   - After an edit, only changed or new paragraphs are checked again, 500 ms after typing stops,
     as spelling does.
   - One paragraph takes 5.5 ms (median) to 23 ms (95th percentile); a 14 KB paragraph 275 ms.
   - Checking the whole text again would cost 2 s per pause at 100 KB and 11 s at 512 KB.
   - The few rules that look across paragraphs lose that, which costs little.
2. **Visible paragraphs first.** The rest of a newly opened file follows in the background at about
   20 µs per byte (512 KB: about 10 s of one core). Results that arrive for an older text are
   dropped (`edit_serial`, as spelling does).
3. **Never on the UI thread.** Results come back with `update` / `update_in`, following CLAUDE.md's
   re-entrancy rules.
4. **Large files:** not checked above 512 KB (decision 9) or when the document is in large-file mode
   (`Document::large`).

### Settings stored

- `grammar_check: bool` (false) and `prefer_system_spelling: bool` (true) in
  `rp_core::settings::Settings`.
- **Rule overrides:** only the rules the user changed, as rule name → on/off (a map), so
  `settings.toml` doesn't fill with 971 entries as the plugin's `data.json` does. Category switches
  write their rules' overrides. "Reset to defaults" empties the map.
- **Unknown rule names** (a rule renamed or removed in a newer Harper) are kept, and ignored by
  Harper, so an override comes back if the rule does.
- **Ignored suggestions ("Ignore"):** they need to persist somewhere. Open question 1 in section 10:
  storing them is a new file or a new part of the session file, which is the owner's decision.
  - Harper's own `spanless_hash` must not be the key: its documentation says it changes between
    Harper versions.
  - Key them by rule name + the flagged text + a little text around it, as the plugin does with
    its context hashes.

## 6. Performance (from Appendix C)

- **Start-up:** unchanged. Nothing of Harper is touched until grammar checking is on and an English
  document needs checking.
  - To check, per CLAUDE.md's "measure first": start-up time with grammar checking on and an
    English document restored. Harper must load after the window shows.
- **Loading Harper:** about 0.5 s on its thread (0.34 s dictionary, 0.12 s rule set), the first
  time it is needed.
- **Memory:**
  - about +135 MB when Harper loads;
  - the process reached 320 MB in the tests (part of it may be memory freed but not returned);
  - **in rustypad's own process, about 150 MB stays until rustypad exits,** even after dropping
    everything Harper handed out (measured: 7 MB before Harper, 159 MB after dropping it). With "Run
    in the background", that can be days. The options, among them a helper process that returns all
    of it, are in open question 3 (section 10).
- **While typing:** 5–25 ms of background work per pause, whatever the document's size.

## 7. Dependency, size, licences, platforms

- **Version:** pin `harper-core = "=3.2.0"`. A Harper update can rename rules, categories and kinds.
  Each update then needs:
  - the category list checked;
  - the kind/colour table checked (Appendix B);
  - the translations updated for new category or kind names.
- **Size** (rustypad's release profile, measured on a test program):

  | Harper | Exe (installed) | Compressed (Setup, nupkg, zip) |
  | --- | --- | --- |
  | Without the thesaurus (proposed) | +8.7 MB | +3.4 MB |
  | With the thesaurus (default) | +13.1 MB | +7.5 MB |

  Setup.exe goes from about 21.6 MB (0.5.0) to about 25 MB. Only the first update with Harper is
  larger; later delta packages aren't.
- **Dependencies:** 61 crates new to rustypad's build. Among them:
  - `burn` and `ndarray`: a machine-learning framework, for Harper's part-of-speech tagger;
  - `clap`: a command-line parser, pulled in through the tagger (`rs-conllu`);
  - `ammonia` and `cssparser`: for Harper's HTML messages;
  - `fst` and `levenshtein_automata`: for the dictionary.

  A clean release build of Harper alone took 52 s on this 20-core machine, so CI's builds (x64,
  ARM64, Linux) get slower. Check `cargo tree -p rp-app` growth and CI times, per CLAUDE.md.
- **Licences of the new crates:**
  - 28 "MIT OR Apache-2.0", 19 MIT, 4 MIT/Apache-2.0, 4 Apache-2.0, 2 with Unlicense options;
  - 3 MPL-2.0: `colored`, `cssparser`, `dtoa-short`. MPL-2.0 applies file by file and allows use
    in a closed or differently licensed binary. Its notice must ship with rustypad, as Apache-2.0's
    must for Harper.
  - Check where rustypad lists third-party licences (About) and add these.
- **Platforms:**
  - Harper is pure Rust and portable.
  - **To check:** that it builds on all of CI's targets: Windows x64 and ARM64, Linux x64 and ARM64.
  - **Linux:** the whole Spelling section of Settings is Windows-only today (`cfg!(windows)` in
    `settings_view.rs`), because Hunspell isn't ported yet. With Harper, Linux could get grammar
    checking, and English spelling through the fallback (decision 3), before Hunspell. CLAUDE.md
    says what isn't ported is hidden, not disabled. Whether to show grammar checking on Linux before
    Hunspell is open question 2.

## 8. Implementation steps

1. **Owner's go-ahead;** CLAUDE.md updated (section 0).
2. **`rp-grammar` crate:**
   - Harper's thread, lazy start, the paragraph cache;
   - the settings mapping (dialect, categories, rules, SpellCheck);
   - the user's dictionary through `rp-win`;
   - unit tests: a known grammar problem is found, paragraph splitting, cache hits, non-English
     skipped, the SpellCheck switching (decisions 2–5).
3. **Settings:**
   - the fields in `rp_core::settings::Settings`;
   - the cards in `settings_view.rs`;
   - `t!()` strings, then `i18n_source.py` and the translations (`i18n_check.py --strict`).
4. **Underlines:** `grammar.rs` with the colours and `Document::recheck_grammar`, visible paragraphs
   first.
5. **Right-click menu:** in `ctx_menu.rs`: the kind's name, the message, the suggestions, Ignore,
   Don't check for this, and Add to dictionary when Harper spells. Accessibility as in section 3.
6. **Commands:** next/previous suggestion and toggle grammar checking, in the keymap, `actions.rs`,
   `Workspace::render` and the menus.
7. **Ignored suggestions storage,** once open question 1 is answered.
8. **Where Harper runs,** once open question 3 is answered: the thread in step 2 stays (option A), or
   becomes a helper process (option B), or the vendored patch is added (option C).
9. **Release checks:** size, CI build times on all targets, licence notices, start-up time
   (section 9).

## 9. How to check it

- **Start-up:** grammar checking on, an English document restored. Start-up time is the same as
  with it off; Harper loads after the window shows.
- **Typing:** in a 512 KB English text, typing with pauses leaves the CPU idle between them, apart
  from 5–25 ms per pause. Underlines of a new problem appear about 0.5 s after typing stops.
- **Opening a large file:** the visible part is underlined first, the rest within about 10 s.
- **Spelling decisions:**
  - With "Prefer system spellchecker" on, a misspelled word is underlined once, in red.
  - Off: Harper's Spelling colour is used, and "Add to dictionary" still writes to Windows'
    dictionary.
  - Spell checking off: no spelling at all.
  - With the English Windows dictionary removed, Harper spells (decisions 2–5).
- **Non-English:** a Polish document gets no grammar underlines.
- **Colours:** each kind's colour in Light and Dark; the adjusted ones are readable on Mica, Mica
  Alt, Acrylic and Solid.
- **Undo:** after applying a suggestion, one Ctrl+Z restores the text.
- **Screen readers:** the menu rows, the commands' announcements and the Settings controls with a
  UI Automation client; later by ear with Narrator and NVDA.
- **Memory after turning grammar checking off:**
  - with Harper in rustypad's process (option A), about 150 MB stays, as known;
  - with a helper process (option B), rustypad's memory returns to what it was before;
  - with option B, killing the helper from Task Manager while typing must leave rustypad running and
    start a new helper.

## 10. Open questions for the owner

1. **Where to keep ignored suggestions:** a new file in the config folder, or a part of the session
   file. Either is a change of file formats.
2. **Linux before Hunspell:** show grammar checking (with Harper's spelling as the fallback) on
   Linux, or keep the Spelling section hidden there until Hunspell is ported.
3. **Harper's memory after use: three options, decision open.**

   **Why it can't be freed in rustypad's process.**
   - The embedded word lists are in a private module (`spell::dictionary`), so rustypad can't
     build its own dictionary (`MutableDictionary::from_rune_files` is public, its input isn't).
   - Some rules call `FstDictionary::curated()` themselves (`MergeableWords`, for one), so the
     static loads anyway.
   - Other parts are process-wide statics too: the part-of-speech tagger and chunker (`harper-brill`),
     the word map, the irregular nouns and verbs, and a parse cache.

   **Measured** (a test program with rustypad's release settings, harper-core 3.2.0):

   | Point | Process memory |
   | --- | --- |
   | Before Harper | 7 MB |
   | Harper loaded | 119 MB |
   | After checking 100 KB, paragraph by paragraph | 242 MB |
   | After dropping the rule set and the dictionary handle | 159 MB |

   - **A. Accept it.**
     - Nothing to build.
     - From the first grammar check until rustypad is quit, about 150 MB stays. With "Run in the
       background", that can be days.
     - A crash in Harper ends rustypad: rustypad is built with `panic = "abort"`, so a panic in any
       of Harper's rules is a crash of the whole editor. Unsaved text is kept by the recovery store.
   - **B. A helper process.** rustypad starts its own exe again with a hidden option (e.g.
     `rustypad --grammar-worker`) and sends it paragraphs over a pipe.

     | Measured | Result |
     | --- | --- |
     | Starting the helper and loading Harper | 0.37 s (in-process: about 0.46 s) |
     | 300 paragraphs through the pipe | 2.050 s |
     | The same 300 paragraphs in-process | 2.042 s, so the pipe adds about 0.03 ms per paragraph |
     | rustypad's own memory | unchanged (7 MB in the test); Harper's memory is in the helper |

     - **Memory is fully returned:** the helper stops when grammar checking is turned off.
       Optionally it also stops after some idle time (e.g. 10 minutes with no English document to
       check) and starts again in about 0.4 s when needed.
     - **A crash in Harper can't take the editor down:** only the helper ends, and rustypad starts
       it again.
     - **What it costs to build:**
       - a small message format over the pipe: paragraphs and settings in, results out, with
         `serde`, which rustypad already has;
       - the helper mode in `lib.rs`, before the single-instance check, as the elevated helper is
         started;
       - the helper ending with rustypad: on Windows a Job object with
         `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, and everywhere an exit when the pipe closes.
     - **No size cost:** it's the same exe. Task Manager shows a second rustypad process while
       grammar checking is in use. It works the same on Linux.
     - To check: Velopack updates and "Restart and update" while a helper runs, and antivirus
       behaviour with a second process of the same exe.
   - **C. Patch Harper** (a vendored copy in `vendor/`, as for four crates already).
     - Change every static to something rustypad can drop: the dictionary, the word map, the
       tagger, the chunker, the irregular nouns and verbs, the parse cache, and the rules that call
       `curated()`.
     - That's a large change to carry through every Harper update, and freed memory may still not
       all go back to the system (not measured).
     - It could be proposed upstream. If Harper accepted it, the vendored copy could go.
     - It doesn't protect against crashes in Harper.
4. **The items in section 2,** if any should change.

---

## Appendix A: Spelling dictionaries compared (17 December 2026)

Harper's spell check (harper-core 3.2.0, only its SpellCheck rule, American English) against
Windows' checker (`ISpellChecker`, en-US, through rustypad's `rp_win::spell`). Each word was
checked on its own.

The test sets:

- Norvig's two sets: subsets of Birkbeck's;
- Roger Mitton's Birkbeck corpora: aspell, wikipedia, and the full one of learners' errors;
- Wikipedia's current list of common misspellings.

"Flagged" means the misspelling is underlined; "top 1" / "top 3" mean the right word is the first
suggestion / among the first three (Harper never gives more than three). Percentages are of all
misspellings in the set.

### Catching misspellings

| Test set | Words | Harper flagged | Harper top 1 | Harper top 3 | Windows flagged | Windows top 1 | Windows top 3 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Norvig 1 | 270 | 98.5 % | 73.3 % | 87.0 % | 96.7 % | 77.8 % | 88.9 % |
| Norvig 2 | 400 | 97.2 % | 73.2 % | 84.2 % | 96.5 % | 79.0 % | 88.5 % |
| Birkbeck aspell | 513 | 97.1 % | 54.8 % | 70.8 % | 94.2 % | 56.5 % | 70.2 % |
| Birkbeck wikipedia | 2,427 | 98.7 % | 76.1 % | 89.2 % | 96.5 % | 80.7 % | 88.3 % |
| Wikipedia list (2026) | 4,259 | 99.6 % | 81.1 % | 92.1 % | 97.9 % | 86.3 % | 91.9 % |
| Birkbeck full (learners) | 34,846 | 89.6 % | 35.3 % | 45.8 % | 87.9 % | 37.3 % | 46.6 % |

- Harper underlines 1–3 points more misspellings. Windows accepts some real misspellings:
  "accidently", "dependance", "hinderance", "liquify", "heterogenous".
- Windows' first suggestion is right 2–6 points more often. "acused": Harper "abused", Windows
  "accused"; "anual": Harper "anal", Windows "annual".
- Top 3 is a tie.

### Underlining correct words

Unique words, after rustypad's existing skip rule (words in capitals and camelCase,
`rp_core::spell::ignorable`).

| Correct words | Unique words | Harper flags | Windows flags |
| --- | --- | --- | --- |
| Correct spellings from the test sets | 7,894 | 3.6 % | 2.4 % |
| Google's 10,000 most common web words | 9,858 | 17.3 % | 15.3 % |
| *Pride and Prejudice* | 7,035 | 3.6 % | 1.6 % |
| rustypad's README, CLAUDE.md, PORTING.md (prose) | 1,683 | 6.4 % | 6.5 % |

- Harper flags twice as many correct words in a novel, mostly names (Bennet, Bingley, Derbyshire).
  It is also strict about the dialect: in American English it flags "cancelled", "catalogue",
  "judgement", which Windows' en-US accepts.
- Windows flags every non-Latin word in an English document (Русский, 日本語) and terms such as
  "Flatpak" and "vendored".

### Cost

| | Harper | Windows |
| --- | --- | --- |
| Loading the dictionary | 0.34 s, +100 MB (+125 MB with the rule set) | 0.01 s, +3.4 MB |
| A 494 KB novel, whole | 6.0 s on the first pass (suggestions for every flag), then 1.15 s | 3.5 s (no suggestions, as rustypad underlines) |
| 74 KB of docs, whole | 1.7 s on the first pass, then 0.24 s | 0.22 s |

Harper's grammar rules need the 100 MB dictionary too, so with Harper on, turning off Windows'
spelling saves no memory.

### Which to prefer

On English the two are about level: Harper catches slightly more, and Windows suggests slightly
better and flags fewer correct words. What decides it is everything else: Windows checks every
installed language, Harper English only, and Windows' personal dictionary is shared with Office and
Edge. Hence decision 2 (prefer the system checker, on by default), with Harper's spelling as an
option and as the fallback.

### Autocorrection

Harper has no list of fixes and no confidence value on a suggestion, so autocorrect with it would
mean taking a suggestion without asking. Windows' `ComprehensiveCheck` returns replacements for
confident typos, as Notepad's Autocorrect does (see `autocorrect-comprehensive-check.md`).
Percentages are of all misspellings; "wrong" means a different word was put in.

| Test set | Harper first suggestion: right / wrong | Harper, only one suggestion: right / wrong | Windows, only one suggestion: right / wrong | Windows `ComprehensiveCheck`: right / wrong |
| --- | --- | --- | --- | --- |
| Norvig 1 | 73.3 % / 25.2 % | 14.4 % / 0.7 % | 37.8 % / 0.7 % | 31.9 % / 0.7 % |
| Norvig 2 | 73.2 % / 24.0 % | 12.0 % / 1.2 % | 43.0 % / 1.2 % | 34.8 % / 0.2 % |
| Birkbeck aspell | 54.8 % / 42.1 % | 13.6 % / 3.1 % | 25.7 % / 2.3 % | 20.3 % / 1.0 % |
| Birkbeck wikipedia | 76.1 % / 22.6 % | 15.2 % / 1.1 % | 49.1 % / 2.3 % | 43.2 % / 2.2 % |
| Wikipedia list (2026) | 81.1 % / 18.2 % | 17.6 % / 1.5 % | 51.8 % / 1.2 % | 44.4 % / 0.8 % |
| Birkbeck full (learners) | 35.3 % / 53.8 % | 11.2 % / 5.9 % | 15.3 % / 4.2 % | 9.9 % / 1.9 % |

| Correct words changed | Harper first suggestion | Harper, only one suggestion | Windows, only one suggestion | Windows `ComprehensiveCheck` |
| --- | --- | --- | --- | --- |
| *Pride and Prejudice* (7,035) | 250 (3.6 %) | 40 (0.6 %) | 33 (0.5 %) | 17 (0.2 %) |
| rustypad docs (1,683) | 102 (6.1 %) | 10 (0.6 %) | 18 (1.1 %) | 4 (0.2 %) |

- Harper's wrong fixes can reverse the meaning ("undutiful" → "dutiful", "unostentatious" →
  "ostentatious", "enthralling" → "thralling") or turn names into other words ("Derbyshire" →
  "Berkshire"). Windows' are mostly British spellings made American in an en-US check
  ("honourable" → "honorable") and split names ("rustypad" → "rusty pad").
- Hence proposal 6 in section 2: autocorrect stays with Windows (`ComprehensiveCheck`); Harper is
  used for underlines and suggestions only.

### Limits

- The Birkbeck sets are older and largely British, and Microsoft may have tuned its checker on the
  same well-known lists. Both checkers ran on the same data.
- Norvig 1 and 2 rows under "Harper first suggestion" are derived from the top-1 results above
  (wrong = flagged − right). All other autocorrection figures were measured directly.

## Appendix B: Underline colours (decided 17 December 2026)

Taken from Harper's Obsidian plugin (2.11.0, its `main.js`). The plugin colours each underline by
Harper's kind of problem (`LintKind` of the lint), with one fixed table for both themes. harper-core
itself has no colours.

**Decided by the owner:**

- Use the plugin's colours.
- A colour with less than 3:1 contrast against the editor's background is adjusted, only in the
  theme where it fails: same hue and saturation, lightness moved until it reaches 3:1.
- System spelling keeps rustypad's red (`#D13438` light, `#FF6B6B` dark; 4.4 and 5.9).
- Harper's own Spelling kind uses `#EE4266`. It shows only when Harper does the spelling: with
  "Prefer system spellchecker" off, or as the fallback.

Contrast is measured against Windows' base window colours, `#F3F3F3` (light) and `#202020` (dark),
slightly stricter than the editor's actual Mica background. 3:1 is WCAG's minimum for graphics (1.4.11).

| Kind | What it marks | Plugin colour | Light contrast | **Light theme** | Dark contrast | **Dark theme** |
| --- | --- | --- | --- | --- | --- | --- |
| Agreement | subject–verb and similar agreement | `#228B22` | 4.0 | `#228B22` | 3.7 | `#228B22` |
| BoundaryError | words joined or split wrongly | `#8B4513` | 6.4 | `#8B4513` | 2.3 | **`#A85317`** |
| Capitalization | capital letters | `#540D6E` | 11.4 | `#540D6E` | 1.3 | **`#A91ADD`** |
| Eggcorn | a sound-alike that makes sense ("on mass") | `#FF8C00` | 2.1 | **`#D47400`** | 7.0 | `#FF8C00` |
| Enhancement | improvements, not errors | `#0EAD69` | 2.6 | **`#0DA061`** | 5.6 | `#0EAD69` |
| Formatting | formatting | `#7D3C98` | 6.4 | `#7D3C98` | 2.3 | **`#9548B5`** |
| Grammar | grammar | `#9B59B6` | 4.2 | `#9B59B6` | 3.5 | `#9B59B6` |
| Malapropism | a wrong sound-alike ("eluded to") | `#C71585` | 4.9 | `#C71585` | 3.0 | `#C71585` |
| Miscellaneous | everything else | `#3BCEAC` | 1.8 | **`#279D81`** | 8.2 | `#3BCEAC` |
| Nonstandard | nonstandard forms | `#008B8B` | 3.7 | `#008B8B` | 3.9 | `#008B8B` |
| Punctuation | punctuation and hyphens | `#D4850F` | 2.6 | **`#C57B0E`** | 5.6 | `#D4850F` |
| Readability | readability | `#2E8B57` | 3.8 | `#2E8B57` | 3.8 | `#2E8B57` |
| Redundancy | "free gift" → "gift" | `#4682B4` | 3.7 | `#4682B4` | 4.0 | `#4682B4` |
| Regionalism | regional or dialect wording | `#C061CB` | 3.3 | `#C061CB` | 4.5 | `#C061CB` |
| Repetition | repeated word | `#00A67C` | 2.8 | **`#00A077`** | 5.2 | `#00A67C` |
| Spelling | misspelled word (Harper's spelling only) | `#EE4266` | 3.4 | `#EE4266` | 4.3 | `#EE4266` |
| Style | several correct options, one preferred | `#FFD23F` | 1.3 | **`#AF8600`** | 11.3 | `#FFD23F` |
| Typo | the fingers slipped ("can be seem") | `#FF6B35` | 2.6 | **`#FF4C0A`** | 5.7 | `#FF6B35` |
| Usage | standard word usage and collocations | `#1E90FF` | 2.9 | **`#188DFF`** | 5.0 | `#1E90FF` |
| WordChoice | better-fitting word | `#228B22` | 4.0 | `#228B22` | 3.7 | `#228B22` |
| WordOrder | word order | `#4D4DFF` | 5.0 | `#4D4DFF` | 3.0 | **`#4F4FFF`** |

Notes:

- Bold colours are the adjusted ones; each reaches 3.0:1 against its theme's background. Usage
  (light) and WordOrder (dark) change only slightly.
- Agreement and WordChoice share `#228B22` in the plugin, and keep it.
- How often each kind appears in harper-core 3.2.0's rule source, as a guide to how often a colour
  is seen: Usage 126, WordChoice 100, Miscellaneous 50, Grammar 42, Style 32, Redundancy 29, Typo
  26, Eggcorn 26, Spelling 20, Nonstandard 18, Agreement 17, Formatting 16, Punctuation 13,
  Capitalization 12, Malapropism 11, Repetition 10, Regionalism 8, BoundaryError 6, Readability 5,
  Enhancement 5, WordOrder 3.
- **A kind not in the table** (a future harper-core version) falls back to `#DB2B39`, the colour
  the plugin uses for a suggestion without a kind.

**How the plugin draws them, and what rustypad does:**

- **The underline:** in the plugin, a repeated 6 × 3 px SVG wave, a 1 px line, at the bottom of the
  text. In rustypad it is GPUI's wavy `UnderlineStyle`, thickness 1 px, in the kind's colour, as
  `spelling::underline` already draws the spelling one. GPUI draws its own wave, so it matches the
  plugin in colour and thickness, not pixel for pixel.
- **The plugin's "Use Web-Style Lints"** (a solid 2 px line plus the colour as background at alpha
  `0x22`, about 13 %) is not taken (section 2, proposal 7).
- **The popup title:** the plugin's popup has the kind's name as a bold title in the kind's colour.
  rustypad shows it at the top of the right-click menu's grammar rows (section 3).
- **A problem with no width:** the plugin draws a small mark in the kind's colour (section 3).

## Appendix C: Performance while working with text (measured 17 December 2026)

Measured with harper-core 3.2.0's full curated rule set, its SpellCheck rule off ("Prefer system
spellchecker", the default), American English. Release build, one thread. Texts: *Pride and
Prejudice* cut to each size, and rustypad's README, CLAUDE.md and PORTING.md as Markdown.

### Loading Harper

- **Time:** 0.34 s for the dictionary plus 0.12 s for the rule set.
- **Memory:** about +135 MB at once, 320 MB for the process by the end of the tests below.
- **The dictionary stays in memory until the process exits:** it is
  `static DICT: LazyLock<Arc<FstDictionary>>` in harper-core, behind `FstDictionary::curated()`.
  In a separate test, about 150 MB stayed after dropping everything (open question 3).

### Checking the whole document after each pause

That is how spelling works today. Times include building Harper's document from the text (its
tokens and parts of speech).

| Text | Building the document | 1st check | Again, same text | After a letter typed in the middle | After typing at the end | Harper doing spelling too | Windows' spelling today (with suggestions) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Novel, 1 KB | 3 ms | 11 ms | 3 ms | 3 ms | 3 ms | 21 ms | 1 ms |
| Novel, 10 KB | 53 ms | 155 ms | 35 ms | 37 ms | 37 ms | 199 ms | 97 ms |
| Novel, 50 KB | 253 ms | 0.8 s | 0.9 s | 0.9 s | 0.9 s | 2.0 s | 0.5 s |
| Novel, 100 KB | 368 ms | 2.0 s | 2.0 s | 2.1 s | 2.1 s | 2.2 s | 1.1 s |
| Novel, 250 KB | 1.2 s | 5.1 s | 5.3 s | 5.3 s | 5.3 s | 5.6 s | 3.4 s |
| Novel, 512 KB (the limit) | 2.2 s | 10.5 s | 11.1 s | 11.4 s | 11.4 s | 12.0 s | 8.4 s |
| rustypad docs, 73 KB, Markdown | 0.4 s | 1.3 s | 1.3 s | 1.3 s | 1.3 s | 1.7 s | 8.3 s |

- **Speed:** about 20 µs per byte on one core. Building the document is a fifth of that, the rules
  the rest.
- **Harper's own caches stop helping above about 10 KB.** It keeps the results of its sentence and
  chunk rules in two LRU caches of 1,000 entries each. Larger texts have more sentences and chunks
  than that, so an edit costs as much as the first check. Rules that look at the whole document are
  never cached.
- **Conclusion:** whole-document checking is fine up to about 20 KB. At 100 KB every pause in typing
  costs 2 s of CPU; at 512 KB, 11 s. Hence paragraph-by-paragraph checking (section 5).

### Checking only the changed paragraph

1,500 paragraphs of the novel, average 355 bytes, longest 14 KB. Each was changed a little so
nothing came from Harper's caches.

| Average | Median | 95th percentile | Longest |
| --- | --- | --- | --- |
| 8.2 ms | 5.5 ms | 22.6 ms | 275 ms (the 14 KB paragraph) |

## Appendix D: Harper's Obsidian plugin (2.11.0), what it has

Read from the owner's installed copy (`.obsidian/plugins/harper`: `main.js`, `manifest.json`,
`data.json`). Its `main.js` is 21.5 MB, mostly Harper compiled to WebAssembly.

- **Settings page:** Use Web Worker, English Dialect (American, Canadian, British, Australian,
  Indian), Activate Harper, Use Web-Style Lints, Mask (a regular expression), Personal Dictionary,
  Ignored Files (globs), Delay, and "The Danger Zone" (Forget Ignored Suggestions). Then the rules:
  a search box, Reset Rules to Defaults, Toggle All Rules, and the rule list.
- **Rules:** 971 in 16 categories, from harper-core's structured config (`default_config.json`):

  | Category | Rules |
  | --- | --- |
  | Word Choice and Usage | 283 |
  | Grammar and Agreement | 116 |
  | Phrase Corrections | 92 |
  | Closed Compounds | 73 |
  | Spelling and Orthography | 71 |
  | Style and Redundancy | 66 |
  | Miscellaneous | 46 |
  | Punctuation and Spacing | 40 |
  | Word Confusions | 38 |
  | Pronouns and Possession | 33 |
  | Numbers and Units | 28 |
  | Initialisms | 27 |
  | Proper Nouns | 26 |
  | Compounds and Hyphenation | 18 |
  | Capitalization and Case | 11 |
  | Regionalisms and Dialect | 3 |

  - **Choices:** each category and each rule has Default / On / Off.
  - **One-of-several rules:** Oxford comma / No Oxford comma; Prefer "pleaded" / "pled"; Prefer
    "sneaked" / "snuck"; Vicious circle / circle or cycle / cycle.
  - **Off by default (7 rules):** SpelledNumbers, PossessiveNoun, AvoidContractions, BoringWords,
    MoreAdjective, AnalogAcousticBike, AnotherThinkComing.
- **Menu on a flagged word:** the suggestions, Ignore Diagnostic, Disable Rule, Ignore all errors in
  file.
- **Commands:** toggle checking, toggle the sidebar, jump to the next / previous suggestion, add the
  current word to the dictionary, ignore the focused suggestion, ignore all suggestions in the file.
- **Status bar:** the dialect (US, GB, AU, CA).
- **The owner's own settings:** everything at its defaults. No rule changed, the dictionary empty,
  delay -1 (no delay), Web Worker on. A list of 971 rules is detail few people go through.

## Appendix E: How the measurements were made

These were made in a temporary session folder and are not kept:

- **A small Rust program:** harper-core 3.2.0 and Windows' Spell Checking API, built with
  rustypad's release settings;
- **the plugin's code:** read from the owner's installed copy;
- **Notepad:** tested through UI Automation (`autocorrect-comprehensive-check.md`).

To repeat them, the test sets are:

- Roger Mitton's Birkbeck corpora: `https://www.dcs.bbk.ac.uk/~ROGER/` (`aspell.dat`,
  `wikipedia.dat`, `missp.dat`);
- Norvig's sets: `https://norvig.com/spell-testset1.txt`, `spell-testset2.txt`;
- Wikipedia's list: `Wikipedia:Lists_of_common_misspellings/For_machines` (`action=raw`);
- the novel: Project Gutenberg's *Pride and Prejudice* (`pg1342.txt`);
- the common words: Google's 10,000 most common English words (`first20hours/google-10000-english`).
