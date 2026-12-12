//! Where rustypad keeps its files.
//!
//! * settings: `%APPDATA%\rustypad\settings.toml` (roams with the user profile);
//! * sessions, recovery copies of unsaved text, logs: `%LOCALAPPDATA%\rustypad`.
//!
//! `RUSTYPAD_CONFIG_DIR` puts both in one folder (tests, side-by-side copies). The portable
//! build (Velopack's portable zip: `<root>\current\rustypad.exe` beside a `<root>\.portable`
//! marker) keeps everything in `<root>\data`, as rustyfiles' portable copy does.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const ENV_CONFIG_DIR: &str = "RUSTYPAD_CONFIG_DIR";

/// The data folder of a portable copy whose exe is `exe`, if it is one.
pub fn portable_dir_for(exe: &Path, is_file: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    let current = exe.parent()?;
    if !current.file_name()?.to_string_lossy().eq_ignore_ascii_case("current") {
        return None;
    }
    let root = current.parent()?;
    is_file(&root.join(".portable")).then(|| root.join("data"))
}

pub fn portable_dir() -> Option<PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let exe = std::env::current_exe().ok()?;
        portable_dir_for(&exe, &|p| p.is_file())
    })
    .clone()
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

/// Linux: the folder of applications menu entries (`$XDG_DATA_HOME/applications`).
pub fn applications_dir() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("applications"))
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

pub fn log_file() -> Option<PathBuf> {
    Some(local_dir()?.join("rustypad.log"))
}

/// Writes `bytes` to `path` through a temporary file in the same folder, so a crash or a full
/// disk never leaves a half-written file behind.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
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
    fn a_portable_copy_is_current_beside_a_marker() {
        let root = Path::new("/apps/rustypad");
        let exe = root.join("current").join("rustypad.exe");
        let marker = root.join(".portable");
        assert_eq!(portable_dir_for(&exe, &|p| p == marker), Some(root.join("data")));
        assert_eq!(portable_dir_for(&exe, &|_| false), None, "no marker");
        assert_eq!(portable_dir_for(&root.join("rustypad.exe"), &|_| true), None, "not in current");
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
}
