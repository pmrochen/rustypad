//! Linux desktop integration, done by rustypad itself because Velopack ships an AppImage as it is
//! and a tar.gz has no setup either: the applications menu entry (`rustypad.desktop`, which a
//! Wayland desktop also reads for the window's icon), the icons it names, and through them "Open
//! with" for text files (`assoc`) and the start at sign-in (`startup`). The entry is written for
//! an installed copy at every start, so it follows the AppImage when it is moved or updated. A copy
//! installed from a .deb or .rpm (`from_package`) has the package's entry and icons in /usr/share;
//! it writes an entry of its own only for "Open with". Elsewhere the functions do nothing.

use std::path::PathBuf;
use std::sync::OnceLock;

/// What the entry says and shows; the app gives it once at start (`init`).
pub struct Info {
    pub comment: String,
    pub new_window: String,
    /// (desktop entry locale, comment, "New window") for each UI language.
    pub translations: Vec<(String, String, String)>,
    pub icon_png: &'static [u8],
    pub icon_svg: &'static [u8],
}

static INFO: OnceLock<Info> = OnceLock::new();

/// Gives the entry's text and icons, then writes or refreshes the entry (on a thread of its own:
/// it reads and writes a few small files) when this copy is an installed one.
pub fn init(info: Info) {
    let _ = INFO.set(info);
    #[cfg(all(unix, not(target_os = "macos")))]
    if integrates() {
        let _ = std::thread::Builder::new().name("desktop-entry".into()).spawn(|| {
            // a package's own entry is in the menu already: only the user's "Open with" entry, if
            // there is one, is kept up to date
            if (!from_package() || imp::current_entry().is_some())
                && let Err(e) = imp::write_menu_entry(None)
            {
                log::warn!("desktop entry: {e}");
            }
            // the start at sign-in names the program too
            if crate::startup::is_enabled()
                && let Some(exe) = launcher()
                && let Err(e) = crate::startup::set_enabled(true, &exe)
            {
                log::warn!("autostart entry: {e}");
            }
        });
    }
}

/// The app's icon as PNG, once `init` has been called (the tray uses it off Windows).
#[allow(dead_code)]
pub(crate) fn icon_png() -> Option<&'static [u8]> {
    INFO.get().map(|i| i.icon_png)
}

/// The program as the desktop should start it: the AppImage file when running from one (the
/// binary itself is inside its mount, gone once it quits), else the binary.
pub fn launcher() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file()).or_else(|| std::env::current_exe().ok())
}

/// Whether this copy puts itself in the applications menu: an AppImage or a release build (an
/// unpacked tar.gz); a development build only with `RUSTYPAD_DESKTOP_ENTRY=1`, none with `=0`.
pub fn integrates() -> bool {
    cfg!(all(unix, not(target_os = "macos")))
        && match std::env::var("RUSTYPAD_DESKTOP_ENTRY").as_deref() {
            Ok("1") => true,
            // test runs of a release build (scripts/smoke_linux.sh) leave the user's menu alone
            Ok("0") => false,
            _ => std::env::var_os("APPIMAGE").is_some() || !cfg!(debug_assertions),
        }
}

/// Whether this copy was installed by the system's package manager (a .deb or .rpm, which put
/// the binary in /usr/bin). The package brings the menu entry (without the MIME types: "Open with"
/// stays opt-in) and the icons, and takes them away when it is removed; the app neither updates
/// nor removes such a copy.
pub fn from_package() -> bool {
    cfg!(all(unix, not(target_os = "macos")))
        && std::env::var_os("APPIMAGE").is_none()
        && std::env::current_exe().is_ok_and(|exe| exe.starts_with("/usr/"))
}

/// The AppImage this process runs from, if it does: what "Remove rustypad from this computer"
/// deletes, as an AppImage has no uninstaller of its own.
pub fn appimage() -> Option<PathBuf> {
    if !cfg!(all(unix, not(target_os = "macos"))) {
        return None;
    }
    std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file())
}

/// Linux: lets go of AppImage mounts that this process would keep alive for others, so that their
/// runtimes can unmount them and end. Call it first thing at start-up, before any other process is
/// started. After a self-update the old version's runtime and mount stayed for as long as the new
/// version ran (December 2026). An AppImage's runtime serves its mount until no process holds the
/// read end of a pipe it gives the app (and it also gives the app a handle on the mount, fd 1023);
/// both were inherited by every process the app started, Velopack's updater among them, which
/// passed the old ones on to the restarted app. So descriptors this process inherited are no
/// longer passed on (rustypad hands none to the programs it starts; Rust's own are close-on-exec
/// already), and the vendored Velopack runs the updater from a copy outside the mount. The updater
/// works in its own folder, which the restarted app inherits as its working folder (inside the old
/// mount when the old version is 0.7.0 or earlier): a restarted app, or one working in another
/// AppImage's mount, works in the home folder instead.
pub fn release_appimage_mounts() {
    #[cfg(all(unix, not(target_os = "macos")))]
    imp::release_appimage_mounts();
}

