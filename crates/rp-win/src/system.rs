//! What the system looks like: Windows version, accent colour, animation preference.

/// Windows build number (0 elsewhere).
pub fn windows_build() -> u32 {
    #[cfg(windows)]
    {
        use std::sync::OnceLock;
        static BUILD: OnceLock<u32> = OnceLock::new();
        *BUILD.get_or_init(|| {
            windows_registry::LOCAL_MACHINE
                .open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
                .and_then(|k| k.get_string("CurrentBuildNumber"))
                .ok()
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(0)
        })
    }
    #[cfg(not(windows))]
    {
        0
    }
}

/// Whether the window materials (Mica, Mica Alt, Acrylic) exist: Windows 11 22H2 (build 22621) and later.
pub fn materials_available() -> bool {
    cfg!(windows) && windows_build() >= 22621
}

/// The user's Windows accent colour as 0xRRGGBB.
pub fn accent_color() -> Option<u32> {
    #[cfg(windows)]
    {
        // DWM stores it as 0xAABBGGRR
        let v = windows_registry::CURRENT_USER.open(r"Software\Microsoft\Windows\DWM").and_then(|k| k.get_u32("AccentColor")).ok()?;
        let (r, g, b) = (v & 0xFF, (v >> 8) & 0xFF, (v >> 16) & 0xFF);
        Some((r << 16) | (g << 8) | b)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Windows' "Animation effects" switch (Accessibility > Visual effects).
pub fn animations_enabled() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{
            SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
        };
        let mut on = windows::core::BOOL(1);
        let _ =
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        on.as_bool()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Opens a folder in the file manager with `file` selected (Explorer; rustyfiles when it is the
/// default file manager, since it takes over that verb).
pub fn reveal(file: &std::path::Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{}", file.display())).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg("-R").arg(file).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(dir) = file.parent() {
            let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
        }
    }
}

/// Opens a URL or a file with its default program.
pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let (verb, target) = (crate::wide("open"), crate::wide(url));
        unsafe {
            ShellExecuteW(None, windows::core::PCWSTR(verb.as_ptr()), windows::core::PCWSTR(target.as_ptr()), None, None, SW_SHOWNORMAL);
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

/// Lets the running instance bring its window to the front when this process hands it a file
/// (Windows only lets the foreground process give that right away).
pub fn allow_foreground() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}
