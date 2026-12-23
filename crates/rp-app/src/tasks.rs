//! Work that goes on in the background while the user types: a small ring in the status bar shows how
//! far it is, and its tooltip what it is ("Exporting notes.pdf", "Page 312 of 1139 · 27%"). Nothing
//! here knows about PDFs: anything that takes a while can use it.
//!
//! ```ignore
//! let progress = tasks::begin(title, first_stage, |n, count| "File n of count", cx);
//! cx.background_spawn(async move {
//!     for (i, f) in files.iter().enumerate() {
//!         if progress.cancelled() {
//!             return;
//!         }
//!         progress.done(i, files.len());
//!         …
//!     }
//! })
//! ```
//!
//! A task runs for as long as someone holds its `Progress`, so an error or an early return ends it
//! too. The ring comes only after a moment (`DELAY`): quick work shows nothing. The worker only sets
//! numbers; the windows are drawn again when what they show has changed, a few times a second.
//!
//! A click on the ring opens a menu to cancel the work (`menu_items`; also the command "Cancel background
//! work"). That only sets a flag: the worker looks at `Progress::cancelled` between its steps, stops,
//! puts things as they were and says itself what came of it. Until it has, the ring says "Cancelling…".
//!
//! The app does not end under a task: with the last window closed it stays until the work is done
//! (`app::last_window_closed`), then goes (`when_idle`).

use std::f32::consts::TAU;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use gpui_kit::assets::IconName as L;
use gpui_kit::component::plot::shape::{Arc as Ring, ArcData};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::ctx_menu::Item;
use crate::t;
use crate::theme::Palette;

/// How long a task runs before the ring shows.
const DELAY: Duration = Duration::from_millis(400);
/// How often the tasks are looked at.
const TICK: Duration = Duration::from_millis(100);
/// The ring's size and the thickness of its line.
const SIZE: f32 = 16.;
const LINE: f32 = 2.5;

/// "Page 3 of 10" for (3, 10), in the UI's language.
type Counted = fn(usize, usize) -> String;

/// A running task, given to whoever does the work (on any thread).
#[derive(Clone)]
pub struct Progress(Arc<State>);

struct State {
    title: String,
    /// What is going on while there is nothing to count.
    stage: Mutex<String>,
    counted: Counted,
    done: AtomicUsize,
    /// 0: not known (yet).
    total: AtomicUsize,
    started: Instant,
    cancelled: AtomicBool,
}

impl Progress {
    fn new(title: String, stage: String, counted: Counted) -> Self {
        Self(Arc::new(State {
            title,
            stage: Mutex::new(stage),
            counted,
            done: AtomicUsize::new(0),
            total: AtomicUsize::new(0),
            started: Instant::now(),
            cancelled: AtomicBool::new(false),
        }))
    }

    /// `done` of `total` steps are finished: the ring is as full as that.
    pub fn done(&self, done: usize, total: usize) {
        self.0.done.store(done, Ordering::Relaxed);
        self.0.total.store(total, Ordering::Relaxed);
    }

    /// Something that cannot be counted begins: the ring turns.
    pub fn stage(&self, words: impl Into<String>) {
        if let Ok(mut stage) = self.0.stage.lock() {
            *stage = words.into();
        }
        self.0.total.store(0, Ordering::Relaxed);
    }

    /// Whether the user wants no more of it: the worker should stop soon.
    pub fn cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Relaxed)
    }

    /// `work`'s result, or `None` as soon as the task is cancelled: for work that cannot look itself
    /// and that may be dropped.
    pub async fn unless_cancelled<T>(&self, work: impl Future<Output = T>, cx: &AsyncApp) -> Option<T> {
        use futures::future::{Either, select};
        let mut work = Box::pin(work);
        while !self.cancelled() {
            match select(work, cx.background_executor().timer(TICK)).await {
                Either::Left((result, _)) => return Some(result),
                Either::Right((_, unfinished)) => work = unfinished,
            }
        }
        None
    }
}

/// A task as the windows show it.
#[derive(Clone, PartialEq, Debug)]
struct Shown {
    title: String,
    detail: String,
    /// From 0 to 1; `None` while it cannot be told.
    fraction: Option<f32>,
}

impl State {
    fn shown(&self) -> Shown {
        let total = self.total.load(Ordering::Relaxed);
        let done = self.done.load(Ordering::Relaxed).min(total);
        let (detail, fraction) = if self.cancelled.load(Ordering::Relaxed) {
            (t!("Cancelling…").to_string(), None)
        } else if total == 0 {
            (self.stage.lock().map(|s| s.clone()).unwrap_or_default(), None)
        } else {
            // (the step it is at, not the last finished one; whole percents, 100 only at the end)
            let step = (self.counted)((done + 1).min(total), total);
            (format!("{step} · {}%", done * 100 / total), Some(done as f32 / total as f32))
        };
        Shown { title: self.title.clone(), detail, fraction }
    }
}

