//! One shortcut that works in every app, while rustypad runs: `RegisterHotKey` on Windows, a passive
//! grab of the key on X11 (where a desktop's own shortcuts are made the same way).
//!
//! Wayland has nothing like it for an app: there a shortcut has to be asked for through the desktop's
//! portal, which is not done yet, and the feature is hidden ([`available`]), as on macOS.
//!
//! The functions may be called from any thread and return at once. The system is spoken to on a thread
//! of this module, which starts with the first shortcut.

use std::sync::{Mutex, MutexGuard, PoisonError};

use rp_core::keymap::GlobalKeys;

#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(windows)]
use self::windows as platform;
#[cfg(all(unix, not(target_os = "macos")))]
use linux as platform;

#[cfg(target_os = "macos")]
mod platform {
    pub fn available() -> bool {
        false
    }
    pub fn changed() {}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The shortcut was pressed, in whatever app.
    Pressed,
    /// The shortcut last given to [`set`] works, or does not: another app has it already, or the keyboard
    /// has no such key.
    Works(bool),
}

/// How long until a shortcut that another app has is tried again: that app may have ended.
#[cfg_attr(target_os = "macos", allow(dead_code))]
const AGAIN: std::time::Duration = std::time::Duration::from_secs(10);

type Listener = Box<dyn Fn(Event) + Send>;

static LISTENER: Mutex<Option<Listener>> = Mutex::new(None);
static WANTED: Mutex<Option<GlobalKeys>> = Mutex::new(None);

/// Whether an app can have such a shortcut here.
pub fn available() -> bool {
    platform::available()
}

/// Sets who is told about the shortcut. The listener is called on this module's thread and should only
/// pass the event on.
pub fn set_listener(listener: impl Fn(Event) + Send + 'static) {
    *lock(&LISTENER) = Some(Box::new(listener));
}

/// The shortcut from now on, in place of an earlier one; `None` for none.
pub fn set(keys: Option<GlobalKeys>) {
    if !available() {
        return;
    }
    let mut wanted = lock(&WANTED);
    if *wanted != keys {
        *wanted = keys;
        drop(wanted);
        platform::changed();
    }
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn wanted() -> Option<GlobalKeys> {
    lock(&WANTED).clone()
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn tell(event: Event) {
    if let Some(listener) = &*lock(&LISTENER) {
        listener(event);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
