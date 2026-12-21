//! Which processes of a program show a window on the taskbar. The update splash waits with it for
//! the updated rustypad's window (rustyfiles' `tasklist::processes_with_task_windows`).

use std::path::Path;

/// The processes running `exe` that have a visible window of the taskbar's kind: top-level, not
/// owned, not a tool window, not cloaked, of some size. Only the windows' styles, sizes and
/// processes are read, never their titles: a window that does not answer its messages cannot hold
/// the check up. Empty outside Windows.
pub fn with_task_windows(exe: &Path) -> Vec<u32> {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::{HWND, LPARAM, RECT};
        use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
        use windows::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic,
            IsWindowVisible, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        };
        use windows::core::BOOL;

        unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
            let out = unsafe { &mut *(l.0 as *mut Vec<u32>) };
            unsafe {
                if !IsWindowVisible(h).as_bool() {
                    return BOOL(1);
                }
                let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
                let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
                let task = ex & WS_EX_APPWINDOW.0 != 0 || !owned && ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) == 0;
                let mut cloaked: u32 = 0;
                let is_cloaked = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4).is_ok() && cloaked != 0;
                if !task || is_cloaked {
                    return BOOL(1);
                }
                let mut r = RECT::default();
                let _ = GetWindowRect(h, &mut r);
                if !IsIconic(h).as_bool() && (r.right - r.left <= 0 || r.bottom - r.top <= 0) {
                    return BOOL(1);
                }
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid != 0 && !out.contains(&pid) {
                    out.push(pid);
                }
            }
            BOOL(1)
        }

        let mut pids: Vec<u32> = Vec::new();
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut pids as *mut Vec<u32> as isize));
        }
        let want = exe.to_string_lossy().to_lowercase();
        pids.into_iter().filter(|&pid| exe_of(pid).is_some_and(|e| e.to_lowercase() == want)).collect()
    }
    #[cfg(not(windows))]
    {
        let _ = exe;
        Vec::new()
    }
}

/// The full path of the program a process runs; `None` when it cannot be opened with the limited
/// query right, or has ended.
#[cfg(windows)]
fn exe_of(pid: u32) -> Option<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows::core::PWSTR;
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(p);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}
