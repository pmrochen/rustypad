//! The system's own menu of a window (Restore, Move, Size, Minimize, Maximize, Close). rustypad
//! draws its title bar itself, so Windows does not know the app's icon in it as the place that opens
//! this menu; GPUI has a call for it on Linux (`Window::show_window_menu`) and none on Windows.
//!
//! Outside Windows the one that opens it does nothing.

/// Where a menu opened from the app's icon goes, in the window's client area (screen pixels): the
/// icon's place, under which the menu drops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IconRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// What opened a window's menu, which decides its place and what the next press does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenedBy {
    /// A press on the app's icon: under the icon. A second press there closes the menu, and the window
    /// too when the two make a double-click, as in Windows' own title bars.
    Icon,
    /// Alt+Space: under the icon's place, the first item highlighted, as Windows does.
    Keys,
    /// A right-click on the title bar: at the pointer, in the window's client area (screen pixels).
    Pointer { x: i32, y: i32 },
}

/// Opens the window's menu (`hwnd`: its Win32 handle; `icon`: the place of the app's icon, or of the
/// menu button there) and does what is chosen in it.
///
/// It returns once the menu has closed, and Windows runs the app's messages meanwhile: call it with
/// nothing of the app borrowed (GPUI would panic), from a task and not from an event handler.
pub fn show(hwnd: isize, icon: IconRect, by: OpenedBy) {
    #[cfg(windows)]
    imp::show(hwnd, icon, by);
    #[cfg(not(windows))]
    let _ = (hwnd, icon, by);
}

/// Whether a window is a Wayland one, where the place of its menu is counted from the window without
/// its shadow (on X11 with it).
pub fn is_wayland(window: &impl raw_window_handle::HasWindowHandle) -> bool {
    window.window_handle().is_ok_and(|h| matches!(h.as_raw(), raw_window_handle::RawWindowHandle::Wayland(_)))
}

#[cfg(windows)]
mod imp {
    use super::{IconRect, OpenedBy};
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{ClientToScreen, PtInRect};
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetDoubleClickTime, VK_DOWN};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnableMenuItem, GWL_STYLE, GetSystemMenu, GetWindowLongW, HMENU, IsIconic, IsZoomed, MF_BYCOMMAND, MF_ENABLED, MF_GRAYED, MSG,
        PM_NOREMOVE, PM_REMOVE, PeekMessageW, PostMessageW, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_MOVE, SC_RESTORE, SC_SIZE,
        SetMenuDefaultItem, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_TOPALIGN, TrackPopupMenu, WINDOW_STYLE, WM_KEYDOWN,
        WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_SYSCOMMAND, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
        WS_THICKFRAME,
    };

    fn window(hwnd: isize) -> HWND {
        HWND(hwnd as *mut core::ffi::c_void)
    }

    pub(super) fn show(hwnd: isize, icon: IconRect, by: OpenedBy) {
        let hwnd = window(hwnd);
        crate::system::allow_dark_menus();
        unsafe {
            let menu = GetSystemMenu(hwnd, false);
            if menu.is_invalid() {
                return;
            }
            set_states(hwnd, menu);
            let (mut from, mut to) = (POINT { x: icon.left, y: icon.top }, POINT { x: icon.right, y: icon.bottom });
            let _ = ClientToScreen(hwnd, &mut from);
            let _ = ClientToScreen(hwnd, &mut to);
            let mut at = POINT { x: from.x, y: to.y };
            if let OpenedBy::Pointer { x, y } = by {
                at = POINT { x, y };
                let _ = ClientToScreen(hwnd, &mut at);
            }
            if by == OpenedBy::Keys {
                // Highlights the first item once the menu is open. (Not `SC_KEYMENU`, which Windows itself
                // sends for Alt+Space: after it an Escape closes the menu but leaves the window in
                // Windows' menu mode, and the next key typed is lost.)
                let _ = PostMessageW(Some(hwnd), WM_KEYDOWN, WPARAM(VK_DOWN.0 as usize), LPARAM(0x0150_0001));
            }
            let opened = GetTickCount();
            // (the right button chooses in it too, as in Windows' own)
            let flags = TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON;
            let chosen = TrackPopupMenu(menu, flags, at.x, at.y, None, hwnd, None);
            if chosen.0 != 0 {
                let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(chosen.0 as usize), LPARAM(0));
                return;
            }
            if matches!(by, OpenedBy::Pointer { .. }) {
                return;
            }
            // The press that closes the menu goes on to what is under it. On the icon it would open the
            // menu again: there it only closes it. As the second press of a double-click it closes the
            // window; the app cannot see that one itself, since the first press opened the menu.
            let place = RECT { left: from.x, top: from.y, right: to.x, bottom: to.y };
            for (first, last) in [(WM_NCLBUTTONDOWN, WM_NCLBUTTONDBLCLK), (WM_LBUTTONDOWN, WM_LBUTTONDBLCLK)] {
                let mut msg = MSG::default();
                if PeekMessageW(&mut msg, Some(hwnd), first, last, PM_NOREMOVE).as_bool()
                    && (msg.message == first || msg.message == last)
                    && PtInRect(&place, msg.pt).as_bool()
                {
                    let _ = PeekMessageW(&mut msg, Some(hwnd), msg.message, msg.message, PM_REMOVE);
                    let since = msg.time.wrapping_sub(opened) as i32;
                    if by == OpenedBy::Icon && since <= GetDoubleClickTime() as i32 {
                        let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0));
                    }
                    return;
                }
            }
        }
    }

    /// What can be chosen now, as Windows sets it when it opens the menu itself.
    unsafe fn set_states(hwnd: HWND, menu: HMENU) {
        unsafe {
            let style = WINDOW_STYLE(GetWindowLongW(hwnd, GWL_STYLE) as u32);
            let (maximized, minimized) = (IsZoomed(hwnd).as_bool(), IsIconic(hwnd).as_bool());
            let normal = !maximized && !minimized;
            for (item, on) in [
                (SC_RESTORE, !normal),
                (SC_MOVE, normal),
                (SC_SIZE, normal && style.contains(WS_THICKFRAME)),
                (SC_MINIMIZE, !minimized && style.contains(WS_MINIMIZEBOX)),
                (SC_MAXIMIZE, !maximized && style.contains(WS_MAXIMIZEBOX)),
                (SC_CLOSE, true),
            ] {
                let _ = EnableMenuItem(menu, item, MF_BYCOMMAND | if on { MF_ENABLED } else { MF_GRAYED });
            }
            let _ = SetMenuDefaultItem(menu, SC_CLOSE, 0);
        }
    }
}
