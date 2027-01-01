//! One running rustypad per user: the first process listens on a local socket (a named pipe on
//! Windows), later launches send it their command line and exit. That is what makes a launch
//! from Explorer or rustyfiles instant once rustypad is running (or waiting in the background).
//!
//! A launch writes its arguments as one line of JSON and waits for the answer: `ok` once the
//! running instance has handled them, `retry` once it is quitting (`quitting`). On `retry` the
//! launch tries again until that instance has ended, then becomes the running instance itself,
//! so a file opened just as rustypad quits still opens. When the connection ends with no answer,
//! the launch looks whether the name is free: then the instance ended before reading the line,
//! and the launch takes its place; else an older rustypad, which reads the line and closes the
//! connection without answering, has handled it.

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use interprocess::local_socket::traits::{ListenerExt as _, Stream as _};
use interprocess::local_socket::{GenericNamespaced, Listener, ListenerOptions, Stream, ToNsName};
use rp_core::cli::Args;

const OK: &[u8] = b"ok\n";
const RETRY: &[u8] = b"retry\n";
/// How long a launch keeps trying while the running instance is quitting. Its process ends
/// within a second; past this, something is wrong with it and the launch runs on its own.
const TAKE_OVER_WITHIN: Duration = Duration::from_secs(10);
/// The pause between two tries while the running instance is quitting.
const RETRY_PAUSE: Duration = Duration::from_millis(20);
/// How long a launch waits for its answer. A running instance answers as soon as it has opened
/// the files, and one that is starting once it is up (well under a second); this only keeps
/// launches from waiting for ever, unseen, on an instance that hangs.
const ANSWER_WITHIN: Duration = Duration::from_secs(30);
/// After a connection that ended with no answer: how long the name may take to become free when
/// the instance has ended. Its sockets close together as the process ends, so this is short; an
/// older rustypad keeps the name, and a launch handed to it waits this long before it leaves.
const FREE_WITHIN: Duration = Duration::from_millis(200);

/// Set by `quitting`: the app's instance stops handling launches and answers `retry`.
static APP_QUITTING: AtomicBool = AtomicBool::new(false);
/// Set by `release`: the name is given up.
static APP_RELEASED: AtomicBool = AtomicBool::new(false);

/// The name the running copy listens under: one for each user of the computer, and for each settings folder of its own
/// (`RUSTYPAD_CONFIG_DIR`: tests, copies side by side).
fn name() -> String {
    let variable = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let user = variable("USERNAME").or_else(|| variable("USER")).unwrap_or_else(|| "user".to_owned());
    let folder = std::env::var_os(rp_core::paths::ENV_CONFIG_DIR).map(|folder| short_hash(&folder.to_string_lossy()));
    let own = folder.map(|hash| format!("-{hash:08x}")).unwrap_or_default();
    format!("rustypad-{user}{own}.sock")
}

/// 32 bits that tell folders apart, however their letters' case is written.
fn short_hash(folder: &str) -> u32 {
    use std::hash::BuildHasher as _;
    // (its keys are always the same: two processes must come to the same name)
    std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default().hash_one(folder.to_lowercase()) as u32
}

pub enum Role {
    Primary(Listener),
    /// Another instance took the request.
    Forwarded,
}

/// What became of a launch handed to the running instance.
#[derive(Debug, PartialEq)]
enum Sent {
    Handled,
    /// The running instance is quitting: try again.
    Retry,
    /// The connection ended with no answer: an older rustypad has handled the launch, or the
    /// instance ended before reading it.
    NoAnswer,
    /// No instance is listening.
    NoInstance,
}

fn listen(name: &str) -> Option<Listener> {
    let ns = name.to_ns_name::<GenericNamespaced>().ok()?;
    ListenerOptions::new().name(ns).create_sync().ok()
}

