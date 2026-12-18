//! "Keep running in the background when the window is closed", as in rustyfiles: the last window
//! closes but the process stays, with an icon in the notification area (a StatusNotifierItem on Linux). A click (or a second
//! launch) opens a window instantly, with the session restored.

use gpui_kit::*;

use crate::t;

fn labels() -> rp_win::tray::Labels {
    rp_win::tray::Labels {
        tooltip: "rustypad".into(),
        open: t!("Open rustypad").into(),
        new_window: t!("New window").into(),
        settings: t!("Settings").into(),
        quit: t!("Exit").into(),
    }
}

/// Starts listening to the tray icon (once).
pub fn init(cx: &mut App) {
    let (tx, mut rx) = futures::channel::mpsc::unbounded::<rp_win::tray::TrayEvent>();
    rp_win::tray::set_handler(move |e| {
        let _ = tx.unbounded_send(e);
    });
    cx.spawn(async move |cx| {
        use futures::StreamExt as _;
        while let Some(e) = rx.next().await {
            cx.update(|cx| {
                let token = rp_win::tray::take_activation_token();
                use crate::workspace::WindowInit;
                let target = match e {
                    rp_win::tray::TrayEvent::Open => crate::open_or_focus(cx),
                    rp_win::tray::TrayEvent::NewWindow => Some(crate::Target::Opening(crate::open_window(WindowInit::Empty, cx))),
                    rp_win::tray::TrayEvent::Settings => Some(crate::Target::Opening(crate::open_window(WindowInit::Settings, cx))),
                    rp_win::tray::TrayEvent::Quit => return crate::quit_all(cx),
                };
                // on Wayland the window comes to the front only with the panel's token
                if let (Some(token), Some(target)) = (token, target) {
                    crate::activate(target, token, cx);
                }
            });
        }
    })
    .detach();
    sync(cx);
}

/// Shows or hides the icon as the setting says.
pub fn sync(cx: &mut App) {
    if crate::settings::get(cx).run_in_background && !cfg!(target_os = "macos") {
        rp_win::tray::show(labels());
    } else {
        rp_win::tray::hide();
    }
}

/// The last window closed while background mode is on: everything is saved, the process waits.
pub fn went_background(cx: &mut App) {
    crate::app::save_session_now(cx);
    rp_win::tray::show(labels());
}
