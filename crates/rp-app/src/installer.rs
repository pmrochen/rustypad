//! rustypad's installation and updates, both Velopack's. Updates come from the repository's GitHub releases. A copy
//! looks for one half a minute after it starts and every two hours from then on, downloads it in the background
//! (only what changed, when that is less), and applies it at its next start or with Restart and update. Betas,
//! whose version has a hyphen, are for those who switch them on in Settings and for copies that are betas.
//!
//! Every package has a channel, which its copies stay on: win-x64, win-arm64, linux-x86_64 or linux-aarch64.
//! (linux-x64 and linux-arm64 up to 0.8.1-beta.2: AppImages from then do not see later releases.)

use std::path::Path;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, mpsc};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui_kit::*;
use parking_lot::Mutex;
use velopack::sources::GithubSource;
use velopack::{UpdateCheck, UpdateInfo, UpdateManager, VelopackApp, VelopackAsset};

const FIRST_LOOK: Duration = Duration::from_secs(30);
const LOOK_AGAIN: Duration = Duration::from_secs(2 * 60 * 60);

/// This program's own version, as it was built.
const BUILT_VERSION: &str = env!("CARGO_PKG_VERSION");

// ---------------------------------------------------------------- at the start

/// Velopack's part of a start, before anything else: it answers the installer and the uninstaller, which start the
/// program for that and end it here, and applies an update that is waiting.
pub fn startup() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ours = applies_at_start(args.first().map(String::as_str), rp_win::package::is_packaged());
    // On Windows with rustypad's window (`update_splash`). Not in a copy that an update has just started: if it had
    // failed, that would go on for ever. Velopack keeps to the same rule, with this variable.
    if cfg!(windows) && ours && std::env::var_os("VELOPACK_RESTART").is_none() {
        apply_waiting(args);
    }
    // (still here: there was none, or it has to go without the window)
    let mut velopack = VelopackApp::build().set_auto_apply_on_startup(ours);
    #[cfg(windows)]
    {
        velopack = velopack.on_before_uninstall_fast_callback(|_| forget_registrations());
    }
    velopack.run();
}

/// Whether a start with this first argument applies a waiting update: when a person starts rustypad, with files or
/// without, not when it is started as a helper.
///
/// Never inside another app's package (`rp_win::package`), where Windows may turn what is written under
/// `%LOCALAPPDATA%` to a folder that only that package sees, but really deletes what is deleted there. The updater
/// deletes the installed program and writes the new one: it would be gone for everyone else, as rustyfiles was (its issue
/// 2022). The next start outside applies the update.
fn applies_at_start(first_arg: Option<&str>, packaged: bool) -> bool {
    let helper = first_arg.is_some_and(|arg| arg.starts_with("--"));
    !helper && !packaged
}

/// Applies an update downloaded before, which ends this process. It comes back when there is none, or when it is
/// left to Velopack.
fn apply_waiting(args: Vec<String>) {
    // `<installed>\current\rustypad.exe`, `<installed>\packages`
    let program = std::env::current_exe().unwrap_or_default();
    let Some(installed) = program.ancestors().nth(2) else { return };
    if !update_may_wait(&installed.join("packages"), BUILT_VERSION) {
        return;
    }
    if let Some(manager) = manager()
        && let Some(update) = manager.get_update_pending_restart()
        && let Some(window) = crate::update_splash::launch()
    {
        log::info!("applying {}, downloaded before", update.Version);
        let error = hand_over(&manager, &update, Some(window), args);
        log::warn!("{} was not applied: {error}", update.Version);
    }
}

/// Whether an update may be waiting among Velopack's packages, told from the names of the files there. Opening the
/// packages is what tells for sure, but every start would pay for it. An update is a whole package
/// (`rustypad-<version>-<channel>-full.nupkg`; those of 0.3.0 and before name no channel) of another version.
fn update_may_wait(packages: &Path, version: &str) -> bool {
    let whole = |name: &str| Some(name.strip_suffix("-full.nupkg")?.to_owned());
    let this = format!("rustypad-{}", version.to_lowercase());
    let Ok(files) = std::fs::read_dir(packages) else { return false };
    files
        .filter_map(|file| whole(&file.ok()?.file_name().to_string_lossy().to_lowercase()))
        // (what follows this version in its own package's name is the channel; "-beta.2" is another version)
        .any(|package| !package.strip_prefix(&this).is_some_and(|rest| rest.is_empty() || rest.starts_with("-win")))
}