/// Hands `args` to the instance listening on `name` and waits for its answer.
fn send_to(name: &str, args: &Args) -> Sent {
    let Ok(ns) = name.to_ns_name::<GenericNamespaced>() else {
        return Sent::NoInstance;
    };
    let Ok(mut conn) = Stream::connect(ns) else {
        return Sent::NoInstance;
    };
    rp_win::system::allow_foreground();
    let Ok(mut line) = serde_json::to_string(args) else {
        return Sent::Handled;
    };
    line.push('\n');
    if conn.write_all(line.as_bytes()).is_err() {
        return Sent::NoAnswer;
    }
    // Keep the connection open until the answer comes, also while the running instance is still
    // starting. Closing it earlier lost the line: on Windows a client can connect to the pipe
    // before the server waits for one, the flush then returns at once, and when the client has
    // gone by the time the server looks, the server sees ERROR_NO_DATA and interprocess throws
    // that pipe away with the line in it. Several launches at the same instant (Explorer starts
    // one per file) lost all but one that way. The answer is read on a thread of its own, so
    // that an instance that hangs cannot keep this process waiting for ever.
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut answer = Vec::new();
        let _ = conn.read_to_end(&mut answer);
        let _ = tx.send(answer);
    });
    match rx.recv_timeout(ANSWER_WITHIN) {
        Ok(answer) if answer.starts_with(OK) => Sent::Handled,
        Ok(answer) if answer.starts_with(RETRY) => Sent::Retry,
        Ok(_) => Sent::NoAnswer,
        // given up waiting: the instance hangs, and is left to handle the launch later
        Err(_) => Sent::Handled,
    }
}

/// Becomes the primary instance, or hands `args` to the running one.
pub fn claim(args: &Args) -> Role {
    claim_on(&name(), args)
}

fn claim_on(name: &str, args: &Args) -> Role {
    let until = Instant::now() + TAKE_OVER_WITHIN;
    while Instant::now() < until {
        match send_to(name, args) {
            Sent::Handled => return Role::Forwarded,
            Sent::Retry => {
                std::thread::sleep(RETRY_PAUSE);
                continue;
            }
            // A launch that connects just as the instance's process ends (also after it has
            // answered `retry` to everything it read) gets no answer: the name is free a moment
            // later. An older rustypad keeps it.
            Sent::NoAnswer => {
                return match listen_once_free(name) {
                    Some(l) => Role::Primary(l),
                    None => Role::Forwarded,
                };
            }
            Sent::NoInstance => {}
        }
        if let Some(l) = listen(name) {
            return Role::Primary(l);
        }
        // Lost a race with another first start (hand over to it on the next round), or an
        // instance that is ending still holds the name for a moment.
        std::thread::sleep(RETRY_PAUSE);
    }
    log::warn!("single instance: could not reach or replace the running instance; running on its own");
    match listen(&format!("{name}-{}", std::process::id())) {
        Some(l) => Role::Primary(l),
        None => Role::Forwarded,
    }
}

/// Listens on `name` once it is free, if that is within `FREE_WITHIN`.
fn listen_once_free(name: &str) -> Option<Listener> {
    let until = Instant::now() + FREE_WITHIN;
    loop {
        if let Some(l) = listen(name) {
            return Some(l);
        }
        if Instant::now() >= until {
            return None;
        }
        std::thread::sleep(RETRY_PAUSE);
    }
}

/// A later launch's arguments, to be handled by the app; then `Done::handled` tells the launch.
/// Dropping the `Done` instead answers `retry` (the app is quitting).
pub struct Launch {
    args: Args,
    done: Done,
}

impl Launch {
    pub fn into_parts(self) -> (Args, Done) {
        (self.args, self.done)
    }
}

pub struct Done(mpsc::Sender<()>);

impl Done {
    pub fn handled(self) {
        let _ = self.0.send(());
    }
}

/// The app is about to quit: launches from now on, and those handed over but not handled yet,
/// are answered `retry`. They try again until this process has ended, and one of them then
/// becomes the running instance, after everything here has been saved.
pub fn quitting() {
    APP_QUITTING.store(true, Ordering::SeqCst);
}

/// Gives up the name, when everything is saved and only the end of the process is left: a launch then starts at once.
/// With a busy processor and the graphics driver to take down, that end can take seconds.
pub fn release() {
    quitting();
    release_on(name(), &APP_RELEASED);
}

fn release_on(name: String, released: &AtomicBool) {
    released.store(true, Ordering::SeqCst);
    // (the thread that listens looks at the flag when somebody connects; not waited for)
    std::thread::spawn(move || {
        if let Ok(ns) = name.to_ns_name::<GenericNamespaced>() {
            drop(Stream::connect(ns));
        }
    });
}

pub fn is_quitting() -> bool {
    APP_QUITTING.load(Ordering::SeqCst)
}

