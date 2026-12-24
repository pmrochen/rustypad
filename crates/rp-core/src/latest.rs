//! Files the app writes from several threads (the session, the recovery copies, the settings): the
//! latest content wins.
//!
//! They are written in the background while one works, and at once when a window closes or the app
//! quits, so two writes of one file can overlap, and one that was asked for earlier can come last.
//! It would put an old session in the place of the new one, and delete the recovery copies of text
//! typed since. So whoever collects the content takes a `Turn` with it, a file is written by one
//! thread at a time, and a write whose turn is older than what the file already holds does nothing.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

/// When a content was collected, among all the others of this run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Turn(u64);

impl Turn {
    /// To be taken in the same step as the content is read from the app's state, not when the
    /// writing starts.
    pub fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

/// Runs `write` (which writes or deletes `path`) while no other thread does, unless the file already
/// has the content of a later turn. A write that fails leaves the file open to earlier turns too.
pub fn in_turn(path: &Path, turn: Turn, write: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<()> {
    /// The turn of each file's content. A lock for each file, so that a large recovery copy being
    /// written does not hold back the others.
    static FILES: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<u64>>>>> = LazyLock::new(Default::default);
    let file = FILES.lock().unwrap_or_else(PoisonError::into_inner).entry(path.to_path_buf()).or_default().clone();
    let mut done = file.lock().unwrap_or_else(PoisonError::into_inner);
    if *done > turn.0 {
        return Ok(());
    }
    write()?;
    *done = turn.0;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_earlier_content_never_replaces_a_later_one() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("x.txt");
        let write = |turn, text: &str| in_turn(&file, turn, || std::fs::write(&file, text));
        let (first, second, third) = (Turn::next(), Turn::next(), Turn::next());
        write(second, "second").unwrap();
        write(first, "first").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "second");
        write(third, "third").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "third");
    }

    #[test]
    fn after_a_failed_write_an_earlier_content_is_better_than_none() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("x.txt");
        let (first, second) = (Turn::next(), Turn::next());
        assert!(in_turn(&file, second, || Err(std::io::Error::other("disk full"))).is_err());
        in_turn(&file, first, || std::fs::write(&file, "first")).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "first");
    }
}