/// How full the ring is with these tasks: the mean of those that can tell. `None`: it turns.
fn fraction(tasks: &[Shown]) -> Option<f32> {
    let known: Vec<f32> = tasks.iter().filter_map(|t| t.fraction).collect();
    (!known.is_empty()).then(|| known.iter().sum::<f32>() / known.len() as f32)
}

type Then = Box<dyn FnOnce(&mut App)>;

#[derive(Default)]
struct Tasks {
    running: Vec<Weak<State>>,
    /// The running tasks past `DELAY`, as last drawn.
    shown: Vec<Shown>,
    /// What waits for the last task to end.
    then: Vec<Then>,
    watched: bool,
}
impl Global for Tasks {}

/// A task begins. `title` says what it is, with the file's name; `stage` what comes before its steps
/// can be counted; `counted` words a step.
pub fn begin(title: impl Into<String>, stage: impl Into<String>, counted: Counted, cx: &mut App) -> Progress {
    let progress = Progress::new(title.into(), stage.into(), counted);
    let tasks = cx.default_global::<Tasks>();
    tasks.running.push(Arc::downgrade(&progress.0));
    if !std::mem::replace(&mut tasks.watched, true) {
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if !cx.update(look) {
                    break;
                }
            }
        })
        .detach();
    }
    progress
}

/// Draws the windows again if what they show has changed. False once no task runs.
fn look(cx: &mut App) -> bool {
    let tasks = cx.default_global::<Tasks>();
    let running: Vec<Arc<State>> = tasks.running.iter().filter_map(Weak::upgrade).collect();
    tasks.running.retain(|t| t.strong_count() > 0);
    let shown: Vec<Shown> = running.iter().filter(|t| t.started.elapsed() >= DELAY).map(|t| t.shown()).collect();
    let changed = tasks.shown != shown;
    tasks.shown = shown;
    let more = !running.is_empty();
    let then = if more { Vec::new() } else { std::mem::take(&mut tasks.then) };
    tasks.watched = more;
    if changed {
        cx.refresh_windows();
    }
    for f in then {
        f(cx);
    }
    more
}

/// Whether anything runs.
pub fn running(cx: &App) -> bool {
    cx.try_global::<Tasks>().is_some_and(|t| t.running.iter().any(|t| t.strong_count() > 0))
}

/// Cancels every running task.
pub fn cancel_all(cx: &mut App) {
    let running = cx.default_global::<Tasks>().running.clone();
    for task in running.iter().filter_map(Weak::upgrade) {
        task.cancelled.store(true, Ordering::Relaxed);
    }
}

/// The ring's menu: each task's title with Cancel under it, grayed out once it is being cancelled.
pub fn menu_items(cx: &App) -> Vec<Item> {
    let mut items = Vec::new();
    let running = cx.try_global::<Tasks>().map(|t| t.running.clone()).unwrap_or_default();
    for (task, state) in running.into_iter().filter_map(|t| t.upgrade().map(|s| (t, s))) {
        if !items.is_empty() {
            items.push(Item::Separator);
        }
        items.push(Item::Label(state.title.clone().into()));
        items.push(Item::Action {
            label: t!("Cancel").into(),
            icon: Some(L::X),
            checked: false,
            enabled: !state.cancelled.load(Ordering::Relaxed),
            hint: None,
            note: None,
            // (the task may have ended while the menu was open)
            run: Rc::new(move |_, _| {
                if let Some(task) = task.upgrade() {
                    task.cancelled.store(true, Ordering::Relaxed);
                }
            }),
        });
    }
    items
}

/// Calls `f` once the last running task has ended.
pub fn when_idle(cx: &mut App, f: impl FnOnce(&mut App) + 'static) {
    if cx.try_global::<Tasks>().is_some_and(|t| t.watched) {
        cx.default_global::<Tasks>().then.push(Box::new(f));
    } else {
        cx.defer(f);
    }
}

