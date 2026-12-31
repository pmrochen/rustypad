//! A small window that opens over whatever app is in use, as a launcher's (rustypad's expression
//! evaluator): what GPUI does not set up for it. It is not in the taskbar, stands in the lower middle of
//! the screen that has the pointer, and closes when it loses the keyboard, which is asked of the system
//! here, as GPUI is also told so when a desktop only borrows the keyboard for a shortcut of its own.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// The system's number of a window: its Win32 handle, or its X11 id.
pub fn id(window: &impl HasWindowHandle) -> Option<u64> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(w) => Some(w.hwnd.get() as u64),
        RawWindowHandle::Xcb(w) => Some(u64::from(w.window.get())),
        _ => None,
    }
}

/// The screen with the pointer, by GPUI's number of it. Only on Windows: X11's screens are one to GPUI, so
/// there [`prepare`] finds the place.
pub fn display_in_use() -> Option<u64> {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
        use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut pointer = Default::default();
        GetCursorPos(&mut pointer).ok()?;
        Some(MonitorFromPoint(pointer, MONITOR_DEFAULTTOPRIMARY).0 as u64)
    }
    #[cfg(not(windows))]
    None
}

/// Sets up a window that has just been made. On Windows: rounded corners and the thin frame that Windows draws
/// along them, dark or light. On X11: no title bar, no place in the taskbar, above the others, of the `size`,
/// with a `margin` around it for its shadow that lets clicks through, and `gap` over the bottom of the space that panels leave free (in the screen's pixels).
pub fn prepare(window: u64, dark: bool, size: [i32; 2], margin: i32, gap: i32) {
    #[cfg(windows)]
    {
        let _ = (size, margin, gap);
        crate::popup::round(window as isize, dark);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = dark;
        if let Err(error) = x11::prepare(window as u32, size, margin, gap) {
            log::warn!("the small window could not be set up: {error}");
        }
    }
    #[cfg(target_os = "macos")]
    let _ = (window, dark, size, margin, gap);
}

/// Whether the keyboard is the window's. `None` when the system does not say.
pub fn has_keyboard(window: u64) -> Option<bool> {
    #[cfg(windows)]
    {
        Some(front() == window)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        x11::keyboard().ok().map(|k| u64::from(k) == window)
    }
    #[cfg(target_os = "macos")]
    {
        let _ = window;
        None
    }
}

/// Tells a window that has the keyboard so once more, for screen readers. GPUI asks Windows whether its new window
/// is in front too early when another app was, hears no more of it, and then tells them of no element with the
/// keyboard.
pub fn tell_active(window: u64) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WA_ACTIVE, WM_ACTIVATE};
        let _ = PostMessageW(Some(HWND(window as usize as *mut core::ffi::c_void)), WM_ACTIVATE, WPARAM(WA_ACTIVE as usize), LPARAM(0));
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// The window that has the keyboard, of whatever app (0: none).
pub fn front() -> u64 {
    #[cfg(windows)]
    return unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as u64;
    #[cfg(all(unix, not(target_os = "macos")))]
    return x11::keyboard().map_or(0, u64::from);
    #[cfg(target_os = "macos")]
    0
}

/// Gives the keyboard back to the window that had it ([`front`]). Windows would otherwise go on with another
/// window of rustypad, if there is one; X11's window managers do it themselves.
pub fn give_back(front: u64) {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
        if front != 0 {
            let _ = SetForegroundWindow(HWND(front as usize as *mut core::ffi::c_void));
        }
    }
    #[cfg(not(windows))]
    let _ = front;
}

#[cfg(all(unix, not(target_os = "macos")))]
mod x11 {
    use x11rb::connection::Connection as _;
    use x11rb::properties::{WmSizeHints, WmSizeHintsSpecification};
    use x11rb::protocol::randr::ConnectionExt as _;
    use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
    use x11rb::protocol::xproto::{
        AtomEnum, ClientMessageEvent, ClipOrdering, ConfigureWindowAux, ConnectionExt as _, EventMask, PropMode, Rectangle,
    };
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;

