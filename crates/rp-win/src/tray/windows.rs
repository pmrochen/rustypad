//! The icon on Windows. It belongs to a hidden window on a thread of its own, so that neither a slow
//! Explorer nor an open menu holds the app up. The app's calls are put in a queue, and a message to
//! that window says that there is something in it.
//!
//! Windows runs code of this module inside other calls of it. While the thread waits for Explorer in
//! `Shell_NotifyIconW`, messages that other programs *send* come in; while the menu is open, all
//! messages do. So what is sent is only posted on to the window itself and handled from there, when no
//! call to Explorer is under way, and the state (`TRAY`) is never borrowed while the menu is open or
//! the listener runs. That way the icon can be changed or taken away under an open menu.

use std::cell::RefCell;
use std::mem;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIIF_RESPECT_QUIET_TIME, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETFOCUS, NIM_SETVERSION, NIN_SELECT, NINF_KEY, NOTIFY_ICON_MESSAGE, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER,
    Shell_NotifyIconGetRect, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Owned, PCWSTR, Result, w};

use super::{Request, Texts, lock, send_request};

/// From the app: there are commands in the queue.
const COMMANDS: u32 = WM_APP;
/// From Explorer: something happened on the icon.
const ICON_EVENT: u32 = WM_APP + 1;
/// The same two that Explorer sent, posted on by the window to itself.
const HANDLE_ICON_EVENT: u32 = WM_APP + 2;
const HANDLE_NEW_TASKBAR: u32 = WM_APP + 3;

const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;

const ICON_ID: u32 = 1;

const MESSAGE_TIMER: usize = 1;
/// How long an icon stays that is there only for a message.
const MESSAGE_MS: u32 = 8_000;

const RETRY_TIMER: usize = 2;
const RETRY_MS: u32 = 3_000;
const RETRIES: u32 = 10;

enum Command {
    Show(Texts),
    Hide,
    Notify { title: String, text: String },
}

enum Worker {
    NotStarted,
    Starting,
    /// The window's handle, as a number because handles are not `Send`.
    Running(isize),
    Failed,
}

struct Queue {
    commands: Vec<Command>,
    worker: Worker,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue { commands: Vec::new(), worker: Worker::NotStarted });

/// The message Explorer broadcasts when it has made a new taskbar. Its number is given by Windows.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
}

pub fn show(texts: Texts) {
    enqueue(Command::Show(texts));
}

pub fn hide() {
    enqueue(Command::Hide);
}

pub fn notify(title: &str, text: &str) {
    enqueue(Command::Notify { title: title.into(), text: text.into() });
}

fn enqueue(command: Command) {
    let mut queue = lock(&QUEUE);
    match queue.worker {
        Worker::Failed => return,
        // Without a thread there is no icon either.
        Worker::NotStarted if matches!(command, Command::Hide) => return,
        Worker::NotStarted => {
            if let Err(error) = thread::Builder::new().name("tray".into()).spawn(work) {
                log::warn!("no thread for the notification-area icon: {error}");
                queue.worker = Worker::Failed;
                return;
            }
            queue.worker = Worker::Starting;
        }
        // The thread looks into the queue once its window is there.
        Worker::Starting => {}
        Worker::Running(window) => post(HWND(window as _), COMMANDS, WPARAM(0), LPARAM(0)),
    }
    queue.commands.push(command);
}

fn post(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) {
    // This fails only when thousands of messages are waiting already.
    let _ = unsafe { PostMessageW(Some(window), message, wparam, lparam) };
}

fn work() {
    if let Err(error) = run() {
        log::warn!("no window for the notification-area icon: {error}");
    }
    *lock(&QUEUE) = Queue { commands: Vec::new(), worker: Worker::Failed };
}

