//! The popup windows the app's menus are drawn in (rustypad's `ctx_menu`): what GPUI does not set
//! up for them on Windows, done on the window GPUI made.
//!
//! - A click in the popup does not activate it. GPUI answers `WM_MOUSEACTIVATE` with `MA_ACTIVATE`
//!   for every window; for a menu that would take the focus (and the active look, Mica) from the
//!   window the menu belongs to, which keeps the keyboard. A window subclass answers
//!   `MA_NOACTIVATE` instead; everything else goes on to GPUI.
//! - Windows 11's rounded corners and its thin frame, as its own menus have. Windows offers three
//!   corners only, square, small (about 4 px at 100 %) and normal (about 8 px, as its windows'),
//!   so the menu's radius picks the nearest (`Corners::for_radius`). GPUI (0.3.0)
//!   hides the frame of every popup (`DWMWA_BORDER_COLOR` = none), and without it the corners
//!   could not be seen either: the menu's colour is close to the editor's under it. The frame is
//!   drawn by Windows along its rounded corners: the system's own (a darker see-through grey that
//!   follows the theme), or in a colour the menu asks for (its dividers', `ctx_menu::DIVIDER_FRAME`).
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

/// The corners Windows 11 can give a window (Windows 10 keeps them square).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corners {
    Square,
    /// About 4 px at 100 %, Windows' own menus' and tooltips'.
    Small,
    /// About 8 px at 100 %, Windows' windows'.
    Round,
}

impl Corners {
    /// The corners nearest to a radius in pixels: under 2 square, under 6 small, else normal.
    pub fn for_radius(radius: f32) -> Corners {
        if radius < 2. {
            Corners::Square
        } else if radius < 6. {
            Corners::Small
        } else {
            Corners::Round
        }
    }
}

/// Sets up a menu's popup window (`hwnd`: its Win32 handle), its frame in the colour `frame`
/// (red, green, blue), or the system's.
pub fn prepare(hwnd: isize, backdrop: Backdrop, dark: bool, frame: Option<[u8; 3]>, corners: Corners) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Dwm::{
            DWMSBT_MAINWINDOW, DWMSBT_TABBEDWINDOW, DWMSBT_TRANSIENTWINDOW, DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT,
            DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND,
            DWMWCP_ROUNDSMALL, DwmSetWindowAttribute,
        };
        use windows::Win32::UI::Shell::SetWindowSubclass;
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        let _ = SetWindowSubclass(hwnd, Some(imp::no_activate), imp::SUBCLASS_ID, 0);
        let set = |attr, value: i32| {
            let _ = DwmSetWindowAttribute(hwnd, attr, &value as *const i32 as *const _, std::mem::size_of::<i32>() as u32);
        };
        // (ignored where Windows does not know it: Windows 10 keeps square corners)
        let corners = match corners {
            Corners::Square => DWMWCP_DONOTROUND,
            Corners::Small => DWMWCP_ROUNDSMALL,
            Corners::Round => DWMWCP_ROUND,
        };
        set(DWMWA_WINDOW_CORNER_PREFERENCE, corners.0);
        // the frame, which GPUI turned off (a COLORREF, 0x00BBGGRR; Windows 10 has none and ignores it)
        let colour = match frame {
            Some([r, g, b]) => i32::from(r) | i32::from(g) << 8 | i32::from(b) << 16,
            None => DWMWA_COLOR_DEFAULT as i32,
        };
        set(DWMWA_BORDER_COLOR, colour);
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
    let _ = (hwnd, backdrop, dark, frame, corners);
}

/// Rounded corners with Windows' own thin frame along them for a popup window that takes the keyboard, dark or
/// light as the app's theme.
#[cfg(windows)]
pub(crate) fn round(hwnd: isize, dark: bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
    };
    for (attribute, value) in [(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0), (DWMWA_BORDER_COLOR, DWMWA_COLOR_DEFAULT as i32)] {
        let window = HWND(hwnd as *mut core::ffi::c_void);
        let _ = unsafe { DwmSetWindowAttribute(window, attribute, (&raw const value).cast(), size_of::<i32>() as u32) };
    }
    crate::system::set_window_dark(hwnd, dark);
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

#[cfg(test)]
mod tests {
    use super::Corners;

    #[test]
    fn a_radius_picks_the_nearest_corners_windows_has() {
        assert_eq!(Corners::for_radius(0.), Corners::Square);
        assert_eq!(Corners::for_radius(1.5), Corners::Square);
        assert_eq!(Corners::for_radius(2.), Corners::Small);
        assert_eq!(Corners::for_radius(4.), Corners::Small);
        assert_eq!(Corners::for_radius(6.), Corners::Round);
        assert_eq!(Corners::for_radius(8.), Corners::Round);
    }
}
