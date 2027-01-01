//! Saving a document over its file so that the file is never half written: a full disk, a lost network
//! drive or a power cut in the middle leaves the old content, not a part of the new.
//!
//! The new content goes into a file beside the old one and then takes its place. The place keeps what
//! belongs to the file and not to its content: attributes (hidden, compressed, encrypted), permissions,
//! other streams (where a download came from) and the time it was made. Windows does that itself
//! (`ReplaceFileW`); elsewhere the permissions and the group are set here.
//!
//! Some files have to be written in place: one with several names (hard links), whose other names would
//! keep the old content, one in a folder that takes no new files, and one that another program holds open
//! so that it can be written but not replaced. There the room is asked for first, so that a full disk
//! is known before anything is written over.

use std::fs::{File, OpenOptions};
use std::io::{self, Seek as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Writes `bytes` as the content of `path`, a new file or an old one, after creating its folder.
pub fn save(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let old = match OpenOptions::new().write(true).open(path) {
        Ok(old) => old,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return create(path, bytes),
        // (read-only, or held by another program: replacing it would go around that)
        Err(e) => return Err(e),
    };
    if one_name(&old) {
        // (a link is followed to the file it names: that one is replaced, not the link)
        match std::fs::canonicalize(path).and_then(|real| replace(&real, &old, bytes)) {
            Ok(()) => return Ok(()),
            Err(e) => log::info!("{}: written in place ({e})", path.display()),
        }
    }
    drop(old);
    write_in_place(path, bytes)
}

/// A file that was not there. What a failure leaves of it is taken away.
fn create(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    if written.is_err() {
        drop(file);
        let _ = std::fs::remove_file(path);
    }
    written
}

/// Puts a new file with `bytes` in the place of `path`, which `old` has open.
fn replace(path: &Path, old: &File, bytes: &[u8]) -> io::Result<()> {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let name = format!(".rustypad-{}-{}.tmp", std::process::id(), CALLS.fetch_add(1, Ordering::Relaxed));
    let new = Temporary(path.with_file_name(name));
    let mut file = OpenOptions::new().write(true).create_new(true).open(&new.0)?;
    file.write_all(bytes)?;
    take_over(old, &file)?;
    file.sync_all()?;
    drop(file);
    swap(&new.0, path)
}

/// Goes with its file, unless that has become the document.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Writes over the old content. The file is made as long as it will be before that, which fails on a full
/// disk with the old content still whole.
fn write_in_place(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new().write(true).create(true).truncate(false).open(path)?;
    let (old, new) = (file.metadata()?.len(), bytes.len() as u64);
    if new > old
        && let Err(e) = reserve(&file, new)
    {
        let _ = file.set_len(old);
        return Err(e);
    }
    file.seek(io::SeekFrom::Start(0))?;
    file.write_all(bytes)?;
    file.set_len(new)?;
    file.sync_all()
}

/// Makes the file `len` bytes long, with room for them on the disk.
fn reserve(file: &File, len: u64) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd as _;
        // (`set_len` alone would leave a hole there, and the disk could still be full later)
        let error = unsafe { libc::posix_fallocate(file.as_raw_fd(), 0, len as libc::off_t) };
        if error == libc::ENOSPC || error == libc::EDQUOT || error == libc::EFBIG {
            return Err(io::Error::from_raw_os_error(error));
        }
    }
    file.set_len(len)
}

#[cfg(windows)]
fn one_name(file: &File) -> bool {
    use std::os::windows::io::AsRawHandle as _;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }.is_ok() && info.nNumberOfLinks == 1
}

/// (`ReplaceFileW` does it.)
#[cfg(windows)]
fn take_over(_old: &File, _new: &File) -> io::Result<()> {
    Ok(())
}

#[cfg(windows)]
fn swap(new: &Path, path: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows::Win32::Storage::FileSystem::{REPLACE_FILE_FLAGS, ReplaceFileW};
    use windows::core::PCWSTR;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (new, path) = (wide(new), wide(path));
    // (no flags: when the attributes or permissions cannot be kept, it fails, and the file is written in place)
    unsafe { ReplaceFileW(PCWSTR(path.as_ptr()), PCWSTR(new.as_ptr()), None, REPLACE_FILE_FLAGS(0), None, None) }.map_err(io::Error::from)
}

#[cfg(unix)]
fn one_name(file: &File) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    file.metadata().is_ok_and(|m| m.is_file() && m.nlink() == 1)
}

/// The owner, the group and the permissions. Fails for a file that has more than these (another owner, an
/// access list, attributes of its own), which is written in place then.
#[cfg(unix)]
fn take_over(old: &File, new: &File) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt as _, fchown};
    let (was, is) = (old.metadata()?, new.metadata()?);
    if was.uid() != is.uid() {
        return Err(io::Error::other("another owner"));
    }
    if has_attributes(old) {
        return Err(io::Error::other("it has extended attributes"));
    }
    if was.gid() != is.gid() {
        fchown(new, None, Some(was.gid()))?;
    }
    new.set_permissions(was.permissions())
}

