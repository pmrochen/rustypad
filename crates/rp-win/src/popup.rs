//! The popup windows the app's menus are drawn in (rustypad's `ctx_menu`): what GPUI does not set
//! up for them on Windows, done on the window GPUI made.
//!
//! - A click in the popup does not activate it. GPUI answers `WM_MOUSEACTIVATE` with `MA_ACTIVATE`
//!   for every window; for a menu that would take the focus (and the active look, Mica) from the
//!   window the menu belongs to, which keeps the keyboard. A window subclass answers
//!   `MA_NOACTIVATE` instead; everything else goes on to GPUI.
//! - Windows 11's small rounded corners and its thin frame, as its own menus have. GPUI (0.3.0)
//!   hides the frame of every popup (`DWMWA_BORDER_COLOR` = none), and without it the corners
//!   could not be seen either: the menu's colour is close to the editor's under it. On a solid
//!   colour Windows draws the frame along its rounded corners, in the colour the menu asks for
//!   (its dividers'). On a material it can't: its frame takes one opaque colour, and the
//!   material's colour depends on what is behind it, so the menu draws its own frame there,
//!   rounded as `CORNER_RADIUS`.
//! - The material: GPUI makes the window with a Mica backdrop (so it draws a transparent
//!   background), and this sets the backdrop the menu asked for: Mica, Mica Alt or Acrylic
//!   (Windows' flyout material), dark or light as the app's theme.
//!
//! Outside Windows these do nothing.

/// The backdrop of a popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    /// GPUI's (an opaque window, or whatever it was made with).
    Keep,
    Mica,
    MicaAlt,
    Acrylic,
}

/// The radius of Windows 11's small rounded corners (`DWMWCP_ROUNDSMALL`), in pixels at 100 %
/// (Windows scales it with the display): a frame the menu draws itself follows it.
pub const CORNER_RADIUS: f32 = 4.;

/// Sets up a menu's popup window (`hwnd`: its Win32 handle), with Windows' frame in the colour
/// `frame` (red, green, blue), or none.
pub fn prepare(hwnd: isize, backdrop: Backdrop, dark: bool, frame: Option<[u8; 3]>) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Dwm::{
            DWMSBT_MAINWINDOW, DWMSBT_TABBEDWINDOW, DWMSBT_TRANSIENTWINDOW, DWMWA_BORDER_COLOR, DWMWA_SYSTEMBACKDROP_TYPE,
            DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUNDSMALL, DwmSetWindowAttribute,
        };
        use windows::Win32::UI::Shell::SetWindowSubclass;
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        let _ = SetWindowSubclass(hwnd, Some(imp::no_activate), imp::SUBCLASS_ID, 0);
        let set = |attr, value: i32| {
            let _ = DwmSetWindowAttribute(hwnd, attr, &value as *const i32 as *const _, std::mem::size_of::<i32>() as u32);
        };
        // (ignored where Windows does not know it: Windows 10 keeps square corners)
        set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUNDSMALL.0);
        // the frame, which GPUI turned off (a COLORREF, 0x00BBGGRR; Windows 10 has none and ignores it)
        if let Some([r, g, b]) = frame {
            set(DWMWA_BORDER_COLOR, i32::from(r) | i32::from(g) << 8 | i32::from(b) << 16);
        }
        let kind = match backdrop {
            Backdrop::Keep => return,
            Backdrop::Mica => DWMSBT_MAINWINDOW,
            Backdrop::MicaAlt => DWMSBT_TABBEDWINDOW,
            Backdrop::Acrylic => DWMSBT_TRANSIENTWINDOW,
        };
        set(DWMWA_USE_IMMERSIVE_DARK_MODE, dark as i32);
        set(DWMWA_SYSTEMBACKDROP_TYPE, kind.0);
    }
    #[cfg(not(windows))]
    let _ = (hwnd, backdrop, dark, frame);
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{MA_NOACTIVATE, WM_MOUSEACTIVATE, WM_NCDESTROY};

    pub(super) const SUBCLASS_ID: usize = 0x7270_6d65; // "rpme"

    /// A click does not activate the popup; the rest is GPUI's.
    pub(super) unsafe extern "system" fn no_activate(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize) -> LRESULT {
        match msg {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_NCDESTROY => {
                let _ = unsafe { RemoveWindowSubclass(hwnd, Some(no_activate), SUBCLASS_ID) };
                unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
            }
            _ => unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) },
        }
    }
}
