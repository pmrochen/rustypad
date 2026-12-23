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
    use std::cell::Cell;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{ClientToScreen, PtInRect};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_DOWN;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, EnableMenuItem, GWL_STYLE, GetSystemMenu, GetWindowLongW, HMENU, IsIconic, IsZoomed, MF_BYCOMMAND, MF_ENABLED,
        MF_GRAYED, MSG, MSGF_MENU, PM_NOREMOVE, PM_REMOVE, PeekMessageW, PostMessageW, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_MOVE,
        SC_RESTORE, SC_SIZE, SetMenuDefaultItem, SetWindowsHookExW, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_TOPALIGN,
        TrackPopupMenu, UnhookWindowsHookEx, WH_MSGFILTER, WINDOW_STYLE, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_NCLBUTTONDBLCLK,
        WM_NCLBUTTONDOWN, WM_SYSCOMMAND, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_THICKFRAME,
    };

    fn window(hwnd: isize) -> HWND {
        HWND(hwnd as *mut core::ffi::c_void)
    }

    thread_local! {
        /// The icon's place on the screen while a menu opened from it shows.
        static ICON: Cell<RECT> = const { Cell::new(RECT { left: 0, top: 0, right: 0, bottom: 0 }) };
        /// That menu got the second press of a double-click on the icon.
        static DOUBLE_CLICKED: Cell<bool> = const { Cell::new(false) };
    }

    /// Sees the messages a menu takes while it shows (`WH_MSGFILTER`), and passes them all on.
    unsafe extern "system" fn menu_message(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe {
            if code == MSGF_MENU as i32 && lparam.0 != 0 {
                let msg = &*(lparam.0 as *const MSG);
                if matches!(msg.message, WM_LBUTTONDBLCLK | WM_NCLBUTTONDBLCLK) && PtInRect(&ICON.get(), msg.pt).as_bool() {
                    DOUBLE_CLICKED.set(true);
                }
            }
            CallNextHookEx(None, code, wparam, lparam)
        }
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
            let place = RECT { left: from.x, top: from.y, right: to.x, bottom: to.y };
            // The first press of a double-click on the icon opens the menu, which then takes the second
            // one for itself: nothing of it is left for the app, so it is looked for on its way there.
            ICON.set(place);
            DOUBLE_CLICKED.set(false);
            let hook = (by == OpenedBy::Icon)
                .then(|| SetWindowsHookExW(WH_MSGFILTER, Some(menu_message), None, GetCurrentThreadId()).ok())
                .flatten();
            // (the right button chooses in it too, as in Windows' own)
            let flags = TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_RIGHTBUTTON;
            let chosen = TrackPopupMenu(menu, flags, at.x, at.y, None, hwnd, None);
            if let Some(hook) = hook {
                let _ = UnhookWindowsHookEx(hook);
            }
            if chosen.0 != 0 {
                let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(chosen.0 as usize), LPARAM(0));
                return;
            }
            if by == OpenedBy::Icon && DOUBLE_CLICKED.get() {
                let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0));
                return;
            }
            if matches!(by, OpenedBy::Pointer { .. }) {
                return;
            }
            // Any other press that closes the menu goes on to what is under it. On the icon it would open
            // the menu again: there it only closes it.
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
