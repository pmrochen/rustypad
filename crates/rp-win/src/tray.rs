//! Notification-area (tray) icon for "keep running in the background": the icon stays while no
//! window is open; clicking it opens a window, its menu offers New window / Settings / Exit.
//! Notifications use the icon's balloon, which Windows 10/11 show as a regular toast.
//!
//! Everything runs on its own thread with a hidden window; the public functions only post to it.
//! Adapted from rustyfiles' `rf-win/src/tray.rs` (MIT, Copyright (c) 2026 Özer Güzel).

#[cfg(windows)]
mod imp {
    use std::cell::Cell;
    use std::collections::VecDeque;
    use std::sync::OnceLock;

    use parking_lot::Mutex;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::UI::Shell::{
        NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIIF_RESPECT_QUIET_TIME, NIM_ADD, NIM_DELETE, NIM_MODIFY,
        NIM_SETVERSION, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW, GetCursorPos, GetMessageW,
        GetSystemMetrics, HICON, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, MF_SEPARATOR, MF_STRING, MSG, PostMessageW, RegisterClassW,
        RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
        TrackPopupMenu, TranslateMessage, WM_APP, WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::{PCSTR, PCWSTR, w};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum TrayEvent {
        /// Click on the icon (or "Open" in its menu).
        Open,
        NewWindow,
        /// "Settings" in its menu.
        Settings,
        Quit,
    }

    /// Menu labels (the app's language).
    #[derive(Clone)]
    pub struct Labels {
        pub tooltip: String,
        pub open: String,
        pub new_window: String,
        /// Empty: no such item.
        pub settings: String,
        pub quit: String,
    }

    enum Cmd {
        Show(Labels),
        Hide,
        Notify { title: String, body: String },
    }

    /// Where tray clicks and menu choices go.
    type Handler = Box<dyn Fn(TrayEvent) + Send>;

    struct Tray {
        hwnd: isize,
        queue: Mutex<VecDeque<Cmd>>,
        on_event: Mutex<Option<Handler>>,
    }

    static TRAY: OnceLock<Tray> = OnceLock::new();
    const WM_CMD: u32 = WM_APP + 21;
    const WM_TRAY: u32 = WM_APP + 22;
    const ICON_ID: u32 = 1;

    thread_local! {
        /// Thread-side state: whether the icon is shown on request (vs. only for a notification).
        static STATE: std::cell::RefCell<(Option<Labels>, bool)> = const { std::cell::RefCell::new((None, false)) };
    }

    fn tray() -> &'static Tray {
        TRAY.get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::channel::<isize>();
            std::thread::Builder::new()
                .name("rp-tray".into())
                .spawn(move || unsafe {
                    let hinst = GetModuleHandleW(None).unwrap_or_default();
                    let class = w!("rustypad.Tray");
                    let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
                    RegisterClassW(&wc);
                    let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(hinst.into()), None)
                        .unwrap_or_default();
                    let _ = tx.send(hwnd.0 as isize);
                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                })
                .expect("spawn tray thread");
            let hwnd = rx.recv().unwrap_or(0);
            Tray { hwnd, queue: Mutex::new(VecDeque::new()), on_event: Mutex::new(None) }
        })
    }

    fn post(cmd: Cmd) {
        let t = tray();
        t.queue.lock().push_back(cmd);
        unsafe {
            let _ = PostMessageW(Some(HWND(t.hwnd as *mut _)), WM_CMD, WPARAM(0), LPARAM(0));
        }
    }

    /// Where tray clicks / menu choices go (set once; later calls replace it).
    pub fn set_handler(f: impl Fn(TrayEvent) + Send + 'static) {
        *tray().on_event.lock() = Some(Box::new(f));
    }

    /// Shows (or updates) the icon.
    pub fn show(labels: Labels) {
        post(Cmd::Show(labels));
    }

    /// Removes the icon (a notification still adds it for a moment).
    pub fn hide() {
        post(Cmd::Hide);
    }

    /// A notification (toast) from rustypad. Respects Focus Assist / quiet hours.
    pub fn notify(title: &str, body: &str) {
        post(Cmd::Notify { title: title.to_string(), body: body.to_string() });
    }

    /// The activation token of the last click (Wayland only; Windows lets the app come forward).
    pub fn take_activation_token() -> Option<String> {
        None
    }

    fn copy_into(dst: &mut [u16], s: &str) {
        let v: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
        dst[..v.len()].copy_from_slice(&v);
        dst[v.len()] = 0;
    }

    fn app_icon() -> HICON {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let (cx, cy) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
            // resource id 1 = the app icon (rustypad.rc)
            LoadImageW(Some(hinst.into()), PCWSTR(std::ptr::without_provenance(1)), IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR)
                .map(|h| HICON(h.0))
                .unwrap_or_default()
        }
    }

    fn base(hwnd: HWND) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: ICON_ID, ..Default::default() }
    }

    /// Adds the icon if it is not there yet. Returns whether it was added now.
    fn ensure_icon(hwnd: HWND, tooltip: &str) -> bool {
        if STATE.with(|s| s.borrow().1) {
            return false;
        }
        let mut nid = base(hwnd);
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = app_icon();
        copy_into(&mut nid.szTip, tooltip);
        unsafe {
            if Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
                nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
                let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
                STATE.with(|s| s.borrow_mut().1 = true);
                return true;
            }
        }
        false
    }

    fn remove_icon(hwnd: HWND) {
        let nid = base(hwnd);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
        STATE.with(|s| s.borrow_mut().1 = false);
    }

    fn run_commands(hwnd: HWND) {
        let Some(t) = TRAY.get() else { return };
        loop {
            let cmd = t.queue.lock().pop_front();
            let Some(cmd) = cmd else { break };
            match cmd {
                Cmd::Show(l) => {
                    let tip = l.tooltip.clone();
                    STATE.with(|s| s.borrow_mut().0 = Some(l));
                    if !ensure_icon(hwnd, &tip) {
                        let mut nid = base(hwnd);
                        nid.uFlags = NIF_TIP | NIF_SHOWTIP;
                        copy_into(&mut nid.szTip, &tip);
                        unsafe {
                            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
                        }
                    }
                }
                Cmd::Hide => {
                    STATE.with(|s| s.borrow_mut().0 = None);
                    remove_icon(hwnd);
                }
                Cmd::Notify { title, body } => {
                    let temporary = ensure_icon(hwnd, "rustypad") && STATE.with(|s| s.borrow().0.is_none());
                    let mut nid = base(hwnd);
                    nid.uFlags = NIF_INFO;
                    nid.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
                    copy_into(&mut nid.szInfoTitle, &title);
                    copy_into(&mut nid.szInfo, &body);
                    unsafe {
                        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
                    }
                    if temporary {
                        // the toast stays in the notification center; the icon goes after a while
                        let h = hwnd.0 as isize;
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_secs(8));
                            unsafe {
                                let _ = PostMessageW(Some(HWND(h as *mut _)), WM_CMD, WPARAM(1), LPARAM(0));
                            }
                        });
                    }
                }
            }
        }
    }

    /// The time after an "open" message in which further ones belong to the same click, beyond the system's double-click time.
    const GESTURE_SLACK_MS: u64 = 250;

    /// Whether an "open" message of the icon starts a gesture of the user's, or is one more message of the gesture before it.
    ///
    /// WHY (issue 33: "Double-clicking the system tray ... opens the Settings window multiple times (up to 5)"). The icon acts on
    /// three messages, because which of them a tray sends depends on the tray and on the icon's version: the button-up, `NIN_SELECT`
    /// and the double click. Windows' own tray sends a version 4 icon ALL of them: a click is the button-up and then `NIN_SELECT`
    /// (two), a double click those two, the double click, and the two again (five). Each was taken as "open", and with no window open
    /// yet each opened one. One gesture is one "open": a message that comes within the double-click time (and a little) of the last
    /// one is the same gesture. `since_last_ms`: how long ago the last such message came (`None`: never).
    pub fn starts_gesture(since_last_ms: Option<u64>, double_click_ms: u64) -> bool {
        since_last_ms.is_none_or(|ms| ms > double_click_ms + GESTURE_SLACK_MS)
    }

    thread_local! {
        /// When the icon's last "open" message came (the tray thread's own).
        static LAST_OPEN: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    }

    fn first_of_gesture() -> bool {
        let double_click = u64::from(unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() });
        LAST_OPEN.with(|last| {
            let now = std::time::Instant::now();
            let first = starts_gesture(last.get().map(|t| now.duration_since(t).as_millis() as u64), double_click);
            // (every message moves the mark: a double click's five are each within reach of the one before)
            last.set(Some(now));
            first
        })
    }

    fn fire(e: TrayEvent) {
        if let Some(t) = TRAY.get()
            && let Some(f) = t.on_event.lock().as_ref()
        {
            f(e);
        }
    }

    /// Lets the menu follow the system's dark mode (uxtheme's undocumented SetPreferredAppMode, ordinal 135,
    /// the same call File Explorer's menus rely on). Harmless where it is missing.
    fn allow_dark_menus() {
        unsafe {
            let Ok(ux) = LoadLibraryW(w!("uxtheme.dll")) else {
                return;
            };
            if let Some(f) = GetProcAddress(ux, PCSTR(135 as *const u8)) {
                // 1 = AllowDark: dark when Windows' app mode is dark
                let set_mode: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
                set_mode(1);
            }
        }
    }

    fn menu(hwnd: HWND) {
        let Some(l) = STATE.with(|s| s.borrow().0.clone()) else {
            return;
        };
        unsafe {
            let Ok(m) = CreatePopupMenu() else { return };
            let ws = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
            let (a, b, c, d) = (ws(&l.open), ws(&l.new_window), ws(&l.quit), ws(&l.settings));
            let _ = AppendMenuW(m, MF_STRING, 1, PCWSTR(a.as_ptr()));
            // an empty label: no such item
            if !l.new_window.is_empty() {
                let _ = AppendMenuW(m, MF_STRING, 2, PCWSTR(b.as_ptr()));
            }
            if !l.settings.is_empty() {
                let _ = AppendMenuW(m, MF_STRING, 4, PCWSTR(d.as_ptr()));
            }
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(m, MF_STRING, 3, PCWSTR(c.as_ptr()));
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            // required so the menu closes when clicking elsewhere
            let _ = SetForegroundWindow(hwnd);
            // dark or light as Windows is
            allow_dark_menus();
            let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, Some(0), hwnd, None);
            let _ = DestroyMenu(m);
            match id.0 {
                1 => fire(TrayEvent::Open),
                2 => fire(TrayEvent::NewWindow),
                3 => fire(TrayEvent::Quit),
                4 => fire(TrayEvent::Settings),
                _ => {}
            }
        }
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
        let taskbar_created = *TASKBAR_CREATED.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
        match msg {
            WM_CMD => {
                if wp.0 == 1 {
                    // end of a temporary (notification-only) icon
                    if STATE.with(|s| s.borrow().0.is_none()) {
                        remove_icon(hwnd);
                    }
                } else {
                    run_commands(hwnd);
                }
                LRESULT(0)
            }
            WM_TRAY => {
                // NOTIFYICON_VERSION_4: the event is in LOWORD(lParam)
                match (lp.0 as u32) & 0xFFFF {
                    x if x == WM_LBUTTONUP || x == NIN_SELECT || x == WM_LBUTTONDBLCLK => {
                        if STATE.with(|s| s.borrow().0.is_some()) && first_of_gesture() {
                            fire(TrayEvent::Open);
                        }
                    }
                    x if x == WM_CONTEXTMENU => menu(hwnd),
                    _ => {}
                }
                LRESULT(0)
            }
            m if m == taskbar_created && taskbar_created != 0 => {
                // Explorer restarted: the icon is gone, add it back if it should be there
                STATE.with(|s| s.borrow_mut().1 = false);
                if let Some(l) = STATE.with(|s| s.borrow().0.clone()) {
                    ensure_icon(hwnd, &l.tooltip);
                }
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        }
    }

    #[cfg(test)]
    mod tests {
        /// A click on the icon is two messages from Windows' tray and a double click five: one "open" each.
        #[test]
        fn the_messages_of_one_click_are_one_open() {
            assert!(super::starts_gesture(None, 500), "the first ever");
            for after in [0, 10, 120, 500, 750] {
                assert!(!super::starts_gesture(Some(after), 500), "{after} ms after the last one: the same gesture");
            }
            assert!(super::starts_gesture(Some(751), 500));
            assert!(super::starts_gesture(Some(60_000), 500));
            // a system set to a long double-click time waits that long
            assert!(!super::starts_gesture(Some(1000), 900) && super::starts_gesture(Some(1200), 900));
        }
    }
}

