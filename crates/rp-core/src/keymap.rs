//! Every command that can have a keyboard shortcut, with its default keys.
//!
//! Keys use GPUI's keystroke syntax: `secondary-s` is Ctrl+S on Windows and Linux and Cmd+S on
//! macOS (so the table is ready for the ports), chords are separated by a space
//! (`secondary-k secondary-0`). The user's own keys are kept in `settings.toml` under
//! `[keybindings]` (action name → keys; an empty string removes the shortcut) and replace the
//! default of that command.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    File,
    Edit,
    Selection,
    Search,
    View,
    Tabs,
    Developer,
}

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Group::File => "File",
            Group::Edit => "Edit",
            Group::Selection => "Selection",
            Group::Search => "Find",
            Group::View => "View",
            Group::Tabs => "Tabs",
            Group::Developer => "Developer",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    /// The GPUI action's name (namespace `rustypad`, or `input` for the editor's own actions).
    pub action: &'static str,
    /// English label, translated in the UI.
    pub label: &'static str,
    pub group: Group,
    /// Default keys ("" = none). Several alternatives are separated by `|`.
    pub keys: &'static str,
}

const fn c(action: &'static str, label: &'static str, group: Group, keys: &'static str) -> Command {
    Command { action, label, group, keys }
}

/// The commands, in the order the Actions page lists them.
pub static COMMANDS: &[Command] = &[
    // File
    c("NewTab", "New tab", Group::File, "secondary-n|secondary-t"),
    c("NewWindow", "New window", Group::File, "secondary-shift-n"),
    c("Open", "Open…", Group::File, "secondary-o"),
    c("Save", "Save", Group::File, "secondary-s"),
    c("SaveAs", "Save as…", Group::File, "secondary-shift-s"),
    c("SaveAll", "Save all", Group::File, "secondary-alt-s"),
    c("ExportPdf", "Export as PDF", Group::File, ""),
    c("ExportHtml", "Export as HTML", Group::File, ""),
    c("Print", "Print…", Group::File, "secondary-p"),
    // (what the status bar's ring shows: exports and printing; for the keyboard)
    c("CancelTasks", "Cancel background work", Group::File, ""),
    c("Revert", "Revert to saved", Group::File, ""),
    c("CloseTab", "Close tab", Group::File, "secondary-w|secondary-f4"),
    c("CloseWindow", "Close window", Group::File, "secondary-shift-w"),
    c("OpenContainingFolder", "Open containing folder", Group::File, ""),
    c("CopyFilePath", "Copy file path", Group::File, ""),
    c("Quit", "Exit", Group::File, ""),
    // Edit (the editor's own)
    c("Undo", "Undo", Group::Edit, "secondary-z"),
    c("Redo", "Redo", Group::Edit, "secondary-y|secondary-shift-z"),
    c("Cut", "Cut", Group::Edit, "secondary-x"),
    c("Copy", "Copy", Group::Edit, "secondary-c"),
    c("Paste", "Paste", Group::Edit, "secondary-v"),
    c("Delete", "Delete", Group::Edit, "delete"),
    c("InsertTimeDate", "Time/Date", Group::Edit, "f5"),
    // (Excel's own key for its sum)
    c("EvaluateExpression", "Evaluate expression", Group::Edit, "alt-="),
    c("DuplicateLine", "Duplicate line", Group::Edit, "secondary-shift-d|alt-shift-down"),
    c("DeleteLine", "Delete line", Group::Edit, "secondary-shift-k"),
    c("MoveLineUp", "Move line up", Group::Edit, "alt-up"),
    c("MoveLineDown", "Move line down", Group::Edit, "alt-down"),
    c("JoinLines", "Join lines", Group::Edit, "secondary-j"),
    c("ToggleComment", "Toggle comment", Group::Edit, "secondary-/"),
    c("UpperCase", "UPPERCASE", Group::Edit, "secondary-shift-u"),
    c("LowerCase", "lowercase", Group::Edit, "secondary-u"),
    c("TitleCase", "Title Case", Group::Edit, ""),
    c("SortLinesAscending", "Sort lines ascending", Group::Edit, ""),
    c("SortLinesDescending", "Sort lines descending", Group::Edit, ""),
    c("RemoveDuplicateLines", "Remove duplicate lines", Group::Edit, ""),
    c("ReverseLines", "Reverse lines", Group::Edit, ""),
    c("TrimTrailingWhitespace", "Trim trailing whitespace", Group::Edit, ""),
    // the editor's right-click menu, at the caret, as Windows' Shift+F10 and context-menu key do
    // ("menu" is that key's name in GPUI, on Windows and on Linux)
    c("ShowContextMenu", "Show context menu", Group::Edit, "shift-f10|menu"),
    // Selection
    c("SelectAll", "Select all", Group::Selection, "secondary-a"),
    c("SelectLine", "Select line", Group::Selection, "secondary-l"),
    // Find
    c("Find", "Find", Group::Search, "secondary-f"),
    c("FindNext", "Find next", Group::Search, "f3"),
    c("FindPrevious", "Find previous", Group::Search, "shift-f3"),
    c("Replace", "Replace", Group::Search, "secondary-h"),
    c("GoToLine", "Go to line…", Group::Search, "secondary-g"),
    // ({engine} is the search engine chosen in Settings)
    c("SearchWeb", "Search with {engine}", Group::Search, "secondary-e"),
    // View
    c("ZoomIn", "Zoom in", Group::View, "secondary-=|secondary-+|secondary-shift-="),
    c("ZoomOut", "Zoom out", Group::View, "secondary--"),
    c("ZoomReset", "Restore default zoom", Group::View, "secondary-0"),
    c("ToggleWordWrap", "Word wrap", Group::View, "alt-z"),
    c("ToggleStatusBar", "Status bar", Group::View, ""),
    c("ToggleLineNumbers", "Line numbers", Group::View, ""),
    c("ToggleMinimap", "Minimap", Group::View, "secondary-shift-m"),
    c("TogglePreview", "Preview", Group::View, "secondary-shift-v"),
    c("ToggleWhitespace", "Show whitespace", Group::View, ""),
    c("ToggleFullScreen", "Full screen", Group::View, "f11"),
    // (Windows' and most Linux desktops' own keys for it)
    c("ShowWindowMenu", "Show window menu", Group::View, "alt-space"),
    c("FoldAll", "Fold all", Group::View, "secondary-k secondary-0"),
    c("UnfoldAll", "Unfold all", Group::View, "secondary-k secondary-j"),
    c("OpenHome", "Home page", Group::View, ""),
    c("OpenSettings", "Settings", Group::View, "secondary-,"),
    // Tabs
    c("NextTab", "Next tab", Group::Tabs, "secondary-tab|secondary-pagedown"),
    c("PrevTab", "Previous tab", Group::Tabs, "secondary-shift-tab|secondary-pageup"),
    c("ReopenClosedTab", "Reopen closed tab", Group::Tabs, "secondary-shift-t"),
    // Developer
    c("CommandPalette", "Command palette", Group::Developer, "secondary-shift-p|f1"),
    c("ChangeLanguage", "Change language mode", Group::Developer, "secondary-k m"),
    c("ToggleEol", "Change line ending", Group::Developer, ""),
    c("FormatJson", "Format JSON", Group::Developer, ""),
    c("MinifyJson", "Minify JSON", Group::Developer, ""),
];

