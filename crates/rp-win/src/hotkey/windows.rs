//! The shortcut on Windows. `RegisterHotKey` belongs to the thread that calls it, and its message comes to
//! that thread, so one thread does both and is told of changes with a message.

use std::sync::Mutex;
use std::thread;

use rp_core::keymap::GlobalKeys;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, KillTimer, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetTimer,
    WM_APP, WM_HOTKEY, WM_TIMER,
};

use super::{AGAIN, Event, lock, tell, wanted};

/// Another shortcut is wanted.
const CHANGED: u32 = WM_APP;
const ID: i32 = 1;

enum Worker {
    NotStarted,
    /// It looks at what is wanted once it can get messages.
    Starting,
    Running(u32),
}

static WORKER: Mutex<Worker> = Mutex::new(Worker::NotStarted);

pub fn available() -> bool {
    true
}

pub fn changed() {
    let mut worker = lock(&WORKER);
    match *worker {
        Worker::NotStarted => match thread::Builder::new().name("hotkey".into()).spawn(work) {
            Ok(_) => *worker = Worker::Starting,
            Err(error) => log::warn!("no thread for the shortcut: {error}"),
        },
        Worker::Starting => {}
        Worker::Running(thread) => {
            let _ = unsafe { PostThreadMessageW(thread, CHANGED, WPARAM(0), LPARAM(0)) };
        }
    }
}

fn work() {
    let mut message = MSG::default();
    unsafe {
        // (a thread gets messages only after it has asked for some)
        let _ = PeekMessageW(&mut message, None, WM_APP, WM_APP, PM_NOREMOVE);
        *lock(&WORKER) = Worker::Running(GetCurrentThreadId());
        let mut registered = false;
        register(&mut registered, true);
        // (0: none; a thread's timer sends it a message)
        let mut timer = 0;
        loop {
            let again = !registered && wanted().is_some();
            if again && timer == 0 {
                timer = SetTimer(None, 0, AGAIN.as_millis() as u32, None);
            } else if !again && timer != 0 {
                let _ = KillTimer(None, std::mem::take(&mut timer));
            }
            if GetMessageW(&mut message, None, 0, 0).0 <= 0 {
                break;
            }
            match message.message {
                WM_HOTKEY if registered => tell(Event::Pressed),
                CHANGED => register(&mut registered, true),
                WM_TIMER if !registered => register(&mut registered, false),
                _ => {}
            }
        }
    }
}

/// `first`: not one more try of the same shortcut, which would fill the log.
fn register(registered: &mut bool, first: bool) {
    if std::mem::take(registered) {
        let _ = unsafe { UnregisterHotKey(None, ID) };
    }
    let Some(keys) = wanted() else { return };
    let result = match virtual_key(&keys) {
        Some((modifiers, key)) => unsafe { RegisterHotKey(None, ID, modifiers | MOD_NOREPEAT, key) }.map_err(|e| e.to_string()),
        None => Err("the keyboard has no such key".into()),
    };
    if let Err(error) = &result
        && first
    {
        log::warn!("the shortcut {keys:?} does not work: {error}");
    }
    *registered = result.is_ok();
    tell(Event::Works(*registered));
}

/// The key as Windows knows it, with the modifiers. A sign that needs Shift on the keyboard's layout (`=` on a
/// German one) gets it, so the shortcut is pressed as the sign is typed.
fn virtual_key(keys: &GlobalKeys) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut modifiers = HOT_KEY_MODIFIERS(0);
    for (held, modifier) in [(keys.ctrl, MOD_CONTROL), (keys.alt, MOD_ALT), (keys.shift, MOD_SHIFT), (keys.win, MOD_WIN)] {
        if held {
            modifiers |= modifier;
        }
    }
    if let Some(key) = named(&keys.key) {
        return Some((modifiers, u32::from(key.0)));
    }
    let mut signs = keys.key.encode_utf16();
    let (sign, None) = (signs.next()?, signs.next()) else { return None };
    // the layout of the app in front, as each has its own
    let typed = unsafe {
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
        VkKeyScanExW(sign, layout)
    };
    if typed != -1 {
        let [key, held] = typed.to_le_bytes();
        // (1 Shift, 2 Ctrl, 4 Alt)
        for (bit, modifier) in [(1, MOD_SHIFT), (2, MOD_CONTROL), (4, MOD_ALT)] {
            if held & bit != 0 {
                modifiers |= modifier;
            }
        }
        return Some((modifiers, u32::from(key)));
    }
    // a Latin letter on another script's layout: its key has the letter's number
    u8::try_from(sign).ok().filter(u8::is_ascii_alphanumeric).map(|c| (modifiers, u32::from(c.to_ascii_uppercase())))
}

/// The keys that type no sign, by GPUI's names.
fn named(key: &str) -> Option<VIRTUAL_KEY> {
    Some(match key {
        "space" => VK_SPACE,
        "enter" => VK_RETURN,
        "tab" => VK_TAB,
        "escape" => VK_ESCAPE,
        "backspace" => VK_BACK,
        "insert" => VK_INSERT,
        "delete" => VK_DELETE,
        "home" => VK_HOME,
        "end" => VK_END,
        "pageup" => VK_PRIOR,
        "pagedown" => VK_NEXT,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        "menu" => VK_APPS,
        _ => {
            let number: u16 = key.strip_prefix('f')?.parse().ok().filter(|n| (1..=24).contains(n))?;
            VIRTUAL_KEY(VK_F1.0 + number - 1)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_found() {
        let find = |keys: &str| virtual_key(&rp_core::keymap::global_keys(keys).unwrap());
        assert_eq!(find("ctrl-alt-space"), Some((MOD_CONTROL | MOD_ALT, u32::from(VK_SPACE.0))));
        assert_eq!(find("win-f5"), Some((MOD_WIN, u32::from(VK_F5.0))));
        assert_eq!(find("ctrl-alt-c"), Some((MOD_CONTROL | MOD_ALT, u32::from(VK_C.0))));
        // (whatever the layout, there is a key for it)
        assert!(find("ctrl-alt-=").is_some());
        assert_eq!(find("ctrl-nokey"), None);
    }
}
