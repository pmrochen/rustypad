//! The command line. The same syntax works for a first start and for a second launch that hands
//! its files to the running instance, so rustyfiles (or any program) can use it as its editor:
//!
//! ```text
//! rustypad [--new-window] [--line N] [--column N] [--encoding LABEL] [FILE[:LINE[:COL]]]...
//! rustypad --background          start hidden in the notification area (start with Windows)
//! rustypad /A FILE  /W FILE      Notepad's ANSI / Unicode switches, accepted and ignored
//! ```
//!
//! `FILE:LINE:COL` is only split when the file itself does not exist, so `C:\x.txt` stays a path.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OpenRequest {
    pub path: String,
    pub line: Option<u32>,
    pub column: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Args {
    pub files: Vec<OpenRequest>,
    pub new_window: bool,
    /// Started by Windows at sign-in: stay in the notification area.
    pub background: bool,
    pub encoding: Option<String>,
    /// The working folder of the launch, so a second instance resolves relative paths right.
    pub cwd: Option<String>,
    /// `--settings`: open the settings page.
    pub settings: bool,
    /// The launch's XDG activation token (`XDG_ACTIVATION_TOKEN`, Wayland), handed to the running
    /// instance with the rest: a window there comes to the front only with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation_token: Option<String>,
}

/// Parses `args` (without the program name). `exists` tells whether a path is a file.
pub fn parse(args: &[String], exists: &dyn Fn(&str) -> bool) -> Args {
    let mut out = Args::default();
    let (mut line, mut column) = (None, None);
    let mut it = args.iter().peekable();
    while let Some(a) = it.next() {
        let lower = a.to_ascii_lowercase();
        match lower.as_str() {
            "--new-window" | "-n" => out.new_window = true,
            "--background" => out.background = true,
            "--settings" => out.settings = true,
            "--line" | "-l" => line = it.next().and_then(|v| v.parse().ok()),
            "--column" | "-c" => column = it.next().and_then(|v| v.parse().ok()),
            "--encoding" | "-e" => out.encoding = it.next().cloned(),
            // Notepad's switches: /A (ANSI), /W (Unicode), /P (print) take the file after them
            "/a" | "/w" | "/p" | "/pt" => {}
            _ if lower.starts_with("--line=") => line = a[7..].parse().ok(),
            _ if lower.starts_with("--column=") => column = a[9..].parse().ok(),
            _ if lower.starts_with("--encoding=") => out.encoding = Some(a[11..].to_string()),
            _ if a.starts_with("--") => log::warn!("unknown argument {a}"),
            _ => out.files.push(split_location(a, exists)),
        }
    }
    // --line / --column apply to the first file that has no position of its own
    if let Some(first) = out.files.first_mut()
        && first.line.is_none()
    {
        first.line = line;
        first.column = column;
    }
    out
}

/// `file:12:3` → (file, 12, 3) when `file:12:3` itself is not a file.
fn split_location(arg: &str, exists: &dyn Fn(&str) -> bool) -> OpenRequest {
    let arg = arg.trim_matches('"');
    if exists(arg) {
        return OpenRequest { path: arg.into(), ..Default::default() };
    }
    let mut parts: Vec<&str> = arg.rsplitn(3, ':').collect();
    parts.reverse();
    let num = |s: &str| s.parse::<u32>().ok().filter(|n| *n > 0);
    match parts.as_slice() {
        [p, l, c] if num(l).is_some() && num(c).is_some() && is_pathlike(p) => {
            OpenRequest { path: p.to_string(), line: num(l), column: num(c) }
        }
        [_, _, _] | [_, _] => {
            if let Some((p, l)) = arg.rsplit_once(':')
                && let Some(n) = num(l).filter(|_| is_pathlike(p))
            {
                return OpenRequest { path: p.to_string(), line: Some(n), column: None };
            }
            OpenRequest { path: arg.into(), ..Default::default() }
        }
        _ => OpenRequest { path: arg.into(), ..Default::default() },
    }
}

/// Not just a drive letter ("C").
fn is_pathlike(p: &str) -> bool {
    p.len() > 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn files_and_switches() {
        let a = parse(&args(&["--new-window", "a.txt", "b.rs"]), &|_| true);
        assert!(a.new_window);
        assert_eq!(a.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["a.txt", "b.rs"]);
    }

    #[test]
    fn line_and_column() {
        let a = parse(&args(&["--line", "12", "--column=3", "x.rs"]), &|_| true);
        assert_eq!(a.files[0], OpenRequest { path: "x.rs".into(), line: Some(12), column: Some(3) });
        let a = parse(&args(&["src/main.rs:40:7"]), &|_| false);
        assert_eq!(a.files[0], OpenRequest { path: "src/main.rs".into(), line: Some(40), column: Some(7) });
        let a = parse(&args(&["C:\\x\\y.txt:9"]), &|_| false);
        assert_eq!(a.files[0], OpenRequest { path: "C:\\x\\y.txt".into(), line: Some(9), column: None });
    }

    #[test]
    fn drive_paths_are_not_split() {
        let a = parse(&args(&["C:\\notes.txt"]), &|_| false);
        assert_eq!(a.files[0].path, "C:\\notes.txt");
        assert_eq!(a.files[0].line, None);
    }

    #[test]
    fn notepad_switches_are_ignored() {
        let a = parse(&args(&["/A", "f.txt"]), &|_| true);
        assert_eq!(a.files.len(), 1);
        assert_eq!(a.files[0].path, "f.txt");
    }

    #[test]
    fn activation_token_is_optional_between_versions() {
        // a launch of an older copy sends no token; a launch without one sends no field
        let old: Args =
            serde_json::from_str(r#"{"files":[],"new_window":false,"background":false,"encoding":null,"cwd":null,"settings":false}"#)
                .unwrap();
        assert_eq!(old.activation_token, None);
        assert!(!serde_json::to_string(&Args::default()).unwrap().contains("activation_token"));
        let with = Args { activation_token: Some("t".into()), ..Args::default() };
        let back: Args = serde_json::from_str(&serde_json::to_string(&with).unwrap()).unwrap();
        assert_eq!(back.activation_token.as_deref(), Some("t"));
    }
}
