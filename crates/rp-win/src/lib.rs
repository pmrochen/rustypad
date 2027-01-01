//! rustypad's Windows integration. Every module has the same API on every platform; outside
//! Windows the functions are stubs that report "not available", so the app compiles and runs on
//! Linux and macOS (the planned ports) without `cfg` at each call site.

pub mod activation;
pub mod assoc;
pub mod clipboard;
pub mod desktop;
pub mod files;
pub mod hotkey;
pub mod notepad;
pub mod package;
pub mod popup;
pub mod print;
pub mod process;
pub mod quick_window;
pub mod spell;
pub mod startup;
pub mod system;
pub mod tray;
pub mod window_menu;

#[cfg(windows)]
pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