/// Removes what an AppImage of rustypad put on this computer: the menu entry (and with it "Open
/// with"), its icons, the start at sign-in, the updates Velopack downloaded and its log, and the
/// AppImage itself. The settings, the session and the copies of unsaved text stay, as Windows'
/// uninstaller leaves them. Every item is tried; the first failure is returned. Reads and deletes
/// files: call it off the UI thread. The running process goes on from its mount until it quits.
pub fn remove_appimage() -> anyhow::Result<()> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        imp::remove_appimage()
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        anyhow::bail!("not available on this system")
    }
}

/// The menu entry a Linux package installs in /usr/share/applications: the program at `exec`,
/// without the MIME types. The release makes it with rp-app's `desktop_entry` example.
pub fn package_menu_entry(info: &Info, exec: &str) -> String {
    entry_text(info, exec, false)
}

fn entry_text(info: &Info, exec: &str, mime_types: bool) -> String {
    rp_core::desktop_entry::menu_entry(&rp_core::desktop_entry::MenuEntry {
        exec,
        comment: &info.comment,
        new_window: &info.new_window,
        translations: &info.translations,
        mime_types,
    })
}

/// Whether the menu entry lists the text MIME types (rustypad in "Open with").
pub fn lists_mime_types() -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        imp::current_entry().is_some_and(|e| rp_core::desktop_entry::lists_mime_types(&e))
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        false
    }
}