/// Leaves the program to Velopack's updater, which waits for this process to end, puts `update` in its place and starts
/// that with `args`. Behind `window` it does so silently. It comes back only with an error, the window gone.
fn hand_over(manager: &UpdateManager, update: &VelopackAsset, window: Option<Child>, args: Vec<String>) -> velopack::Error {
    let silent = window.is_some();
    let Err(error) = manager.wait_exit_then_apply_updates(update, silent, true, args) else { std::process::exit(0) };
    if let Some(mut window) = window {
        let _ = window.kill();
    }
    error
}

/// Before rustypad is uninstalled: it no longer starts with Windows and opens no file types. (Notepad's
/// redirection needs an administrator: whoever switched it on switches it off first.)
#[cfg(windows)]
fn forget_registrations() {
    let _ = rp_win::startup::set_enabled(false, Path::new(""));
    if rp_win::assoc::is_registered() {
        let types: Vec<&str> = rp_core::language::LANGUAGES.iter().flat_map(|language| language.extensions).copied().collect();
        let _ = rp_win::assoc::unregister(&types);
    }
}

// ---------------------------------------------------------------- the version

pub fn is_beta(version: &str) -> bool {
    // (what follows a "+" names a build, and may have a hyphen too)
    version.split_once('+').map_or(version, |(version, _)| version).contains('-')
}

/// The version for About: "0.1.0 · a1b2c3d · 2026-11-28 18:00", with the commit and its time.
pub fn version_full() -> String {
    // (the installed package's, which has "-beta.1" that the program's own lacks)
    static VERSION: LazyLock<String> =
        LazyLock::new(|| manager().map_or_else(|| BUILT_VERSION.to_owned(), |manager| manager.get_current_version_as_string()));
    let seconds = env!("RUSTYPAD_BUILT").parse().unwrap_or_default();
    let time = chrono::DateTime::from_timestamp(seconds, 0).unwrap_or_default().with_timezone(&chrono::Local);
    [VERSION.as_str(), env!("RUSTYPAD_COMMIT"), &time.format("%Y-%m-%d %H:%M").to_string()].join(" · ")
}

// ---------------------------------------------------------------- looking for updates

/// How things stand with updates, for About.
#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// Nothing looked for yet.
    Idle,
    Checking,
    UpToDate,
    /// A version on its way, and how much of it is here, in percent.
    Downloading(String, u8),
    /// A version that the next start applies.
    Ready(String),
    Failed(String),
    /// A copy that Velopack did not install (the portable archives of Linux, a build of one's own).
    NotInstalled,
    /// Another app's package started this copy, where it does nothing about updates (see `applies_at_start`).
    InOtherApp,
}

static STATE: Mutex<State> = Mutex::new(State::Idle);
/// The update downloaded by this process.
static DOWNLOADED: Mutex<Option<VelopackAsset>> = Mutex::new(None);
/// The setting Take beta versions too, for the threads that have no settings at hand.
static BETAS: AtomicBool = AtomicBool::new(false);

pub fn state() -> State {
    STATE.lock().clone()
}

/// Velopack's view of this copy; `None` when it did not install it.
fn manager() -> Option<UpdateManager> {
    let betas = is_beta(BUILT_VERSION) || BETAS.load(Ordering::Relaxed);
    let releases = GithubSource::new(rp_core::REPO_URL, None, betas);
    UpdateManager::new(releases, None, None).ok()
}

/// Looks for an update and downloads it, giving each new state to `tell`. It takes as long as the network does.
fn look(tell: &(dyn Fn(State) + Sync)) {
    let end = match manager() {
        None => State::NotInstalled,
        Some(_) if rp_win::package::is_packaged() => State::InOtherApp,
        Some(manager) => update_from(&manager, tell).unwrap_or_else(|error| State::Failed(error.to_string())),
    };
    tell(end);
}

