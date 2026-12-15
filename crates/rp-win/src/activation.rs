//! Bringing a window to the front on Wayland. A Wayland compositor lets an app take the focus only
//! with an XDG activation token from whatever the user clicked: the launcher that started a second
//! rustypad (`XDG_ACTIVATION_TOKEN`, which the second process hands to the running one) or the
//! panel holding the tray icon. GPUI uses its own process's token for its first window only, so a
//! window that already exists is activated here, on GPUI's own Wayland connection: a guest
//! connection on the same `wl_display` with its own event queue, which binds `xdg_activation_v1`
//! and passes the token with the window's surface. Without a token the compositor only marks the
//! window as wanting attention (GNOME's "rustypad is ready"). On X11 and elsewhere this does
//! nothing: GPUI's `activate_window` is enough there.

use raw_window_handle::{HasDisplayHandle, HasWindowHandle};

/// Brings `window` to the front with `token`. Returns whether the request was sent (Wayland only);
/// the compositor still decides.
pub fn activate(window: &(impl HasWindowHandle + HasDisplayHandle), token: &str) -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use raw_window_handle::{RawDisplayHandle, RawWindowHandle};
        let (Ok(w), Ok(d)) = (window.window_handle(), window.display_handle()) else { return false };
        let (RawWindowHandle::Wayland(w), RawDisplayHandle::Wayland(d)) = (w.as_raw(), d.as_raw()) else {
            log::debug!("activation: not a Wayland window");
            return false;
        };
        // SAFETY: GPUI's window keeps its surface and display alive while the caller holds it
        match unsafe { wayland::activate(d.display.as_ptr(), w.surface.as_ptr(), token) } {
            Ok(()) => {
                log::debug!("activation: token passed to the compositor");
                true
            }
            Err(e) => {
                log::warn!("activation: {e}");
                false
            }
        }
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        let _ = (window, token);
        false
    }
}

/// The token a launcher gave this process, to hand to the running instance with its command line.
pub fn token_from_environment() -> Option<String> {
    if cfg!(all(unix, not(target_os = "macos"))) { std::env::var("XDG_ACTIVATION_TOKEN").ok().filter(|t| !t.is_empty()) } else { None }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod wayland {
    use std::cell::RefCell;
    use std::ffi::c_void;
    use wayland_client::backend::{Backend, ObjectId};
    use wayland_client::globals::{GlobalListContents, registry_queue_init};
    use wayland_client::protocol::{wl_registry, wl_surface::WlSurface};
    use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
    use wayland_protocols::xdg::activation::v1::client::xdg_activation_v1::{self, XdgActivationV1};

    struct State;

    impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
        fn event(
            _: &mut Self,
            _: &wl_registry::WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<XdgActivationV1, ()> for State {
        fn event(_: &mut Self, _: &XdgActivationV1, _: xdg_activation_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
    }

    /// The guest connection, made once per `wl_display` and kept: dropping it would destroy its
    /// event queue while its registry is still attached to it.
    struct Guest {
        display: usize,
        conn: Connection,
        queue: EventQueue<State>,
        activation: XdgActivationV1,
    }

    thread_local! {
        static GUEST: RefCell<Option<Guest>> = const { RefCell::new(None) };
    }

    /// # Safety
    /// `display` and `surface` must be the live `wl_display` and `wl_surface` of a GPUI window.
    pub unsafe fn activate(display: *mut c_void, surface: *mut c_void, token: &str) -> anyhow::Result<()> {
        GUEST.with_borrow_mut(|guest| {
            if guest.as_ref().is_none_or(|g| g.display != display as usize) {
                // a guest on GPUI's connection: it never closes it, and its events go to a queue
                // of its own, so GPUI's queue is left alone
                let backend = unsafe { Backend::from_foreign_display(display.cast()) };
                let conn = Connection::from_backend(backend);
                let (globals, queue) = registry_queue_init::<State>(&conn)?;
                let activation = globals.bind(&queue.handle(), 1..=1, ())?;
                *guest = Some(Guest { display: display as usize, conn, queue, activation });
            }
            let Some(g) = guest.as_mut() else { anyhow::bail!("no Wayland connection") };
            let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.cast()) }?;
            let surface = WlSurface::from_id(&g.conn, id)?;
            g.activation.activate(token.to_string(), &surface);
            // sends the request now, and takes in the registry's news meanwhile (a new output)
            g.queue.roundtrip(&mut State)?;
            Ok(())
        })
    }
}
