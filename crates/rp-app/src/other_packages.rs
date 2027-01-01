//! Started from inside another app's package (Windows, `rp_win::package`), rustypad would keep its session and the
//! unsaved text in that app's private storage: an ordinary start would not show them, and they would be deleted with
//! that app. So such a start goes on outside the package (`leave`), and text that is in there from before comes back
//! in new tabs (`bring_back`). Nothing is changed or deleted in the other app's folder.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::component::notification::NotificationType;
use gpui_kit::*;
use rp_core::latest::Turn;
use rp_core::other_packages::{self, Found};
use rp_core::session::TabSession;

use crate::document::{self, Document, Loaded};
use crate::t;
use crate::workspace::{Tab, TabKind, Workspace};

// ---------------------------------------------------------------- out of the package

/// Counts the starts that were to leave a package, for the next one, which takes it out of its environment. (Set to
/// 2 for a start that is to stay in the package, in tests.)
const STARTS: &str = "RUSTYPAD_PACKAGE_STARTS";

/// The first new process is outside already (seen on Windows 11). By Microsoft's description of the policy only those
/// that it starts are sure to be, hence a second one. Then rustypad stays where it is, rather than start for ever.
const MOST_STARTS: u32 = 2;

fn goes_outside(packaged: bool, first_arg: Option<&str>, starts: u32) -> bool {
    // (Velopack waits for its hooks to end, and the installer's helpers leave nothing behind)
    let hook = first_arg.is_some_and(|arg| arg.starts_with("--velo"));
    packaged && !hook && starts < MOST_STARTS
}

/// At the very start, before anything is written: whether another process, outside the package, has taken over, and
/// this one is to end. An error when it has to stay in the package.
pub fn leave(args: &[String]) -> anyhow::Result<bool> {
    let starts = std::env::var(STARTS).ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    // SAFETY: there is no other thread yet
    let set = |value: Option<u32>| unsafe {
        match value {
            Some(n) => std::env::set_var(STARTS, n.to_string()),
            None => std::env::remove_var(STARTS),
        }
    };
    // (not passed on to the programs that rustypad starts)
    set(None);
    let packaged = rp_win::package::is_packaged();
    if !goes_outside(packaged, args.first().map(String::as_str), starts) {
        anyhow::ensure!(!packaged || starts == 0, "still in it after {starts} starts");
        return Ok(false);
    }
    // (the new process may come to the front, as this one may)
    rp_win::system::allow_foreground();
    set(Some(starts + 1));
    let started = rp_win::package::start_outside();
    set(None);
    started.map(|()| true)
}

// ---------------------------------------------------------------- text from before

/// Looks for unsaved text in the packages' folders, once in a run and in the background, and gives it tabs in the
/// front window. Called when a window is there.
pub fn bring_back(cx: &mut App) {
    static LOOKED: AtomicBool = AtomicBool::new(false);
    // (a start that could not leave its package sees that package's folder as its own)
    if rp_win::package::is_packaged() || LOOKED.swap(true, Ordering::Relaxed) {
        return;
    }
    let Some(packages) = rp_core::paths::packages_dir() else { return };
    cx.spawn(async move |cx| {
        let look = cx.background_spawn(async move {
            let known = other_packages::known();
            let found: Vec<_> = other_packages::find(&packages, &known).into_iter().map(|f| (read_file(&f.tab), f)).collect();
            (known, found)
        });
        let (known, found) = look.await;
        if found.is_empty() {
            return;
        }
        log::info!("{} unsaved texts are in other apps' packages", found.len());
        let Some(copies) = cx.update(|cx| add_tabs(&found, cx)) else {
            // (the window has closed meanwhile)
            LOOKED.store(false, Ordering::Relaxed);
            return;
        };
        // They count as brought back once this copy's own session has them, each with its text.
        if !futures::future::join_all(copies).await.into_iter().all(|written| written) {
            return;
        }
        // (without a window its tabs have been saved as it closed)
        let session = cx.update(|cx| (crate::app::window_count(cx) > 0).then(|| (crate::app::collect_session(cx), Turn::next())));
        let noted = cx.background_spawn(async move {
            if let Some((session, turn)) = session {
                session.save(turn)?;
            }
            other_packages::note(known, found.into_iter().map(|(_, found)| found))
        });
        if let Err(e) = noted.await {
            log::error!("text from other apps' packages: {e}");
        }
    })
    .detach();
}

