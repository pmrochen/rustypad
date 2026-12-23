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

/// Lets the menus Windows draws (the tray icon's, a window's own) follow the system's dark mode (uxtheme's
/// undocumented SetPreferredAppMode, ordinal 135, the same call File Explorer's menus rely on).
/// Harmless where it is missing.
#[cfg(windows)]
pub(crate) fn allow_dark_menus() {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::core::{PCSTR, w};
    unsafe {
        let Ok(ux) = LoadLibraryW(w!("uxtheme.dll")) else {
            return;
        };
        if let Some(f) = GetProcAddress(ux, PCSTR(135 as *const u8)) {
            // 1 = AllowDark: dark when Windows' app mode is dark
            let set_mode: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set_mode(1);
        }
    }
}

/// The system's accent colour as 0xRRGGBB: Windows' own, or on Linux the one the desktop reports
/// through the settings portal (known once `watch_desktop` has read it; GNOME 47 and later, KDE).
pub fn accent_color() -> Option<u32> {
    #[cfg(windows)]
    {
        // DWM stores it as 0xAABBGGRR
        let v = windows_registry::CURRENT_USER.open(r"Software\Microsoft\Windows\DWM").and_then(|k| k.get_u32("AccentColor")).ok()?;
        let (r, g, b) = (v & 0xFF, (v >> 8) & 0xFF, (v >> 16) & 0xFF);
        Some((r << 16) | (g << 8) | b)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        *portal::ACCENT.lock().unwrap_or_else(|e| e.into_inner())
    }
    #[cfg(target_os = "macos")]
    {
        None
    }
}

/// Follows the desktop's accent colour and reduced-motion setting where they have to be asked
/// for: on Linux a thread of its own reads the settings portal, then waits for its changes, and runs
/// `accent_changed` (on that thread) each time the colour is known or changes. Windows' values are
/// read when needed: nothing to do there.
pub fn watch_desktop(accent_changed: impl Fn() + Send + 'static) {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::thread::Builder::new()
            .name("desktop-settings".into())
            .spawn(move || futures::executor::block_on(portal::watch(accent_changed)));
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    let _ = accent_changed;
}

#[cfg(all(unix, not(target_os = "macos")))]
mod portal {
    use ashpd::desktop::settings::{ReducedMotion, Settings};
    use futures::{StreamExt as _, stream};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    pub static ACCENT: Mutex<Option<u32>> = Mutex::new(None);
    pub static REDUCED_MOTION: AtomicBool = AtomicBool::new(false);

    /// The portal gives the colour as red, green and blue from 0 to 1; a value outside that range
    /// means the desktop has no accent colour set.
    fn rgb(c: ashpd::desktop::Color) -> Option<u32> {
        let channel = |v: f64| (0.0..=1.0).contains(&v).then(|| (v * 255.).round() as u32);
        Some((channel(c.red())? << 16) | (channel(c.green())? << 8) | channel(c.blue())?)
    }

    fn set_accent(value: Option<u32>, changed: &impl Fn()) {
        let mut accent = ACCENT.lock().unwrap_or_else(|e| e.into_inner());
        if *accent != value {
            *accent = value;
            drop(accent);
            changed();
        }
    }

    fn set_motion(m: ReducedMotion) {
        REDUCED_MOTION.store(m == ReducedMotion::ReducedMotion, Ordering::Relaxed);
    }

    enum Change {
        Accent(ashpd::desktop::Color),
        Motion(ReducedMotion),
    }

    /// See `reveal`: the file manager, the portal, then `xdg-open` on the folder.
    pub async fn reveal(file: &std::path::Path) {
        let uri = rp_core::paths::file_uri(file);
        if let Ok(bus) = ashpd::zbus::Connection::session().await {
            let shown = bus
                .call_method(
                    Some("org.freedesktop.FileManager1"),
                    "/org/freedesktop/FileManager1",
                    Some("org.freedesktop.FileManager1"),
                    "ShowItems",
                    &(vec![uri.as_str()], ""),
                )
                .await;
            match shown {
                Ok(_) => return,
                Err(e) => log::info!("file manager over D-Bus: {e}"),
            }
        }
        if let Ok(f) = std::fs::File::open(file) {
            match ashpd::desktop::open_uri::OpenDirectoryRequest::default().send(&f).await {
                Ok(_) => return,
                Err(e) => log::info!("OpenDirectory portal: {e}"),
            }
        }
        if let Some(dir) = file.parent() {
            let _ = std::process::Command::new("xdg-open").arg(dir).status();
        }
    }

    pub async fn watch(accent_changed: impl Fn()) {
        // no portal, or one without these settings (older desktops): the app's own defaults stay
        let Ok(settings) = Settings::new().await else { return };
        if let Ok(c) = settings.accent_color().await {
            set_accent(rgb(c), &accent_changed);
        }
        if let Ok(m) = settings.reduced_motion().await {
            set_motion(m);
        }
        let accent = settings.receive_accent_color_changed().await.ok().map(|s| s.map(Change::Accent));
        let motion = settings.receive_reduced_motion_changed().await.ok().map(|s| s.map(Change::Motion));
        let mut changes = stream::select(stream::iter(accent).flatten(), stream::iter(motion).flatten());
        while let Some(change) = changes.next().await {
            match change {
                Change::Accent(c) => set_accent(rgb(c), &accent_changed),
                Change::Motion(m) => set_motion(m),
            }
        }
    }
}

/// Whether the system wants animations: Windows' "Animation effects" switch (Accessibility > Visual
/// effects), or on Linux the desktop's reduced-motion setting.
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
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // the desktop's "reduce motion" through the settings portal (see `watch_desktop`)
        !portal::REDUCED_MOTION.load(std::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(target_os = "macos")]
    {
        true
    }
}

/// Opens a folder in the file manager with `file` selected: in rustyfiles when it is installed
/// (`rustyfiles.exe --select <file>`: a new tab of its window, which comes to the front, or a new
/// window when rustyfiles is set to open folders from other programs in one), else in Explorer.
/// On Linux the file manager is asked over D-Bus (`org.freedesktop.FileManager1`, which Nautilus,
/// Dolphin, Nemo, Caja and Thunar answer), else through the portal's OpenDirectory, else the
/// folder opens with `xdg-open` (nothing selected).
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
        // off the UI thread: D-Bus calls, and a file manager may be started by D-Bus activation
        let file = file.to_path_buf();
        let _ = std::thread::Builder::new().name("reveal".into()).spawn(move || futures::executor::block_on(portal::reveal(&file)));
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
