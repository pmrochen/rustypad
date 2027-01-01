//! App-wide state: the open windows, the session file, reopening closed tabs, and what happens
//! when the settings change or the last window closes (quit, or stay in the background).
//!
//! GPUI makes a window in a later foreground task, not before `open_window` returns. Until then
//! the window is in `Opening`: what it will show (the restored tabs of a session window) is saved
//! with the session as if it were open, and files or a Settings request meant for it wait there.
//! Without that, a session saved meanwhile would lack its tabs and delete their recovery copies.

use std::time::Duration;

use gpui_kit::*;
use rp_core::cli::OpenRequest;
use rp_core::encoding::TextEncoding;
use rp_core::latest::Turn;
use rp_core::session::{Session, TabSession, WindowSession};

use crate::theme::Palette;
use crate::workspace::Workspace;

#[derive(Default)]
pub struct AppState {
    pub windows: Vec<WindowHandle<gpui_kit::base::Root>>,
    pub workspaces: Vec<WeakEntity<Workspace>>,
    /// Recently closed tabs (newest last), for Ctrl+Shift+T.
    pub closed: Vec<TabSession>,
    pub next_id: u64,
    session_save_pending: bool,
    /// The palette of the last drawn window (used by code that has no window at hand).
    pub palette: Option<Palette>,
    pub quitting: bool,
    /// The app is closed, but for the work it still does in the background (`quit_when_done`).
    pub leaving: bool,
    /// Windows asked for and not made yet.
    pub opening: Opening,
}

impl Global for AppState {}

impl AppState {
    /// Keeps a closed tab for Ctrl+Shift+T.
    pub fn note_closed(&mut self, tab: TabSession) {
        self.closed.push(tab);
        if self.closed.len() > 30 {
            self.closed.remove(0);
        }
    }
}

/// A window asked for and not made yet.
#[derive(Debug, Default)]
pub struct OpeningWindow {
    pub id: u64,
    /// The tabs of a restored session window: saved with the session until the window has them.
    pub session: Option<WindowSession>,
    /// Files and the Settings page sent to the window meanwhile (a launch's command line).
    pub files: Vec<(OpenRequest, Option<TextEncoding>)>,
    pub settings: bool,
    /// The activation token of the launch that asked for it (Wayland): used once it is shown.
    pub token: Option<String>,
    /// Asked for through the tray icon on Windows: it takes the keyboard once it is made (`take_keyboard`).
    pub activate: bool,
}

/// The windows on their way, and the restored tabs of those that could not be made.
#[derive(Debug, Default)]
pub struct Opening {
    pub windows: Vec<OpeningWindow>,
    /// Session windows that failed to open: their tabs stay in the saved session (and their
    /// recovery copies on disk) for the next start.
    pub failed: Vec<WindowSession>,
    seq: u64,
}

impl Opening {
    /// Records a window about to be asked for; `session`: the tabs it will restore.
    pub fn begin(&mut self, session: Option<WindowSession>) -> u64 {
        self.seq += 1;
        self.windows.push(OpeningWindow { id: self.seq, session, ..Default::default() });
        self.seq
    }