/// The file that a text belongs to, as it is now.
fn read_file(tab: &TabSession) -> Option<Loaded> {
    document::read_file(Path::new(tab.path.as_ref()?), Document::encoding_to_read(tab)).ok()
}

/// Tabs for the texts; what is given back tells when each has its recovery copy. `None` without a window.
fn add_tabs(found: &[(Option<Loaded>, Found)], cx: &mut App) -> Option<Vec<Task<bool>>> {
    let (handle, ws) = crate::front_workspace(cx)?;
    let mut open = Open::default();
    for ws in crate::app::workspaces(cx) {
        ws.read(cx).note_open(&mut open, cx);
    }
    handle.update(cx, |_, window, cx| ws.update(cx, |ws, cx| ws.add_unsaved(found, open, window, cx))).ok()
}

/// What is open already, in all windows.
#[derive(Default)]
pub struct Open {
    files: Vec<PathBuf>,
    unsaved: Vec<String>,
}

impl Workspace {
    fn note_open(&self, open: &mut Open, cx: &App) {
        for tab in &self.tabs {
            open.files.extend(tab.path(cx));
            if let Some(doc) = tab.doc().map(|doc| doc.read(cx)) {
                open.files.extend(doc.real_path.clone());
                open.unsaved.extend(doc.dirty.then(|| doc.text(cx)));
            }
        }
    }

    fn add_unsaved(
        &mut self,
        found: &[(Option<Loaded>, Found)],
        mut open: Open,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Task<bool>> {
        let mut copies = Vec::new();
        for (file, Found { tab, text, .. }) in found {
            // (brought back before, when that could not be noted)
            if open.unsaved.contains(text) {
                continue;
            }
            let mut tab = TabSession { id: crate::app::take_id(cx), dirty: true, ..tab.clone() };
            let mut file = file.as_ref();
            // A file is not opened twice: what is in its tab stays, and this text gets one without a file.
            if let Some(path) = tab.path.take_if(|path| {
                let real = file.and_then(|file| file.real_path.as_deref());
                open.files.iter().any(|f| f == Path::new(path) || Some(f.as_path()) == real)
            }) {
                if file.is_some_and(|file| file.text == *text) {
                    continue;
                }
                tab.language = tab.language.or_else(|| Some(rp_core::language::detect(Some(&path), text)));
                file = None;
            }
            if tab.path.is_none() {
                tab.untitled = crate::app::next_untitled(cx.entity_id(), self.untitled_numbers(cx), cx);
            }
            let doc = self.make_doc(tab.id, tab.untitled, window, cx);
            doc.update(cx, |doc, cx| doc.restore(&tab, file.cloned(), Some(text.clone()), window, cx));
            // (its file has the text by now)
            if !doc.read(cx).dirty {
                continue;
            }
            open.files.extend(tab.path.map(PathBuf::from));
            copies.push(doc.update(cx, |doc, cx| doc.back_up(cx)));
            self.insert_tab_at(self.tabs.len(), Tab { kind: TabKind::Doc(doc) }, false, window, cx);
        }
        if !copies.is_empty() {
            let words = t!("Unsaved text that was kept in another app's storage is back, in new tabs.");
            crate::workspace::notice(NotificationType::Info, words, window, cx);
        }
        copies
    }
}

#[cfg(test)]
mod tests {
    use super::goes_outside;

    #[test]
    fn a_packaged_start_leaves_but_not_for_ever() {
        assert!(goes_outside(true, None, 0) && goes_outside(true, Some("notes.txt"), 1) && goes_outside(true, Some("--new-window"), 0));
        assert!(!goes_outside(true, None, 2), "the second new process is still in it");
        assert!(!goes_outside(false, None, 0), "an ordinary start");
        assert!(!goes_outside(true, Some("--veloapp-install"), 0), "the installer waits for it");
    }
}