pub fn command(action: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.action == action)
}

/// Commands that are not on macOS: printing is not ported yet (it works on Windows and Linux, and the
/// PDF export with it), and windows have no menu of their own there. They have no keys, and the menus, the command palette and
/// Settings leave them out.
pub const NOT_ON_MACOS: &[&str] = &["ExportPdf", "Print", "ShowWindowMenu"];

/// Whether a command works on this platform (see `NOT_ON_MACOS`).
pub fn available(action: &str) -> bool {
    !cfg!(target_os = "macos") || !NOT_ON_MACOS.contains(&action)
}

/// Commands whose keys also work while something covers the window (the Print dialog, Settings, the
/// command palette, an open menu): those of its text boxes, and the window's own. The others would change the
/// document under it, which has not got the keyboard.
pub const IN_DIALOGS: &[&str] = &["Undo", "Redo", "Cut", "Copy", "Paste", "Delete", "SelectAll", "ToggleFullScreen", "ShowWindowMenu"];

/// The keys in effect for each command available here: the user's (when set) or the default.
pub fn effective(user: &BTreeMap<String, String>) -> Vec<(&'static Command, Vec<String>)> {
    COMMANDS
        .iter()
        .filter(|cmd| available(cmd.action))
        .map(|cmd| {
            let keys = match user.get(cmd.action) {
                Some(k) => k.clone(),
                None => cmd.keys.to_string(),
            };
            (cmd, keys.split('|').map(str::trim).filter(|k| !k.is_empty()).map(String::from).collect())
        })
        .collect()
}

