//! Prints the applications menu entry that the Linux packages (.deb, .rpm) install as
//! /usr/share/applications/rustypad.desktop, made from the same text and translations as the entry
//! an AppImage writes for itself. The release workflow runs it:
//! `cargo run --release -p rp-app --example desktop_entry -- /usr/bin/rustypad`.

fn main() {
    let exec = std::env::args().nth(1).unwrap_or_else(|| "/usr/bin/rustypad".into());
    print!("{}", rp_app::package_menu_entry(&exec));
}
