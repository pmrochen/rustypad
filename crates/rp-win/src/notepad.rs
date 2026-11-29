//! "Replace Notepad": Windows starts rustypad whenever anything runs notepad.exe, through the
//! Image File Execution Options "Debugger" value (as Notepad++ does). Windows then runs
//! `rustypad.exe --notepad C:\Windows\notepad.exe <notepad's arguments>`, and rustypad drops the
//! notepad path. The key is machine-wide (HKLM), so changing it needs administrator rights: the
//! app restarts itself elevated with `--set-notepad-redirect=on|off` for just that write.

#[cfg(windows)]
const IFEO: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\notepad.exe";

/// The argument Windows' redirection puts first; the notepad.exe path follows it.
pub const REDIRECT_ARG: &str = "--notepad";
/// The elevated helper's argument.
pub const SET_ARG: &str = "--set-notepad-redirect";

pub fn is_redirected() -> bool {
    #[cfg(windows)]
    {
        windows_registry::LOCAL_MACHINE
            .open(IFEO)
            .and_then(|k| k.get_string("Debugger"))
            .is_ok_and(|d| d.to_ascii_lowercase().contains("rustypad"))
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Writes or removes the redirection. Needs administrator rights (see [`set_elevated`]).
pub fn write(on: bool, exe: &std::path::Path) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        let key = windows_registry::LOCAL_MACHINE.create(IFEO)?;
        if on {
            key.set_string("Debugger", format!("\"{}\" {REDIRECT_ARG}", exe.display()))?;
        } else {
            let _ = key.remove_value("Debugger");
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
    fn the_notepad_path_is_dropped() {
        let mut a: Vec<String> = ["--notepad", "C:\\Windows\\System32\\notepad.exe", "x.txt"].map(String::from).to_vec();
        super::strip_redirect_args(&mut a);
        assert_eq!(a, ["x.txt"]);
        let mut a: Vec<String> = ["x.txt"].map(String::from).to_vec();
        super::strip_redirect_args(&mut a);
        assert_eq!(a, ["x.txt"]);
    }
}