#[cfg(windows)]
pub use imp::*;

#[cfg(not(windows))]
mod imp_other {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum TrayEvent {
        Open,
        NewWindow,
        Settings,
        Quit,
    }

    #[derive(Clone)]
    pub struct Labels {
        pub tooltip: String,
        pub open: String,
        pub new_window: String,
        pub settings: String,
        pub quit: String,
    }

    pub fn set_handler(f: impl Fn(TrayEvent) + Send + 'static) {
        #[cfg(all(unix, not(target_os = "macos")))]
        super::sni::set_handler(Box::new(f));
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        let _ = f;
    }

    pub fn show(labels: Labels) {
        #[cfg(all(unix, not(target_os = "macos")))]
        super::sni::show(labels);
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        let _ = labels;
    }

    pub fn hide() {
        #[cfg(all(unix, not(target_os = "macos")))]
        super::sni::hide();
    }

    /// Nothing calls it off Windows yet; a desktop notification would go through
    /// org.freedesktop.Notifications.
    pub fn notify(_: &str, _: &str) {}

    /// The XDG activation token that came with the last click on the icon or its menu, if the
    /// panel gave one: a Wayland window comes to the front only with it (`crate::activation`).
    pub fn take_activation_token() -> Option<String> {
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            super::sni::take_activation_token()
        }
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        {
            None
        }
    }
}