/// Serves later launches on a thread; each one arrives on the returned channel.
pub fn serve(listener: Listener) -> futures::channel::mpsc::UnboundedReceiver<Launch> {
    serve_with(listener, &APP_QUITTING, &APP_RELEASED)
}

fn serve_with(
    listener: Listener,
    quitting: &'static AtomicBool,
    released: &'static AtomicBool,
) -> futures::channel::mpsc::UnboundedReceiver<Launch> {
    let (tx, rx) = futures::channel::mpsc::unbounded();
    std::thread::Builder::new()
        .name("rp-instance".into())
        .spawn(move || {
            for conn in listener.incoming() {
                let Ok(conn) = conn else { continue };
                let mut reader = BufReader::new(conn);
                let mut line = String::new();
                let read = reader.read_line(&mut line);
                if line.is_empty() && released.load(Ordering::SeqCst) {
                    return;
                }
                if read.is_err() {
                    continue;
                }
                let answer = if quitting.load(Ordering::SeqCst) {
                    RETRY
                } else {
                    match serde_json::from_str::<Args>(&line) {
                        Ok(args) => {
                            let (done_tx, done_rx) = mpsc::channel();
                            if tx.unbounded_send(Launch { args, done: Done(done_tx) }).is_err() {
                                RETRY
                            } else {
                                wait_handled(&done_rx, quitting)
                            }
                        }
                        Err(e) => {
                            log::warn!("single instance: bad message: {e}");
                            OK
                        }
                    }
                };
                // the launch may have gone (an older rustypad does not wait for the answer)
                let _ = reader.get_mut().write_all(answer);
                if released.load(Ordering::SeqCst) {
                    return;
                }
            }
        })
        .expect("spawn instance thread");
    rx
}

