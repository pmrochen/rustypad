//! Installation and auto-update with Velopack, the same way rustyfiles does it: updates come
//! from the GitHub releases of the repository, are checked 30 seconds after start and then every
//! two hours, downloaded in the background (deltas when smaller), and applied at the next start
//! or by "Restart and update". Betas (versions with a hyphen) are only taken with the beta
//! switch on, or by a copy that is a beta itself. Each architecture follows its own channel
//! (win-x64, win-arm64, linux-x86_64, linux-aarch64), the one its package was built with. The
//! Linux channels were linux-x64 and linux-arm64 up to 0.8.1-beta.2; AppImages of those versions
//! don't see later releases.

use std::sync::Mutex;
use std::time::Duration;

use gpui_kit::*;
use velopack::sources::GithubSource;
use velopack::{UpdateCheck, UpdateInfo, UpdateManager, VelopackApp};

/// Whether a start with this first argument applies a downloaded update first: one with files (or
/// no arguments) does, helper starts do not.
///
/// Never inside another app's package (`rp_win::package`). Windows can send what we write under
/// `%LOCALAPPDATA%` to the package's private folder, while what we delete there is really deleted:
/// an update removes the installed `current` and puts the new one where only that package sees it,
/// and the app is gone. That happened to rustyfiles (its issue 2022). The update is not lost: the
/// next ordinary start applies it.
fn applies_at_start(first_arg: Option<&str>, packaged: bool) -> bool {
    !packaged && first_arg.is_none_or(|a| !a.starts_with("--"))
}

/// The first thing `main` does: Velopack's install/update/uninstall hooks run here and exit.
pub fn startup() {
    let first = std::env::args().nth(1);
    let applies = applies_at_start(first.as_deref(), rp_win::package::is_packaged());
    let app = VelopackApp::build().set_auto_apply_on_startup(applies);
    #[cfg(windows)]
    let app = app.on_before_uninstall_fast_callback(|_| before_uninstall());
    let mut app = app;
    app.run();
}

