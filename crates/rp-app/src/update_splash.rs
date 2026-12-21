//! The window shown while an update is applied on Windows: the installer's splash picture (the
//! one Setup.exe shows, `assets/splash.png`) with a running orange bar, as rustyfiles does it,
//! instead of Velopack's plain "Installing update" box. Velopack's updater shows a splash picture
//! only when it installs; applying an update (`Update.exe apply`) always opens a task dialog with
//! a progress bar unless it is told to be silent.
//!
//! `installer::restart_to_update`, and `installer::startup` for an update downloaded earlier,
//! copy this exe to a temporary folder (the installed one is being replaced) and start the copy
//! with [`ARG`]; the update is then applied silently. The window closes when the updated rustypad
//! has a window on the taskbar, after two minutes at most, or at a click.

use std::path::PathBuf;

pub const ARG: &str = "--update-splash";

/// Starts a copy of this exe showing the window. `None` when it could not be started (or outside
/// Windows, where Velopack shows no box): the update is then applied with Velopack's own box.
pub fn launch() -> Option<std::process::Child> {
    if !cfg!(windows) {
        return None;
    }
    let me = std::env::current_exe().ok()?;
    let dir = std::env::temp_dir().join("rustypad-update");
    std::fs::create_dir_all(&dir).ok()?;
    let copy = dir.join("rustypad-update.exe");
    if let Err(e) = std::fs::copy(&me, &copy) {
        log::warn!("update splash: copying {} failed: {e}", me.display());
        return None;
    }
    // Its working directory is the temporary folder, not the installed one: Velopack renames the
    // installed folder, which Windows refuses while a process has it as its working directory
    // (rustyfiles' updates gave up after ten tries for that reason).
    std::process::Command::new(&copy)
        .arg(ARG)
        // (whose new window ends the splash: this exe's place, which is not the installed one for a portable copy)
        .arg(format!("--exe={}", me.display()))
        .current_dir(std::env::temp_dir())
        .spawn()
        .inspect_err(|e| log::warn!("update splash: {e}"))
        .ok()
}

/// The `--exe=<path>` among the arguments.
#[cfg_attr(not(windows), allow(dead_code))]
fn exe_from_args(args: impl IntoIterator<Item = String>) -> Option<PathBuf> {
    args.into_iter().find_map(|a| a.strip_prefix("--exe=").map(PathBuf::from)).filter(|p| !p.as_os_str().is_empty())
}

/// Shows the window until the updated rustypad has one of its own (a process started with [`ARG`]).
#[cfg(windows)]
pub fn run() {
    use std::sync::Arc;
    use std::time::Duration;

    use gpui_kit::*;

    const PICTURE: &[u8] = include_bytes!("../assets/splash.png");
    const W: f32 = 520.;
    const H: f32 = 300.;
    /// The bar's colour, as Setup.exe's (`--splashProgressColor` in release.yml).
    const ORANGE: u32 = 0xff6a1a;
    const GIVE_UP: Duration = Duration::from_secs(120);

    struct Splash {
        picture: Arc<Image>,
    }

    impl Render for Splash {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .relative()
                .bg(rgb(0x0b0b0d))
                // (should the new window never be seen, a click puts this one away)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.quit())
                .child(img(self.picture.clone()).size_full())
                // how far the update is is not known: a stretch of orange runs along the bottom
                .child(div().absolute().left_0().right_0().bottom_0().h(px(4.)).bg(hsla(0., 0., 1., 0.08)).child(
                    div().absolute().top_0().bottom_0().w(px(W * 0.3)).bg(rgb(ORANGE)).with_animation(
                        "run",
                        Animation::new(Duration::from_millis(1400)).repeat(),
                        |d, t| d.left(px(-W * 0.3 + t * W * 1.3)),
                    ),
                ))
        }
    }

    let Some(exe) = exe_from_args(std::env::args()) else {
        log::warn!("update splash: started without --exe");
        return;
    };
    let windows_of_app = move || rp_win::process::with_task_windows(&exe);
    // (a window of the old version that is still closing is not the new one)
    let before = windows_of_app();
    gpui_kit::application().with_quit_mode(QuitMode::Explicit).run(move |cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(W), px(H)), cx))),
            titlebar: None,
            focus: false,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            // the bar runs smoothly though the window never becomes active
            inactive_frame_interval: None,
            ..Default::default()
        };
        let picture = Arc::new(Image::from_bytes(ImageFormat::Png, PICTURE.to_vec()));
        let opening = cx.open_window(options, move |_, cx| cx.new(|_| Splash { picture }));
        cx.spawn(async move |cx| {
            if let Err(e) = opening.await {
                log::warn!("update splash: {e:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        // the two minutes on a timer of their own, whatever the checks do
        cx.spawn(async move |cx| {
            cx.background_executor().timer(GIVE_UP).await;
            log::warn!("update splash: no window of the updated app after {} s; closing", GIVE_UP.as_secs());
            cx.update(|cx| cx.quit());
        })
        .detach();
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(300)).await;
                let before = before.clone();
                let windows_of_app = windows_of_app.clone();
                let done =
                    cx.background_executor().spawn(async move { windows_of_app().into_iter().any(|pid| !before.contains(&pid)) }).await;
                if done {
                    // a moment for the new window to draw before this one goes
                    cx.background_executor().timer(Duration::from_millis(400)).await;
                    cx.update(|cx| cx.quit());
                    break;
                }
            }
        })
        .detach();
    });
}

/// Nothing to show outside Windows (`launch` starts no splash there).
#[cfg(not(windows))]
pub fn run() {}

#[cfg(test)]
mod tests {
    #[test]
    fn the_splash_waits_for_the_exe_it_was_started_for() {
        let args = ["x.exe", "--update-splash", r"--exe=C:\Users\x\AppData\Local\rustypad\current\rustypad.exe"].map(String::from);
        assert_eq!(super::exe_from_args(args), Some(std::path::PathBuf::from(r"C:\Users\x\AppData\Local\rustypad\current\rustypad.exe")));
        assert_eq!(super::exe_from_args(["x.exe", "--update-splash"].map(String::from)), None);
    }
}
