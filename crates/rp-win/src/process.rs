//! Which processes of a program have a button on the taskbar. The window shown while an update is applied stays until
//! the updated rustypad has one.

use std::collections::BTreeSet;
use std::path::Path;

/// The processes that run `program` and have a window with a button on the taskbar. It asks the windows for nothing
/// that they would have to answer (a title, say), so one that hangs does not hold it up. Empty outside Windows.
pub fn with_task_windows(program: &Path) -> BTreeSet<u32> {
    #[cfg(windows)]
    {
        let mut processes: BTreeSet<u32> =
            taskbar::top_level_windows().filter(|w| taskbar::has_button(*w)).filter_map(taskbar::process).collect();
        // (paths differ in case only by who wrote them)
        let wanted = program.to_string_lossy().to_lowercase();
        processes.retain(|id| taskbar::program(*id).is_some_and(|path| path.to_lowercase() == wanted));
        processes
    }
    #[cfg(not(windows))]
    {
        let _ = program;
        BTreeSet::new()
    }
}

#[cfg(windows)]
mod taskbar {
    use windows::Win32::Foundation::{HANDLE, HWND};
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GW_OWNER, GetWindow, GetWindowInfo, GetWindowThreadProcessId, WINDOWINFO, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_MINIMIZE, WS_VISIBLE,
    };
    use windows::core::{Owned, PCWSTR, PWSTR};

    /// The windows on the desktop, from the front to the back. It ends early when the window it is at closes
    /// meanwhile: whoever waits for a window asks again anyway.
    pub fn top_level_windows() -> impl Iterator<Item = HWND> {
        let after = |window: Option<HWND>| unsafe { FindWindowExW(None, window, PCWSTR::null(), PCWSTR::null()).ok() };
        std::iter::successors(after(None), move |window| after(Some(*window)))
    }

    /// Whether the taskbar has a button for a window. It has one for a window that asks for it, and for one that
    /// belongs to no other and is neither a tool window nor one that never takes the keyboard. Seen it must be:
    /// not hidden, not cloaked (a store app that is suspended, a window on another desktop), not empty.
    pub fn has_button(window: HWND) -> bool {
        let mut info = WINDOWINFO { cbSize: size_of::<WINDOWINFO>() as u32, ..Default::default() };
        if unsafe { GetWindowInfo(window, &mut info) }.is_err() || !info.dwStyle.contains(WS_VISIBLE) {
            return false;
        }
        let place = info.rcWindow;
        let empty = place.left >= place.right || place.top >= place.bottom;
        if empty && !info.dwStyle.contains(WS_MINIMIZE) {
            return false;
        }
        let kind = info.dwExStyle;
        let listed = kind.contains(WS_EX_APPWINDOW)
            || !(kind.contains(WS_EX_TOOLWINDOW) || kind.contains(WS_EX_NOACTIVATE) || unsafe { GetWindow(window, GW_OWNER) }.is_ok());
        listed && !cloaked(window)
    }

    fn cloaked(window: HWND) -> bool {
        let mut why = 0_u32;
        let answer = unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut why).cast(), size_of_val(&why) as u32) };
        answer.is_ok() && why != 0
    }

    pub fn process(window: HWND) -> Option<u32> {
        let mut id = 0;
        let thread = unsafe { GetWindowThreadProcessId(window, Some(&mut id)) };
        (thread != 0).then_some(id)
    }

    /// The path of the program that a process runs. `None` for one that has ended, or may not be asked.
    pub fn program(process: u32) -> Option<String> {
        // (the longest path Windows has)
        let mut path = vec![0_u16; 0x8000];
        let mut letters = path.len() as u32;
        unsafe {
            let handle: Owned<HANDLE> = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?);
            QueryFullProcessImageNameW(*handle, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut letters).ok()?;
        }
        path.truncate(letters as usize);
        Some(String::from_utf16_lossy(&path))
    }
}
