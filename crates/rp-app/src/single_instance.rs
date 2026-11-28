//! One running rustypad per user: the first process listens on a local socket (a named pipe on
//! Windows), later launches send it their command line and exit. That is what makes a launch
//! from Explorer or rustyfiles instant once rustypad is running (or waiting in the background).

use std::io::{BufRead, BufReader, Write};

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
    let Ok(ns) = name().to_ns_name::<GenericNamespaced>() else {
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
    conn.write_all(line.as_bytes()).is_ok() && conn.flush().is_ok()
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