    pub fn len(&self) -> usize {
        self.windows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut OpeningWindow> {
        self.windows.iter_mut().find(|w| w.id == id)
    }

    /// The newest window on its way (where a launch's files go when no window is open yet).
    pub fn last(&self) -> Option<u64> {
        self.windows.last().map(|w| w.id)
    }

    /// The window is made (its workspace is registered in the same update): what waits for it.
    pub fn arrived(&mut self, id: u64) -> Option<OpeningWindow> {
        let ix = self.windows.iter().position(|w| w.id == id)?;
        Some(self.windows.remove(ix))
    }

    /// The window could not be made: its tabs are kept for the saved session.
    pub fn failed(&mut self, id: u64) -> Option<OpeningWindow> {
        let mut w = self.arrived(id)?;
        if let Some(s) = w.session.take().filter(|s| !s.tabs.is_empty()) {
            self.failed.push(s);
        }
        Some(w)
    }

    /// The session's windows: those open (`open`), then those on their way, then those that failed.
    pub fn session(&self, open: Vec<WindowSession>, next_id: u64) -> Session {
        let opening = self.windows.iter().filter_map(|w| w.session.clone());
        let windows = open.into_iter().chain(opening).chain(self.failed.iter().cloned()).filter(|w| !w.tabs.is_empty()).collect();
        Session { windows, next_id }
    }
}

pub fn state(cx: &mut App) -> &mut AppState {
    if !cx.has_global::<AppState>() {
        cx.set_global(AppState::default());
    }
    cx.global_mut::<AppState>()
}

pub fn take_id(cx: &mut App) -> u64 {
    let s = state(cx);
    s.next_id = s.next_id.max(1);
    let id = s.next_id;
    s.next_id += 1;
    id
}

pub fn palette(cx: &App) -> Palette {
    cx.try_global::<AppState>().and_then(|s| s.palette).unwrap_or_else(|| Palette::light(rgb(0x005FB8).into()))
}

/// The workspaces of all open windows.
pub fn workspaces(cx: &mut App) -> Vec<Entity<Workspace>> {
    let s = state(cx);
    s.workspaces.retain(|w| w.upgrade().is_some());
    s.workspaces.iter().filter_map(|w| w.upgrade()).collect()
}

/// The lowest "Untitled N" number not in use.
/// `this` is the workspace asking, with the numbers it uses: it is being updated, and GPUI
/// panics when an entity is read from inside its own update, so it is not read here.
pub fn next_untitled(this: EntityId, used_here: Vec<u32>, cx: &mut App) -> u32 {
    let mut used = used_here;
    for w in workspaces(cx).iter().filter(|w| w.entity_id() != this) {
        used.extend(w.read(cx).untitled_numbers(cx));
    }
    (1..).find(|n| !used.contains(n)).unwrap_or(1)
}

/// Asks for the session to be written soon (coalesced).
pub fn session_dirty(cx: &mut App) {
    if state(cx).session_save_pending || state(cx).quitting {
        return;
    }
    state(cx).session_save_pending = true;
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(800)).await;
        let session = cx.update(|cx| {
            state(cx).session_save_pending = false;
            // (the last window has closed meanwhile, and the process stays: its tabs were saved as it
            // closed, and a session without windows would delete their unsaved text)
            (window_count(cx) > 0).then(|| (collect_session(cx), Turn::next()))
        });
        let Some((session, turn)) = session else { return };
        cx.background_executor()
            .spawn(async move {
                if let Err(e) = session.save(turn) {
                    log::error!("saving the session: {e}");
                }
            })
            .await;
    })
    .detach();
}

/// The session: the open windows' tabs, and those of windows still opening or that failed to open.
pub fn collect_session(cx: &mut App) -> Session {
    let open: Vec<WindowSession> = workspaces(cx).iter().map(|w| w.read(cx).session(cx)).collect();
    let s = state(cx);
    s.opening.session(open, s.next_id)
}

/// Open windows and windows on their way (placement, "is this the last window").
pub fn window_count(cx: &mut App) -> usize {
    workspaces(cx).len() + state(cx).opening.len()
}

/// Whether every window is closed, not counting the expression evaluator's: it is no reason to stay.
pub fn no_windows(cx: &App) -> bool {
    cx.windows().iter().all(|w| crate::evaluator::owns(w.window_id(), cx))
}

/// Writes the session and every pending recovery copy now (quit, Windows shutting down).
pub fn save_session_now(cx: &mut App) {
    for w in workspaces(cx) {
        w.update(cx, |w, cx| w.flush_backups(cx));
    }
    // (without a window, as when started at sign-in to wait in the background, the session is the saved one: one
    // without windows in its place would delete the unsaved text)
    if window_count(cx) > 0
        && let Err(e) = collect_session(cx).save(Turn::next())
    {
        log::error!("saving the session: {e}");
    }
    crate::settings::save_now(cx);
}

/// A window has agreed to close (it goes a moment later): when it is the last one, its tabs are
/// saved as the session. Later launches no longer go to it, since files opened there would close
/// with it; when the app quits with it, they wait for this process to end and start afresh.
/// Must not be called from inside a workspace's update (it updates every workspace).
pub fn window_closing(id: WindowId, cx: &mut App) {
    // (windows still on their way count: this one is not the last while another is coming)
    let last = window_count(cx) <= 1;
    if last {
        save_session_now(cx);
    }
    state(cx).windows.retain(|w| w.window_id() != id);
    if last && !stays_in_background(cx) && !crate::tasks::running(cx) {
        crate::single_instance::quitting();
    }
}