#[cfg(not(windows))]
pub use imp_other::*;

/// The icon on Linux desktops: a StatusNotifierItem (KDE Plasma, XFCE, Cinnamon, MATE, Budgie, and
/// GNOME with the AppIndicator extension), through ksni. Its D-Bus service runs on a thread of its
/// own; a click and the menu's items come back through the handler, as on Windows. Without a host
/// (plain GNOME) nothing shows, and the process still stays in the background: a second launch, or
/// opening a file from the file manager, brings a window back.
#[cfg(all(unix, not(target_os = "macos")))]
mod sni {
    use std::sync::{Mutex, OnceLock};

    use ksni::blocking::TrayMethods as _;

    use super::{Labels, TrayEvent};

    type Handler = Box<dyn Fn(TrayEvent) + Send>;

    static HANDLER: Mutex<Option<Handler>> = Mutex::new(None);

    enum Cmd {
        Show(Labels),
        Hide,
    }

    pub fn set_handler(f: Handler) {
        *HANDLER.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    /// The token of the last event, kept for the app to take with the event.
    static TOKEN: Mutex<Option<String>> = Mutex::new(None);

    /// Hands an event to the app, with its activation token. The panel sends the token in a call
    /// of its own; ksni pairs it with the event when it comes first or while the event runs;
    /// one that arrives after the event is handled is missed: the window then only asks for
    /// attention.
    fn emit(e: TrayEvent) {
        *TOKEN.lock().unwrap_or_else(|e| e.into_inner()) = ksni::current_xdg_activation_token();
        if let Some(f) = HANDLER.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            f(e);
        }
    }