fn run() -> Result<()> {
    unsafe {
        // Sizes and places are real pixels then, whatever the rest of the app has chosen.
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let new_taskbar = RegisterWindowMessageW(w!("TaskbarCreated"));
        TASKBAR_CREATED.store(new_taskbar, Ordering::Relaxed);

        let instance = HINSTANCE::from(GetModuleHandleW(None)?);
        let class =
            WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: instance, lpszClassName: w!("rustypad.tray"), ..Default::default() };
        RegisterClassW(&class);
        // An ordinary window that is never shown: a message-only one gets no broadcasts, and could not
        // come to the foreground, which the menu needs.
        let style = WS_POPUP;
        let window = CreateWindowExW(WS_EX_TOOLWINDOW, class.lpszClassName, None, style, 0, 0, 0, 0, None, None, Some(instance), None)?;
        // Windows keeps Explorer's messages from a rustypad that runs as administrator otherwise.
        for message in [new_taskbar, ICON_EVENT] {
            let _ = ChangeWindowMessageFilterEx(window, message, MSGFLT_ALLOW, None);
        }
        TRAY.set(Some(Tray::new(window)));
        lock(&QUEUE).worker = Worker::Running(window.0 as isize);
        run_commands();

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        COMMANDS => run_commands(),
        // The pointer's movements come as events too and are not worth a message.
        ICON_EVENT if lparam.0 as u32 & 0xffff != WM_MOUSEMOVE => post(window, HANDLE_ICON_EVENT, wparam, lparam),
        ICON_EVENT => {}
        HANDLE_ICON_EVENT => on_icon_event(window, lparam.0 as u32 & 0xffff, anchor(wparam)),
        HANDLE_NEW_TASKBAR => with_tray(Tray::appear_again).unwrap_or_default(),
        WM_TIMER => with_tray(|tray| tray.on_timer(wparam.0)).unwrap_or_default(),
        // Whoever closes all windows of the process would leave it without its icon.
        WM_CLOSE => {}
        _ if message == TASKBAR_CREATED.load(Ordering::Relaxed) => post(window, HANDLE_NEW_TASKBAR, WPARAM(0), LPARAM(0)),
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

/// `None` before the window is ready. The state is not borrowed twice (see the top of the file), and if
/// it were, leaving something out would be better than a panic, which would end the app.
fn with_tray<R>(work: impl FnOnce(&mut Tray) -> R) -> Option<R> {
    TRAY.with(|tray| tray.try_borrow_mut().ok()?.as_mut().map(work))
}

fn run_commands() {
    let commands = mem::take(&mut lock(&QUEUE).commands);
    with_tray(|tray| {
        for command in commands {
            match command {
                Command::Show(texts) => tray.show(texts),
                Command::Hide => tray.hide(),
                Command::Notify { title, text } => tray.notify(title, &text),
            }
        }
    });
}

/// The place an event of the icon carries. It has a meaning only for the mouse's messages and for
/// `NIN_SELECT` and `NIN_KEYSELECT`.
fn anchor(wparam: WPARAM) -> POINT {
    let coordinate = |word: usize| i32::from(word as u16 as i16);
    POINT { x: coordinate(wparam.0), y: coordinate(wparam.0 >> 16) }
}

fn on_icon_event(window: HWND, event: u32, anchor: POINT) {
    let now = Instant::now();
    let limit = Duration::from_millis(unsafe { GetDoubleClickTime() }.into());
    match event {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            with_tray(|tray| tray.clicks.press(event == WM_LBUTTONDBLCLK, now, limit));
        }
        NIN_SELECT | NIN_KEYSELECT => {
            // The click counts even when nothing comes of it: the icon may be back before its second half.
            let choice = with_tray(|tray| (tray.clicks.select(now, limit), tray.wanted.is_some()));
            // The second half of a double-click takes the keyboard from the window that the first one opened.
            if let Some((first, true)) = choice {
                send_request(if first { Request::Open } else { Request::Raise }, None);
            }
        }
        WM_RBUTTONUP => {
            with_tray(|tray| tray.right_click = Some(anchor));
        }
        WM_CONTEXTMENU => open_menu(window),
        _ => {}
    }
}

/// Shows the menu and stays here until it is closed. Windows handles this thread's messages meanwhile.
fn open_menu(window: HWND) {
    let texts = with_tray(|tray| {
        let place = tray.right_click.take();
        let texts = tray.wanted.clone().filter(|_| !tray.menu_open)?;
        tray.menu_open = true;
        Some((texts, place))
    });
    let Some((texts, place)) = texts.flatten() else { return };
    let chosen = choose(window, &texts, place.unwrap_or_else(|| place_of_icon(window)));
    with_tray(|tray| tray.menu_open = false);
    match chosen {
        Ok(Some(request)) => send_request(request, None),
        // Our hidden window is still in front after Escape, but not after a click elsewhere. The keyboard
        // goes back to the notification area then instead of to a window nobody sees.
        Ok(None) if unsafe { GetForegroundWindow() } == window => {
            let _ = call_shell(NIM_SETFOCUS, &identity(window));
        }
        Ok(None) => {}
        Err(error) => log::warn!("the menu of the notification-area icon could not be made: {error}"),
    }
}