/// What to bind, in order (a later entry wins over an earlier one with the same keys): the keys and
/// their command, or `None` for keys to switch off. Those are the defaults of commands the user has
/// changed, which the editor may use on its own as well (Ctrl+Z). They all come first, so that they
/// never take away a key that another command has now. A command's first key is its main one: it comes
/// last of its keys.
pub fn bindings(user: &BTreeMap<String, String>) -> Vec<(String, Option<&'static Command>)> {
    let commands = effective(user);
    let changed = commands.iter().filter(|(cmd, _)| user.contains_key(cmd.action));
    let off = changed.flat_map(|(cmd, _)| cmd.keys.split('|').map(str::trim).filter(|k| !k.is_empty())).map(|k| (k.to_string(), None));
    let on = commands.iter().flat_map(|(cmd, keys)| keys.iter().rev().map(|k| (k.clone(), Some(*cmd))));
    off.chain(on).collect()
}

/// Pairs of commands that end up with the same keys: action → the other action.
pub fn conflicts(user: &BTreeMap<String, String>) -> BTreeMap<&'static str, &'static str> {
    let mut seen: BTreeMap<String, &'static str> = BTreeMap::new();
    let mut out = BTreeMap::new();
    for (cmd, keys) in effective(user) {
        for k in keys {
            let norm = normalize(&k);
            if let Some(other) = seen.get(&norm) {
                out.insert(cmd.action, *other);
                out.insert(*other, cmd.action);
            } else {
                seen.insert(norm, cmd.action);
            }
        }
    }
    out
}

/// One spelling for comparing keys: `secondary` is `ctrl` on this platform.
fn normalize(keys: &str) -> String {
    let ctrl = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
    keys.to_ascii_lowercase().replace("secondary", ctrl)
}

/// Keys that work in every app (the expression evaluator's): one keystroke, taken apart for the system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobalKeys {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The Windows key.
    pub win: bool,
    /// GPUI's name of the key ("=", "k", "f9", "space").
    pub key: String,
}

/// Reads `keys` ("ctrl-alt-=") as a shortcut for every app. `None` for what cannot be one: more than one
/// keystroke, and a key without Ctrl, Alt or the Windows key, which no app could be typed in any more (but
/// for the function keys).
pub fn global_keys(keys: &str) -> Option<GlobalKeys> {
    let keys = keys.trim().to_ascii_lowercase();
    if keys.contains(char::is_whitespace) {
        return None;
    }
    let (held, key) = split_stroke(&keys);
    let mut read = GlobalKeys { ctrl: false, alt: false, shift: false, win: false, key: key.to_string() };
    for m in held.split('-').filter(|m| !m.is_empty()) {
        match m {
            "ctrl" | "control" | "secondary" => read.ctrl = true,
            "alt" => read.alt = true,
            "shift" => read.shift = true,
            "cmd" | "platform" | "win" | "super" => read.win = true,
            _ => return None,
        }
    }
    let function = key.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=24).contains(&n));
    (!key.is_empty() && (read.ctrl || read.alt || read.win || function)).then_some(read)
}

/// The modifiers of a keystroke, joined by hyphens, and its key.
fn split_stroke(stroke: &str) -> (&str, &str) {
    // "ctrl--" means Ctrl + minus: keep the trailing '-' as the key
    match stroke.strip_suffix("--") {
        Some(held) => (held, "-"),
        None => stroke.rsplit_once('-').filter(|(_, key)| !key.is_empty()).unwrap_or(("", stroke)),
    }
}

/// "secondary-shift-k" → "Ctrl+Shift+K" (as shown in menus and on the Actions page).
pub fn pretty(keys: &str) -> String {
    keys.split(' ').map(pretty_one).collect::<Vec<_>>().join(", ")
}

