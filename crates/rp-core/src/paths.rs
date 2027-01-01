//! Where rustypad keeps its files.
//!
//! * settings: `%APPDATA%\rustypad\settings.toml` (roams with the user profile);
//! * sessions, recovery copies of unsaved text, logs: `%LOCALAPPDATA%\rustypad`.
//!
//! `RUSTYPAD_CONFIG_DIR` puts both in one folder (tests, side-by-side copies). The portable
//! build (Velopack's portable zip: `<root>\current\rustypad.exe` beside a `<root>\.portable`
//! marker) keeps everything in `<root>\data`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, mpsc};
use std::time::{Duration, Instant};

pub const ENV_CONFIG_DIR: &str = "RUSTYPAD_CONFIG_DIR";

/// The folder a copy keeps its files in when it is a portable one, told from its program's path and `is_file`.
/// `<root>` is made by unpacking the zip; an installed copy has the same folders but no marker.
fn portable_root(program: &Path, is_file: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let [_, versions, root] = program.ancestors().take(3).collect::<Vec<_>>()[..] else { return None };
    let unpacked = versions.file_name().is_some_and(|name| name.eq_ignore_ascii_case("current")) && is_file(&root.join(".portable"));
    unpacked.then(|| root.join("data"))
}

/// This copy's `<root>\data` when it is portable. (Asked of the disk once: a copy does not change what it is.)
pub fn portable_dir() -> Option<PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND.get_or_init(|| portable_root(&std::env::current_exe().ok()?, Path::is_file)).clone()
}

pub fn is_portable() -> bool {
    portable_dir().is_some()
}

fn override_dir() -> Option<PathBuf> {
    std::env::var_os(ENV_CONFIG_DIR).filter(|d| !d.is_empty()).map(PathBuf::from)
}

/// Settings folder (roaming).
pub fn config_dir() -> Option<PathBuf> {
    override_dir().or_else(portable_dir).or_else(|| dirs::config_dir().map(|d| d.join(crate::APP_NAME)))
}

/// Machine-local folder: session, recovery copies, logs.
pub fn local_dir() -> Option<PathBuf> {
    override_dir().or_else(portable_dir).or_else(|| dirs::data_local_dir().map(|d| d.join(crate::APP_NAME)))
}

/// Which of these files do not exist any more. One that is only out of reach, as its drive or network folder is away,
/// is not among them, nor one whose drive has not answered after `wait`.
pub fn gone(files: Vec<PathBuf>, wait: Duration) -> HashSet<PathBuf> {
    let until = Instant::now() + wait;
    // (a drive that does not answer holds up only its own files)
    let mut drives: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    for file in files {
        let drive = file.ancestors().last().unwrap_or(&file).to_path_buf();
        drives.entry(drive).or_default().push(file);
    }
    let (found, heard) = mpsc::channel();
    for (drive, files) in drives {
        let found = found.clone();
        std::thread::spawn(move || {
            for file in files.into_iter().filter(|file| is_gone(file, &drive)) {
                let _ = found.send(file);
            }
        });
    }
    drop(found);
    std::iter::from_fn(|| heard.recv_timeout(until.saturating_duration_since(Instant::now())).ok()).collect()
}

fn is_gone(file: &Path, drive: &Path) -> bool {
    // (where Linux and macOS have their other drives: an empty folder there may be one that is away)
    const DRIVES: [&str; 5] = ["/media", "/run/media", "/run/user", "/mnt", "/Volumes"];
    let missing = std::fs::metadata(file).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    missing && drive.exists() && !(cfg!(unix) && DRIVES.iter().any(|drives| file.starts_with(drives)))
}

/// Linux: the folder of applications menu entries (`$XDG_DATA_HOME/applications`).
pub fn applications_dir() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("applications"))
}

/// Linux: every folder of applications menu entries, the user's first (`$XDG_DATA_DIRS` holds the
/// system's, `/usr/share` among them).
pub fn all_applications_dirs() -> Vec<PathBuf> {
    let system = std::env::var_os("XDG_DATA_DIRS").filter(|d| !d.is_empty()).unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let system: Vec<PathBuf> = std::env::split_paths(&system).filter(|d| d.is_absolute()).map(|d| d.join("applications")).collect();
    applications_dir().into_iter().chain(system).collect()
}

/// Linux: the user's icon theme fallback (`$XDG_DATA_HOME/icons/hicolor`), where desktops look
/// for an entry's icon by name.
pub fn hicolor_dir() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("icons").join("hicolor"))
}

/// Linux: the folder of entries started at sign-in (`$XDG_CONFIG_HOME/autostart`).
pub fn autostart_dir() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("autostart"))
}