/// Whether the app keeps running in the notification area when its last window closes.
fn stays_in_background(cx: &App) -> bool {
    crate::settings::get(cx).run_in_background && !cfg!(target_os = "macos")
}

/// Something in the settings changed: windows, editors and the theme follow. Deferred: a change
/// usually comes from inside a window's own handler, which cannot be updated again from there.
pub fn settings_changed(before: &rp_core::settings::Settings, cx: &mut App) {
    let before = before.clone();
    cx.defer(move |cx| apply_settings_change(&before, cx));
}

/// Applies the theme (colours, fonts, material) to every window again.
pub fn apply_theme_everywhere(cx: &mut App) {
    let windows = state(cx).windows.clone();
    for handle in windows {
        let _ = handle.update(cx, |_, window, cx| {
            crate::theme::apply(window, cx);
        });
    }
}

fn apply_settings_change(before: &rp_core::settings::Settings, cx: &mut App) {
    let after = crate::settings::get(cx).clone();
    apply_theme_everywhere(cx);
    let editor_changed = before.word_wrap != after.word_wrap
        || before.line_numbers != after.line_numbers
        || before.folding != after.folding
        || before.indent_guides != after.indent_guides
        || before.match_brackets != after.match_brackets
        || before.auto_close_brackets != after.auto_close_brackets
        || before.smart_indent != after.smart_indent
        || before.show_whitespace != after.show_whitespace
        || before.scroll_beyond_last_line != after.scroll_beyond_last_line
        || before.highlight_current_line != after.highlight_current_line
        || before.syntax_highlighting != after.syntax_highlighting
        || before.change_markers != after.change_markers
        || before.large_file_mb != after.large_file_mb
        || before.word_count != after.word_count
        || before.tab_size != after.tab_size
        || before.insert_spaces != after.insert_spaces
        || before.detect_indentation != after.detect_indentation
        || before.spell_check != after.spell_check
        || before.spell_check_strings != after.spell_check_strings
        || before.spell_language != after.spell_language;
    for w in workspaces(cx) {
        w.update(cx, |w, cx| w.settings_changed(editor_changed, cx));
    }
    // (the tray icon's menu keeps the words it was given, so a new language is passed on too)
    if before.run_in_background != after.run_in_background || before.language != after.language {
        crate::background::sync(cx);
    }
    if before.evaluator != after.evaluator || before.evaluator_shortcut != after.evaluator_shortcut {
        crate::evaluator::sync(cx);
    }
    cx.refresh_windows();
}

/// Adds a word to the dictionary (`add`) or ignores it, off the UI thread, then every open
/// document checks its spelling again.
pub fn spelling_word(word: String, add: bool, cx: &mut App) {
    let setting = crate::settings::get(cx).spell_language.clone();
    let ui = crate::i18n::current_code();
    cx.spawn(async move |cx| {
        cx.background_executor()
            .spawn(async move {
                if let Some(lang) = crate::spelling::resolve(&setting, ui) {
                    if add { rp_win::spell::add_to_dictionary(&lang, &word) } else { rp_win::spell::ignore(&lang, &word) }
                }
            })
            .await;
        cx.update(|cx| {
            for w in workspaces(cx) {
                w.update(cx, |w, cx| w.recheck_spelling(cx));
            }
        });
    })
    .detach();
}

/// The last window closed: quit, or stay in the notification area.
pub fn last_window_closed(cx: &mut App) {
    // (a window on its way is not closed: it will be there in a moment)
    if state(cx).quitting || !state(cx).opening.is_empty() {
        return;
    }
    if stays_in_background(cx) && !state(cx).leaving {
        crate::background::went_background(cx);
    } else {
        quit_when_done(cx);
    }
}

