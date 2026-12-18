//! One running rustypad per user: the first process listens on a local socket (a named pipe on
//! Windows), later launches send it their command line and exit. That is what makes a launch
//! from Explorer or rustyfiles instant once rustypad is running (or waiting in the background).

use std::io::{BufRead, BufReader, Read, Write};

use interprocess::local_socket::traits::{ListenerExt as _, Stream as _};
use interprocess::local_socket::{GenericNamespaced, Listener, ListenerOptions, Stream, ToNsName};
use rp_core::cli::Args;

fn name() -> String {
    let user = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_else(|_| "user".into());
    // a separate settings folder (tests, side-by-side copies) is a separate instance
    let suffix = match std::env::var_os(rp_core::paths::ENV_CONFIG_DIR) {
        Some(dir) => {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            dir.to_string_lossy().to_lowercase().hash(&mut h);
            format!("-{:08x}", h.finish() as u32)
        }
        None => String::new(),
    };
    format!("rustypad-{user}{suffix}.sock")
}

pub enum Role {
    Primary(Listener),
    /// Another instance took the request.
    Forwarded,
}

fn send(args: &Args) -> bool {
    send_to(&name(), args)
}

/// Hands `args` to the instance listening on `name`, and returns once it has read them.
fn send_to(name: &str, args: &Args) -> bool {
    let Ok(ns) = name.to_ns_name::<GenericNamespaced>() else {
        return false;
    };
    let Ok(mut conn) = Stream::connect(ns) else {
        return false;
    };
    rp_win::system::allow_foreground();
    let Ok(mut line) = serde_json::to_string(args) else {
        return false;
    };
    line.push('\n');
    if conn.write_all(line.as_bytes()).is_err() {
        return false;
    }
    // Wait until the running instance has read the line and closed the connection (`serve` does
    // after each line). Leaving earlier loses the line when that instance is still starting: on
    // Windows a client can connect to the pipe before the server waits for one, the flush then
    // returns at once, and when the client has gone by the time the server looks, the server sees
    // ERROR_NO_DATA and interprocess throws that pipe away with the line in it. Several launches
    // at the same instant (Explorer starts one per file) lost all but one that way.
    let mut rest = Vec::new();
    let _ = conn.read_to_end(&mut rest);
    true
}

/// Becomes the primary instance, or hands `args` to the running one.
pub fn claim(args: &Args) -> Role {
    if send(args) {
        return Role::Forwarded;
    }
    let Ok(ns) = name().to_ns_name::<GenericNamespaced>() else {
        return Role::Forwarded;
    };
    match ListenerOptions::new().name(ns).create_sync() {
        Ok(l) => Role::Primary(l),
        Err(e) => {
            // lost a race with another first start: hand over to it
            if send(args) {
                Role::Forwarded
            } else {
                log::warn!("single instance: {e}; running on its own");
                let fallback = format!("{}-{}", name(), std::process::id());
                match fallback.to_ns_name::<GenericNamespaced>().ok().and_then(|n| ListenerOptions::new().name(n).create_sync().ok()) {
                    Some(l) => Role::Primary(l),
                    None => Role::Forwarded,
                }
            }
        }
    }
}

/// Serves later launches on a thread; each one's arguments arrive on the returned channel.
pub fn serve(listener: Listener) -> futures::channel::mpsc::UnboundedReceiver<Args> {
    let (tx, rx) = futures::channel::mpsc::unbounded();
    std::thread::Builder::new()
        .name("rp-instance".into())
        .spawn(move || {
            for conn in listener.incoming() {
                let Ok(conn) = conn else { continue };
                let mut line = String::new();
                if BufReader::new(conn).read_line(&mut line).is_ok() {
                    match serde_json::from_str::<Args>(&line) {
                        Ok(args) => {
                            if tx.unbounded_send(args).is_err() {
                                break;
                            }
                        }
                        Err(e) => log::warn!("single instance: bad message: {e}"),
                    }
                }
            }
        })
        .expect("spawn instance thread");
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHILD_NAME: &str = "RUSTYPAD_TEST_SINGLE_INSTANCE_NAME";
    const CHILD_ID: &str = "RUSTYPAD_TEST_SINGLE_INSTANCE_ID";

    /// A later launch, run in a child process by `launches_before_serve_are_all_delivered`; does
    /// nothing in an ordinary test run.
    #[test]
    fn child_launch() {
        if let (Ok(name), Ok(id)) = (std::env::var(CHILD_NAME), std::env::var(CHILD_ID)) {
            assert!(send_to(&name, &Args { cwd: Some(id), ..Args::default() }));
        }
    }

    /// Launches that connect while the first instance is still starting (before `serve`) and
    /// whose processes end before it reads (as forwarded launches do) all arrive. Separate
    /// processes, not threads: the line was lost only when the sending process had ended.
    #[test]
    fn launches_before_serve_are_all_delivered() {
        let name = format!("rustypad-test-{}.sock", std::process::id());
        let ns = name.clone().to_ns_name::<GenericNamespaced>().unwrap();
        let listener = ListenerOptions::new().name(ns).create_sync().unwrap();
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
        std::thread::sleep(std::time::Duration::from_millis(500));
        let rx = serve(listener);
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let got: Vec<_> = futures::executor::block_on_stream(rx).take(3).filter_map(|a| a.cwd).collect();
            let _ = done_tx.send(got);
        });
        for mut c in children {
            assert!(c.wait().unwrap().success());
        }
        let mut got = done_rx.recv_timeout(std::time::Duration::from_secs(10)).expect("a launch was lost");
        got.sort();
        assert_eq!(got, ["0", "1", "2"]);
    }
}
