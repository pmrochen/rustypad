//! The icon on Linux desktops: a StatusNotifierItem (KDE Plasma, XFCE, Cinnamon, MATE, Budgie, and
//! GNOME with the AppIndicator extension), through ksni. Its D-Bus service runs on a thread of its
//! own; a click and the menu's items reach the app's listener, as on Windows. Without a host
//! (plain GNOME) nothing shows, and the process still stays in the background: a second launch, or
//! opening a file from the file manager, brings a window back.

use std::sync::OnceLock;

use ksni::blocking::TrayMethods as _;

use super::{Request, Texts, send_request};

enum Command {
    Show(Texts),
    Hide,
}

pub fn show(texts: Texts) {
    post(Command::Show(texts));
}

pub fn hide() {
    post(Command::Hide);
}

/// Nothing calls it off Windows yet; a desktop notification would go through
/// org.freedesktop.Notifications.
pub fn notify(_title: &str, _text: &str) {}

/// Hands a request to the app, with its XDG activation token. The panel sends the token in a call
/// of its own; ksni pairs it with the event when it comes first or while the event runs;
/// one that arrives after the event is handled is missed: the window then only asks for
/// attention.
fn report(request: Request) {
    send_request(request, ksni::current_xdg_activation_token());
}

/// Starting and stopping the icon talk to D-Bus, so they run on a thread of their own, never
/// on the UI thread. Only the last of the waiting requests counts: a window opening hides the
/// icon and shows it again at once, which must not restart the icon's service.
fn post(command: Command) {
    static QUEUE: OnceLock<Option<std::sync::mpsc::Sender<Command>>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Command>();
        let spawned = std::thread::Builder::new().name("tray".into()).spawn(move || {
            let mut icon: Option<ksni::blocking::Handle<Item>> = None;
            while let Ok(mut command) = rx.recv() {
                while let Ok(later) = rx.try_recv() {
                    command = later;
                }
                match command {
                    Command::Show(texts) => match icon.as_ref().filter(|h| !h.is_closed()) {
                        Some(h) => {
                            h.update(|item| item.texts = texts);
                        }
                        // a watcher that is not there yet (the panel starts after rustypad
                        // at sign-in) is waited for, not an error
                        None => match (Item { texts }).assume_sni_available(true).spawn() {
                            Ok(h) => icon = Some(h),
                            Err(e) => log::info!("tray icon: {e}"),
                        },
                    },
                    Command::Hide => {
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
        let _ = tx.send(command);
    }
}

struct Item {
    texts: Texts,
}

/// The menu shows `_` as an access key marker: a label's own underscores are doubled.
fn label(s: &str) -> String {
    s.replace('_', "__")
}

fn entry(text: &str, request: Request) -> ksni::MenuItem<Item> {
    ksni::menu::StandardItem { label: label(text), activate: Box::new(move |_| report(request)), ..Default::default() }.into()
}

impl ksni::Tray for Item {
    fn id(&self) -> String {
        "rustypad".into()
    }

    fn title(&self) -> String {
        self.texts.tooltip.clone()
    }

    fn category(&self) -> ksni::Category {
        ksni::Category::ApplicationStatus
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        pixmaps().to_vec()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip { title: self.texts.tooltip.clone(), ..Default::default() }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        report(Request::Open);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let texts = &self.texts;
        vec![
            entry(&texts.open, Request::Open),
            entry(&texts.new_window, Request::NewWindow),
            entry(&texts.settings, Request::Settings),
            ksni::MenuItem::Separator,
            entry(&texts.exit, Request::Exit),
        ]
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
