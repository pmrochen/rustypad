//! HTML on the clipboard, with its plain text beside it, so that a paste into an email or a word
//! processor is formatted and one into a text editor is the text. GPUI's clipboard takes only text,
//! pictures and files.
//!
//! Windows has a format for it ("HTML Format": the HTML in UTF-8 after a header with its places). On
//! Linux the program that copied hands the content over when another one pastes, so a thread of its own
//! waits for that until something else is copied: GPUI's windows read the clipboard on the UI thread
//! (a menu asks whether there is something to paste) and must not wait for themselves. As with any
//! copy there, the content goes with the app unless the desktop keeps it (see [`hand_over`]).

use raw_window_handle::HasDisplayHandle;

/// Whether [`set_html`] works here (not on macOS yet).
pub const AVAILABLE: bool = cfg!(any(windows, all(unix, not(target_os = "macos"))));

/// Puts `html` (elements, not a whole page) and `text` on the clipboard, for `window`'s app.
pub fn set_html(window: &impl HasDisplayHandle, html: &str, text: &str) -> anyhow::Result<()> {
    #[cfg(windows)]
    {
        let _ = window;
        win::set(&cf_html(html), text)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use raw_window_handle::RawDisplayHandle;
        // (the encoding named as browsers do: the content is only bytes)
        let html = format!("<meta http-equiv=\"content-type\" content=\"text/html; charset=utf-8\">{html}");
        let content = std::sync::Arc::new(linux::Content { html, text: text.to_string() });
        match window.display_handle().map(|d| d.as_raw()) {
            // SAFETY: the display of a GPUI window lives as long as the app
            Ok(RawDisplayHandle::Wayland(d)) => unsafe { linux::wayland::offer(d.display.as_ptr(), content) },
            _ => linux::x11::offer(content),
        }
    }
    #[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
    {
        let _ = (window, html, text);
        anyhow::bail!("not available on this system")
    }
}

/// Whether a window without the focus is told what others copy: not on Wayland, where the clipboard still
/// seems to have what the app put there.
pub fn seen_without_focus(window: &impl HasDisplayHandle) -> bool {
    !matches!(window.display_handle().map(|d| d.as_raw()), Ok(raw_window_handle::RawDisplayHandle::Wayland(_)))
}

/// Before the app ends: on X11 the content would go with it, so it is given to the desktop's clipboard
/// manager when there is one, as GPUI does with its own copies.
pub fn hand_over() {
    #[cfg(all(unix, not(target_os = "macos")))]
    linux::x11::hand_over();
}

/// Windows' "HTML Format": a header with the places (in bytes) of the page and of the part to paste.
#[cfg(any(windows, test))]
fn cf_html(fragment: &str) -> String {
    const START: &str = "<html>\r\n<body>\r\n<!--StartFragment-->";
    const END: &str = "<!--EndFragment-->\r\n</body>\r\n</html>";
    let header = |a: usize, b: usize, c: usize, d: usize| {
        format!("Version:0.9\r\nStartHTML:{a:010}\r\nEndHTML:{b:010}\r\nStartFragment:{c:010}\r\nEndFragment:{d:010}\r\n")
    };
    let page = header(0, 0, 0, 0).len();
    let from = page + START.len();
    let to = from + fragment.len();
    format!("{}{START}{fragment}{END}", header(page, to + END.len(), from, to))
}

#[cfg(windows)]
mod win {
    use anyhow::Context as _;
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    use windows::core::w;

    const CF_UNICODETEXT: u32 = 13;