fn update_from(manager: &UpdateManager, tell: &(dyn Fn(State) + Sync)) -> Result<State, velopack::Error> {
    if let Some(waiting) = manager.get_update_pending_restart() {
        return Ok(State::Ready(waiting.Version));
    }
    tell(State::Checking);
    let UpdateCheck::UpdateAvailable(mut update) = manager.check_for_updates()? else { return Ok(State::UpToDate) };
    take_the_smaller_way(&mut update);
    let version = update.TargetFullRelease.Version.clone();
    tell(State::Downloading(version.clone(), 0));
    let (percent, percents) = mpsc::channel::<i16>();
    std::thread::scope(|scope| {
        let version = &version;
        scope.spawn(move || {
            for percent in percents {
                tell(State::Downloading(version.clone(), percent.clamp(0, 100) as u8));
            }
        });
        manager.download_updates(&update, Some(percent))
    })?;
    *DOWNLOADED.lock() = Some(update.TargetFullRelease);
    Ok(State::Ready(version))
}

/// An update made from the installed version with patches is downloaded whole after all when the patches are not
/// smaller together.
fn take_the_smaller_way(update: &mut UpdateInfo) {
    let patches = update.DeltasToTarget.iter().fold(0_u64, |sum, patch| sum.saturating_add(patch.Size));
    if patches >= update.TargetFullRelease.Size {
        update.DeltasToTarget.clear();
        update.BaseRelease = None;
    }
}

/// `look`, off the UI thread, the windows drawn again at each new state.
async fn look_and_show(cx: &mut AsyncApp) {
    let betas = cx.update(|cx| crate::settings::get(cx).beta_updates);
    BETAS.store(betas, Ordering::Relaxed);
    let (changed, mut changes) = unbounded();
    let looking = cx.background_spawn(async move {
        let changed: UnboundedSender<()> = changed;
        look(&|state| {
            *STATE.lock() = state;
            let _ = changed.unbounded_send(());
        });
    });
    // (it ends with the look, which has the other end)
    while changes.next().await.is_some() {
        cx.update(|cx| cx.refresh_windows());
    }
    looking.await;
}

/// Check for updates, on About.
pub fn check_now(cx: &mut App) {
    cx.spawn(async move |cx| look_and_show(cx).await).detach();
}

/// Looks for updates from now on, while Download updates automatically is on. Not in a copy with a settings folder of
/// its own, which is there for tests.
pub fn spawn_checks(cx: &mut App) {
    if std::env::var_os(rp_core::paths::ENV_CONFIG_DIR).is_some() {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(FIRST_LOOK).await;
        loop {
            if cx.update(|cx| crate::settings::get(cx).auto_update) {
                look_and_show(cx).await;
            }
            cx.background_executor().timer(LOOK_AGAIN).await;
        }
    })
    .detach();
}

/// Restart and update, on About: applies the update that is ready, which ends the app. First it saves the session,
/// and before that lets work in the background finish.
pub fn restart_to_update(cx: &mut App) {
    if crate::tasks::running(cx) {
        return crate::tasks::when_idle(cx, restart_to_update);
    }
    // (About does not offer it there, but this is where it would do harm)
    if rp_win::package::is_packaged() {
        *STATE.lock() = State::InOtherApp;
        return cx.refresh_windows();
    }
    crate::app::save_session_now(cx);
    cx.spawn(async move |cx| {
        cx.background_spawn(async {
            let Some(manager) = manager() else { return };
            let downloaded = DOWNLOADED.lock().clone();
            if let Some(update) = downloaded.or_else(|| manager.get_update_pending_restart()) {
                let error = hand_over(&manager, &update, crate::update_splash::launch(), Vec::new());
                *STATE.lock() = State::Failed(error.to_string());
            }
        })
        .await;
        cx.update(|cx| cx.refresh_windows());
    })
    .detach();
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
