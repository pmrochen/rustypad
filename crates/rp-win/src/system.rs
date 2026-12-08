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

/// Draws a window's frame and material in their dark or light variant (`hwnd`: its Win32 handle).
/// Windows otherwise picks the variant from its own light/dark setting, which leaves the light
/// Mica under the app's Dark theme on a light system (and the other way round).
pub fn set_window_dark(hwnd: isize, dark: bool) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
        // (a Win32 BOOL)
        let value = dark as i32;
        let _ = DwmSetWindowAttribute(
            HWND(hwnd as *mut core::ffi::c_void),
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &value as *const i32 as *const _,
            std::mem::size_of::<i32>() as u32,
        );
    }
    #[cfg(not(windows))]
    let _ = (hwnd, dark);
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

/// Opens a folder in the file manager with `file` selected: in rustyfiles when it is installed
/// (`rustyfiles.exe --select <file>`: a new tab of its window, which comes to the front, or a new
/// window when rustyfiles is set to open folders from other programs in one), else in Explorer.
pub fn reveal(file: &std::path::Path) {
    #[cfg(windows)]
    {
        // (rustyfiles brings its window forward itself: it may, as this program is in front now)
        allow_foreground();
        let file = file.to_path_buf();
        // off the UI thread: finding rustyfiles reads the registry and the disk
        std::thread::spawn(move || {
            if let Some(exe) = rustyfiles_exe()
                && std::process::Command::new(exe).arg("--select").arg(&file).spawn().is_ok()
            {
                return;
            }
            let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{}", file.display())).spawn();
        });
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

/// rustyfiles' program when it is installed (by its setup: Velopack puts it in
/// `<install folder>\current\rustyfiles.exe`, the folder named by its uninstall entry, by default
/// `%LOCALAPPDATA%\rustyfiles`). A portable copy is not found.
pub fn rustyfiles_exe() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        use std::path::PathBuf;
        let registered = windows_registry::CURRENT_USER
            .open(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\rustyfiles")
            .and_then(|k| k.get_string("InstallLocation"))
            .ok()
            .map(PathBuf::from);
        let default = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("rustyfiles"));
        registered.into_iter().chain(default).map(|d| d.join("current").join("rustyfiles.exe")).find(|p| p.is_file())
    }
    #[cfg(not(windows))]
    {
        None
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
