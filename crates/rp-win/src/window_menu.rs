//! The system's own menu of a window (Restore, Move, Size, Minimize, Maximize, Close). rustypad
//! draws its title bar itself, so Windows does not know the app's icon in it as the place that opens
//! this menu; GPUI has a call for it on Linux (`Window::show_window_menu`) and none on Windows.
//!
//! Outside Windows the two that open it do nothing.

/// Where a menu opened from the app's icon goes, in the window's client area (screen pixels): the
/// icon's place, under which the menu drops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IconRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Opens the window's menu (`hwnd`: its Win32 handle) under the app's icon and does what is chosen in
/// it.
///
/// It returns once the menu has closed, and Windows runs the app's messages meanwhile: call it with
/// nothing of the app borrowed (GPUI would panic), from a task and not from an event handler.
pub fn show_under_icon(hwnd: isize, icon: IconRect) {
    #[cfg(windows)]
    imp::show_under_icon(hwnd, icon);
    #[cfg(not(windows))]
    let _ = (hwnd, icon);
}

/// Opens the window's menu as Alt+Space does: where Windows puts it, its first item highlighted. The
/// menu opens after this returns.
pub fn show_from_keyboard(hwnd: isize) {
    #[cfg(windows)]
    imp::show_from_keyboard(hwnd);
    #[cfg(not(windows))]
    let _ = hwnd;
}

/// Whether a window is a Wayland one, where the place of its menu is counted from the window without
/// its shadow (on X11 with it).
pub fn is_wayland(window: &impl raw_window_handle::HasWindowHandle) -> bool {
    window.window_handle().is_ok_and(|h| matches!(h.as_raw(), raw_window_handle::RawWindowHandle::Wayland(_)))
}

#[cfg(windows)]
mod imp {
    use super::IconRect;
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{ClientToScreen, PtInRect};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnableMenuItem, GWL_STYLE, GetSystemMenu, GetWindowLongW, HMENU, IsIconic, IsZoomed, MF_BYCOMMAND, MF_ENABLED, MF_GRAYED, MSG,
        PM_NOREMOVE, PM_REMOVE, PeekMessageW, PostMessageW, SC_CLOSE, SC_KEYMENU, SC_MAXIMIZE, SC_MINIMIZE, SC_MOVE, SC_RESTORE, SC_SIZE,
        SetMenuDefaultItem, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_TOPALIGN, TrackPopupMenu, WINDOW_STYLE, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
        WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_SYSCOMMAND, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_THICKFRAME,
    };

    fn window(hwnd: isize) -> HWND {
        HWND(hwnd as *mut core::ffi::c_void)
    }

    pub(super) fn show_from_keyboard(hwnd: isize) {
        crate::system::allow_dark_menus();
        // (what Windows itself sends for Alt+Space)
        let _ = unsafe { PostMessageW(Some(window(hwnd)), WM_SYSCOMMAND, WPARAM(SC_KEYMENU as usize), LPARAM(' ' as isize)) };
    }

    pub(super) fn show_under_icon(hwnd: isize, icon: IconRect) {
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
            let chosen = TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD, from.x, to.y, None, hwnd, None);
            if chosen.0 != 0 {
                let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(chosen.0 as usize), LPARAM(0));
                return;
            }
            // The press that closes the menu goes on to what is under it. On the icon it would open the
            // menu again: there it only closes it.
            let place = RECT { left: from.x, top: from.y, right: to.x, bottom: to.y };
            for (first, last) in [(WM_NCLBUTTONDOWN, WM_NCLBUTTONDBLCLK), (WM_LBUTTONDOWN, WM_LBUTTONDBLCLK)] {
                let mut msg = MSG::default();
                if PeekMessageW(&mut msg, Some(hwnd), first, last, PM_NOREMOVE).as_bool()
                    && (msg.message == first || msg.message == last)
                    && PtInRect(&place, msg.pt).as_bool()
                {
                    let _ = PeekMessageW(&mut msg, Some(hwnd), msg.message, msg.message, PM_REMOVE);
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
