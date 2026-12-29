//! The icon in the notification area: the way back into rustypad while it keeps running without a
//! window. It opens rustypad when it is clicked, has a short menu, and can carry a notification.
//!
//! The functions here may be called from any thread on every platform. They only note what is wanted
//! and return at once; the work is done in the order of the calls, and a failure only reaches the log.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(windows)]
use self::windows as platform;
#[cfg(all(unix, not(target_os = "macos")))]
use linux as platform;

/// There is no icon on macOS yet.
#[cfg(target_os = "macos")]
mod platform {
    pub fn show(_texts: super::Texts) {}
    pub fn hide() {}
    pub fn notify(_title: &str, _text: &str) {}
}

/// What the user asked for through the icon or its menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Open,
    /// The icon was clicked again right after `Open` (a double-click): the window goes to the front again, as
    /// the click gave the keyboard to the taskbar, but none is opened.
    Raise,
    NewWindow,
    Settings,
    Exit,
}

/// The words on the icon and in its menu, in the language of the app.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Texts {
    pub tooltip: String,
    pub open: String,
    pub new_window: String,
    pub settings: String,
    pub exit: String,
}

type Listener = Arc<Mutex<dyn Fn(Request) + Send>>;

static LISTENER: Mutex<Option<Listener>> = Mutex::new(None);
static ACTIVATION_TOKEN: Mutex<Option<String>> = Mutex::new(None);

/// Sets who is told about requests, in place of an earlier listener. It is called on a thread of this
/// module and should only pass the request on: the icon does not react while the listener runs. It may
/// call the functions of this module.
pub fn set_listener(listener: impl Fn(Request) + Send + 'static) {
    *lock(&LISTENER) = Some(Arc::new(Mutex::new(listener)));
}

/// Shows the icon, or gives the one that is there new texts.
pub fn show(texts: Texts) {
    platform::show(texts);
}

/// Takes the icon away, and with it a notification that is still on the screen.
pub fn hide() {
    platform::hide();
}

/// Shows a message, through an icon that is there only for as long as the message if there is no other.
/// Without a text nothing is shown.
pub fn notify(title: &str, text: &str) {
    platform::notify(title, text);
}

/// The token that came with the last request and lets a window come to the front (Wayland). It can be
/// used only once, so it is given out only once.
pub fn take_activation_token() -> Option<String> {
    lock(&ACTIVATION_TOKEN).take()
}

/// Passes a request on to the listener. The token of an earlier request is no longer good after it.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn send_request(request: Request, activation_token: Option<String>) {
    *lock(&ACTIVATION_TOKEN) = activation_token;
    // The listener is called without the lock on its place, so that it can set another one.
    let listener = lock(&LISTENER).clone();
    if let Some(listener) = listener {
        lock(&listener)(request);
    }
}

/// A panic elsewhere must not take the icon with it, and nothing here is left half changed by one.
fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The listener is one for the whole process, so tests that set it take turns.
#[cfg(test)]
static LISTENER_TESTS: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn requests_reach_the_latest_listener() {
        let _turn = lock(&LISTENER_TESTS);
        let (first, first_requests) = mpsc::channel();
        let (second, second_requests) = mpsc::channel();
        set_listener(move |request| {
            first.send(request).unwrap();
            let second = second.clone();
            set_listener(move |request| second.send(request).unwrap());
        });
        send_request(Request::Open, None);
        send_request(Request::Exit, None);
        assert_eq!(first_requests.try_iter().collect::<Vec<_>>(), [Request::Open]);
        assert_eq!(second_requests.try_iter().collect::<Vec<_>>(), [Request::Exit]);
    }

    #[test]
    fn a_token_is_given_out_once_and_only_for_the_last_request() {
        let _turn = lock(&LISTENER_TESTS);
        set_listener(|_| {});
        send_request(Request::Open, Some("token".into()));
        assert_eq!(take_activation_token().as_deref(), Some("token"));
        assert_eq!(take_activation_token(), None);
        send_request(Request::Open, Some("old".into()));
        send_request(Request::Open, None);
        assert_eq!(take_activation_token(), None);
    }
}
