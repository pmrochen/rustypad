//! "Keep running in the background when the window is closed", as in rustyfiles: the last window
//! closes but the process stays, with an icon in the notification area (a StatusNotifierItem on Linux). A click (or a second
//! launch) opens a window instantly, with the session restored.

use futures::StreamExt as _;
use gpui_kit::*;
use rp_win::tray;

use crate::t;
use crate::workspace::WindowInit;

/// The icon's texts, in the UI's language now.
fn texts() -> tray::Texts {
    tray::Texts {
        tooltip: "rustypad".to_string(),
        open: t!("Open rustypad").to_string(),
        new_window: t!("New window").to_string(),
        settings: t!("Settings").to_string(),
        exit: t!("Exit").to_string(),
    }
}

/// Has the requests made through the icon carried out, one after the other. They come from the icon's own
/// thread, so they wait in a channel for the app's.
pub fn init(cx: &mut App) {
    let (requests, mut waiting) = futures::channel::mpsc::unbounded();
    tray::set_listener(move |request| {
        // (this fails only while the app is ending)
        requests.unbounded_send(request).ok();
    });
    cx.spawn(async move |cx| {
        while let Some(request) = waiting.next().await {
            cx.update(|cx| carry_out(request, cx));
        }
    })
    .detach();
    sync(cx);
}

fn carry_out(request: tray::Request, cx: &mut App) {
    let token = tray::take_activation_token();
    let target = match request {
        tray::Request::Open => crate::open_or_focus(cx),
        tray::Request::Raise => crate::raise_front(cx),
        tray::Request::NewWindow => Some(crate::open_from_tray(WindowInit::Empty, cx)),
        tray::Request::Settings => Some(crate::open_from_tray(WindowInit::Settings, cx)),
        tray::Request::Exit => return crate::quit_all(cx),
    };
    let Some(target) = target else { return };
    crate::take_keyboard(&target, cx);
    // on Wayland the window comes to the front only with the panel's token
    if let Some(token) = token {
        crate::activate(target, token, cx);
    }
}

/// Shows or hides the icon as the setting says.
pub fn sync(cx: &mut App) {
    if crate::settings::get(cx).run_in_background && !cfg!(target_os = "macos") {
        tray::show(texts());
    } else {
        tray::hide();
    }
}

/// The last window closed while background mode is on: everything is saved, the process waits.
pub fn went_background(cx: &mut App) {
    crate::app::save_session_now(cx);
    tray::show(texts());
}