fn pretty_one(stroke: &str) -> String {
    let (mods, key) = split_stroke(stroke);
    let mut parts: Vec<String> = mods
        .split('-')
        .filter(|m| !m.is_empty())
        .map(|m| match m {
            "ctrl" | "control" => "Ctrl".into(),
            "secondary" => if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" }.into(),
            "alt" => "Alt".into(),
            "shift" => "Shift".into(),
            "cmd" | "platform" | "win" | "super" => if cfg!(target_os = "macos") { "Cmd" } else { "Win" }.into(),
            "fn" | "function" => "Fn".into(),
            other => other.into(),
        })
        .collect();
    let key = match key {
        "pageup" => "PgUp".into(),
        "pagedown" => "PgDn".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "escape" => "Esc".into(),
        "enter" => "Enter".into(),
        "tab" => "Tab".into(),
        "space" => "Space".into(),
        "backspace" => "Backspace".into(),
        "delete" => "Del".into(),
        k if k.len() == 1 => k.to_uppercase(),
        k => {
            let mut c = k.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
        }
    };
    parts.push(key);
    parts.join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_are_unique() {
        let mut names: Vec<_> = COMMANDS.iter().map(|c| c.action).collect();
        names.sort();
        let n = names.len();
        names.dedup();
        assert_eq!(names.len(), n);
    }

    #[test]
    fn dialogs_keep_commands_that_exist_and_none_that_edits_the_document() {
        assert!(IN_DIALOGS.iter().all(|a| command(a).is_some()));
        assert!(!["DeleteLine", "NewTab", "Save", "CloseTab", "Print"].iter().any(|a| IN_DIALOGS.contains(a)));
    }

    #[test]
    fn defaults_do_not_conflict() {
        assert!(conflicts(&BTreeMap::new()).is_empty(), "{:?}", conflicts(&BTreeMap::new()));
    }

    #[test]
    fn user_keys_replace_defaults_and_conflicts_show() {
        let mut user = BTreeMap::new();
        user.insert("DeleteLine".to_string(), "ctrl-s".to_string());
        let eff = effective(&user);
        let del = eff.iter().find(|(c, _)| c.action == "DeleteLine").unwrap();
        assert_eq!(del.1, ["ctrl-s"]);
        let c = conflicts(&user);
        assert_eq!(c.get("DeleteLine"), Some(&"Save"));
        user.insert("DeleteLine".into(), String::new());
        assert!(effective(&user).iter().find(|(c, _)| c.action == "DeleteLine").unwrap().1.is_empty());
    }

    /// The command that a key runs with these user keys (the last binding wins).
    fn runs(user: &[(&str, &str)], key: &str) -> Option<&'static str> {
        let user = user.iter().map(|(a, k)| (a.to_string(), k.to_string())).collect();
        let all = bindings(&user);
        all.iter().rev().find(|(k, _)| normalize(k) == normalize(key)).and_then(|(_, cmd)| cmd.map(|c| c.action))
    }

    #[test]
    fn a_key_runs_only_the_command_that_has_it_now() {
        assert_eq!(runs(&[], "secondary-s"), Some("Save"));
        assert_eq!(runs(&[("Save", "f9")], "f9"), Some("Save"));
        assert_eq!(runs(&[("Save", "f9")], "secondary-s"), None);
        assert_eq!(runs(&[("Save", "")], "secondary-s"), None);
        // the default key of one command given to another, before and after it in the table
        assert_eq!(runs(&[("NewTab", "secondary-s"), ("Save", "")], "secondary-s"), Some("NewTab"));
        assert_eq!(runs(&[("DeleteLine", "secondary-s"), ("Save", "f9")], "secondary-s"), Some("DeleteLine"));
        // one of the default keys kept
        assert_eq!(runs(&[("NewTab", "secondary-t")], "secondary-t"), Some("NewTab"));
        assert_eq!(runs(&[("NewTab", "secondary-t")], "secondary-n"), None);
    }

    #[test]
    fn the_main_key_is_bound_last() {
        let all = bindings(&BTreeMap::new());
        let keys: Vec<_> = all.iter().filter(|(_, c)| c.is_some_and(|c| c.action == "NewTab")).map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["secondary-t", "secondary-n"]);
    }

    #[test]
    fn a_shortcut_for_every_app_needs_a_modifier_or_a_function_key() {
        let keys = global_keys("ctrl-alt-=").unwrap();
        assert_eq!(keys, GlobalKeys { ctrl: true, alt: true, shift: false, win: false, key: "=".into() });
        assert_eq!(global_keys("ctrl--").unwrap().key, "-");
        assert!(global_keys("cmd-shift-space").is_some_and(|k| k.win && k.shift && k.key == "space"));
        assert!(global_keys("f9").is_some());
        for bad in ["", "a", "-", "shift-a", "f", "f25", "enter", "ctrl-k ctrl-e", "ctrl-", "hyper-a"] {
            assert_eq!(global_keys(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn pretty_keys() {
        assert_eq!(pretty("ctrl-shift-k"), "Ctrl+Shift+K");
        assert_eq!(pretty("ctrl--"), "Ctrl+-");
        assert_eq!(pretty("f3"), "F3");
        assert_eq!(pretty("alt-up"), "Alt+↑");
        assert_eq!(pretty("shift-f10"), "Shift+F10");
        assert_eq!(pretty("menu"), "Menu");
        if !cfg!(target_os = "macos") {
            assert_eq!(pretty("secondary-k secondary-0"), "Ctrl+K, Ctrl+0");
        }
    }
}