/// Writes the menu entry with or without the MIME types. A copy from a package removes its entry
/// instead of listing none, which brings back the package's own.
pub fn set_mime_types(on: bool) -> anyhow::Result<()> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if !on && from_package() { imp::remove_menu_entry() } else { imp::write_menu_entry(Some(on)) }
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        let _ = on;
        anyhow::bail!("not available on this system")
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) mod imp {
    use super::*;
    use rp_core::desktop_entry;
    use std::path::Path;

    pub fn entry_path() -> Option<PathBuf> {
        Some(rp_core::paths::applications_dir()?.join(desktop_entry::FILE_NAME))
    }

    pub fn current_entry() -> Option<String> {
        std::fs::read_to_string(entry_path()?).ok()
    }

    /// Writes `bytes` unless the file already has them; true when it wrote.
    fn write_if_changed(path: &Path, bytes: &[u8]) -> anyhow::Result<bool> {
        if std::fs::read(path).is_ok_and(|old| old == bytes) {
            return Ok(false);
        }
        rp_core::paths::write_atomic(path, bytes)?;
        Ok(true)
    }

    /// Writes the entry and the icons. `mime_types`: `None` keeps what the entry says now.
    pub fn write_menu_entry(mime_types: Option<bool>) -> anyhow::Result<()> {
        let info = INFO.get().ok_or_else(|| anyhow::anyhow!("no entry text"))?;
        let exec = launcher().ok_or_else(|| anyhow::anyhow!("no program path"))?;
        let path = entry_path().ok_or_else(|| anyhow::anyhow!("no applications folder"))?;
        let mime = mime_types.unwrap_or_else(lists_mime_types);
        let hicolor = rp_core::paths::hicolor_dir().ok_or_else(|| anyhow::anyhow!("no icons folder"))?;
        // a package's icons are in /usr/share/icons already
        let mut icons = false;
        if !from_package() {
            icons |= write_if_changed(&hicolor.join("256x256/apps/rustypad.png"), info.icon_png)?;
            icons |= write_if_changed(&hicolor.join("scalable/apps/rustypad.svg"), info.icon_svg)?;
        }
        let text = entry_text(info, &exec.to_string_lossy(), mime);
        let before = current_entry();
        if write_if_changed(&path, text.as_bytes())? {
            log::info!("desktop entry written: {}", path.display());
            // the MIME cache of the folder, where there is one, lists the types an entry opens
            let mime_changed = before.as_deref().is_some_and(desktop_entry::lists_mime_types) != mime;
            if mime_changed && let Some(dir) = path.parent() {
                run_quietly("update-desktop-database", &[dir.as_os_str()]);
            }
        }
        // an icon theme cache, where there is one, hides icons added after it was made
        if icons && hicolor.join("icon-theme.cache").exists() {
            run_quietly("gtk-update-icon-cache", &["-q".as_ref(), "-t".as_ref(), hicolor.as_os_str()]);
        }
        Ok(())
    }

    /// Removes the user's entry (a copy from a package: its own entry in /usr/share is used again).
    pub fn remove_menu_entry() -> anyhow::Result<()> {
        let path = entry_path().ok_or_else(|| anyhow::anyhow!("no applications folder"))?;
        match std::fs::remove_file(&path) {
            Ok(()) => {
                log::info!("desktop entry removed: {}", path.display());
                if let Some(dir) = path.parent() {
                    run_quietly("update-desktop-database", &[dir.as_os_str()]);
                }
                Ok(())
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    /// The package id the release gives Velopack (`vpk pack -u rustypad` in release.yml).
    const VELOPACK_ID: &str = "rustypad";

    /// The AppImage mount a path is in: the folder named `.mount_…` (the AppImage runtime makes
    /// `$TMPDIR/.mount_<name><random>`) that holds it.
    fn appimage_mount(path: &Path) -> Option<PathBuf> {
        path.ancestors().find(|a| a.file_name().is_some_and(|n| n.to_string_lossy().starts_with(".mount_"))).map(Path::to_path_buf)
    }

    pub fn release_appimage_mounts() {
        let ours = std::env::var_os("APPDIR").map(PathBuf::from);
        let restarted = std::env::var_os("VELOPACK_RESTART").is_some();
        if let Ok(cwd) = std::env::current_dir()
            && (restarted || appimage_mount(&cwd).is_some_and(|mount| ours.as_ref() != Some(&mount)))
            && let Some(home) = std::env::var_os("HOME")
        {
            log::info!("leaving {} for the home folder", cwd.display());
            if let Err(e) = std::env::set_current_dir(&home) {
                log::warn!("could not leave {}: {e}", cwd.display());
            }
        }
        let Ok(fds) = std::fs::read_dir("/proc/self/fd") else { return };
        let fds: Vec<i32> = fds.flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).filter(|&fd| fd >= 3).collect();
        for fd in fds {
            // SAFETY: fcntl on a descriptor number only reads or changes its flags; the one
            // read_dir used is closed by now and gives EBADF, which is ignored.
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
            if flags >= 0 && flags & libc::FD_CLOEXEC == 0 {
                unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) };
                log::debug!("fd {fd} is no longer passed on");
            }
        }
    }

    pub fn remove_appimage() -> anyhow::Result<()> {
        // the start at sign-in first: it names the AppImage
        let mut first_error = crate::startup::set_enabled(false, Path::new("")).err();
        let mut note = |r: std::io::Result<()>, what: &Path| {
            if let Err(e) = r
                && e.kind() != std::io::ErrorKind::NotFound
            {
                log::warn!("removing {}: {e}", what.display());
                first_error.get_or_insert_with(|| anyhow::anyhow!("{}: {e}", what.display()));
            }
        };
        let image = appimage();
        let entry = entry_path();
        let had_mime = current_entry().is_some_and(|e| desktop_entry::lists_mime_types(&e));
        if let Some(path) = &entry {
            note(std::fs::remove_file(path), path);
            // the folder's MIME cache still lists the types the entry opened
            if had_mime && let Some(dir) = path.parent() {
                run_and_wait("update-desktop-database", &[dir.as_os_str()]);
            }
        }
        if let Some(hicolor) = rp_core::paths::hicolor_dir() {
            for icon in ["256x256/apps/rustypad.png", "scalable/apps/rustypad.svg"] {
                let path = hicolor.join(icon);
                note(std::fs::remove_file(&path), &path);
            }
            if hicolor.join("icon-theme.cache").exists() {
                run_and_wait("gtk-update-icon-cache", &["-q".as_ref(), "-t".as_ref(), hicolor.as_os_str()]);
            }
        }
        // Velopack keeps downloaded updates under /var/tmp/velopack/<app id> (its locator) and
        // logs to the temporary folder
        let velopack = Path::new("/var/tmp/velopack").join(VELOPACK_ID);
        note(std::fs::remove_dir_all(&velopack), &velopack);
        let log = std::env::temp_dir().join(format!("velopack_{VELOPACK_ID}.log"));
        note(std::fs::remove_file(&log), &log);
        if let Some(image) = &image {
            note(std::fs::remove_file(image), image);
        }
        match first_error {
            Some(e) => Err(e),
            None => {
                log::info!("removed from this computer: {}", image.as_deref().unwrap_or(Path::new("?")).display());
                Ok(())
            }
        }
    }

    /// Runs a desktop tool when it is installed, on a thread of its own (the caller may be the UI
    /// thread), ignoring its result: the desktops that need it ship it; elsewhere the files alone
    /// are enough.
    fn run_quietly(program: &'static str, args: &[&std::ffi::OsStr]) {
        let args: Vec<std::ffi::OsString> = args.iter().map(|a| a.to_os_string()).collect();
        let _ = std::thread::Builder::new().name(program.into()).spawn(move || run_and_wait(program, &args));
    }

    /// The same, waiting for the tool: for a caller already off the UI thread whose process may
    /// end right after (the removal, which closes rustypad).
    fn run_and_wait(program: &str, args: &[impl AsRef<std::ffi::OsStr>]) {
        let _ =
            std::process::Command::new(program).args(args).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    }
}