/// A `file://` URI for an absolute path, every byte but the unreserved ones and `/` percent-encoded
/// (as file managers expect in `org.freedesktop.FileManager1.ShowItems`).
pub fn file_uri(path: &Path) -> String {
    #[cfg(unix)]
    let bytes = std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec();
    #[cfg(not(unix))]
    let bytes = path.to_string_lossy().replace('\\', "/").into_bytes();
    let mut uri = String::from("file://");
    for b in bytes {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            uri.push(b as char);
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    uri
}

pub fn settings_file() -> Option<PathBuf> {
    Some(config_dir()?.join("settings.toml"))
}

pub fn session_file() -> Option<PathBuf> {
    Some(local_dir()?.join("session.json"))
}

/// Recovery copies of text that is not saved (untitled tabs, unsaved changes).
pub fn backup_dir() -> Option<PathBuf> {
    Some(local_dir()?.join("backup"))
}

/// Windows: the folder with the private storage of every installed app package (`other_packages`). With a settings
/// folder of its own it is in there (for tests); a portable copy has none, as its data is not under `%LOCALAPPDATA%`.
pub fn packages_dir() -> Option<PathBuf> {
    let base = match override_dir() {
        Some(own) => own,
        None if cfg!(windows) && !is_portable() => dirs::data_local_dir()?,
        None => return None,
    };
    Some(base.join("Packages"))
}

pub fn log_file() -> Option<PathBuf> {
    Some(local_dir()?.join("rustypad.log"))
}

/// A new temporary file's name for writing `path`, in the same folder. Each call gives another one: two
/// threads writing the same file would otherwise take it from each other, and one of them fail.
/// (Which of them comes last is for `latest` to decide.)
fn temporary(path: &Path) -> PathBuf {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!(".{name}.{}-{}.tmp", std::process::id(), CALLS.fetch_add(1, Ordering::Relaxed)))
}

/// Writes a new file and waits until it is on the disk: without that, a file renamed after it can be
/// there after a power cut without its content (a session of zeros).
fn write_through(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut file = std::fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Writes `bytes` to `path` through a temporary file in the same folder, so a crash, a power cut or a
/// full disk never leaves a half-written file behind.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = temporary(path);
    match write_through(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path)) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// `path` made to fit (as `fits` says of a text) for a list of files such as File > Recent: folders
