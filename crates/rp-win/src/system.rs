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

/// Lets this program write to the console it was started from: a Windows program with windows has
/// none of its own. Output sent to a file or a pipe stays there. Nothing to do elsewhere.
pub fn attach_console() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE};
        use windows::Win32::Storage::FileSystem::{
            CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        };
        use windows::Win32::System::Console::{
            ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
        };
        let given = |h| GetStdHandle(h).ok().filter(|h: &HANDLE| !h.is_invalid() && !h.0.is_null());
        let before = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|h| (h, given(h)));
        if AttachConsole(ATTACH_PARENT_PROCESS).is_err() {
            return;
        }
        for (h, was) in before {
            let to = was.or_else(|| {
                let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
                let access = GENERIC_READ.0 | GENERIC_WRITE.0;
                let flags = FILE_FLAGS_AND_ATTRIBUTES(0);
                CreateFileW(windows::core::w!("CONOUT$"), access, share, None, OPEN_EXISTING, flags, None).ok()
            });
            if let Some(to) = to {
                let _ = SetStdHandle(h, to);
            }
        }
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

/// Whether the user's numbers have a decimal comma, by the system's regional settings (not its
/// display language, which can be another one).
pub fn decimal_comma() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SDECIMAL};
        // (no name: the user's own settings, with a separator changed by hand. Asked for each time, as
        // they can change while rustypad runs)
        let mut text = [0u16; 8];
        let len = unsafe { GetLocaleInfoEx(windows::core::PCWSTR::null(), LOCALE_SDECIMAL, Some(&mut text)) };
        len > 1 && text[0] == u16::from(b',')
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // LC_ALL, LC_NUMERIC or LANG, which stay as they were when rustypad started. A locale that is
        // not installed has a decimal point, as in other programs.
        static COMMA: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *COMMA.get_or_init(|| unsafe {
            let locale = libc::newlocale(libc::LC_NUMERIC_MASK, c"".as_ptr(), std::ptr::null_mut());
            if locale.is_null() {
                return false;
            }
            let separator = libc::nl_langinfo_l(libc::RADIXCHAR, locale);
            let comma = !separator.is_null() && std::ffi::CStr::from_ptr(separator) == c",";
            libc::freelocale(locale);
            comma
        })
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    false
}

/// A date and time (year, month, day, hour, minute) as the user's regional settings write short ones
/// ("23.12.2026 14:16"), on Linux as the locale does (LC_TIME). `None` where there is no such format, also in
/// the locale "C", whose American short year nobody has chosen: the caller writes its own.
pub fn short_date_time(date: (u16, u16, u16), time: (u16, u16)) -> Option<String> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::SYSTEMTIME;
        use windows::Win32::Globalization::{DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};
        use windows::core::PCWSTR;
        let at = SYSTEMTIME { wYear: date.0, wMonth: date.1, wDay: date.2, wHour: time.0, wMinute: time.1, ..Default::default() };
        let (mut day, mut clock) = ([0u16; 80], [0u16; 80]);
        // (no name: the user's own settings; the length counts the zero at the end)
        let (n, m) = unsafe {
            (
                GetDateFormatEx(PCWSTR::null(), DATE_SHORTDATE, Some(&at), PCWSTR::null(), Some(&mut day), PCWSTR::null()),
                GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(&at), PCWSTR::null(), Some(&mut clock)),
            )
        };
        let text = |s: &[u16], n: i32| (n > 1).then(|| String::from_utf16_lossy(&s[..n as usize - 1]));
        Some(format!("{} {}", text(&day, n)?, text(&clock, m)?))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        // (kept for the life of the process, as its environment does not change)
        static FORMAT: std::sync::OnceLock<Option<TimeFormat>> = std::sync::OnceLock::new();
        FORMAT.get_or_init(|| TimeFormat::of(c"")).as_ref()?.write(date, time)
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    {
        let _ = (date, time);
        None
    }
}

/// A locale's short date and time without seconds.
#[cfg(all(unix, not(target_os = "macos")))]
struct TimeFormat {
    locale: libc::locale_t,
    format: &'static std::ffi::CStr,
}

// SAFETY: a locale made by `newlocale` is only read from then on, which any thread may do.
#[cfg(all(unix, not(target_os = "macos")))]
unsafe impl Send for TimeFormat {}
#[cfg(all(unix, not(target_os = "macos")))]
unsafe impl Sync for TimeFormat {}