/// Undo what rustypad registered (file types, start with Windows, Notepad redirection cannot be
/// removed without elevation: it is left for the user to switch off first).
#[cfg_attr(not(windows), allow(dead_code))]
fn before_uninstall() {
    let _ = rp_win::startup::set_enabled(false, std::path::Path::new(""));
    if rp_win::assoc::is_registered() {
        let exts: Vec<&str> = rp_core::language::LANGUAGES.iter().flat_map(|l| l.extensions.iter().copied()).collect();
        let _ = rp_win::assoc::unregister(&exts);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    NotInstalled,
    /// Running inside another app's package: nothing is checked, downloaded or applied.
    InOtherApp,
    Idle,
    Checking,
    UpToDate,
    Downloading(String, u8),
    Ready(String),
    Failed(String),
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static PENDING: Mutex<Option<UpdateInfo>> = Mutex::new(None);
static BETAS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn state() -> State {
    STATE.lock().unwrap().clone().unwrap_or(State::Idle)
}

fn set(s: State) {
    *STATE.lock().unwrap() = Some(s);
}

pub fn busy() -> bool {
    matches!(state(), State::Checking | State::Downloading(..))
}

pub fn is_beta(version: &str) -> bool {
    version.split('+').next().unwrap_or("").contains('-')
}

fn manager() -> Option<UpdateManager> {
    let betas = BETAS.load(std::sync::atomic::Ordering::Relaxed) || is_beta(env!("CARGO_PKG_VERSION"));
    UpdateManager::new(GithubSource::new(rp_core::REPO_URL, None, betas), None, None).ok()
}

pub fn version() -> String {
    static V: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    V.get_or_init(|| manager().map(|m| m.get_current_version_as_string()).unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())).clone()
}

/// "0.1.0 · a1b2c3d · 28.11.2026 18:00"
pub fn version_full() -> String {
    let built = env!("RUSTYPAD_BUILT").parse::<i64>().ok().and_then(|s| chrono::DateTime::from_timestamp(s, 0));
    let when = built.map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default();
    format!("{} · {} · {when}", version(), env!("RUSTYPAD_COMMIT"))
}

fn deltas_are_smaller(deltas: &[u64], full: u64) -> bool {
    !deltas.is_empty() && deltas.iter().fold(0u64, |a, b| a.saturating_add(*b)) < full
}

/// Checks and downloads (blocking: run off the UI thread).
fn check() {
    let Some(um) = manager() else {
        set(State::NotInstalled);
        return;
    };
    // (a download could go to the package's private folder too: see `applies_at_start`)
    if rp_win::package::is_packaged() {
        set(State::InOtherApp);
        return;
    }
    if let Some(ready) = um.get_update_pending_restart() {
        set(State::Ready(ready.Version));
        return;
    }
    set(State::Checking);
    match um.check_for_updates() {
        Ok(UpdateCheck::UpdateAvailable(mut info)) => {
            let deltas: Vec<u64> = info.DeltasToTarget.iter().map(|a| a.Size).collect();
            if !deltas.is_empty() && !deltas_are_smaller(&deltas, info.TargetFullRelease.Size) {
                info.DeltasToTarget.clear();
                info.BaseRelease = None;
            }
            let v = info.TargetFullRelease.Version.clone();
            set(State::Downloading(v.clone(), 0));
            let (tx, rx) = std::sync::mpsc::channel::<i16>();
            let pv = v.clone();
            let progress = std::thread::spawn(move || {
                for pct in rx {
                    set(State::Downloading(pv.clone(), pct.clamp(0, 100) as u8));
                }
            });
            let result = um.download_updates(&info, Some(tx));
            let _ = progress.join();
            match result {
                Ok(()) => {
                    *PENDING.lock().unwrap() = Some(*info);
                    set(State::Ready(v));
                }
                Err(e) => set(State::Failed(e.to_string())),
            }
        }
        Ok(_) => set(State::UpToDate),
        Err(e) => set(State::Failed(e.to_string())),
    }
}

async fn redraw_while_busy(cx: &mut AsyncApp) {
    cx.background_executor().timer(Duration::from_millis(50)).await;
    while busy() {
        cx.update(|cx| cx.refresh_windows());
        cx.background_executor().timer(Duration::from_millis(150)).await;
    }
    cx.update(|cx| cx.refresh_windows());
}

/// "Check for updates" on the About page.
pub fn check_now(cx: &mut App) {
    BETAS.store(crate::settings::get(cx).beta_updates, std::sync::atomic::Ordering::Relaxed);
    cx.spawn(async move |cx| {
        let run = cx.background_executor().spawn(async { check() });
        redraw_while_busy(cx).await;
        run.await;
        cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// The periodic check: 30 s after start, then every two hours (when "Download updates
/// automatically" is on). A copy with its own settings folder (tests) does not check.
pub fn spawn_checks(cx: &mut App) {
    if std::env::var_os(rp_core::paths::ENV_CONFIG_DIR).is_some() {
        return;
    }
    cx.spawn(async move |cx| {
        let mut wait = Duration::from_secs(30);
        loop {
            cx.background_executor().timer(wait).await;
            wait = Duration::from_secs(2 * 3600);
            let (auto, betas) = cx.update(|cx| {
                let s = crate::settings::get(cx);
                (s.auto_update, s.beta_updates)
            });
            BETAS.store(betas, std::sync::atomic::Ordering::Relaxed);
            if !auto {
                continue;
            }
            let run = cx.background_executor().spawn(async { check() });
            redraw_while_busy(cx).await;
            run.await;
        }
    })
    .detach();
}

/// "Restart and update": saves the session, then lets Velopack swap the files and start again.
pub fn restart_to_update(cx: &mut App) {
    // (About has no button for it there; checked here too, as this is what would remove the app)
    if rp_win::package::is_packaged() {
        log::warn!("update: not applied inside another app's package");
        set(State::InOtherApp);
        cx.refresh_windows();
        return;
    }
    crate::app::save_session_now(cx);
    std::thread::spawn(|| {
        let Some(um) = manager() else { return };
        let asset = match PENDING.lock().unwrap().clone() {
            Some(info) => info.TargetFullRelease.clone(),
            None => match um.get_update_pending_restart() {
                Some(a) => a,
                None => return,
            },
        };
        // our window with the installer's picture while Velopack applies the update silently
        // (its own box is a plain progress dialog); Velopack's box when ours couldn't start
        let splash = crate::update_splash::launch();
        match um.wait_exit_then_apply_updates(&asset, splash.is_some(), true, Vec::<String>::new()) {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                if let Some(mut s) = splash {
                    let _ = s.kill();
                }
                set(State::Failed(e.to_string()));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::applies_at_start;

    #[test]
    fn an_update_is_applied_by_an_ordinary_start_only() {
        for open in [None, Some("notes.txt"), Some(r"C:\Users\x\notes.txt")] {
            assert!(applies_at_start(open, false), "{open:?}");
            assert!(!applies_at_start(open, true), "{open:?} inside another app's package");
        }
        for helper in ["--background", "--settings", "--veloapp-updated", crate::update_splash::ARG] {
            assert!(!applies_at_start(Some(helper), false), "{helper}");
            assert!(!applies_at_start(Some(helper), true), "{helper}");
        }
    }
}
