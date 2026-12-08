//! "Replace Notepad": Windows starts rustypad whenever anything runs notepad.exe, through the
//! Image File Execution Options "Debugger" value (as Notepad++ does). Windows then runs
//! `rustypad.exe --notepad C:\Windows\notepad.exe <notepad's arguments>`, and rustypad drops the
//! notepad path. The key is machine-wide (HKLM), so changing it needs administrator rights: the
//! app restarts itself elevated with `--set-notepad-redirect=on|off` for just that write.
//!
//! Windows 11 has its own entry there for the Store Notepad: `UseFilter = 1` and one subkey per
//! notepad.exe path (`FilterFullPath`) that sends that path to the Store app. When a subkey's path
//! matches, Windows reads only that subkey, so a `Debugger` on the main key is ignored. The value
//! therefore goes into each such subkey as well (and on the main key, for systems without filters).

#[cfg(windows)]
const IFEO: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\notepad.exe";

/// The argument Windows' redirection puts first; the notepad.exe path follows it.
pub const REDIRECT_ARG: &str = "--notepad";
/// The elevated helper's argument.
pub const SET_ARG: &str = "--set-notepad-redirect";

/// Whether a filter subkey's `FilterFullPath` is a notepad.exe (Windows' own subkeys are for
/// System32, SysWOW64 and the Windows folder).
#[cfg_attr(not(windows), allow(dead_code))]
fn is_notepad_path(path: &str) -> bool {
    let p = path.trim().trim_matches('"').to_ascii_lowercase().replace('/', "\\");
    p == "notepad.exe" || p.ends_with("\\notepad.exe")
}

/// The filter subkeys Windows reads instead of the main key, when filters are on.
#[cfg(windows)]
fn filter_subkeys(key: &windows_registry::Key) -> Vec<String> {
    if key.get_u32("UseFilter").unwrap_or(0) == 0 {
        return Vec::new();
    }
    let Ok(names) = key.keys() else { return Vec::new() };
    names.filter(|name| key.open(name).and_then(|k| k.get_string("FilterFullPath")).is_ok_and(|p| is_notepad_path(&p))).collect()
}

/// Whether running notepad.exe starts rustypad: all of Windows' filter subkeys say so when it has
/// them, else the main key.
pub fn is_redirected() -> bool {
    #[cfg(windows)]
    {
        let ours = |k: &windows_registry::Key| k.get_string("Debugger").is_ok_and(|d| d.to_ascii_lowercase().contains("rustypad"));
        let Ok(key) = windows_registry::LOCAL_MACHINE.open(IFEO) else { return false };
        let filters = filter_subkeys(&key);
        if filters.is_empty() {
            return ours(&key);
        }
        filters.iter().all(|name| key.open(name).is_ok_and(|k| ours(&k)))
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Writes or removes the redirection, on the main key and on Windows' filter subkeys (their own
/// values stay). Needs administrator rights (see [`set_elevated`]).
pub fn write(on: bool, exe: &std::path::Path) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        let key = windows_registry::LOCAL_MACHINE.create(IFEO)?;
        let value = format!("\"{}\" {REDIRECT_ARG}", exe.display());
        let mut targets = vec![key.create("")?];
        for name in filter_subkeys(&key) {
            targets.push(key.create(&name)?);
        }
        for k in targets {
            if on {
                k.set_string("Debugger", &value)?;
            } else {
                let _ = k.remove_value("Debugger");
            }
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (on, exe);
        anyhow::bail!("not available on this system")
    }
}

/// Runs `exe --set-notepad-redirect=on|off` elevated (a UAC prompt) and waits for it. Returns
/// whether the redirection is now as asked.
pub fn set_elevated(on: bool, exe: &std::path::Path) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{INFINITE, WaitForSingleObject};
        use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
        use windows::core::PCWSTR;
        let verb = crate::wide("runas");
        let file = crate::wide(&exe.display().to_string());
        let params = crate::wide(&format!("{SET_ARG}={}", if on { "on" } else { "off" }));
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(params.as_ptr()),
            nShow: 0,
            ..Default::default()
        };
        if ShellExecuteExW(&mut info).is_ok() && !info.hProcess.is_invalid() {
            WaitForSingleObject(info.hProcess, INFINITE);
            let _ = CloseHandle(info.hProcess);
        }
        is_redirected() == on
    }
    #[cfg(not(windows))]
    {
        let _ = (on, exe);
        false
    }
}

/// Drops the `--notepad <path to notepad.exe>` pair Windows' redirection puts in front.
pub fn strip_redirect_args(args: &mut Vec<String>) {
    if let Some(i) = args.iter().position(|a| a == REDIRECT_ARG) {
        args.remove(i);
        if args.get(i).is_some_and(|a| a.to_ascii_lowercase().trim_matches('"').ends_with("notepad.exe")) {
            args.remove(i);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn windows_filters_for_notepad_are_recognised() {
        assert!(super::is_notepad_path(r"C:\Windows\System32\notepad.exe"));
        assert!(super::is_notepad_path(r"C:\WINDOWS\SysWOW64\NOTEPAD.EXE"));
        assert!(super::is_notepad_path(r#""C:\Windows\notepad.exe""#));
        assert!(!super::is_notepad_path(r"C:\Tools\notepad.exe.bak"));
        assert!(!super::is_notepad_path(r"C:\Tools\mynotepad.exe"));
    }

    #[test]
    fn the_notepad_path_is_dropped() {
        let mut a: Vec<String> = ["--notepad", "C:\\Windows\\System32\\notepad.exe", "x.txt"].map(String::from).to_vec();
        super::strip_redirect_args(&mut a);
        assert_eq!(a, ["x.txt"]);
        let mut a: Vec<String> = ["x.txt"].map(String::from).to_vec();
        super::strip_redirect_args(&mut a);
        assert_eq!(a, ["x.txt"]);
    }
}
