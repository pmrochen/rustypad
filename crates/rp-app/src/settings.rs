//! The settings as a GPUI global: read anywhere with [`get`], changed with [`update`], which
//! saves `settings.toml` (off the UI thread, coalesced) and re-applies what depends on it.

use gpui_kit::*;
use rp_core::rustyfiles::RustyfilesLook;
use rp_core::settings::{BackdropPref, Settings, ThemePref};

struct Global_(Settings);
impl Global for Global_ {}

/// rustyfiles' appearance, read at start and whenever a window is activated (it may have changed there).
#[derive(Default)]
struct Companion(Option<RustyfilesLook>);
impl Global for Companion {}

pub fn init(s: Settings, cx: &mut App) {
    cx.set_global(Global_(s));
    cx.set_global(Companion(RustyfilesLook::load()));
}

pub fn get(cx: &App) -> &Settings {
    &cx.global::<Global_>().0
}

/// The appearance in effect: the user's own, or rustyfiles' when "Match rustyfiles" is on.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub theme: ThemePref,
    pub backdrop: BackdropPref,
    pub accent_color: String,
    pub language: String,
}

pub fn look(cx: &App) -> Look {
    let s = get(cx);
    let mut l = Look { theme: s.theme, backdrop: s.backdrop, accent_color: s.accent_color.clone(), language: s.language.clone() };
    if s.follow_rustyfiles {
        if let Some(rf) = cx.try_global::<Companion>().and_then(|c| c.0.as_ref()) {
            if let Some(t) = rf.theme {
                l.theme = t;
            }
            if let Some(b) = rf.backdrop {
                l.backdrop = b;
            }
            if let Some(a) = &rf.accent_color {
                l.accent_color = a.clone();
            }
            if let Some(lang) = &rf.language {
                l.language = lang.clone();
            }
        }
    }
    l
}

pub fn rustyfiles_installed(cx: &App) -> bool {
    cx.try_global::<Companion>().is_some_and(|c| c.0.is_some())
}

/// Re-reads rustyfiles' settings; true when the look changed.
pub fn refresh_companion(cx: &mut App) -> bool {
    if !get(cx).follow_rustyfiles {
        return false;
    }
    let before = look(cx);
    cx.set_global(Companion(RustyfilesLook::load()));
    look(cx) != before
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
    let lang_before = look_language(&before, cx);
    crate::i18n::activate(&look(cx).language);
    if look_language(&s, cx) != lang_before {
        crate::apply_layout_direction(cx);
    }
    if s.keybindings != before.keybindings {
        crate::actions::bind_keys(cx);
    }
    if s.start_with_windows != before.start_with_windows {
        if let Ok(exe) = std::env::current_exe() {
            if let Err(e) = rp_win::startup::set_enabled(s.start_with_windows, &exe) {
                log::warn!("start with Windows: {e}");
            }
        }
    }
    crate::app::settings_changed(&before, cx);
}

fn look_language(s: &Settings, cx: &App) -> String {
    if s.follow_rustyfiles {
        if let Some(l) = cx.try_global::<Companion>().and_then(|c| c.0.as_ref()).and_then(|r| r.language.clone()) {
            return l;
        }
    }
    s.language.clone()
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
        let s = cx.update(|cx| {
            cx.set_global(SavePending(false));
            get(cx).clone()
        });
        cx.background_executor()
            .spawn(async move {
                if let Err(e) = s.save() {
                    log::error!("saving settings: {e}");
                }
            })
            .await;
    })
    .detach();
}

/// Saves now (on quit).
pub fn save_now(cx: &App) {
    if let Err(e) = get(cx).save() {
        log::error!("saving settings: {e}");
    }
}