/// Quits, but not under a running task (a PDF being written): the windows close at once, and the
/// process goes when the work is done, unless a window has been opened again by then. Launches are
/// answered meanwhile. The session has been saved.
pub fn quit_when_done(cx: &mut App) {
    if !crate::tasks::running(cx) {
        quit(cx);
        return;
    }
    if std::mem::replace(&mut state(cx).leaving, true) {
        return;
    }
    log::info!("the process stays until its background work is done");
    rp_win::tray::hide();
    // (deferred: Exit comes from inside a window, which cannot be updated again from there)
    cx.defer(|cx| {
        for w in state(cx).windows.clone() {
            let _ = w.update(cx, |_, window, _| window.remove_window());
        }
    });
    crate::tasks::when_idle(cx, |cx| {
        if std::mem::take(&mut state(cx).leaving) && window_count(cx) == 0 {
            quit(cx);
        }
    });
}

pub fn quit(cx: &mut App) {
    state(cx).quitting = true;
    // later launches wait for this process to end and start afresh, instead of being handed to
    // an app that is going away
    crate::single_instance::quitting();
    crate::settings::save_now(cx);
    rp_win::tray::hide();
    rp_win::clipboard::hand_over();
    crate::single_instance::release();
    cx.quit();
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use rp_core::cli::OpenRequest;
    use rp_core::latest::Turn;
    use rp_core::session::{Session, TabSession, WindowSession};

    use super::Opening;

    /// A window of one unsaved tab (its text in `backup/<id>.txt`).
    fn window(id: u64) -> WindowSession {
        WindowSession { tabs: vec![TabSession { id, dirty: true, ..Default::default() }], active: 0 }
    }

    fn ids(s: &Session) -> Vec<u64> {
        s.windows.iter().flat_map(|w| &w.tabs).map(|t| t.id).collect()
    }

    /// A folder of its own with `session.json` and the backups of `ids`.
    fn profile(name: &str, ids: &[u64]) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("rustypad-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let backups = dir.join("backup");
        std::fs::create_dir_all(&backups).unwrap();
        for id in ids {
            std::fs::write(backups.join(format!("{id}.txt")), "unsaved").unwrap();
        }
        (dir.join("session.json"), backups)
    }

    fn has_backup(dir: &Path, id: u64) -> bool {
        dir.join(format!("{id}.txt")).exists()
    }

    #[test]
    fn a_save_while_windows_are_opening_keeps_their_tabs_and_recovery_copies() {
        let (file, backups) = profile("opening", &[1, 2, 3, 9]);
        let mut opening = Opening::default();
        let a = opening.begin(Some(window(2)));
        let _b = opening.begin(Some(window(3)));
        // window 1 is open; 2 and 3 are on their way; 9 belongs to no tab
        let session = opening.session(vec![window(1)], 10);
        assert_eq!(ids(&session), [1, 2, 3]);
        session.save_to(&file, &backups, Turn::next()).unwrap();
        assert!(has_backup(&backups, 1) && has_backup(&backups, 2) && has_backup(&backups, 3));
        assert!(!has_backup(&backups, 9), "a copy no tab refers to still goes");
        // once a window is made its tabs come from it, counted once
        opening.arrived(a);
        assert_eq!(ids(&opening.session(vec![window(1), window(2)], 10)), [1, 2, 3]);
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn a_window_that_fails_to_open_keeps_its_tabs_and_recovery_copies() {
        let (file, backups) = profile("failed", &[4]);
        let mut opening = Opening::default();
        let id = opening.begin(Some(window(4)));
        assert!(opening.failed(id).is_some());
        assert!(opening.is_empty(), "no longer on its way");
        let session = opening.session(Vec::new(), 5);
        assert_eq!(ids(&session), [4]);
        session.save_to(&file, &backups, Turn::next()).unwrap();
        assert!(has_backup(&backups, 4));
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn files_given_at_start_up_wait_for_the_restored_window() {
        let mut opening = Opening::default();
        let _first = opening.begin(Some(window(1)));
        let last = opening.begin(Some(window(2)));
        // what `open_args` does with no window made yet: the files go to the last restored one
        let target = opening.last().unwrap();
        assert_eq!(target, last);
        let req = OpenRequest { path: "a.txt".into(), line: None, column: None };
        opening.get_mut(target).unwrap().files.push((req, None));
        let waiting = opening.arrived(last).unwrap();
        assert_eq!(waiting.files.len(), 1);
        assert_eq!(waiting.files[0].0.path, "a.txt");
    }
}