    struct Open;
    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY: made only once the clipboard is open
            let _ = unsafe { CloseClipboard() };
        }
    }

    pub fn set(html: &str, text: &str) -> anyhow::Result<()> {
        // (Windows' own line ends, for programs that know no others)
        let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
        let text: Vec<u8> = crate::wide(&text).iter().flat_map(|c| c.to_le_bytes()).collect();
        let mut html = html.as_bytes().to_vec();
        html.push(0);
        // SAFETY: plain calls; the memory goes to the clipboard, or is freed when it does not take it
        unsafe {
            // (another program may be looking at it for a moment, a clipboard history for one)
            let mut tries = 0;
            while let Err(e) = OpenClipboard(None) {
                tries += 1;
                if tries == 10 {
                    return Err(e).context("the clipboard is in use");
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let _open = Open;
            let format = RegisterClipboardFormatW(w!("HTML Format"));
            anyhow::ensure!(format != 0, windows::core::Error::from_thread());
            EmptyClipboard()?;
            put(CF_UNICODETEXT, &text)?;
            put(format, &html)
        }
    }

    unsafe fn put(format: u32, bytes: &[u8]) -> anyhow::Result<()> {
        unsafe {
            let memory: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            let to = GlobalLock(memory);
            if to.is_null() {
                let e = windows::core::Error::from_thread();
                let _ = GlobalFree(Some(memory));
                return Err(e.into());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), to.cast(), bytes.len());
            let _ = GlobalUnlock(memory);
            if let Err(e) = SetClipboardData(format, Some(HANDLE(memory.0))) {
                let _ = GlobalFree(Some(memory));
                return Err(e.into());
            }
            Ok(())
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod linux {
    pub struct Content {
        pub html: String,
        pub text: String,
    }

    /// The names the content is offered under, the HTML first.
    pub const HTML: &str = "text/html";
    pub const TEXT: [&str; 5] = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING", "STRING", "TEXT"];

    impl Content {
        fn named(&self, mime: &str) -> Option<&str> {
            if mime == HTML {
                Some(&self.html)
            } else if TEXT.contains(&mime) {
                Some(&self.text)
            } else {
                None
            }
        }
    }

    pub mod wayland {
        //! Three ways, by what the desktop has. Clipboard managers' protocols (`ext-data-control`, and
        //! wlroots' older one: KDE, Sway, Hyprland, COSMIC) take a selection from any connection. GNOME
        //! has neither: there the app with the focus sets the selection the ordinary way, on GPUI's own
        //! connection (as `activation.rs`), with the number (serial) of a recent event. GPUI does not
        //! tell its last one, but a `sync` answers with the compositor's current one.

        use std::ffi::c_void;
        use std::io::Write as _;
        use std::mem::ManuallyDrop;
        use std::os::fd::{AsRawFd as _, OwnedFd};
        use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

        use wayland_client::backend::Backend;
        use wayland_client::globals::{BindError, GlobalList, GlobalListContents, registry_queue_init};
        use wayland_client::protocol::{
            wl_callback::{self, WlCallback},
            wl_data_device::{self, WlDataDevice},
            wl_data_device_manager::{self, WlDataDeviceManager},
            wl_data_offer::{self, WlDataOffer},
            wl_data_source::{self, WlDataSource},
            wl_registry,
            wl_seat::{self, WlSeat},
        };
        use wayland_client::{Connection, Dispatch, EventQueue, Proxy as _, QueueHandle, event_created_child};
        use wayland_protocols::ext::data_control::v1::client::{
            ext_data_control_device_v1::{self as ext_device, ExtDataControlDeviceV1},
            ext_data_control_manager_v1::{self as ext_manager, ExtDataControlManagerV1},
            ext_data_control_offer_v1::{self as ext_offer, ExtDataControlOfferV1},
            ext_data_control_source_v1::{self as ext_source, ExtDataControlSourceV1},
        };
        use wayland_protocols_wlr::data_control::v1::client::{
            zwlr_data_control_device_v1::{self as wlr_device, ZwlrDataControlDeviceV1},
            zwlr_data_control_manager_v1::{self as wlr_manager, ZwlrDataControlManagerV1},
            zwlr_data_control_offer_v1::{self as wlr_offer, ZwlrDataControlOfferV1},
            zwlr_data_control_source_v1::{self as wlr_source, ZwlrDataControlSourceV1},
        };

        use super::{Content, HTML, TEXT};

        struct State {
            content: Arc<Content>,
            serial: Option<u32>,
            /// Something else was copied, or the selection was refused.
            replaced: bool,
        }

        impl State {
            /// Gives the content to whoever pastes, on a thread of its own: it may read slowly or never.
            fn send(&self, mime: String, fd: OwnedFd) {
                let content = self.content.clone();
                let _ = std::thread::Builder::new().name("clipboard".into()).spawn(move || {
                    let Some(mut rest) = content.named(&mime).map(str::as_bytes) else { return };
                    let mut to = std::fs::File::from(fd);
                    while !rest.is_empty() {
                        match to.write(rest) {
                            Ok(0) => return,
                            Ok(n) => rest = &rest[n..],
                            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                                let mut wait = libc::pollfd { fd: to.as_raw_fd(), events: libc::POLLOUT, revents: 0 };
                                // SAFETY: one descriptor, open while `to` is
                                if unsafe { libc::poll(&mut wait, 1, 10_000) } <= 0 {
                                    return;
                                }
                            }
                            Err(_) => return,
                        }
                    }
                });
            }
        }

        /// # Safety
        /// `display` must be the `wl_display` of GPUI, which lives as long as the app.
        pub unsafe fn offer(display: *mut c_void, content: Arc<Content>) -> anyhow::Result<()> {
            let state = State { content, serial: None, replaced: false };
            match managers(state.content.clone()) {
                Ok((conn, mut queue, mut state)) => thread(move || {
                    answer(&mut queue, &mut state);
                    drop(conn);
                }),
                Err(e) => {
                    log::debug!("clipboard: {e}; as the window with the focus");
                    // SAFETY: as this function's
                    unsafe { focused(display, state) }
                }
            }
        }

        fn thread(work: impl FnOnce() + Send + 'static) -> anyhow::Result<()> {
            std::thread::Builder::new().name("clipboard".into()).spawn(work)?;
            Ok(())
        }

        /// Answers pastes until something else is copied.
        fn answer(queue: &mut EventQueue<State>, state: &mut State) {
            while !state.replaced {
                if let Err(e) = queue.blocking_dispatch(state) {
                    log::debug!("clipboard: {e}");
                    break;
                }
            }
        }

        /// Through a clipboard manager's protocol, on a connection of its own.
        fn managers(content: Arc<Content>) -> anyhow::Result<(Connection, EventQueue<State>, State)> {
            let mut state = State { content, serial: None, replaced: false };
            let conn = Connection::connect_to_env()?;
            let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
            let qh = queue.handle();
            let seat: WlSeat = globals.bind(&qh, 1..=1, ())?;
            if let Ok(manager) = bind::<ExtDataControlManagerV1>(&globals, &qh) {
                let source = manager.create_data_source(&qh, ());
                names().for_each(|m| source.offer(m.into()));
                manager.get_data_device(&seat, &qh, ()).set_selection(Some(&source));
            } else {
                let manager = bind::<ZwlrDataControlManagerV1>(&globals, &qh)?;
                let source = manager.create_data_source(&qh, ());
                names().for_each(|m| source.offer(m.into()));
                manager.get_data_device(&seat, &qh, ()).set_selection(Some(&source));
            }
            queue.roundtrip(&mut state)?;
            anyhow::ensure!(!state.replaced, "the desktop did not take it");
            Ok((conn, queue, state))
        }

        fn bind<I>(globals: &GlobalList, qh: &QueueHandle<State>) -> Result<I, BindError>
        where
            I: wayland_client::Proxy + 'static,
            State: Dispatch<I, ()>,
        {
            globals.bind(qh, 1..=1, ())
        }

        /// A guest on GPUI's connection: it does not close it, and its events come to a queue of its own.
        /// It is never dropped, only kept for the next copy ([`GUESTS`]): its registry cannot be let go of,
        /// and an event for an object whose queue is gone breaks the connection, and the app with it.
        struct Guest {
            display: usize,
            conn: Connection,
            queue: ManuallyDrop<EventQueue<State>>,
            seat: WlSeat,
            manager: WlDataDeviceManager,
        }

        /// The guests not in use: one, or two when HTML was copied over HTML.
        static GUESTS: Mutex<Vec<Guest>> = Mutex::new(Vec::new());

        fn guests() -> MutexGuard<'static, Vec<Guest>> {
            GUESTS.lock().unwrap_or_else(PoisonError::into_inner)
        }

        impl Guest {
            /// # Safety
            /// As [`offer`]'s.
            unsafe fn get(display: *mut c_void) -> anyhow::Result<Self> {
                let mut free = guests();
                if let Some(i) = free.iter().position(|g| g.display == display as usize) {
                    return Ok(free.swap_remove(i));
                }
                let conn = Connection::from_backend(unsafe { Backend::from_foreign_display(display.cast()) });
                let (globals, queue) = registry_queue_init::<State>(&conn)?;
                let queue = ManuallyDrop::new(queue);
                let qh = queue.handle();
                let (seat, manager) = (globals.bind(&qh, 1..=1, ())?, globals.bind(&qh, 1..=3, ())?);
                Ok(Self { display: display as usize, conn, queue, seat, manager })
            }
        }

        /// As the app with the focus, on GPUI's connection.
        ///
        /// # Safety
        /// As [`offer`]'s.
        unsafe fn focused(display: *mut c_void, mut state: State) -> anyhow::Result<()> {
            // SAFETY: as this function's
            let mut guest = unsafe { Guest::get(display) }?;
            let qh = guest.queue.handle();
            let device = guest.manager.get_data_device(&guest.seat, &qh, ());
            let source = guest.manager.create_data_source(&qh, ());
            names().for_each(|m| source.offer(m.into()));
            guest.conn.display().sync(&qh, ());
            guest.queue.roundtrip(&mut state)?;
            device.set_selection(Some(&source), state.serial.unwrap_or(0));
            guest.queue.roundtrip(&mut state)?;
            let taken = !state.replaced;
            let work = move || {
                answer(&mut guest.queue, &mut state);
                // (else what is copied from now on would be told to it too)
                if device.version() >= 2 {
                    device.release();
                }
                let _ = guest.conn.flush();
                guests().push(guest);
            };
            if taken {
                thread(work)
            } else {
                work();
                anyhow::bail!("the desktop did not take it")
            }
        }

        fn names() -> impl Iterator<Item = &'static str> {
            std::iter::once(HTML).chain(TEXT)
        }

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

        impl Dispatch<WlCallback, ()> for State {
            fn event(this: &mut Self, _: &WlCallback, event: wl_callback::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
                if let wl_callback::Event::Done { callback_data } = event {
                    this.serial = Some(callback_data);
                }
            }
        }

        /// Objects whose news are of no use here.
        macro_rules! ignore {
            ($($object:ty, $event:ty;)*) => {$(
                impl Dispatch<$object, ()> for State {
                    fn event(_: &mut Self, _: &$object, _: $event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
                }
            )*};
        }
        ignore! {
            WlSeat, wl_seat::Event;
            WlDataDeviceManager, wl_data_device_manager::Event;
            WlDataOffer, wl_data_offer::Event;
            ExtDataControlManagerV1, ext_manager::Event;
            ExtDataControlOfferV1, ext_offer::Event;
            ZwlrDataControlManagerV1, wlr_manager::Event;
            ZwlrDataControlOfferV1, wlr_offer::Event;
        }

        /// The content asked for, or not wanted any more.
        macro_rules! source {
            ($($object:ty, $event:ident;)*) => {$(
                impl Dispatch<$object, ()> for State {
                    fn event(this: &mut Self, source: &$object, event: $event::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
                        match event {
                            $event::Event::Send { mime_type, fd } => this.send(mime_type, fd),
                            $event::Event::Cancelled => {
                                source.destroy();
                                this.replaced = true;
                            }
                            _ => {}
                        }
                    }
                }
            )*};
        }
        source! {
            WlDataSource, wl_data_source;
            ExtDataControlSourceV1, ext_source;
            ZwlrDataControlSourceV1, wlr_source;
        }

        /// What is on the clipboard, told to everyone who can set it: let go of at once.
        macro_rules! device {
            ($($object:ty, $event:ident, $offer:ty;)*) => {$(
                impl Dispatch<$object, ()> for State {
                    fn event(_: &mut Self, _: &$object, event: $event::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
                        if let $event::Event::DataOffer { id } = event {
                            id.destroy();
                        }
                    }
                    event_created_child!(State, $object, [$event::EVT_DATA_OFFER_OPCODE => ($offer, ())]);
                }
            )*};
        }
        device! {
            WlDataDevice, wl_data_device, WlDataOffer;
            ExtDataControlDeviceV1, ext_device, ExtDataControlOfferV1;
            ZwlrDataControlDeviceV1, wlr_device, ZwlrDataControlOfferV1;
        }
    }

    pub mod x11 {
        //! A window nobody sees owns the selection and answers for it, on a connection of its own.

        use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
        use std::time::Duration;

        use x11rb::connection::{Connection, RequestConnection as _};
        use x11rb::protocol::Event;
        use x11rb::protocol::xproto::{
            Atom, AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, PropMode, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent,
            SelectionRequestEvent, Window, WindowClass,
        };
        use x11rb::rust_connection::RustConnection;
        use x11rb::wrapper::ConnectionExt as _;
        use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE};

        use super::{Content, HTML, TEXT};

        struct Owner {
            conn: RustConnection,
            window: Window,
            targets: Atom,
            multiple: Atom,
            atom_pair: Atom,
            save_targets: Atom,
            /// The names the content goes by, as atoms.
            names: Vec<(Atom, &'static str)>,
            content: Arc<Content>,
            /// How far the clipboard manager is, once it was asked to take the content.
            handover: Mutex<Handover>,
            handed_over: Condvar,
        }

        #[derive(Default)]
        struct Handover {
            asked: bool,
            taken: bool,
            answered: bool,
        }

        /// The owner of the selection while it is ours.
        static OWNER: Mutex<Option<Arc<Owner>>> = Mutex::new(None);

        fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
            m.lock().unwrap_or_else(PoisonError::into_inner)
        }

        pub fn hand_over() {
            let owner = lock(&OWNER).clone();
            if let Some(owner) = owner
                && let Err(e) = owner.hand_over()
            {
                log::debug!("clipboard: {e}");
            }
        }

        pub fn offer(content: Arc<Content>) -> anyhow::Result<()> {
            let (conn, screen) = x11rb::connect(None)?;
            // (a larger one would have to go in pieces)
            anyhow::ensure!(
                content.html.len().max(content.text.len()) + 1024 < conn.maximum_request_bytes(),
                "too large for the clipboard"
            );
            let atom = |name: &str| anyhow::Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom);
            let (clipboard, targets) = (atom("CLIPBOARD")?, atom("TARGETS")?);
            let names = std::iter::once(HTML).chain(TEXT).map(|n| anyhow::Ok((atom(n)?, n))).collect::<anyhow::Result<Vec<_>>>()?;
            let window = conn.generate_id()?;
            let root = conn.setup().roots[screen].root;
            conn.create_window(
                COPY_DEPTH_FROM_PARENT,
                window,
                root,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_OUTPUT,
                COPY_FROM_PARENT,
                &CreateWindowAux::new(),
            )?
            .check()?;
            conn.set_selection_owner(window, clipboard, CURRENT_TIME)?.check()?;
            anyhow::ensure!(conn.get_selection_owner(clipboard)?.reply()?.owner == window, "the clipboard is in use");
            let (multiple, atom_pair, save_targets) = (atom("MULTIPLE")?, atom("ATOM_PAIR")?, atom("SAVE_TARGETS")?);
            let (handover, handed_over) = Default::default();
            let owner = Arc::new(Owner { conn, window, targets, multiple, atom_pair, save_targets, names, content, handover, handed_over });
            *lock(&OWNER) = Some(owner.clone());
            std::thread::Builder::new().name("clipboard".into()).spawn(move || {
                if let Err(e) = owner.answer() {
                    log::debug!("clipboard: {e}");
                }
                lock(&OWNER).take_if(|o| Arc::ptr_eq(o, &owner));
            })?;
            Ok(())
        }

        impl Owner {
            /// Answers pastes until something else is copied.
            fn answer(&self) -> anyhow::Result<()> {
                loop {
                    match self.conn.wait_for_event()? {
                        Event::SelectionRequest(r) => {
                            // (one that went away meanwhile is no reason to stop)
                            if let Err(e) = self.give(&r) {
                                log::debug!("clipboard: {e}");
                            }
                        }
                        Event::SelectionClear(c) if c.owner == self.window => return Ok(()),
                        // (only the clipboard manager is ever asked for something)
                        Event::SelectionNotify(_) => {
                            lock(&self.handover).answered = true;
                            self.handed_over.notify_all();
                        }
                        _ => {}
                    }
                }
            }

            /// Asks the clipboard manager to take the content, and waits a moment until it has.
            fn hand_over(&self) -> anyhow::Result<()> {
                let atom = |name: &str| anyhow::Ok(self.conn.intern_atom(false, name.as_bytes())?.reply()?.atom);
                let manager = atom("CLIPBOARD_MANAGER")?;
                if self.conn.get_selection_owner(manager)?.reply()?.owner == NONE {
                    return Ok(());
                }
                let property = atom("RUSTYPAD_CLIPBOARD")?;
                let mut state = lock(&self.handover);
                state.asked = true;
                self.conn.convert_selection(self.window, manager, self.save_targets, property, CURRENT_TIME)?;
                self.conn.flush()?;
                // (some answer before they ask for the content)
                let wait = Duration::from_millis(200);
                let _ = self.handed_over.wait_timeout_while(state, wait, |s| !(s.taken && s.answered));
                Ok(())
            }

            /// Puts the content into `property` of `to`, in the form `target`; whether there is one.
            fn put(&self, to: Window, target: Atom, property: Atom) -> anyhow::Result<bool> {
                if target == self.targets {
                    let own = [self.targets, self.multiple, self.save_targets];
                    let all: Vec<Atom> = own.into_iter().chain(self.names.iter().map(|n| n.0)).collect();
                    self.conn.change_property32(PropMode::REPLACE, to, property, AtomEnum::ATOM, &all)?.check()?;
                } else if let Some(bytes) = self.names.iter().find(|n| n.0 == target).and_then(|n| self.content.named(n.1)) {
                    self.conn.change_property8(PropMode::REPLACE, to, property, target, bytes.as_bytes())?.check()?;
                    let mut state = lock(&self.handover);
                    state.taken = state.asked;
                    self.handed_over.notify_all();
                } else {
                    return Ok(false);
                }
                Ok(true)
            }

            /// Several forms at once, as clipboard managers ask: the property has pairs of a form and where
            /// it goes. A form there is none of gets no place.
            fn put_all(&self, to: Window, property: Atom) -> anyhow::Result<bool> {
                let pairs = self.conn.get_property(false, to, property, self.atom_pair, 0, 1024)?.reply()?;
                let mut pairs: Vec<Atom> = pairs.value32().into_iter().flatten().collect();
                for pair in pairs.as_chunks_mut::<2>().0 {
                    if !self.put(to, pair[0], pair[1])? {
                        pair[1] = NONE;
                    }
                }
                self.conn.change_property32(PropMode::REPLACE, to, property, self.atom_pair, &pairs)?.check()?;
                Ok(true)
            }

            fn give(&self, r: &SelectionRequestEvent) -> anyhow::Result<()> {
                // (an old program names no property: the target's name is used)
                let mut property = if r.property == NONE { r.target } else { r.property };
                let given = if r.target == self.multiple && r.property != NONE {
                    self.put_all(r.requestor, property)?
                } else {
                    self.put(r.requestor, r.target, property)?
                };
                if !given {
                    property = NONE;
                }
                let told = SelectionNotifyEvent {
                    response_type: SELECTION_NOTIFY_EVENT,
                    sequence: 0,
                    time: r.time,
                    requestor: r.requestor,
                    selection: r.selection,
                    target: r.target,
                    property,
                };
                self.conn.send_event(false, r.requestor, EventMask::NO_EVENT, told)?.check()?;
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::cf_html;

    #[test]
    fn the_header_has_the_places_in_bytes() {
        let all = cf_html("<p>zażółć</p>");
        let at = |name: &str| all.split_once(name).unwrap().1[..10].parse::<usize>().unwrap();
        assert_eq!(&all[at("StartFragment:")..at("EndFragment:")], "<p>zażółć</p>");
        assert!(all[at("StartHTML:")..].starts_with("<html>") && at("EndHTML:") == all.len());
    }
}