#[cfg(all(unix, not(target_os = "macos")))]
impl TimeFormat {
    /// `name`: a locale, or nothing for the user's own.
    fn of(name: &std::ffi::CStr) -> Option<Self> {
        unsafe {
            let locale = libc::newlocale(libc::LC_TIME_MASK, name.as_ptr(), std::ptr::null_mut());
            if locale.is_null() {
                return None;
            }
            let own = |item| std::ffi::CStr::from_ptr(libc::nl_langinfo_l(item, locale)).to_bytes();
            if own(libc::D_FMT) == b"%m/%d/%y" {
                libc::freelocale(locale);
                return None;
            }
            // A locale has its time only with seconds. What it says is whether the hours go to 12 or 24.
            let twelve = own(libc::T_FMT).windows(2).any(|w| matches!(w, b"%r" | b"%I" | b"%l" | b"%p"));
            Some(Self { locale, format: if twelve { c"%x %-I:%M %p" } else { c"%x %H:%M" } })
        }
    }

    fn write(&self, date: (u16, u16, u16), time: (u16, u16)) -> Option<String> {
        let mut text = [0u8; 200];
        let len = unsafe {
            let mut at: libc::tm = std::mem::zeroed();
            at.tm_year = i32::from(date.0) - 1900;
            at.tm_mon = i32::from(date.1) - 1;
            at.tm_mday = i32::from(date.2);
            at.tm_hour = i32::from(time.0);
            at.tm_min = i32::from(time.1);
            // (fills in the day of the week, which some locales write)
            libc::timegm(&mut at);
            libc::strftime_l(text.as_mut_ptr().cast(), text.len(), self.format.as_ptr(), &at, self.locale)
        };
        // (one with an older encoding than UTF-8 may give what is not text here)
        std::str::from_utf8(&text[..len]).ok().filter(|t| !t.is_empty()).map(String::from)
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
/// On Linux it is rustyfiles too when it is installed, else the file manager is asked over D-Bus
/// (`org.freedesktop.FileManager1`, which Nautilus, Dolphin, Nemo, Caja and Thunar answer), else
/// through the portal's OpenDirectory, else the folder opens with `xdg-open` (nothing selected).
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
        // off the UI thread: finding rustyfiles reads the disk, and a file manager may be started
        // by D-Bus activation
        let file = file.to_path_buf();
        let _ = std::thread::Builder::new().name("reveal".into()).spawn(move || {
            if !rustyfiles_exe().is_some_and(|exe| rustyfiles::select(&exe, &file)) {
                futures::executor::block_on(portal::reveal(&file));
            }
        });
    }
}

/// rustyfiles' program when it is installed (by its setup: Velopack puts it in
/// `<install folder>\current\rustyfiles.exe`, the folder named by its uninstall entry, by default
/// `%LOCALAPPDATA%\rustyfiles`). A portable copy is not found. On Linux: `rustyfiles` on the PATH
/// (its .deb and .rpm put it in /usr/bin), else the program its applications menu entry starts,
/// which is how an AppImage is found.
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
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        rustyfiles::find(&std::env::var_os("PATH").unwrap_or_default(), &rp_core::paths::all_applications_dirs())
    }
    #[cfg(target_os = "macos")]
    {
        None
    }
}

/// rustyfiles on Linux: where it is, and asking it to show a file.
#[cfg(all(unix, not(target_os = "macos")))]
mod rustyfiles {
    use std::ffi::OsStr;
    use std::os::unix::fs::PermissionsExt as _;
    use std::os::unix::process::CommandExt as _;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// A rustyfiles that ends with an error within this time has shown nothing.
    const FAILED_START: Duration = Duration::from_secs(10);

    fn is_program(p: &Path) -> bool {
        p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }

    /// `rustyfiles` in a folder of `path`, else the program of a menu entry in `applications`.
    /// An AppImage has an entry when AppImageLauncher, Gear Lever or the like put it in the menu, or
    /// when rustyfiles is the default file manager (it then writes `com.rustyfiles.linux.desktop`
    /// itself). The entries' file names differ, but each has "rustyfiles" in it; `Name` tells
    /// rustyfiles from its relatives (AppImageLauncher can add the version: "rustyfiles (1.3.3)").
    pub fn find(path: &OsStr, applications: &[PathBuf]) -> Option<PathBuf> {
        let on_path = std::env::split_paths(path).filter(|d| d.is_absolute()).map(|d| d.join("rustyfiles")).find(|p| is_program(p));
        on_path.or_else(|| {
            applications.iter().find_map(|dir| {
                let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
                    .ok()?
                    .flatten()
                    .filter(|e| {
                        let name = e.file_name().to_string_lossy().to_lowercase();
                        name.contains("rustyfiles") && name.ends_with(".desktop")
                    })
                    .map(|e| e.path())
                    .collect();
                // (a folder is read in no particular order)
                entries.sort();
                entries.iter().find_map(|entry| {
                    let (name, program) = rp_core::desktop_entry::name_and_program(&std::fs::read_to_string(entry).ok()?)?;
                    let name = name.to_lowercase();
                    let program = PathBuf::from(program);
                    let ours = name == "rustyfiles" || name.starts_with("rustyfiles (");
                    (ours && program.is_absolute() && is_program(&program)).then_some(program)
                })
            })
        })
    }