/// The answer for a launch handed to the app: `ok` once it is handled, `retry` when the app
/// dropped it or started quitting first. Launches wait meanwhile, one after the other.
fn wait_handled(done: &mpsc::Receiver<()>, quitting: &AtomicBool) -> &'static [u8] {
    loop {
        match done.recv_timeout(Duration::from_millis(50)) {
            Ok(()) => return OK,
            Err(mpsc::RecvTimeoutError::Disconnected) => return RETRY,
            // handling and quitting happen on the app's thread one after the other, so a launch
            // handled before the app started quitting is already in the channel
            Err(mpsc::RecvTimeoutError::Timeout) if quitting.load(Ordering::SeqCst) => {
                return if done.try_recv().is_ok() { OK } else { RETRY };
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHILD_NAME: &str = "RUSTYPAD_TEST_SINGLE_INSTANCE_NAME";
    const CHILD_ID: &str = "RUSTYPAD_TEST_SINGLE_INSTANCE_ID";

    fn test_name(what: &str) -> String {
        format!("rustypad-test-{}-{what}.sock", std::process::id())
    }

    fn flag() -> &'static AtomicBool {
        Box::leak(Box::new(AtomicBool::new(false)))
    }

    fn launch(id: &str) -> Args {
        Args { cwd: Some(id.into()), ..Args::default() }
    }

    /// Reads one launch's line from `listener`, the way an older rustypad does.
    fn read_one(listener: &Listener) -> (String, BufReader<Stream>) {
        let conn = listener.incoming().next().unwrap().unwrap();
        let mut reader = BufReader::new(conn);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        (line, reader)
    }

    /// A later launch, run in a child process by `launches_before_serve_are_all_delivered`; does
    /// nothing in an ordinary test run.
    #[test]
    fn child_launch() {
        if let (Ok(name), Ok(id)) = (std::env::var(CHILD_NAME), std::env::var(CHILD_ID)) {
            assert_eq!(send_to(&name, &launch(&id)), Sent::Handled);
        }
    }

    /// Launches that connect while the first instance is still starting (before `serve`) all
    /// arrive. Separate processes, not threads: the line was lost only when the sending process
    /// had ended.
    #[test]
    fn launches_before_serve_are_all_delivered() {
        let name = test_name("early");
        let listener = listen(&name).unwrap();
        let exe = std::env::current_exe().unwrap();
        let children: Vec<_> = (0..3)
            .map(|i| {
                std::process::Command::new(&exe)
                    .args(["single_instance::tests::child_launch", "--exact", "--quiet"])
                    .env(CHILD_NAME, &name)
                    .env(CHILD_ID, i.to_string())
                    .stdout(std::process::Stdio::null())
                    .spawn()
                    .unwrap()
            })
            .collect();
        // the first instance's start-up (settings, GPUI) before it serves
        std::thread::sleep(Duration::from_millis(500));
        let rx = serve_with(listener, flag(), flag());
        let (done_tx, done_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let got: Vec<_> = futures::executor::block_on_stream(rx)
                .take(3)
                .filter_map(|l| {
                    let (args, done) = l.into_parts();
                    done.handled();
                    args.cwd
                })
                .collect();
            let _ = done_tx.send(got);
        });
        for mut c in children {
            assert!(c.wait().unwrap().success());
        }
        let mut got = done_rx.recv_timeout(Duration::from_secs(10)).expect("a launch was lost");
        got.sort();
        assert_eq!(got, ["0", "1", "2"]);
    }

    /// A quitting instance answers `retry`: to launches that come after, to one handed over and
    /// still waiting when quitting starts, and to one the app drops unhandled.
    #[test]
    fn quitting_instance_answers_retry() {
        let name = test_name("quit");
        let quitting = flag();
        let rx = serve_with(listen(&name).unwrap(), quitting, flag());
        let mut rx = futures::executor::block_on_stream(rx);
        let send = |id: &'static str| {
            let name = name.clone();
            std::thread::spawn(move || send_to(&name, &launch(id)))
        };

        let handled = send("handled");
        rx.next().unwrap().into_parts().1.handled();
        assert_eq!(handled.join().unwrap(), Sent::Handled);

        let dropped = send("dropped");
        drop(rx.next().unwrap());
        assert_eq!(dropped.join().unwrap(), Sent::Retry);

        let waiting = send("waiting");
        let pending = rx.next().unwrap();
        quitting.store(true, Ordering::SeqCst);
        assert_eq!(waiting.join().unwrap(), Sent::Retry);
        drop(pending);

        assert_eq!(send("later").join().unwrap(), Sent::Retry);
    }

    /// A launch told `retry` keeps trying and becomes the running instance once the quitting one
    /// has gone.
    #[test]
    fn launch_takes_over_from_quitting_instance() {
        let name = test_name("takeover");
        let listener = listen(&name).unwrap();
        let ending = std::thread::spawn(move || {
            for _ in 0..3 {
                let (_, mut reader) = read_one(&listener);
                reader.get_mut().write_all(RETRY).unwrap();
            }
            // the process ends: the socket goes with it
        });
        let role = claim_on(&name, &launch("x"));
        ending.join().unwrap();
        assert!(matches!(role, Role::Primary(_)));
    }

    /// The name is free as soon as the quitting instance gives it up, while its process goes on.
    #[test]
    fn released_name_is_free_before_the_process_ends() {
        let name = test_name("release");
        let (quitting, released) = (flag(), flag());
        let _rx = serve_with(listen(&name).unwrap(), quitting, released);
        quitting.store(true, Ordering::SeqCst);
        assert_eq!(send_to(&name, &launch("early")), Sent::Retry);
        release_on(name.clone(), released);
        let begin = Instant::now();
        assert!(matches!(claim_on(&name, &launch("x")), Role::Primary(_)));
        assert!(begin.elapsed() < Duration::from_secs(5));
    }

    /// An instance that ends just as a launch has connected, without answering it, is replaced
    /// by the launch.
    #[test]
    fn launch_takes_over_from_instance_that_ended_without_answer() {
        let name = test_name("ended");
        let listener = listen(&name).unwrap();
        let ending = std::thread::spawn(move || {
            let (_, reader) = read_one(&listener);
            drop(reader);
            drop(listener);
        });
        let role = claim_on(&name, &launch("x"));
        ending.join().unwrap();
        assert!(matches!(role, Role::Primary(_)));
    }

    /// An older rustypad reads the line and closes the connection without answering, and keeps
    /// running: handled, once.
    #[test]
    fn older_instance_counts_as_handled() {
        let name = test_name("old");
        let listener = listen(&name).unwrap();
        let (lines_tx, lines_rx) = mpsc::channel();
        std::thread::spawn(move || {
            loop {
                let (line, _) = read_one(&listener);
                if lines_tx.send(line).is_err() {
                    break;
                }
            }
        });
        assert!(matches!(claim_on(&name, &launch("x")), Role::Forwarded));
        let lines: Vec<_> = lines_rx.try_iter().collect();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("\"cwd\":\"x\""));
    }
}