/// Extended attributes other than SELinux's label, which a new file in the same folder gets too.
#[cfg(all(unix, not(target_os = "macos")))]
fn has_attributes(file: &File) -> bool {
    use std::os::fd::AsRawFd as _;
    let mut names = [0u8; 1024];
    let len = unsafe { libc::flistxattr(file.as_raw_fd(), names.as_mut_ptr().cast(), names.len()) };
    match usize::try_from(len) {
        Ok(len) => names[..len].split(|b| *b == 0).any(|name| !name.is_empty() && name != b"security.selinux"),
        // (a file system without them, or more names than fit)
        Err(_) => io::Error::last_os_error().raw_os_error() != Some(libc::ENOTSUP),
    }
}

/// (not looked at yet: the macOS port is to come, and its files are written in place until then)
#[cfg(target_os = "macos")]
fn has_attributes(_file: &File) -> bool {
    true
}

#[cfg(unix)]
fn swap(new: &Path, path: &Path) -> io::Result<()> {
    std::fs::rename(new, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with the file `a.txt` ("old content") in it.
    fn folder() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        std::fs::write(&file, "old content").unwrap();
        (dir, file)
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn old_and_new_files_are_written_and_nothing_else_is_left() {
        let (dir, file) = folder();
        save(&file, b"new").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"new");
        let new = dir.path().join("sub").join("b.txt");
        save(&new, b"first").unwrap();
        save(&new, b"").unwrap();
        assert_eq!(std::fs::read(&new).unwrap(), b"");
        assert_eq!(names(dir.path()), ["a.txt", "sub"]);
        assert_eq!(names(new.parent().unwrap()), ["b.txt"]);
    }

    #[test]
    fn a_read_only_file_stays_as_it_is() {
        let (dir, file) = folder();
        let mut may = std::fs::metadata(&file).unwrap().permissions();
        may.set_readonly(true);
        std::fs::set_permissions(&file, may.clone()).unwrap();
        // (root may write it all the same)
        if OpenOptions::new().write(true).open(&file).is_err() {
            assert_eq!(save(&file, b"new").unwrap_err().kind(), io::ErrorKind::PermissionDenied);
            assert_eq!(std::fs::read(&file).unwrap(), b"old content");
        }
        assert_eq!(names(dir.path()), ["a.txt"]);
        #[allow(clippy::permissions_set_readonly_false)]
        may.set_readonly(false);
        std::fs::set_permissions(&file, may).unwrap();
    }

    #[test]
    fn a_second_name_of_the_file_sees_the_new_content() {
        let (dir, file) = folder();
        let other = dir.path().join("b.txt");
        std::fs::hard_link(&file, &other).unwrap();
        for text in ["longer than the old content", "short"] {
            save(&file, text.as_bytes()).unwrap();
            assert_eq!(std::fs::read(&other).unwrap(), text.as_bytes());
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_stays_a_link_and_permissions_stay() {
        use std::os::unix::fs::PermissionsExt as _;
        let (dir, file) = folder();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o751)).unwrap();
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        save(&link, b"new").unwrap();
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(std::fs::read(&file).unwrap(), b"new");
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o751);
    }

    #[cfg(windows)]
    #[test]
    fn attributes_streams_and_the_time_it_was_made_stay() {
        use std::os::windows::fs::{MetadataExt as _, OpenOptionsExt as _};
        let (_dir, file) = folder();
        let stream = PathBuf::from(format!("{}:Zone.Identifier", file.display()));
        std::fs::write(&stream, "[ZoneTransfer]").unwrap();
        let made = std::fs::metadata(&file).unwrap().creation_time();
        // (FILE_ATTRIBUTE_HIDDEN)
        let hide = std::process::Command::new("attrib").arg("+h").arg(&file).status().unwrap();
        assert!(hide.success());
        std::thread::sleep(std::time::Duration::from_millis(20));
        // (not written in place)
        let old = OpenOptions::new().write(true).open(&file).unwrap();
        replace(&file, &old, b"new").unwrap();
        drop(old);
        let now = std::fs::metadata(&file).unwrap();
        assert_eq!(now.file_attributes() & 2, 2);
        assert_eq!(now.creation_time(), made);
        assert_eq!(std::fs::read(&file).unwrap(), b"new");
        assert_eq!(std::fs::read(&stream).unwrap(), b"[ZoneTransfer]");
        // another program has it open, and lets it be read and written, but not replaced
        let _held = OpenOptions::new().read(true).share_mode(3).open(&file).unwrap();
        save(&file, b"newer").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"newer");
        // and one that does not let it be written
        drop(_held);
        let _held = OpenOptions::new().read(true).share_mode(1).open(&file).unwrap();
        assert!(save(&file, b"never").is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"newer");
    }
}
