//! "Open rustypad when Windows starts": a value under HKCU\...\Run that starts it in the
//! notification area (`--background`), ready to open a window instantly.

#[cfg(windows)]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const VALUE: &str = "rustypad";

pub fn is_enabled() -> bool {
    #[cfg(windows)]
    {
        windows_registry::CURRENT_USER.open(RUN_KEY).and_then(|k| k.get_string(VALUE)).is_ok()
    }
    #[cfg(not(windows))]
    {
        false
    }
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
    #[cfg(not(windows))]
    {
        let _ = (on, exe);
        anyhow::bail!("not available on this system")
    }
}
