//! The app's actions and their keys. The command table (names, labels, default keys) lives in
//! `rp_core::keymap`; this binds it, with the user's own keys from Settings > Actions on top.

use gpui_kit::*;

gpui_kit::actions!(
    rustypad,
    [
        NewTab,
        NewWindow,
        Open,
        Save,
        SaveAs,
        SaveAll,
        ExportHtml,
        CancelTasks,
        ExportPdf,
        Print,
        Revert,
        CloseTab,
        CloseWindow,
        OpenContainingFolder,
        CopyFilePath,
        Quit,
        InsertTimeDate,
        EvaluateExpression,
        DuplicateLine,
        DeleteLine,
        MoveLineUp,
        MoveLineDown,
        JoinLines,
        ToggleComment,
        UpperCase,
        LowerCase,
        TitleCase,
        SortLinesAscending,
        SortLinesDescending,
        RemoveDuplicateLines,
        ReverseLines,
        TrimTrailingWhitespace,
        ShowContextMenu,
        SelectLine,
        Find,
        FindNext,
        FindPrevious,
        Replace,
        GoToLine,
        SearchWeb,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        ToggleWordWrap,
        ToggleStatusBar,
        ToggleLineNumbers,
        ToggleMinimap,
        TogglePreview,
        ToggleWhitespace,
        ToggleFullScreen,
        ShowWindowMenu,
        FoldAll,
        UnfoldAll,
        OpenSettings,
        NextTab,
        PrevTab,
        ReopenClosedTab,
        CommandPalette,
        ChangeLanguage,
        ToggleEol,
        FormatJson,
        MinifyJson,
    ]
);

/// Commands that are the editor's own actions (gpui-component's `input` namespace).
const EDITOR_ACTIONS: &[&str] = &["Undo", "Redo", "Cut", "Copy", "Paste", "Delete", "SelectAll"];

/// The registered name of a command's action ("rustypad::Save", "input::Undo").
pub fn action_name(command: &str) -> String {
    if EDITOR_ACTIONS.contains(&command) { format!("input::{command}") } else { format!("rustypad::{command}") }
}

/// A command's label in the UI language. "Search with {engine}" names the search engine chosen in
/// Settings (the menu, the command palette and the Actions page all show it).
pub fn label(command: &rp_core::keymap::Command, cx: &App) -> String {
    crate::i18n::tf(command.label, &[("engine", crate::settings::get(cx).web_search.name())])
}

pub fn build(command: &str, cx: &App) -> Option<Box<dyn Action>> {
    cx.build_action(&action_name(command), None).ok()
}

/// The keys of the editor context. Bindings for it win inside the editor over the editor's own
/// defaults, because they are added after them.
const EDITOR_CONTEXT: &str = "Input";

fn contexts() -> [Option<std::rc::Rc<KeyBindingContextPredicate>>; 2] {
    [None, KeyBindingContextPredicate::parse(EDITOR_CONTEXT).ok().map(std::rc::Rc::new)]
}

/// Binds every command (call again after the user changes a shortcut). Bindings are additive in
/// GPUI, so keys a command no longer uses are bound to `NoAction`, which wins over the old binding.
pub fn bind_keys(cx: &mut App) {
    let user = crate::settings::get(cx).keybindings.clone();
    let mut bindings = Vec::new();
    for (cmd, keys) in rp_core::keymap::effective(&user) {
        // keys that were the default but are no longer this command's: disable them
        if user.contains_key(cmd.action) {
            for old in cmd.keys.split('|').map(str::trim).filter(|k| !k.is_empty()) {
                if !keys.iter().any(|k| k == old) {
                    for ctx in contexts() {
                        if let Ok(b) = KeyBinding::load(old, Box::new(NoAction), ctx, false, None, cx) {
                            bindings.push(b);
                        }
                    }
                }
            }
        }
        let Some(action) = build(cmd.action, cx) else {
            log::warn!("no action for command {}", cmd.action);
            continue;
        };
        // the first key of a command is its main one: bound last, so menus show it
        for k in keys.iter().rev() {
            for ctx in contexts() {
                match KeyBinding::load(k, action.boxed_clone(), ctx, false, None, cx) {
                    Ok(b) => bindings.push(b),
                    Err(e) => log::warn!("bad keys {k:?} for {}: {e}", cmd.action),
                }
            }
        }
    }
    cx.bind_keys(bindings);
}