    /// GPUI has asked for the window to be shown already. The window manager is told of each change as well, so
    /// it does not matter which it sees first.
    pub fn prepare(window: u32, [width, height]: [i32; 2], margin: i32, gap: i32) -> anyhow::Result<()> {
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let atom = |name: &str| anyhow::Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom);

        // no title bar (Motif's hints: only the decorations are given, and there are none)
        let motif = atom("_MOTIF_WM_HINTS")?;
        conn.change_property32(PropMode::REPLACE, window, motif, motif, &[1 << 1, 0, 0, 0, 0])?;
        let dialog = atom("_NET_WM_WINDOW_TYPE_DIALOG")?;
        conn.change_property32(PropMode::REPLACE, window, atom("_NET_WM_WINDOW_TYPE")?, AtomEnum::ATOM, &[dialog])?;

        let state = atom("_NET_WM_STATE")?;
        let states = [atom("_NET_WM_STATE_SKIP_TASKBAR")?, atom("_NET_WM_STATE_SKIP_PAGER")?, atom("_NET_WM_STATE_ABOVE")?];
        conn.change_property32(PropMode::REPLACE, window, state, AtomEnum::ATOM, &states)?;
        for pair in [[states[0], states[1]], [states[2], 0]] {
            // (1: add them; 1: an ordinary app asks)
            let message = ClientMessageEvent::new(32, window, state, [1, pair[0], pair[1], 1, 0]);
            conn.send_event(false, root, EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY, message)?;
        }

        let [left, _, right, bottom] = free_space(&conn, root)?;
        let (x, y) = (left + (right - left - width) / 2, bottom - gap - height);
        let mut hints = WmSizeHints::new();
        hints.position = Some((WmSizeHintsSpecification::UserSpecified, x, y));
        hints.min_size = Some((width, height));
        hints.max_size = Some((width, height));
        hints.set_normal_hints(&conn, window)?;
        conn.configure_window(window, &ConfigureWindowAux::new().x(x).y(y).width(width as u32).height(height as u32))?;
        if margin > 0 {
            let inside = |v: i32| (v - 2 * margin) as u16;
            let card = Rectangle { x: margin as i16, y: margin as i16, width: inside(width), height: inside(height) };
            conn.shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, window, 0, 0, &[card])?;
        }
        conn.sync()?;
        Ok(())
    }

    /// The monitor with the pointer, without the panels: left, top, right, bottom.
    fn free_space(conn: &RustConnection, root: u32) -> anyhow::Result<[i32; 4]> {
        let all = conn.get_geometry(root)?.reply()?;
        let mut space = [0, 0, i32::from(all.width), i32::from(all.height)];
        let pointer = conn.query_pointer(root)?.reply()?;
        let (x, y) = (i32::from(pointer.root_x), i32::from(pointer.root_y));
        if let Ok(monitors) = conn.randr_get_monitors(root, true)?.reply() {
            let edges = |m: &x11rb::protocol::randr::MonitorInfo| {
                let (left, top) = (i32::from(m.x), i32::from(m.y));
                [left, top, left + i32::from(m.width), top + i32::from(m.height)]
            };
            let holds = |[left, top, right, bottom]: &[i32; 4]| (*left..*right).contains(&x) && (*top..*bottom).contains(&y);
            space = monitors.monitors.iter().map(edges).find(holds).unwrap_or(space);
        }
        // (one area for all monitors, each desktop's own; the first is taken)
        let name = conn.intern_atom(false, b"_NET_WORKAREA")?.reply()?.atom;
        let area = conn.get_property(false, root, name, AtomEnum::CARDINAL, 0, 4)?.reply()?;
        if let Some([left, top, width, height]) = area.value32().map(|v| v.map(|v| v as i32).collect::<Vec<_>>()).as_deref() {
            let free = [space[0].max(*left), space[1].max(*top), space[2].min(left + width), space[3].min(top + height)];
            if free[0] < free[2] && free[1] < free[3] {
                space = free;
            }
        }
        Ok(space)
    }

    /// The window with the keyboard.
    pub fn keyboard() -> anyhow::Result<u32> {
        let (conn, _) = x11rb::connect(None)?;
        Ok(conn.get_input_focus()?.reply()?.focus)
    }
}
