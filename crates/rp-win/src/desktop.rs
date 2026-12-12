//! Linux desktop integration, done by rustypad itself because Velopack ships an AppImage as it is
//! and a tar.gz has no setup either: the applications menu entry (`rustypad.desktop`, which a
//! Wayland desktop also reads for the window's icon), the icons it names, and through them "Open
//! with" for text files (`assoc`) and the start at sign-in (`startup`). The entry is written for
//! an installed copy at every start, so it follows the AppImage when it is moved or updated.
//! Elsewhere the functions do nothing.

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
            if let Err(e) = imp::write_menu_entry(None) {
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

/// Writes the menu entry with or without the MIME types.
pub fn set_mime_types(on: bool) -> anyhow::Result<()> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        imp::write_menu_entry(Some(on))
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
        let mut icons = write_if_changed(&hicolor.join("256x256/apps/rustypad.png"), info.icon_png)?;
        icons |= write_if_changed(&hicolor.join("scalable/apps/rustypad.svg"), info.icon_svg)?;
        let text = desktop_entry::menu_entry(&desktop_entry::MenuEntry {
            exec: &exec.to_string_lossy(),
            comment: &info.comment,
            new_window: &info.new_window,
            translations: &info.translations,
            mime_types: mime,
        });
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

    /// Runs a desktop tool when it is installed, on a thread of its own (the caller may be the UI
    /// thread), ignoring its result: the desktops that need it ship it; elsewhere the files alone
    /// are enough.
    fn run_quietly(program: &'static str, args: &[&std::ffi::OsStr]) {
        let args: Vec<std::ffi::OsString> = args.iter().map(|a| a.to_os_string()).collect();
        let _ = std::thread::Builder::new().name(program.into()).spawn(move || {
            let _ = std::process::Command::new(program)
                .args(args)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        });
    }
}
