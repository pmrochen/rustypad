//! The shortcut on X11: the key is grabbed on the root window, so the server sends its presses here
//! whichever window has the keyboard. One thread grabs, another waits for the presses on the same
//! connection.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use rp_core::keymap::GlobalKeys;
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{ConnectionExt as _, GrabMode, ModMask};
use x11rb::rust_connection::RustConnection;

use super::{AGAIN, Event, lock, tell, wanted};

/// Tells the thread to grab what is wanted now.
static WORKER: Mutex<Option<Sender<()>>> = Mutex::new(None);

/// Caps Lock and Num Lock count as held keys, so the key is grabbed with and without them.
const LOCKS: [u16; 4] = [0, LOCK, NUM, LOCK | NUM];
const LOCK: u16 = 1 << 1;
const NUM: u16 = 1 << 4;

/// Not on Wayland, where such a grab sees only the X11 apps' keys.
pub fn available() -> bool {
    let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    set("DISPLAY").is_some() && set("WAYLAND_DISPLAY").is_none() && set("XDG_SESSION_TYPE").is_none_or(|t| t != "wayland")
}

pub fn changed() {
    let mut worker = lock(&WORKER);
    if worker.as_ref().is_some_and(|w| w.send(()).is_ok()) {
        return;
    }
    let (wake, woken) = channel();
    let _ = wake.send(());
    let again = wake.clone();
    match thread::Builder::new().name("hotkey".into()).spawn(move || work(&woken, again)) {
        Ok(_) => *worker = Some(wake),
        Err(error) => log::warn!("no thread for the shortcut: {error}"),
    }
}

