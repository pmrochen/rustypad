//! "Open rustypad when Windows starts": a value under HKCU\...\Run that starts it in the
//! notification area (`--background`), ready to open a window instantly. On Linux the same is an
//! XDG autostart entry (`$XDG_CONFIG_HOME/autostart/rustypad.desktop`).

#[cfg(windows)]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const VALUE: &str = "rustypad";

pub fn is_enabled() -> bool {
    #[cfg(windows)]
    {
        windows_registry::CURRENT_USER.open(RUN_KEY).and_then(|k| k.get_string(VALUE)).is_ok()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        autostart_path().is_some_and(|p| p.is_file())
    }
    #[cfg(target_os = "macos")]
    {
        false
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn autostart_path() -> Option<std::path::PathBuf> {
    Some(rp_core::paths::autostart_dir()?.join(rp_core::desktop_entry::FILE_NAME))
}

pub fn set_enabled(on: bool, exe: &std::path::Path) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        let key = windows_registry::CURRENT_USER.create(RUN_KEY)?;
        if on {
            key.set_string(VALUE, format!("\"{}\" --background", exe.display()))?;
        } else {
            let _ = key.remove_value(VALUE);
        }
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let Some(path) = autostart_path() else { anyhow::bail!("no autostart folder") };
        if on {
            // the AppImage file rather than the binary inside it (see desktop::launcher)
            let exec = crate::desktop::launcher().unwrap_or_else(|| exe.to_path_buf());
            rp_core::paths::write_atomic(&path, rp_core::desktop_entry::autostart_entry(&exec.to_string_lossy()).as_bytes())?;
        } else if path.exists() {
            std::fs::remove_file(&path)?;
        }
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (on, exe);
        anyhow::bail!("not available on this system")
    }
}
