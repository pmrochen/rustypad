//! Tabs of the last session whose files are read only when they are shown: a start with many or large files is
//! then as quick as with one. Such a tab has no document yet, so nothing can be typed into it or saved over its
//! file. It keeps the entry it has in the session, and stays when its file cannot be read: a network folder or an
//! external drive may be away for now. A tab with unsaved text is not one of them; it is read at the start.

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::component::{Icon, v_flex};
use gpui_kit::*;
use rp_core::session::TabSession;

use crate::controls::Look as _;
use crate::document::{self, Document, Loaded};
use crate::t;
use crate::theme::Palette;
use crate::workspace::{Tab, TabKind, Workspace};

/// How long the window waits for the file, so that most of them are there at once, without an empty page first.
const WAIT: Duration = Duration::from_millis(40);

pub struct Later {
    pub entry: TabSession,
    /// Line and column to go to in it.
    at: Option<(u32, u32)>,
    reading: bool,
    /// Why it could not be read.
    problem: Option<String>,
}

impl Later {
    pub fn new(entry: TabSession) -> Self {
        // (there is no unsaved text, or it would have been restored)
        Self { entry: TabSession { dirty: false, ..entry }, at: None, reading: false, problem: None }
    }

    pub fn path(&self) -> PathBuf {
        PathBuf::from(self.entry.path.as_deref().unwrap_or_default())
    }

    pub fn title(&self) -> String {
        let path = self.path();
        path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
    }

    pub fn language(&self) -> String {
        self.entry.language.clone().unwrap_or_else(|| rp_core::language::detect(Some(&self.title()), ""))
    }
}

impl Workspace {
    pub fn active_later(&self) -> Option<&Later> {
        self.tabs.get(self.active).and_then(Tab::later)
    }

    /// Where to go in a file that is open in such a tab, once it is read.
    pub fn go_to_later(&mut self, ix: usize, place: (u32, u32)) {
        if let Some(TabKind::Later(later)) = self.tabs.get_mut(ix).map(|tab| &mut tab.kind) {
            later.at = Some(place);
        }
    }

    /// Reads the file of the tab at `ix` when that has not been done. When it takes longer than a moment, the tab
    /// is empty until then.
    pub fn read_later(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(TabKind::Later(later)) = self.tabs.get_mut(ix).map(|tab| &mut tab.kind) else { return };
        if std::mem::replace(&mut later.reading, true) {
            return;
        }
        let (id, path, encoding) = (later.entry.id, later.path(), Document::encoding_to_read(&later.entry));
        let read = cx.background_spawn(async move { document::read_file(&path, encoding) });
        match cx.foreground_executor().block_with_timeout(WAIT, read) {
            Ok(file) => self.have_read(id, file, window, cx),
            Err(read) => cx
                .spawn_in(window, async move |this, cx| {
                    let file = read.await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        let shown = this.active_later().is_some_and(|later| later.entry.id == id);
                        this.have_read(id, file, window, cx);
                        // (the keyboard, the title and the find bar, as if the tab had just been chosen)
                        if shown && this.active_doc().is_some() {
                            this.activate(this.active, window, cx);
                        }
                    });
                })
                .detach(),
        }
    }

    fn have_read(&mut self, id: u64, file: Result<Loaded, String>, window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        // (the tab may be closed by now, or have another place)
        let Some(ix) = self.tabs.iter().position(|tab| tab.later().is_some_and(|later| later.entry.id == id)) else { return };
        let TabKind::Later(later) = &mut self.tabs[ix].kind else { return };
        later.reading = false;
        let file = match file {
            Ok(file) => file,
            Err(problem) => {
                log::warn!("{} of the last session: {problem}", later.path().display());
                later.problem = Some(problem);
                return;
            }
        };
        let (entry, at) = (later.entry.clone(), later.at);
        // (opened by another name meanwhile: its tab is the one that stays)
        if let Some(other) = file.real_path.as_ref().and_then(|real| self.tab_of(real, cx)) {
            self.tabs.remove(ix);
            let active = if self.active == ix { other } else { self.active };
            self.active = active - usize::from(active > ix);
            crate::app::session_dirty(cx);
            return;
        }
        let doc = self.make_doc(id, 0, window, cx);
        doc.update(cx, |doc, cx| {
            doc.restore(&entry, Some(file), None, window, cx);
            if let Some((line, column)) = at {
                doc.go_to(line, column, window, cx);
            }
        });
        self.tabs[ix].kind = TabKind::Doc(doc);
    }
}

/// The page of a tab whose file is not there: why, and a button that tries again. Empty while it is being read.
pub fn render(later: &Later, p: &Palette, cx: &mut Context<Workspace>) -> AnyElement {
    let page = v_flex().size_full().bg(p.content_bg);
    let Some(problem) = &later.problem else { return page.into_any_element() };
    let words = crate::i18n::tf("Couldn't open {name}: {error}", &[("name", &later.path().display().to_string()), ("error", problem)]);
    let ws = cx.entity().downgrade();
    let again = crate::settings_view::button("read-again", p, t!("Try again"), move |window, cx| {
        let _ = ws.update(cx, |ws, cx| ws.activate(ws.active, window, cx));
    });
    page.centred()
        .flex_col()
        .gap_4()
        .p_6()
        .child(Icon::new(crate::workspace::doc_icon(&later.language())).size(px(32.)).text_color(p.text_secondary))
        .child(
            div()
                .id("not-read")
                .role(Role::Label)
                .aria_value(words.clone())
                .max_w(px(560.))
                .text_center()
                .text_sm()
                .text_color(p.text)
                .child(words),
        )
        .child(again)
        .into_any_element()
}
