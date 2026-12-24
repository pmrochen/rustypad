//! The settings as a GPUI global: read anywhere with [`get`], changed with [`update`], which
//! saves `settings.toml` (off the UI thread, coalesced) and re-applies what depends on it.

use gpui_kit::*;
use rp_core::latest::Turn;
use rp_core::settings::Settings;

struct Global_(Settings);
impl Global for Global_ {}

pub fn init(s: Settings, cx: &mut App) {
    cx.set_global(Global_(s));
}

pub fn get(cx: &App) -> &Settings {
    &cx.global::<Global_>().0
}

/// Changes the settings, saves them and applies the change.
pub fn update(cx: &mut App, f: impl FnOnce(&mut Settings)) {
    let before = get(cx).clone();
    let mut s = before.clone();
    f(&mut s);
    let s = s.sanitized();
    if s == before {
        return;
    }
    cx.global_mut::<Global_>().0 = s.clone();
    schedule_save(cx);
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
        cx.background_executor()
            .spawn(async move {
                if let Err(e) = s.save(turn) {
                    log::error!("saving settings: {e}");
                }
            })
            .await;
    })
    .detach();
}

/// Saves now (on quit).
pub fn save_now(cx: &App) {
    if let Err(e) = get(cx).save(Turn::next()) {
        log::error!("saving settings: {e}");
    }
}
