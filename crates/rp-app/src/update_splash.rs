//! What Windows shows while an update of rustypad is applied: the installer's picture with an orange bar running
//! along its bottom. Velopack's updater has a picture for installing only; for an update it opens a plain box with a
//! progress bar, or nothing when it is told to be silent. It is told so once this window is on its way.
//!
//! The window belongs to a process of its own ([`ARG`]), as rustypad has to end for its files to be replaced. That
//! process runs from a copy of the program in the temporary folder, as the program is one of those files. It ends when
//! the updated rustypad has a window, at a click, or after two minutes.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};

/// Starts the program as the window; the path of the rustypad that is being updated comes after it.
pub const ARG: &str = "--update-splash";

/// Opens the window. `None` where there is none (elsewhere than on Windows), or when it could not be started; the
/// update then shows Velopack's box.
pub fn launch() -> Option<Child> {
    if !cfg!(windows) {
        return None;
    }
    let started = std::env::current_exe().and_then(|program| start_copy(&program));
    started.inspect_err(|error| log::warn!("no window for the update: {error}")).ok()
}

fn start_copy(program: &Path) -> std::io::Result<Child> {
    let temporary = std::env::temp_dir();
    let folder = temporary.join("rustypad-update");
    std::fs::create_dir_all(&folder)?;
    let copy = folder.join("rustypad-update.exe");
    std::fs::copy(program, &copy)?;
    // (It must not work in the folder of the installed program, as it would if none were given: Windows does not let
    // a process's working folder be renamed, which is how the updater replaces it.)
    Command::new(copy).arg(ARG).arg(program).current_dir(temporary).spawn()
}

/// The rustypad being updated, from the arguments the window's process was started with.
#[cfg_attr(not(windows), allow(dead_code))]
fn updated_program(mut args: impl Iterator<Item = OsString>) -> Option<PathBuf> {
    args.find(|arg| arg == ARG)?;
    args.next().filter(|path| !path.is_empty()).map(PathBuf::from)
}

/// The process of the window.
pub fn run() {
    #[cfg(windows)]
    match updated_program(std::env::args_os()) {
        Some(program) => window::show(program),
        None => log::warn!("{ARG} needs the path of the program that is updated"),
    }
}

#[cfg(windows)]
mod window {
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use gpui_kit::*;

    /// The size of `assets/splash.png` at 100 %.
    const SIZE: Size<Pixels> = size(px(520.), px(300.));
    const BAR_HEIGHT: Pixels = px(4.);
    /// The part of the bar's length that is orange, and how long that takes from the left edge out at the right one.
    const RUNNER: f32 = 0.3;
    const RUN: Duration = Duration::from_millis(1400);
    /// Between two looks for the updated rustypad.
    const LOOK_EVERY: Duration = Duration::from_millis(300);
    /// What its window gets to draw itself, once it is there.
    const LET_IT_DRAW: Duration = Duration::from_millis(400);
    const LONGEST: Duration = Duration::from_secs(120);

    struct Picture {
        image: Arc<Image>,
        since: Instant,
    }

    impl Render for Picture {
        fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            // How much of the update is done is not known, so the bar only shows that something goes on.
            let round = self.since.elapsed().as_secs_f32() / RUN.as_secs_f32();
            window.request_animation_frame();
            let bar = canvas(|_, _, _| {}, move |track, (), window, _| paint_bar(track, round.fract(), window));
            div()
                .id("update")
                .size_full()
                .bg(rgb(0x0b0b0d))
                .child(img(self.image.clone()).size_full())
                .child(bar.absolute().bottom_0().w_full().h(BAR_HEIGHT))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.quit())
        }
    }

    /// The bar, its orange part `way` (0 to 1) of the way through.
    fn paint_bar(track: Bounds<Pixels>, way: f32, window: &mut Window) {
        window.paint_quad(fill(track, white().opacity(0.08)));
        let length = track.size.width * RUNNER;
        let start = track.left() - length + (track.size.width + length) * way;
        let runner = Bounds::new(point(start, track.top()), size(length, track.size.height));
        // (the installer's colour: `--splashProgressColor` in release.yml)
        window.paint_quad(fill(runner.intersect(&track), rgb(0xff6a1a)));
    }

    pub fn show(program: PathBuf) {
        // the old version may still have a window that is closing
        let old = rp_win::process::with_task_windows(&program);
        gpui_kit::application().with_quit_mode(QuitMode::Explicit).run(move |cx| {
            let options = WindowOptions {
                kind: WindowKind::PopUp,
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, SIZE, cx))),
                titlebar: None,
                // it leaves the keyboard where it is, and so is never the active window, whose frames GPUI does not slow down
                focus: false,
                inactive_frame_interval: None,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                ..WindowOptions::default()
            };
            let png = include_bytes!("../assets/splash.png").to_vec();
            let opened = cx.open_window(options, |_, cx| {
                cx.new(|_| Picture { image: Arc::new(Image::from_bytes(ImageFormat::Png, png)), since: Instant::now() })
            });
            cx.spawn(async move |cx| {
                match opened.await {
                    Ok(_) => stay(program, old, cx.background_executor().clone()).await,
                    Err(error) => log::warn!("the update's window did not open: {error:#}"),
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
    }

    /// Waits for a window of a process of `program` that is not among the `old` ones. No longer than [`LONGEST`], even
    /// if a look for one should never come back.
    async fn stay(program: PathBuf, old: BTreeSet<u32>, background: BackgroundExecutor) {
        let looks = background.spawn({
            let background = background.clone();
            async move {
                while rp_win::process::with_task_windows(&program).is_subset(&old) {
                    background.timer(LOOK_EVERY).await;
                }
                background.timer(LET_IT_DRAW).await;
            }
        });
        if let futures::future::Either::Right(_) = futures::future::select(looks, background.timer(LONGEST)).await {
            log::warn!("the updated rustypad has shown no window in {} s", LONGEST.as_secs());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_windows_process_is_told_which_program_is_updated() {
        let told = |args: &[&str]| updated_program(args.iter().map(OsString::from));
        let program = r"C:\Users\Żaneta K\AppData\Local\rustypad\current\rustypad.exe";
        assert_eq!(told(&["copy.exe", ARG, program]), Some(PathBuf::from(program)));
        assert_eq!(told(&["copy.exe", ARG]), None);
        assert_eq!(told(&["copy.exe", ARG, ""]), None);
    }
}