/// The status bar's ring, while a task runs. For screen readers it is a progress bar named by the
/// tasks, with the details as its description, and it can be pressed.
pub fn ring(p: &Palette, tooltip: bool, cx: &App) -> Option<Stateful<Div>> {
    let tasks = cx.try_global::<Tasks>().map(|t| &t.shown).filter(|t| !t.is_empty())?;
    let known = fraction(tasks);
    let words = |f: fn(&Shown) -> &str| tasks.iter().map(f).collect::<Vec<_>>().join(", ");
    let (track, line) = (p.text.opacity(0.16), p.accent);
    let (muted, hover) = (p.text_secondary, p.hover);
    let el = div()
        .id("st-tasks")
        .role(Role::ProgressIndicator)
        .aria_label(words(|t| &t.title))
        .aria_description(words(|t| &t.detail))
        .aria_min_numeric_value(0.)
        .aria_max_numeric_value(100.)
        .when_some(known, |d, f| d.aria_numeric_value((f * 100.).floor() as f64))
        .flex()
        .items_center()
        .h(px(20.))
        .px_2()
        .rounded(px(4.))
        .hover(|d| d.bg(hover))
        .when(tooltip, |d| {
            d.tooltip(move |window, cx| {
                // (read when it is drawn: it goes on counting while it is open)
                Tooltip::element(move |_, cx| {
                    let tasks = cx.try_global::<Tasks>().map(|t| t.shown.clone()).unwrap_or_default();
                    v_flex().gap_1().py_0p5().children(
                        tasks.into_iter().map(|t| v_flex().child(t.title).child(div().text_xs().text_color(muted).child(t.detail))),
                    )
                })
                .build(window, cx)
            })
        });
    let circle = div().size(px(SIZE)).flex_shrink_0();
    Some(match known {
        Some(f) => el.child(circle.child(arcs(0., f, track, line))),
        // (without animations it stands still: a quarter, which no count leaves there for long)
        None if !crate::theme::animate(cx) => el.child(circle.child(arcs(0., 0.25, track, line))),
        None => el.child(circle.with_animation("st-tasks-turn", Animation::new(Duration::from_millis(1200)).repeat(), move |d, t| {
            d.child(arcs(t, t + 0.25, track, line))
        })),
    })
}

/// The whole circle in `track` with the part from `from` to `to` (turns, from the top) in `line`.
fn arcs(from: f32, to: f32, track: Hsla, line: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let outer = f32::from(bounds.size.width) / 2.;
            let ring = Ring::new().inner_radius(outer - LINE).outer_radius(outer);
            ring.paint(&ArcData::new(&(), 0, 1., 0., TAU), track, &bounds, window);
            if to > from {
                ring.paint(&ArcData::new(&(), 1, 1., from * TAU, to * TAU), line, &bounds, window);
            }
        },
    )
    .size_full()
}

/// The stage after the last step, until the task ends (writing the file, for one).
pub fn finishing() -> &'static str {
    t!("Finishing…")
}

#[cfg(test)]
mod tests {
    // (not everything: GPUI has a `test` of its own)
    use super::{Progress, fraction};

    fn task() -> Progress {
        Progress::new("Exporting a.pdf".into(), "Preparing".into(), |n, count| format!("Page {n} of {count}"))
    }

    #[test]
    fn a_task_says_its_stage_then_counts() {
        let p = task();
        let s = p.0.shown();
        assert_eq!((s.title.as_str(), s.detail.as_str(), s.fraction), ("Exporting a.pdf", "Preparing", None));
        p.done(0, 8);
        assert_eq!((p.0.shown().detail.as_str(), p.0.shown().fraction), ("Page 1 of 8 · 0%", Some(0.)));
        p.done(6, 8);
        assert_eq!((p.0.shown().detail.as_str(), p.0.shown().fraction), ("Page 7 of 8 · 75%", Some(0.75)));
        // (never past the end)
        p.done(9, 8);
        assert_eq!((p.0.shown().detail.as_str(), p.0.shown().fraction), ("Page 8 of 8 · 100%", Some(1.)));
        p.stage("Finishing");
        assert_eq!((p.0.shown().detail.as_str(), p.0.shown().fraction), ("Finishing", None));
    }

    #[test]
    fn a_cancelled_task_says_so_until_it_ends() {
        let p = task();
        p.done(6, 8);
        assert!(!p.cancelled());
        p.0.cancelled.store(true, super::Ordering::Relaxed);
        assert!(p.cancelled());
        p.done(7, 8);
        assert_eq!((p.0.shown().detail.as_str(), p.0.shown().fraction), ("Cancelling…", None));
    }

    #[test]
    fn several_tasks_share_the_ring() {
        let (a, b) = (task(), task());
        assert_eq!(fraction(&[a.0.shown(), b.0.shown()]), None);
        a.done(1, 4);
        // (one that cannot tell is left out)
        assert_eq!(fraction(&[a.0.shown(), b.0.shown()]), Some(0.25));
        b.done(3, 4);
        assert_eq!(fraction(&[a.0.shown(), b.0.shown()]), Some(0.5));
    }
}
