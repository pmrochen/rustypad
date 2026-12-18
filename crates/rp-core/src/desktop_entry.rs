//! The freedesktop.org desktop entries rustypad writes for itself on Linux, where no setup program
//! does it (Velopack ships an AppImage as it is): the applications menu entry, which also names the
//! icon a Wayland desktop shows for the app id `rustypad`, and the autostart entry for "Open
//! rustypad when you sign in". Only the text is made here; `rp_win::desktop` writes the files.

/// The file name of both entries, matching the window's app id so desktops tie the window to it.
pub const FILE_NAME: &str = "rustypad.desktop";

/// The MIME types "Open text and code files with rustypad" registers (the `MimeType` key): plain
/// text, which most text types derive from in shared-mime-info, and the common ones by name, so
/// file managers list rustypad for them however they treat the parent type.
pub const MIME_TYPES: &[&str] = &[
    "text/plain",
    "text/markdown",
    "text/x-markdown",
    "text/csv",
    "text/tab-separated-values",
    "text/x-log",
    "text/x-readme",
    "application/json",
    "application/x-yaml",
    "application/yaml",
    "application/toml",
    "application/xml",
    "text/xml",
    "text/html",
    "text/css",
    "text/javascript",
    "application/javascript",
    "application/typescript",
    "text/x-python",
    "text/x-python3",
    "text/x-rust",
    "text/x-csrc",
    "text/x-chdr",
    "text/x-c++src",
    "text/x-c++hdr",
    "text/x-csharp",
    "text/x-java",
    "text/x-go",
    "text/x-kotlin",
    "text/x-swift",
    "application/x-php",
    "application/x-ruby",
    "application/x-perl",
    "text/x-lua",
    "application/x-shellscript",
    "text/x-sql",
    "text/x-makefile",
    "text/x-cmake",
    "text/x-diff",
    "text/x-patch",
    "text/x-tex",
    "text/x-scss",
    "application/x-desktop",
];

/// What goes into the applications menu entry.
pub struct MenuEntry<'a> {
    /// The program, as it is started: the AppImage file or the binary.
    pub exec: &'a str,
    /// One line about the app (the `Comment` key) and the name of the "New window" action, in
    /// English; `translations` adds the other languages.
    pub comment: &'a str,
    pub new_window: &'a str,
    /// (locale as desktop entries write it, e.g. `pl` or `pt_BR`, comment, "New window").
    pub translations: &'a [(String, String, String)],
    /// Whether the entry lists `MIME_TYPES` (rustypad appears in "Open with").
    pub mime_types: bool,
}

/// The applications menu entry.
pub fn menu_entry(e: &MenuEntry) -> String {
    let mut s = String::from("[Desktop Entry]\nType=Application\nName=rustypad\nGenericName=Text Editor\n");
    s.push_str(&format!("Comment={}\n", escape_value(e.comment)));
    for (locale, comment, _) in e.translations {
        s.push_str(&format!("Comment[{locale}]={}\n", escape_value(comment)));
    }
    s.push_str(&format!("Exec={} %F\n", exec_arg(e.exec)));
    s.push_str(&format!("TryExec={}\n", escape_value(e.exec)));
    s.push_str("Icon=rustypad\nTerminal=false\nStartupNotify=true\nStartupWMClass=rustypad\n");
    s.push_str("Categories=Utility;TextEditor;\n");
    s.push_str("Keywords=Text;Editor;Notepad;Code;Plaintext;\n");
    if e.mime_types {
        s.push_str(&format!("MimeType={};\n", MIME_TYPES.join(";")));
    }
    s.push_str(&format!("Actions=new-window;\n\n[Desktop Action new-window]\nName={}\n", escape_value(e.new_window)));
    for (locale, _, new_window) in e.translations {
        s.push_str(&format!("Name[{locale}]={}\n", escape_value(new_window)));
    }
    s.push_str(&format!("Exec={} --new-window\n", exec_arg(e.exec)));
    s
}

