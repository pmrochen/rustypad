//! Auto Save, as in VS Code (`files.autoSave`): off, after a delay, when the editor loses focus,
//! or when the window loses focus. Only documents that already have a file are saved; untitled
//! text is kept by the recovery store instead (see [`crate::session`]).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AutoSaveMode {
    #[default]
    Off,
    /// `autosave_delay_ms` after the last change.
    AfterDelay,
    /// When the editor loses focus: another tab, another window, a dialog.
    OnFocusChange,
    /// When the rustypad window stops being the active window.
    OnWindowChange,
}

/// Something that may trigger a save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// The delay after the last edit ran out.
    DelayElapsed,
    /// The editor of this document lost focus (another tab became active, a dialog opened, …).
    EditorBlurred,
    /// The window was deactivated (implies the editor lost focus too).
    WindowDeactivated,
}

/// What a document is like when a trigger fires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocState {
    pub has_path: bool,
    pub dirty: bool,
    pub read_only: bool,
    /// The file changed on disk and the user has not decided yet: never overwrite it silently.
    pub conflict: bool,
}

pub fn should_save(mode: AutoSaveMode, trigger: Trigger, doc: DocState) -> bool {
    if !doc.has_path || !doc.dirty || doc.read_only || doc.conflict {
        return false;
    }
    match mode {
        AutoSaveMode::Off => false,
        AutoSaveMode::AfterDelay => trigger == Trigger::DelayElapsed,
        AutoSaveMode::OnFocusChange => {
            matches!(trigger, Trigger::EditorBlurred | Trigger::WindowDeactivated)
        }
        AutoSaveMode::OnWindowChange => trigger == Trigger::WindowDeactivated,
    }
}

/// Whether edits should (re)start the delay timer.
pub fn uses_timer(mode: AutoSaveMode) -> bool {
    mode == AutoSaveMode::AfterDelay
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRTY: DocState = DocState { has_path: true, dirty: true, read_only: false, conflict: false };

    #[test]
    fn each_mode_saves_on_its_own_trigger() {
        use AutoSaveMode::*;
        use Trigger::*;
        let table = [
            (Off, [false, false, false]),
            (AfterDelay, [true, false, false]),
            (OnFocusChange, [false, true, true]),
            (OnWindowChange, [false, false, true]),
        ];
        for (mode, expect) in table {
            for (trigger, want) in [DelayElapsed, EditorBlurred, WindowDeactivated].into_iter().zip(expect) {
                assert_eq!(should_save(mode, trigger, DIRTY), want, "{mode:?} {trigger:?}");
            }
        }
    }

    #[test]
    fn untitled_clean_read_only_or_conflicting_documents_are_never_saved() {
        for doc in [
            DocState { has_path: false, ..DIRTY },
            DocState { dirty: false, ..DIRTY },
            DocState { read_only: true, ..DIRTY },
            DocState { conflict: true, ..DIRTY },
        ] {
            assert!(!should_save(AutoSaveMode::AfterDelay, Trigger::DelayElapsed, doc));
        }
    }
}
