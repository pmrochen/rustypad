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
    let args: Vec<String> = std::env::args().skip(1).collect();
    let applies = applies_at_start(args.first().map(String::as_str), rp_win::package::is_packaged());
    // Velopack would apply an update waiting here with its plain progress box; on Windows it is
    // applied behind rustypad's own window instead, and this process ends. (Not right after an
    // update restarted the app, as Velopack does not either: a failing update would loop.)
    if applies && cfg!(windows) && std::env::var_os("VELOPACK_RESTART").is_none() {
        apply_waiting_update(&args);
    }
    // (left to Velopack when ours could not start or failed: its box, as before)
    let app = VelopackApp::build().set_auto_apply_on_startup(applies);
    #[cfg(windows)]
    let app = app.on_before_uninstall_fast_callback(|_| before_uninstall());
    let mut app = app;
    app.run();
}

/// Whether the folder Velopack keeps its packages in (`packages` beside `current`) may hold a
/// downloaded update: a full package of a version other than this one. Only file names are read,
/// so an ordinary start pays for a folder listing, not for opening the packages. This version's own
/// is `rustypad-<version>-<channel>-full.nupkg` (the channel `win-x64`, `win-arm64`, or `win` up to
/// 0.3.0), or without the channel.
fn update_may_wait(packages: &std::path::Path, version: &str) -> bool {
    let mine = format!("rustypad-{}-", version.to_lowercase());
    std::fs::read_dir(packages).into_iter().flatten().flatten().any(|e| {
        let name = e.file_name().to_string_lossy().to_lowercase();
        let own = name.strip_prefix(&mine).is_some_and(|rest| rest == "full.nupkg" || rest.starts_with("win"));
        name.ends_with("-full.nupkg") && !own
    })
}

/// Applies a downloaded update at start-up with the update window (`update_splash`), and ends
/// this process when it is on its way. Returns when there is none, or it could not start.
fn apply_waiting_update(args: &[String]) {
    let Some(packages) = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.parent()?.join("packages"))) else { return };
    if !update_may_wait(&packages, env!("CARGO_PKG_VERSION")) {
        return;
    }
    let Some(um) = manager() else { return };
    let Some(asset) = um.get_update_pending_restart() else { return };
    let Some(mut splash) = crate::update_splash::launch() else { return };
    log::info!("update: applying {} at start-up", asset.Version);
    match um.wait_exit_then_apply_updates(&asset, true, true, args.to_vec()) {
        Ok(()) => std::process::exit(0),
        Err(e) => {
            log::warn!("update: applying {} at start-up failed: {e}", asset.Version);
            let _ = splash.kill();
        }
    }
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
    // (what is being written in the background is finished first)
    if crate::tasks::running(cx) {
        crate::tasks::when_idle(cx, restart_to_update);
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
    use super::{applies_at_start, update_may_wait};

    #[test]
    fn only_another_versions_package_may_be_an_update() {
        let dir = std::env::temp_dir().join(format!("rp-packages-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!update_may_wait(&dir, "0.8.1"), "empty");
        std::fs::write(dir.join("rustypad-0.8.1-win-x64-full.nupkg"), b"").unwrap();
        std::fs::write(dir.join("rustypad-0.8.2-win-x64-delta.nupkg"), b"").unwrap();
        assert!(!update_may_wait(&dir, "0.8.1"), "this version's own package, and a delta");
        assert!(update_may_wait(&dir, "0.8.1-beta.2"), "0.8.1 is another version than its beta");
        std::fs::write(dir.join("rustypad-0.8.1-beta.3-win-x64-full.nupkg"), b"").unwrap();
        assert!(update_may_wait(&dir, "0.8.1"), "a beta of the same numbers is another version");
        let _ = std::fs::remove_dir_all(&dir);
    }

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
