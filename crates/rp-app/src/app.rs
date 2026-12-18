//! App-wide state: the open windows, the session file, reopening closed tabs, and what happens
//! when the settings change or the last window closes (quit, or stay in the background).

use std::time::Duration;

use gpui_kit::*;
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
}

impl Global for AppState {}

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
            collect_session(cx)
        });
        cx.background_executor()
            .spawn(async move {
                if let Err(e) = session.save() {
                    log::error!("saving the session: {e}");
                }
            })
            .await;
    })
    .detach();
}

pub fn collect_session(cx: &mut App) -> Session {
    let next_id = state(cx).next_id;
    let windows: Vec<WindowSession> = workspaces(cx).iter().map(|w| w.read(cx).session(cx)).filter(|w| !w.tabs.is_empty()).collect();
    Session { windows, next_id }
}

/// Writes the session and every pending recovery copy now (quit, Windows shutting down).
pub fn save_session_now(cx: &mut App) {
    for w in workspaces(cx) {
        w.update(cx, |w, cx| w.flush_backups(cx));
    }
    let session = collect_session(cx);
    if let Err(e) = session.save() {
        log::error!("saving the session: {e}");
    }
    crate::settings::save_now(cx);
}

/// A window has agreed to close (it goes a moment later): when it is the last one, its tabs are
/// saved as the session. Later launches no longer go to it, since files opened there would close
/// with it; when the app quits with it, they wait for this process to end and start afresh.
/// Must not be called from inside a workspace's update (it updates every workspace).
pub fn window_closing(id: WindowId, cx: &mut App) {
    let last = workspaces(cx).len() <= 1;
    if last {
        save_session_now(cx);
    }
    state(cx).windows.retain(|w| w.window_id() != id);
    if last && !stays_in_background(cx) {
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
    if before.run_in_background != after.run_in_background {
        crate::background::sync(cx);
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
    if state(cx).quitting {
        return;
    }
    if stays_in_background(cx) {
        crate::background::went_background(cx);
    } else {
        quit(cx);
    }
}

pub fn quit(cx: &mut App) {
    state(cx).quitting = true;
    // later launches wait for this process to end and start afresh, instead of being handed to
    // an app that is going away
    crate::single_instance::quitting();
    crate::settings::save_now(cx);
    rp_win::tray::hide();
    cx.quit();
}
