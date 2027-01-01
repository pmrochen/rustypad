//! rustypad's platform-independent core. Nothing here knows about GPUI or Windows: the code is
//! shared by every port (Windows today, macOS and Linux later) and is covered by plain unit tests.

pub mod autosave;
pub mod calc;
pub mod cli;
pub mod desktop_entry;
pub mod encoding;
pub mod find;
pub mod formats;
pub mod html;
pub mod indent;
pub mod json;
pub mod keymap;
pub mod language;
pub mod latest;
pub mod markdown;
pub mod markers;
pub mod other_packages;
pub mod paths;
pub mod print;
pub mod recent;
pub mod session;
pub mod settings;
pub mod settings_file;
pub mod spell;
pub mod text_ops;
pub mod words;

/// The product name, as written everywhere (always lower case, like rustyfiles).
pub const APP_NAME: &str = "rustypad";
/// Where releases (and so updates) come from.
pub const REPO_URL: &str = "https://github.com/pmrochen/rustypad";

/// Where a coffee is bought for the developer (Settings › About and the README's badge).
pub const DONATE_URL: &str = "https://buymeacoffee.com/pmrochen";