fn choose(window: HWND, texts: &Texts, place: POINT) -> Result<Option<Request>> {
    let entries = [
        (Request::Open, &texts.open),
        (Request::NewWindow, &texts.new_window),
        (Request::Settings, &texts.settings),
        (Request::Exit, &texts.exit),
    ];
    crate::system::allow_dark_menus();
    unsafe {
        let menu = Owned::new(CreatePopupMenu()?);
        for (number, (request, text)) in (1..).zip(&entries) {
            if *request == Request::Exit {
                AppendMenuW(*menu, MF_SEPARATOR, 0, None)?;
            }
            AppendMenuW(*menu, MF_STRING, number, PCWSTR(menu_text(text).as_ptr()))?;
        }
        // Without this the menu would not close at a click elsewhere, and without the empty message after
        // it the next menu could close at once (both from the documentation of TrackPopupMenu).
        let _ = SetForegroundWindow(window);
        let side = if GetSystemMetrics(SM_MENUDROPALIGNMENT) == 0 { TPM_LEFTALIGN } else { TPM_RIGHTALIGN };
        // Above the place, so that it does not cover the taskbar; Windows moves it when there is no room.
        let flags = side | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY;
        let number = TrackPopupMenuEx(*menu, flags.0, place.x, place.y, window, None).0;
        post(window, WM_NULL, WPARAM(0), LPARAM(0));
        // Nothing chosen is 0.
        Ok((number as usize).checked_sub(1).and_then(|index| entries.get(index)).map(|(request, _)| *request))
    }
}

/// Where the menu opens when it was asked for with the keyboard: that event does not say where the icon is.
fn place_of_icon(window: HWND) -> POINT {
    let icon = NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: window, uID: ICON_ID, ..Default::default() };
    let mut place = POINT::default();
    unsafe {
        match Shell_NotifyIconGetRect(&icon) {
            Ok(area) => place = POINT { x: area.left, y: area.top },
            Err(_) => _ = GetCursorPos(&mut place),
        }
    }
    place
}

struct Tray {
    window: HWND,
    /// What the app wants to be there. It is kept when the icon cannot be shown now, for later tries.
    wanted: Option<Texts>,
    /// The title of a message whose icon the app has not asked for, which is that icon's tooltip.
    message_only: Option<String>,
    /// Nothing says that Explorer makes a copy, so the picture is kept for as long as the icon is there.
    picture: Option<Owned<HICON>>,
    retries: u32,
    clicks: Clicks,
    /// Where the right button was released. The menu's own event comes after it and has no place.
    right_click: Option<POINT>,
    menu_open: bool,
}

impl Tray {
    fn new(window: HWND) -> Self {
        Self {
            window,
            wanted: None,
            message_only: None,
            picture: None,
            retries: 0,
            clicks: Clicks::default(),
            right_click: None,
            menu_open: false,
        }
    }

    fn show(&mut self, texts: Texts) {
        self.stop_timer(MESSAGE_TIMER);
        self.message_only = None;
        self.wanted = Some(texts);
        self.appear_again();
    }

    fn hide(&mut self) {
        self.stop_timer(MESSAGE_TIMER);
        self.stop_timer(RETRY_TIMER);
        self.wanted = None;
        self.message_only = None;
        // This fails when there is no icon, which is just as good.
        let _ = call_shell(NIM_DELETE, &identity(self.window));
        self.picture = None;
    }

    fn notify(&mut self, title: String, text: &str) {
        // Explorer takes an empty text as the wish to remove a message.
        if text.is_empty() {
            return;
        }
        let info_title = fixed(&title);
        if self.wanted.is_none() {
            self.message_only = Some(title);
        }
        let shown = self.put().and_then(|()| {
            let mut data = self.data();
            data.uFlags |= NIF_INFO;
            data.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
            data.szInfoTitle = info_title;
            data.szInfo = fixed(text);
            call_shell(NIM_MODIFY, &data)
        });
        if let Err(error) = &shown {
            log::warn!("a notification could not be shown: {error}");
        }
        if self.message_only.is_some() {
            match shown {
                Ok(()) => self.start_timer(MESSAGE_TIMER, MESSAGE_MS),
                Err(_) => self.hide(),
            }
        }
    }

    /// Shows the icon that should be there, if any: with new texts, and when there is a new taskbar.
    /// Windows also says that there is one when the scaling has changed, with the icon still in it.
    fn appear_again(&mut self) {
        self.retries = RETRIES;
        self.appear();
    }