/// in its middle give way to one "…", so that the file's name and the folders nearest to it stay,
/// with the drive and the first folders as far as there is room:
/// `C:\\Users\\…\\editor\\src\\main.rs`. A name that is too long by itself is shortened in its middle too,
/// keeping its start and its end (the extension). A path that fits is returned as it is.
pub fn shorten_path(path: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(path) {
        return path.to_string();
    }
    // (in a path from the root "/", a backslash is a letter of a name)
    let separator = |c: char| c == '/' || (c == '\\' && !path.starts_with('/'));
    // the parts, each with the separator after it; those a path starts with ("/", a share's "\\\\")
    // belong to its first part
    let start = path.find(|c| !separator(c)).unwrap_or(0);
    let mut parts: Vec<&str> = Vec::new();
    let mut from = 0;
    for (at, c) in path.char_indices() {
        if at >= start && separator(c) {
            parts.push(&path[from..at + 1]);
            from = at + 1;
        }
    }
    let name = &path[from..];
    // (between the parts left out and the rest: the separator the path uses)
    let sep = parts.last().and_then(|p| p.chars().last()).map(String::from).unwrap_or_default();
    let shown = |head: usize, tail: usize, name: &str| {
        let gap = if head + tail < parts.len() { format!("…{sep}") } else { String::new() };
        format!("{}{gap}{}{name}", parts[..head].concat(), parts[parts.len() - tail..].concat())
    };
    // the drive and the name first, then a folder from the end and one from the start in turn
    let mut head = parts.len().min(1);
    if head == 1 && !fits(&shown(1, 0, name)) {
        head = 0;
    }
    if fits(&shown(head, 0, name)) {
        let mut tail = 0;
        loop {
            let before = (head, tail);
            if head + tail + 1 < parts.len() && fits(&shown(head, tail + 1, name)) {
                tail += 1;
            }
            if head + tail + 1 < parts.len() && fits(&shown(head + 1, tail, name)) {
                head += 1;
            }
            if before == (head, tail) {
                return shown(head, tail, name);
            }
        }
    }
    // the name alone is too long: as many of its letters as fit, from both ends
    let letters: Vec<char> = name.chars().collect();
    let cut = |keep: usize| {
        let first = keep / 2;
        let name: String = letters[..first].iter().chain(std::iter::once(&'…')).chain(&letters[letters.len() - (keep - first)..]).collect();
        shown(parts.len().min(1), 0, &name)
    };
    let (mut low, mut high) = (0, letters.len().saturating_sub(1));
    while low < high {
        let mid = (low + high).div_ceil(2);
        if fits(&cut(mid)) { low = mid } else { high = mid - 1 }
    }
    cut(low)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn file_uris_are_percent_encoded() {
        assert_eq!(file_uri(Path::new("/home/a/notes.txt")), "file:///home/a/notes.txt");
        assert_eq!(file_uri(Path::new("/home/a/my notes #1.md")), "file:///home/a/my%20notes%20%231.md");
        assert_eq!(file_uri(Path::new("/tmp/zażółć")), "file:///tmp/za%C5%BC%C3%B3%C5%82%C4%87");
    }

    #[test]
    fn a_file_out_of_reach_is_not_gone() {
        let dir = tempfile::tempdir().unwrap();
        let (here, deleted) = (dir.path().join("here.txt"), dir.path().join("deleted.txt"));
        std::fs::write(&here, "x").unwrap();
        let away =
            if cfg!(windows) { ('D'..='Z').map(|c| PathBuf::from(format!("{c}:\\"))).find(|d| !d.exists()) } else { Some("/mnt".into()) };
        let away = away.map(|drive| drive.join("rustypad-away").join("notes.txt"));
        let files = [here, deleted.clone()].into_iter().chain(away).collect();
        assert_eq!(gone(files, Duration::from_secs(10)), HashSet::from([deleted]));
    }

    #[test]
    fn only_the_unpacked_zip_is_portable() {
        let found = |program: &str, files: &[&str]| portable_root(Path::new(program), |f| files.iter().any(|name| f == Path::new(name)));
        let marker = "/apps/rustypad/.portable";
        assert_eq!(found("/apps/rustypad/current/rustypad.exe", &[marker]), Some(PathBuf::from("/apps/rustypad/data")));
        assert_eq!(found("/apps/rustypad/Current/rustypad.exe", &[marker]), Some(PathBuf::from("/apps/rustypad/data")));
        assert_eq!(found("/apps/rustypad/current/rustypad.exe", &[]), None, "installed");
        assert_eq!(found("/apps/rustypad/rustypad.exe", &[marker]), None, "not where the zip has it");
        assert_eq!(found("rustypad.exe", &[]), None);
    }

    #[test]
    fn atomic_writes_replace_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a").join("x.txt");
        write_atomic(&f, b"one").unwrap();
        write_atomic(&f, b"two").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(f.parent().unwrap()).unwrap().count(), 1, "no temporary file left");
    }

    #[test]
    fn overlapping_writes_have_temporary_files_of_their_own() {
        let (one, two) = (temporary(Path::new("a/x.txt")), temporary(Path::new("a/x.txt")));
        assert_ne!(one, two);
        assert!(one.parent() == Some(Path::new("a")) && two.parent() == Some(Path::new("a")), "the same folder, so the same disk");
    }

    /// `shorten_path` to at most `max` letters.
    fn short(path: &str, max: usize) -> String {
        let out = shorten_path(path, |s| s.chars().count() <= max);
        assert!(out.chars().count() <= max, "{out}");
        out
    }

    #[test]
    fn a_path_that_fits_stays() {
        assert_eq!(short(r"C:\a\b.txt", 10), r"C:\a\b.txt");
        assert_eq!(short("b.txt", 5), "b.txt");
    }

    #[test]
    fn a_long_path_is_shortened_in_its_middle() {
        let path = r"C:\Users\me\Documents\projects\editor\src\main.rs";
        assert_eq!(short(path, 41), r"C:\Users\me\…\projects\editor\src\main.rs");
        assert_eq!(short(path, 30), r"C:\Users\…\editor\src\main.rs");
        assert_eq!(short(path, 14), r"C:\…\main.rs");
        // the drive goes before letters of the name
        assert_eq!(short(path, 10), r"…\main.rs");
        assert_eq!(short("/home/me/projects/editor/src/main.rs", 26), "/home/me/…/src/main.rs");
        // a share: its server is the first part
        assert_eq!(short(r"\\server\share\folder\sub\notes.txt", 26), r"\\server\…\sub\notes.txt");
        // (on Linux a backslash may be in a name)
        assert_eq!(short(r"/home/me/projects/a\b.txt", 18), r"/home/me/…/a\b.txt");
    }

    #[test]
    fn a_long_name_keeps_its_start_and_end() {
        let path = r"C:\Users\me\A very long name of a report, the final version.docx";
        assert_eq!(short(path, 30), r"C:\…\A very long …version.docx");
        assert_eq!(short("żółta łódź i długa nazwa.txt", 11), "żółta…a.txt");
        // (nothing fits: no panic)
        assert_eq!(shorten_path(path, |_| false), r"C:\…\…");
    }
}
