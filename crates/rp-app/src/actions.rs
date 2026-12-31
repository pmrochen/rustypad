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
        OpenHome,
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

/// The window's key context while something covers it that has the keyboard (`Workspace::covered`).
pub const COVERED_CONTEXT: &str = "Covered";

/// Where a command's keys work: anywhere, and over the editor's own. Most only while nothing covers
/// the window (`keymap::IN_DIALOGS`): the Print dialog, Settings, the command palette and the
/// app's menus are drawn inside the workspace, so its commands would run under them.
fn contexts(in_dialogs: bool) -> [Option<std::rc::Rc<KeyBindingContextPredicate>>; 2] {
    let parse = |s: &str| KeyBindingContextPredicate::parse(s).ok().map(std::rc::Rc::new);
    if in_dialogs {
        [None, parse(EDITOR_CONTEXT)]
    } else {
        [parse(&format!("!{COVERED_CONTEXT}")), parse(&format!("{EDITOR_CONTEXT} && !{COVERED_CONTEXT}"))]
    }
}

/// The bindings gpui-kit makes at start-up (the editor's, the dialogs', the lists').
struct LibraryKeys(Vec<KeyBinding>);
impl Global for LibraryKeys {}

/// Binds every command (call again after the user changes a shortcut). GPUI can only add bindings or
/// clear them all, so the keymap is made again each time: gpui-kit's own bindings, then the commands'.
/// Added to the old ones, a key that the user gave a command and then took away would go on working,
/// and switched off instead, it could not do again what it does in the editor by itself. The first
/// call must come after `gpui_kit::init`.
pub fn bind_keys(cx: &mut App) {
    if !cx.has_global::<LibraryKeys>() {
        let keys = cx.key_bindings().borrow().bindings().cloned().collect();
        cx.set_global(LibraryKeys(keys));
    }
    let user = crate::settings::get(cx).keybindings.clone();
    let mut bindings = cx.global::<LibraryKeys>().0.clone();
    for (keys, cmd) in rp_core::keymap::bindings(&user) {
        let name = cmd.map_or("no command", |c| c.action);
        let action: Box<dyn Action> = match cmd {
            None => Box::new(NoAction),
            Some(cmd) => match build(cmd.action, cx) {
                Some(action) => action,
                None => {
                    log::warn!("no action for command {name}");
                    continue;
                }
            },
        };
        // (a key that is switched off is off in the text boxes too)
        for ctx in contexts(cmd.is_none_or(|c| rp_core::keymap::IN_DIALOGS.contains(&c.action))) {
            match KeyBinding::load(&keys, action.boxed_clone(), ctx, false, None, cx) {
                Ok(b) => bindings.push(b),
                Err(e) => log::warn!("bad keys {keys:?} for {name}: {e}"),
            }
        }
    }
    cx.clear_key_bindings();
    cx.bind_keys(bindings);
}