fn work(woken: &Receiver<()>, wake: Sender<()>) {
    let (conn, root) = match x11rb::connect(None) {
        Ok((conn, screen)) => {
            let root = conn.setup().roots[screen].root;
            (Arc::new(conn), root)
        }
        Err(error) => {
            log::warn!("no connection for the shortcut: {error}");
            return tell(Event::Works(false));
        }
    };
    let events = conn.clone();
    if let Err(error) = thread::Builder::new().name("hotkey events".into()).spawn(move || listen(&events, &wake)) {
        log::warn!("no thread for the shortcut: {error}");
        return tell(Event::Works(false));
    }
    let mut grabbed = None;
    let mut refused = false;
    loop {
        let first = match woken.recv_timeout(if refused { AGAIN } else { Duration::MAX }) {
            Ok(()) => true,
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let keys = wanted();
        let place = keys.as_ref().map(|keys| place(&conn, keys));
        // (a new key table comes with each change of the layout, mostly with the key where it was: letting go of
        // it then would give another app the chance to take it)
        if let (Some(have), Some(Ok(place))) = (grabbed, &place)
            && have == *place
        {
            continue;
        }
        if let Some((key, held)) = grabbed.take() {
            let _ = ungrab(&conn, root, key, held);
        }
        let (Some(keys), Some(place)) = (keys, place) else {
            refused = false;
            continue;
        };
        match place.and_then(|place| grab(&conn, root, place)) {
            Ok(place) => grabbed = Some(place),
            Err(error) if first => log::warn!("the shortcut {keys:?} does not work: {error}"),
            Err(_) => {}
        }
        refused = grabbed.is_none();
        tell(Event::Works(!refused));
    }
}

fn listen(conn: &RustConnection, wake: &Sender<()>) {
    use x11rb::protocol::Event as X;
    loop {
        match conn.wait_for_event() {
            Ok(X::KeyPress(press)) => {
                // The server gives this connection the whole keyboard until the key is released. The window
                // that opens needs it at once.
                let _ = conn.ungrab_keyboard(press.time);
                let _ = conn.flush();
                tell(Event::Pressed);
            }
            // another layout can have the sign on another key
            Ok(X::MappingNotify(_)) => {
                let _ = wake.send(());
            }
            Ok(_) => {}
            Err(error) => return log::info!("the shortcut's connection ended: {error}"),
        }
    }
}

fn ungrab(conn: &RustConnection, root: u32, key: u8, held: u16) -> anyhow::Result<()> {
    for locks in LOCKS {
        conn.ungrab_key(key, root, ModMask::from(held | locks))?;
    }
    conn.flush()?;
    Ok(())
}

/// The key's number and the keys held with it.
fn place(conn: &RustConnection, keys: &GlobalKeys) -> anyhow::Result<(u8, u16)> {
    let (first, last) = (conn.setup().min_keycode, conn.setup().max_keycode);
    let map = conn.get_keyboard_mapping(first, last - first + 1)?.reply()?;
    let sign = keysym(&keys.key).and_then(|wanted| find(&map.keysyms, usize::from(map.keysyms_per_keycode), wanted));
    let Some((index, shifted)) = sign else { anyhow::bail!("the keyboard has no such key") };
    let key = first + u8::try_from(index)?;
    let held = [(keys.shift || shifted, 0), (keys.ctrl, 2), (keys.alt, 3), (keys.win, 6)]
        .into_iter()
        .filter(|(on, _)| *on)
        .fold(0, |held, (_, bit)| held | 1 << bit);
    Ok((key, held))
}

/// Grabs the key. Fails when another app has it.
fn grab(conn: &RustConnection, root: u32, (key, held): (u8, u16)) -> anyhow::Result<(u8, u16)> {
    let asked: Vec<_> = LOCKS
        .into_iter()
        .map(|locks| conn.grab_key(false, root, ModMask::from(held | locks), key, GrabMode::ASYNC, GrabMode::ASYNC))
        .collect::<Result<_, _>>()?;
    let refused = asked.into_iter().filter_map(|cookie| cookie.check().err()).last();
    if let Some(error) = refused {
        ungrab(conn, root, key, held)?;
        return Err(error.into());
    }
    Ok((key, held))
}

/// The key with this sign, counted from the first, and whether Shift is needed for it. The columns of the
/// table are the first layout's sign and its sign with Shift, then the second layout's.
fn find(table: &[u32], columns: usize, wanted: u32) -> Option<(usize, bool)> {
    (0..columns.min(4))
        .find_map(|column| table.chunks(columns).position(|key| key.get(column) == Some(&wanted)).map(|index| (index, column % 2 == 1)))
}

/// X11's number of a key named as GPUI does.
fn keysym(key: &str) -> Option<u32> {
    Some(match key {
        "space" => 0x20,
        "enter" => 0xff0d,
        "tab" => 0xff09,
        "escape" => 0xff1b,
        "backspace" => 0xff08,
        "insert" => 0xff63,
        "delete" => 0xffff,
        "home" => 0xff50,
        "end" => 0xff57,
        "pageup" => 0xff55,
        "pagedown" => 0xff56,
        "up" => 0xff52,
        "down" => 0xff54,
        "left" => 0xff51,
        "right" => 0xff53,
        "menu" => 0xff67,
        _ => {
            let mut signs = key.chars();
            match (signs.next()?, signs.next()) {
                // Latin 1 has its own numbers, the rest Unicode's
                (sign, None) if u32::from(sign) < 0x100 => u32::from(sign),
                (sign, None) => 0x0100_0000 | u32::from(sign),
                _ => 0xffbd + key.strip_prefix('f')?.parse::<u32>().ok().filter(|n| (1..=24).contains(n))?,
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_their_numbers() {
        assert_eq!(keysym("="), Some(0x3d));
        assert_eq!(keysym("f"), Some(0x66));
        assert_eq!(keysym("f1"), Some(0xffbe));
        assert_eq!(keysym("f24"), Some(0xffd5));
        assert_eq!(keysym("f25"), None);
        assert_eq!(keysym("ż"), Some(0x0100_017c));
        assert_eq!(keysym("nokey"), None);
    }

    #[test]
    fn a_sign_is_found_with_shift_too() {
        // two keys, two columns: = and +, 0 and = (a German keyboard's)
        assert_eq!(find(&[0x3d, 0x2b, 0x30, 0x29], 2, 0x3d), Some((0, false)));
        assert_eq!(find(&[0x2b, 0x2a, 0x30, 0x3d], 2, 0x3d), Some((1, true)));
        assert_eq!(find(&[0x2b, 0x2a, 0x30, 0x29], 2, 0x3d), None);
        assert_eq!(find(&[], 0, 0x3d), None);
    }
}