    /// Asks rustyfiles to show `file` selected in its folder: in a new tab when it runs (this
    /// process then ends at once), else in a new window. Returns false when it could not, so that
    /// another file manager is asked: it did not start, or it ended with an error right away (no
    /// Vulkan, a folder that is gone). While it runs, this waits for it on the caller's thread,
    /// which also keeps it from staying behind as a zombie once it ends.
    pub fn select(exe: &Path, file: &Path) -> bool {
        let started = Instant::now();
        let child = Command::new(exe)
            .arg("--select")
            .arg(file)
            // rustypad's own AppImage, when it runs from one, is not rustyfiles'
            .env_remove("APPIMAGE")
            .env_remove("APPDIR")
            .env_remove("ARGV0")
            .env_remove("OWD")
            // its log is not rustypad's, and Ctrl+C in the terminal rustypad was started from is not for it
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn();
        match child.and_then(|mut c| c.wait()) {
            Ok(status) if status.success() || started.elapsed() > FAILED_START => true,
            Ok(status) => {
                log::info!("rustyfiles ({}): {status}", exe.display());
                false
            }
            Err(e) => {
                log::info!("rustyfiles ({}): {e}", exe.display());
                false
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// A scratch folder, removed at the end.
        struct Scratch(PathBuf);

        impl Scratch {
            fn new(name: &str) -> Self {
                let dir = std::env::temp_dir().join(format!("rustypad-{name}-{}", std::process::id()));
                let _ = std::fs::remove_dir_all(&dir);
                std::fs::create_dir_all(&dir).unwrap();
                Scratch(dir)
            }

            fn write(&self, name: &str, text: &str, mode: u32) -> PathBuf {
                let path = self.0.join(name);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, text).unwrap();
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
                path
            }

            fn entry(&self, name: &str, title: &str, exec: &Path) {
                self.write(name, &format!("[Desktop Entry]\nName={title}\nExec=\"{}\" %U\n", exec.display()), 0o644);
            }
        }

        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        #[test]
        fn rustyfiles_is_found_on_the_path_first_then_by_its_menu_entry() {
            let s = Scratch::new("find-rustyfiles");
            let bin = s.0.join("bin");
            let apps = [s.0.join("none"), s.0.join("user"), s.0.join("system")];
            let find = || super::find(bin.as_os_str(), &apps);
            let image = s.write("My apps/rustyfiles.AppImage", "", 0o755);
            assert_eq!(find(), None);

            // a relative of rustyfiles, an entry whose program is gone, and one that is not a program
            s.entry("user/rustyfiles-lite.desktop", "rustyfiles lite", &image);
            s.entry("user/a-rustyfiles.desktop", "rustyfiles", &s.0.join("gone"));
            s.entry("user/b-rustyfiles.desktop", "rustyfiles", &s.write("text", "", 0o644));
            assert_eq!(find(), None);

            s.entry("system/appimagekit_0123-rustyfiles.desktop", "rustyfiles (1.3.3)", &image);
            assert_eq!(find(), Some(image.clone()));
            // the user's own entry wins over the system's
            let newer = s.write("rustyfiles-new.AppImage", "", 0o755);
            s.entry("user/com.rustyfiles.linux.desktop", "RustyFiles", &newer);
            assert_eq!(find(), Some(newer));

            let installed = s.write("bin/rustyfiles", "", 0o755);
            assert_eq!(find(), Some(installed));
        }

        #[test]
        fn a_rustyfiles_that_fails_leaves_the_file_to_another_file_manager() {
            let file = Path::new("/tmp/a b.txt");
            assert!(!select(Path::new("/nonexistent/rustyfiles"), file));
            // (programs every system has: `true` takes the arguments and ends well, `false` does not)
            assert!(select(Path::new("/bin/true"), file));
            assert!(!select(Path::new("/bin/false"), file));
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

#[cfg(all(test, unix, not(target_os = "macos")))]
mod linux_tests {
    use super::TimeFormat;

    #[test]
    fn dates_as_the_locale_writes_them() {
        assert!(TimeFormat::of(c"C").is_none());
        // (only where these are installed)
        for (locale, text) in [(c"pl_PL.UTF-8", "23.12.2026 14:16"), (c"en_US.UTF-8", "12/23/2026 2:16 PM")] {
            if let Some(format) = TimeFormat::of(locale) {
                assert_eq!(format.write((2026, 12, 23), (14, 16)).as_deref(), Some(text));
            }
        }
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    /// Whatever the regional format is, the year and the minutes are in it.
    #[test]
    fn dates_in_the_regional_format() {
        let text = super::short_date_time((2026, 12, 23), (14, 16)).unwrap();
        assert!(text.contains("26") && text.contains("23") && text.contains("16"), "{text}");
        assert!(!text.contains('\0'), "{text:?}");
    }
}