/// Whether an applications menu entry rustypad wrote lists the MIME types.
pub fn lists_mime_types(entry: &str) -> bool {
    entry.lines().any(|l| l.starts_with("MimeType="))
}

/// The autostart entry: rustypad starts in the background when the user signs in. `TryExec`, as
/// in the menu entry, makes the desktop skip it once the program is gone (an AppImage deleted by
/// hand, which leaves nothing of rustypad running to remove the entry); without it, the desktop
/// tried to start the missing file at every sign-in.
pub fn autostart_entry(exec: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=rustypad\nExec={} --background\nTryExec={}\nIcon=rustypad\nTerminal=false\n\
         NoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
        exec_arg(exec),
        escape_value(exec)
    )
}

/// A string value of a desktop entry: backslashes, line breaks and tabs escaped.
fn escape_value(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace('\t', "\\t").replace('\r', "\\r")
}

/// A program path as an argument of `Exec`: quoted when it has a reserved character, with the
/// quoting rules of the Exec key, then escaped as any string value (so a backslash is doubled
/// twice), and `%` doubled since it starts a field code.
fn exec_arg(path: &str) -> String {
    let reserved = |c: char| c.is_whitespace() || "\"'\\><~|&;$*?#()`".contains(c);
    let arg = if path.chars().any(reserved) {
        let inner: String = path.chars().flat_map(|c| if matches!(c, '"' | '`' | '$' | '\\') { vec!['\\', c] } else { vec![c] }).collect();
        format!("\"{inner}\"")
    } else {
        path.to_string()
    };
    escape_value(&arg).replace('%', "%%")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exec_paths_are_quoted_when_needed() {
        assert_eq!(exec_arg("/opt/rustypad/rustypad"), "/opt/rustypad/rustypad");
        assert_eq!(exec_arg("/home/a b/rustypad.AppImage"), "\"/home/a b/rustypad.AppImage\"");
        assert_eq!(exec_arg("/home/x/100%/rp"), "/home/x/100%%/rp");
        // a quote is escaped for Exec, then its backslash for the string value
        assert_eq!(exec_arg("/tmp/a\"b"), "\"/tmp/a\\\\\"b\"");
    }

    #[test]
    fn menu_entry_lists_mime_types_on_request() {
        let mut e = MenuEntry {
            exec: "/opt/rp/rustypad",
            comment: "A text editor",
            new_window: "New window",
            translations: &[],
            mime_types: false,
        };
        let plain = menu_entry(&e);
        assert!(plain.starts_with("[Desktop Entry]\n"));
        assert!(plain.contains("Exec=/opt/rp/rustypad %F\n"));
        assert!(plain.contains("StartupWMClass=rustypad\n"));
        assert!(!lists_mime_types(&plain));
        e.mime_types = true;
        let with = menu_entry(&e);
        assert!(lists_mime_types(&with));
        assert!(with.contains("MimeType=text/plain;text/markdown;"));
    }

    #[test]
    fn translations_are_written() {
        let tr = [("pl".to_string(), "Szybki edytor".to_string(), "Nowe okno".to_string())];
        let e = MenuEntry { exec: "/x", comment: "Fast", new_window: "New window", translations: &tr, mime_types: false };
        let text = menu_entry(&e);
        assert!(text.contains("Comment[pl]=Szybki edytor\n"));
        assert!(text.contains("[Desktop Action new-window]\nName=New window\nName[pl]=Nowe okno\n"));
    }

    #[test]
    fn autostart_starts_in_the_background() {
        assert!(autostart_entry("/opt/rp/rustypad").contains("Exec=/opt/rp/rustypad --background\n"));
    }

    #[test]
    fn autostart_is_skipped_once_the_program_is_gone() {
        // TryExec holds the plain path (a string value), Exec the quoted argument
        let text = autostart_entry("/home/a b/rustypad.AppImage");
        assert!(text.contains("TryExec=/home/a b/rustypad.AppImage\n"));
        assert!(text.contains("Exec=\"/home/a b/rustypad.AppImage\" --background\n"));
    }
}
