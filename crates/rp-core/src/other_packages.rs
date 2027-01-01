//! Unsaved text that rustypad left in the private storage of another app's package (Windows).
//!
//! A program inside an app package (MSIX) can start rustypad inside that package. Windows then may turn what it writes
//! under `%LOCALAPPDATA%` to `%LOCALAPPDATA%\Packages\<package>\LocalCache\Local`, which an ordinary start does not
//! look at, and which is deleted with that app. rustypad now leaves the package as it starts (`rp_win::package`),
//! but texts of earlier versions can still be there, or of a start that could not leave.
//!
//! `find` only reads there. What has been brought back is noted in a list of our own (`Known`), so that it comes
//! back once, and again only when it has changed since.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::session::{Session, TabSession, file_stamp};

/// The recovery copies already brought back, with their time and size then.
pub type Known = BTreeMap<String, (i64, u64)>;

/// A text found in a package's folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// Its tab there. The id is that session's, and means nothing here.
    pub tab: TabSession,
    pub text: String,
    copy: String,
    stamp: (i64, u64),
}

/// The unsaved texts in the folders of the packages in `packages` that are not `known`.
pub fn find(packages: &Path, known: &Known) -> Vec<Found> {
    let mut folders: Vec<PathBuf> = std::fs::read_dir(packages)
        .into_iter()
        .flatten()
        .flatten()
        .map(|package| package.path().join("LocalCache").join("Local").join(crate::APP_NAME))
        .collect();
    folders.sort();
    let tabs = folders.iter().flat_map(|folder| Session::unsaved_in(folder));
    tabs.filter_map(|(tab, file)| {
        // (looked at before it is read: when it changes in between, it is found again)
        let (copy, stamp) = (file.display().to_string(), file_stamp(&file));
        if known.get(&copy) == Some(&stamp) {
            return None;
        }
        let bytes = std::fs::read(&file).inspect_err(|e| log::error!("reading {copy}: {e}")).ok()?;
        Some(Found { tab, text: String::from_utf8_lossy(&bytes).into_owned(), copy, stamp })
    })
    .collect()
}

fn list() -> Option<PathBuf> {
    Some(crate::paths::local_dir()?.join("other-packages.json"))
}

pub fn known() -> Known {
    let Some(bytes) = list().and_then(|file| std::fs::read(file).ok()) else { return Known::new() };
    // (a list that cannot be read: the texts come back once more, rather than never)
    serde_json::from_slice(&bytes).inspect_err(|e| log::warn!("the texts brought back before: {e}")).unwrap_or_default()
}

/// Notes `found` as brought back. To be called once it is safe in this copy's own recovery store.
pub fn note(mut known: Known, found: impl IntoIterator<Item = Found>) -> std::io::Result<()> {
    known.extend(found.into_iter().map(|f| (f.copy, f.stamp)));
    let Some(file) = list() else { return Ok(()) };
    crate::paths::write_atomic(&file, &serde_json::to_vec_pretty(&known).map_err(std::io::Error::other)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::latest::Turn;
    use crate::session::{Backups, WindowSession};

    /// What is in a folder, with the contents.
    fn contents(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        let entries = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
        entries.flat_map(|p| if p.is_dir() { contents(&p) } else { [(p.clone(), std::fs::read(&p).unwrap())].into() }).collect()
    }

    #[test]
    fn unsaved_text_in_packages_is_found_once_and_left_there() {
        let dir = tempfile::tempdir().unwrap();
        let profile = |package: &str| dir.path().join(package).join("LocalCache").join("Local").join(crate::APP_NAME);
        std::fs::create_dir_all(dir.path().join("Other_1").join("LocalCache")).unwrap();

        // one with a session: an untitled tab, an edited file, a file without changes, one whose copy is elsewhere
        let (a, b) = (profile("A_1"), profile("B_1"));
        let store = Backups::new(a.join("backup"));
        store.write(1, "untitled", Turn::next()).unwrap();
        store.write(2, "edited", Turn::next()).unwrap();
        let tab = |id, path: Option<&str>, dirty| TabSession { id, path: path.map(Into::into), dirty, ..Default::default() };
        let tabs =
            vec![tab(1, None, true), tab(2, Some("a.txt"), true), tab(3, Some("b.txt"), false), tab(4, None, true), TabSession::home()];
        let session = Session { windows: vec![WindowSession { tabs, active: 0 }], next_id: 5 };
        session.save_to(&a.join("session.json"), &a.join("backup"), Turn::next()).unwrap();
        // one with a damaged session
        Backups::new(b.join("backup")).write(1, "lost", Turn::next()).unwrap();
        std::fs::write(b.join("session.json"), "{").unwrap();

        let before = contents(dir.path());
        let found = find(dir.path(), &Known::new());
        let seen: Vec<_> = found.iter().map(|f| (f.tab.path.as_deref(), f.text.as_str())).collect();
        assert_eq!(seen, [(None, "untitled"), (Some("a.txt"), "edited"), (None, "lost")]);
        assert_eq!(contents(dir.path()), before, "nothing is changed there");

        let known: Known = found.into_iter().map(|f| (f.copy, f.stamp)).collect();
        assert_eq!(find(dir.path(), &known), []);
        // typed there since
        store.write(1, "untitled, longer", Turn::next()).unwrap();
        let texts: Vec<String> = find(dir.path(), &known).into_iter().map(|f| f.text).collect();
        assert_eq!(texts, ["untitled, longer"]);
        assert_eq!(find(&dir.path().join("none"), &known), []);
    }
}