    pub fn take_activation_token() -> Option<String> {
        TOKEN.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    pub fn show(labels: Labels) {
        post(Cmd::Show(labels));
    }

    pub fn hide() {
        post(Cmd::Hide);
    }

    /// Starting and stopping the icon talk to D-Bus, so they run on a thread of their own, never
    /// on the UI thread. Only the last of the waiting requests counts: a window opening hides the
    /// icon and shows it again at once, which must not restart the icon's service.
    fn post(cmd: Cmd) {
        static QUEUE: OnceLock<Option<std::sync::mpsc::Sender<Cmd>>> = OnceLock::new();
        let queue = QUEUE.get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::channel::<Cmd>();
            let spawned = std::thread::Builder::new().name("rp-tray".into()).spawn(move || {
                let mut icon: Option<ksni::blocking::Handle<Item>> = None;
                while let Ok(mut cmd) = rx.recv() {
                    while let Ok(later) = rx.try_recv() {
                        cmd = later;
                    }
                    match cmd {
                        Cmd::Show(labels) => match icon.as_ref().filter(|h| !h.is_closed()) {
                            Some(h) => {
                                h.update(|item| item.labels = labels);
                            }
                            // a watcher that is not there yet (the panel starts after rustypad
                            // at sign-in) is waited for, not an error
                            None => match (Item { labels }).assume_sni_available(true).spawn() {
                                Ok(h) => icon = Some(h),
                                Err(e) => log::info!("tray icon: {e}"),
                            },
                        },
                        Cmd::Hide => {
                            if let Some(h) = icon.take() {
                                h.shutdown().wait();
                            }
                        }
                    }
                }
            });
            if let Err(e) = &spawned {
                log::warn!("tray thread: {e}");
            }
            spawned.ok().map(|_| tx)
        });
        if let Some(tx) = queue {
            let _ = tx.send(cmd);
        }
    }

    struct Item {
        labels: Labels,
    }

    /// The menu shows `_` as an access key marker: a label's own underscores are doubled.
    fn label(s: &str) -> String {
        s.replace('_', "__")
    }

    fn entry(text: &str, e: TrayEvent) -> ksni::MenuItem<Item> {
        ksni::menu::StandardItem { label: label(text), activate: Box::new(move |_| emit(e)), ..Default::default() }.into()
    }

    impl ksni::Tray for Item {
        fn id(&self) -> String {
            "rustypad".into()
        }

        fn title(&self) -> String {
            self.labels.tooltip.clone()
        }

        fn category(&self) -> ksni::Category {
            ksni::Category::ApplicationStatus
        }

        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            pixmaps().to_vec()
        }

        fn tool_tip(&self) -> ksni::ToolTip {
            ksni::ToolTip { title: self.labels.tooltip.clone(), ..Default::default() }
        }

        fn activate(&mut self, _x: i32, _y: i32) {
            emit(TrayEvent::Open);
        }

        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            let l = &self.labels;
            let mut items = vec![entry(&l.open, TrayEvent::Open), entry(&l.new_window, TrayEvent::NewWindow)];
            if !l.settings.is_empty() {
                items.push(entry(&l.settings, TrayEvent::Settings));
            }
            items.push(ksni::MenuItem::Separator);
            items.push(entry(&l.quit, TrayEvent::Quit));
            items
        }
    }

    /// The app's icon in the sizes panels use, ARGB32 in network byte order as the specification
    /// asks. Decoded once.
    fn pixmaps() -> &'static [ksni::Icon] {
        static PIXMAPS: OnceLock<Vec<ksni::Icon>> = OnceLock::new();
        PIXMAPS.get_or_init(|| {
            let Some(png) = crate::desktop::icon_png() else { return Vec::new() };
            let Ok(img) = image::load_from_memory_with_format(png, image::ImageFormat::Png) else { return Vec::new() };
            [16u32, 22, 24, 32, 48, 64]
                .iter()
                .map(|&n| {
                    let rgba = img.resize_exact(n, n, image::imageops::FilterType::Lanczos3).into_rgba8();
                    let data = rgba.pixels().flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
                    ksni::Icon { width: n as i32, height: n as i32, data }
                })
                .collect()
        })
    }
}