    /// At sign-in Explorer can be too busy to answer in time, or not there. In the second case it tells us
    /// when it is, in the first it does not, hence the timer.
    fn appear(&mut self) {
        self.stop_timer(RETRY_TIMER);
        if self.wanted.is_none() && self.message_only.is_none() {
            return;
        }
        match self.put() {
            Ok(()) => {}
            Err(_) if self.retries > 0 => {
                self.retries -= 1;
                self.start_timer(RETRY_TIMER, RETRY_MS);
            }
            Err(error) => log::warn!("the notification-area icon could not be shown: {error}"),
        }
    }

    fn on_timer(&mut self, timer: usize) {
        match timer {
            RETRY_TIMER => self.appear(),
            // The app may have asked for the icon after the timer's message was already on its way.
            MESSAGE_TIMER if self.message_only.is_some() => self.hide(),
            _ => self.stop_timer(timer),
        }
    }

    /// Brings the icon in Explorer up to date, or adds it. Which of the two is needed is not remembered but
    /// tried, because Explorer can have lost the icon, or have it from an attempt that seemed to fail.
    fn put(&mut self) -> Result<()> {
        // The old picture goes only after Explorer has the new one.
        let _old = self.picture.replace(load_picture()?);
        let mut data = self.data();
        call_shell(NIM_MODIFY, &data).or_else(|_| call_shell(NIM_ADD, &data))?;
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        call_shell(NIM_SETVERSION, &data)
    }

    /// All that is known of the icon. Every change carries the whole of it, as the standard tooltip has to
    /// be asked for with a flag.
    fn data(&self) -> NOTIFYICONDATAW {
        let tooltip = self.wanted.as_ref().map(|texts| &texts.tooltip).or(self.message_only.as_ref());
        NOTIFYICONDATAW {
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: ICON_EVENT,
            hIcon: self.picture.as_ref().map(|picture| **picture).unwrap_or_default(),
            szTip: fixed(tooltip.map_or("", |tooltip| tooltip)),
            ..identity(self.window)
        }
    }

    fn start_timer(&self, timer: usize, ms: u32) {
        unsafe { SetTimer(Some(self.window), timer, ms, None) };
    }

    fn stop_timer(&self, timer: usize) {
        // This fails when the timer is not running.
        let _ = unsafe { KillTimer(Some(self.window), timer) };
    }
}

fn identity(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: ICON_ID, ..Default::default() }
}

