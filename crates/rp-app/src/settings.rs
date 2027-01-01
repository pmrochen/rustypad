//! The settings as a GPUI global: read anywhere with [`get`], changed with [`update`], which
//! saves `settings.toml` (off the UI thread, coalesced) and re-applies what depends on it.
//!
//! The file can be edited by hand meanwhile. What was changed in it is taken over when rustypad gets the
//! keyboard back, before it writes the file itself, and at once when it was edited in rustypad
//! (`rp_core::settings_file`).

use gpui_kit::*;
use rp_core::latest::Turn;
use rp_core::settings::Settings;
use rp_core::settings_file::{Problem, Read, Saved, SettingsFile};
use std::path::Path;
use std::sync::LazyLock;

struct Global_(Settings);
impl Global for Global_ {}

static FILE: LazyLock<Option<SettingsFile>> = LazyLock::new(|| rp_core::paths::settings_file().map(SettingsFile::new));

/// What the settings file says (at the start).
pub fn load() -> Read {
    FILE.as_ref().map(SettingsFile::load).unwrap_or_default()
}

pub fn init(read: &Read, cx: &mut App) {
    cx.set_global(Global_(read.settings()));
    cx.set_global(Mistakes(mistakes(&read.problems)));
}

/// What is to be said about lines of the settings file that could not be read, once there is a window.
#[derive(Default)]
struct Mistakes(Option<SharedString>);
impl Global for Mistakes {}

fn mistakes(problems: &[Problem]) -> Option<SharedString> {
    let lines = problems.iter().take(10).map(|p| p.line.to_string()).collect::<Vec<_>>().join(", ");
    (!lines.is_empty()).then(|| {
        crate::i18n::tf(
            "Lines of settings.toml that can't be read and were left out: {lines}. The file as it was is kept as settings.damaged.toml.",
            &[("lines", &lines)],
        )
        .into()
    })
}

/// Says in `window` what is wrong in the settings file, if it was not said yet.
pub fn tell_mistakes(window: &mut Window, cx: &mut App) {
    if let Some(words) = std::mem::take(cx.default_global::<Mistakes>()).0 {
        crate::workspace::notice(gpui_kit::component::notification::NotificationType::Warning, words, window, cx);
    }
}

/// Whether `path` is the settings file, with the text rustypad itself put there or has taken over: nobody
/// else's changes are in it.
pub fn is_own_text(path: &Path) -> bool {
    FILE.as_ref().is_some_and(|f| f.is(path) && f.is_known())
}

/// Whether `path` is the settings file.
pub fn is_file(path: &Path) -> bool {
    FILE.as_ref().is_some_and(|f| f.is(path))
}

/// Writes the settings file with `write`, as its `text` was edited in rustypad. What was changed in it since
/// `read` (the text as the document had read it, if it did) takes effect at once.
pub fn write_edited(read: Option<&str>, text: &str, cx: &mut App, write: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<()> {
    let Some(file) = FILE.as_ref() else { return write() };
    file.edit(write)?;
    let before = match read {
        Some(text) => rp_core::settings_file::read(text),
        None => rp_core::settings_file::read(&get(cx).to_toml()),
    };
    let after = rp_core::settings_file::read(text);
    // (the document and its window are in the middle of an update)
    cx.defer(move |cx| take_over(&before, &after, cx));
    Ok(())
}

/// Looks in the background whether the settings file was edited.
pub fn look(cx: &mut App) {
    let changes = cx.background_spawn(async { FILE.as_ref()?.look() });
    cx.spawn(async move |cx| {
        if let Some((before, after)) = changes.await {
            cx.update(|cx| take_over(&before, &after, cx));
        }
    })
    .detach();
}

/// Takes what was changed in the file into the settings.
fn take_over(before: &Read, after: &Read, cx: &mut App) {
    let s = get(cx).edited(before, after);
    // (the file has them already, unless something changed here meanwhile)
    let save = s != after.settings();
    change(s, save, cx);
    if let Some(words) = mistakes(&after.problems) {
        cx.set_global(Mistakes(Some(words)));
        let window = cx.active_window().or_else(|| cx.windows().first().copied());
        if let Some(window) = window {
            let _ = window.update(cx, |_, window, cx| tell_mistakes(window, cx));
        }
    }
}

pub fn get(cx: &App) -> &Settings {
    &cx.global::<Global_>().0
}

/// Changes the settings, saves them and applies the change.
pub fn update(cx: &mut App, f: impl FnOnce(&mut Settings)) {
    let mut s = get(cx).clone();
    f(&mut s);
    let s = s.sanitized();
    if s != *get(cx) {
        change(s, true, cx);
    }
}

fn change(s: Settings, save: bool, cx: &mut App) {
    if save {
        schedule_save(cx);
    }
    let before = std::mem::replace(&mut cx.global_mut::<Global_>().0, s.clone());
    if s == before {
        return;
    }
    if s.language != before.language {
        crate::i18n::activate(&s.language);
        crate::apply_layout_direction(cx);
    }
    if s.keybindings != before.keybindings {
        crate::actions::bind_keys(cx);
    }
    if s.start_with_windows != before.start_with_windows
        && let Ok(exe) = std::env::current_exe()
        && let Err(e) = rp_win::startup::set_enabled(s.start_with_windows, &exe)
    {
        log::warn!("start with Windows: {e}");
    }
    crate::app::settings_changed(&before, cx);
}

/// Saves the remembered state (window place, zoom, recent files) without the side effects.
pub fn update_quiet(cx: &mut App, f: impl FnOnce(&mut Settings)) {
    f(&mut cx.global_mut::<Global_>().0);
    schedule_save(cx);
}

#[derive(Default)]
struct SavePending(bool);
impl Global for SavePending {}

/// Writes settings.toml half a second after the last change, off the UI thread.
fn schedule_save(cx: &mut App) {
    if cx.try_global::<SavePending>().is_some_and(|p| p.0) {
        return;
    }
    cx.set_global(SavePending(true));
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
        let (s, turn) = cx.update(|cx| {
            cx.set_global(SavePending(false));
            (get(cx).clone(), Turn::next())
        });
        let saved = cx.background_executor().spawn(async move { FILE.as_ref().map(|f| f.save(&s, turn, false)) }).await;
        match saved {
            Some(Ok(Saved::Edited(before, after))) => cx.update(|cx| {
                take_over(&before, &after, cx);
                schedule_save(cx);
            }),
            Some(Err(e)) => log::error!("saving settings: {e}"),
            _ => {}
        }
    })
    .detach();
}

/// Saves now (on quit).
pub fn save_now(cx: &mut App) {
    let Some(file) = FILE.as_ref() else { return };
    let mut saved = file.save(get(cx), Turn::next(), true);
    if let Ok(Saved::Edited(before, after)) = &saved {
        take_over(before, after, cx);
        saved = file.save(get(cx), Turn::next(), true);
    }
    if let Err(e) = saved {
        log::error!("saving settings: {e}");
    }
}