fn call_shell(message: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> Result<()> {
    unsafe { Shell_NotifyIconW(message, data) }.ok()
}

/// The program's icon in the size of small icons on the primary monitor, where the notification area is.
/// Its scaling is asked for each time, as it can change while the app runs.
fn load_picture() -> Result<Owned<HICON>> {
    unsafe {
        let (mut dpi, mut dpi_y) = (0, 0);
        GetDpiForMonitor(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y)?;
        let (width, height) = (GetSystemMetricsForDpi(SM_CXSMICON, dpi), GetSystemMetricsForDpi(SM_CYSMICON, dpi));
        let program = HINSTANCE::from(GetModuleHandleW(None)?);
        // Resources with a number are named by a pointer that is just that number.
        let first = PCWSTR(std::ptr::without_provenance(1));
        let picture = LoadImageW(Some(program), first, IMAGE_ICON, width, height, LR_DEFAULTCOLOR)?;
        Ok(Owned::new(HICON(picture.0)))
    }
}

/// Tells how often the user chose the icon from what Explorer reports. A click is a press and a
/// `NIN_SELECT` at its release; a double-click has both twice, the second press being a
/// `WM_LBUTTONDBLCLK`; Enter can be two `NIN_KEYSELECT`.
#[derive(Default)]
struct Clicks {
    last_select: Option<Instant>,
    /// The button went down for the second half of a double-click. However long it is held then, its
    /// release is not a click of its own.
    second_half: bool,
}

impl Clicks {
    fn press(&mut self, double: bool, now: Instant, limit: Duration) {
        self.second_half = double && self.is_repeat(now, limit);
    }

    /// Whether this selection is a new one, not a part of the one before.
    fn select(&mut self, now: Instant, limit: Duration) -> bool {
        let repeat = mem::take(&mut self.second_half) || self.is_repeat(now, limit);
        self.last_select = Some(now);
        !repeat
    }

    fn is_repeat(&self, now: Instant, limit: Duration) -> bool {
        self.last_select.is_some_and(|last| now.duration_since(last) <= limit)
    }
}

/// The text as one of Explorer's fields of a fixed size: cut between two characters where it is too long,
/// with a zero at the end.
fn fixed<const N: usize>(text: &str) -> [u16; N] {
    let mut field = [0; N];
    let mut length = 0;
    for character in text.chars() {
        let end = length + character.len_utf16();
        if end >= N {
            break;
        }
        character.encode_utf16(&mut field[length..end]);
        length = end;
    }
    field
}

/// The text for a menu, where a single `&` would underline the letter after it and a tab would start a
/// second column.
fn menu_text(text: &str) -> Vec<u16> {
    let shown = text.replace(char::is_control, " ").replace('&', "&&");
    shown.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    const LIMIT: Duration = Duration::from_millis(500);

    fn until_zero(field: &[u16]) -> String {
        let end = field.iter().position(|unit| *unit == 0).expect("no zero at the end");
        String::from_utf16(&field[..end]).expect("half a character")
    }

    #[test]
    fn long_texts_are_cut_between_characters() {
        assert_eq!(until_zero(&fixed::<8>("")), "");
        assert_eq!(until_zero(&fixed::<8>("sevenab")), "sevenab");
        assert_eq!(until_zero(&fixed::<8>("eight_ab")), "eight_a");
        assert_eq!(until_zero(&fixed::<8>("12345😊")), "12345😊");
        assert_eq!(until_zero(&fixed::<8>("123456😊7")), "123456");
        assert_eq!(until_zero(&fixed::<128>(&"ż😊".repeat(200))), "ż😊".repeat(42) + "ż");
    }

    #[test]
    fn menu_texts_are_shown_as_they_are() {
        assert_eq!(until_zero(&menu_text("Find & replace && more")), "Find && replace &&&& more");
        assert_eq!(until_zero(&menu_text("a\tb\0c")), "a b c");
    }

    #[test]
    fn a_place_can_be_left_of_the_primary_monitor() {
        assert_eq!(anchor(WPARAM(0x0010_fff0)), POINT { x: -16, y: 16 });
    }

    #[test]
    fn a_double_click_is_one_choice() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut clicks = Clicks::default();
        clicks.press(false, at(0), LIMIT);
        assert!(clicks.select(at(80), LIMIT));
        clicks.press(true, at(450), LIMIT);
        assert!(!clicks.select(at(1_500), LIMIT), "the second half was held down for long");
        clicks.press(false, at(2_100), LIMIT);
        assert!(clicks.select(at(2_180), LIMIT));
    }

    #[test]
    fn choices_are_told_apart_by_time() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut clicks = Clicks::default();
        assert!(clicks.select(at(0), LIMIT));
        assert!(!clicks.select(at(5), LIMIT), "Enter arrives twice");
        assert!(clicks.select(at(600), LIMIT));
        // Without a first half that was reported, the double-click must still open once.
        clicks.press(true, at(2_000), LIMIT);
        assert!(clicks.select(at(2_050), LIMIT));
    }

    /// Plays Explorer's part, so it does not matter that the test program has no icon to show.
    #[test]
    fn events_become_requests() {
        let _turn = lock(&super::super::LISTENER_TESTS);
        let (sender, requests) = mpsc::channel();
        crate::tray::set_listener(move |request| sender.send(request).unwrap());
        let next = |ms| requests.recv_timeout(Duration::from_millis(ms)).ok();
        let play = |events: &[u32]| {
            let Worker::Running(window) = lock(&QUEUE).worker else { panic!("no window") };
            for event in events {
                post(HWND(window as _), ICON_EVENT, WPARAM(0), LPARAM(*event as isize | 1 << 16));
            }
        };
        let double = [WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT, WM_LBUTTONDBLCLK, WM_LBUTTONUP, NIN_SELECT];
        let pause = || thread::sleep(Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }) + 200));

        hide();
        show(Texts::default());
        while matches!(lock(&QUEUE).worker, Worker::Starting) {
            thread::sleep(Duration::from_millis(5));
        }
        play(&double);
        assert_eq!(next(2_000), Some(Request::Open));
        assert_eq!(next(2_000), Some(Request::Raise));
        assert_eq!(next(200), None);
        pause();
        // An icon that was made anew between the two clicks gets two presses instead.
        play(&[WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT, WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT]);
        assert_eq!(next(2_000), Some(Request::Open));
        assert_eq!(next(2_000), Some(Request::Raise));
        assert_eq!(next(200), None);
        pause();
        play(&[NIN_KEYSELECT, NIN_KEYSELECT]);
        assert_eq!(next(2_000), Some(Request::Open));
        assert_eq!(next(2_000), Some(Request::Raise));
        assert_eq!(next(200), None);
        pause();
        hide();
        play(&double);
        play(&[WM_RBUTTONUP, WM_CONTEXTMENU]);
        assert_eq!(next(300), None, "there is no icon");
    }
}
