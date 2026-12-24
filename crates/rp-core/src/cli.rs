//! The command line. The same syntax works for a first start and for a second launch that hands
//! its files to the running instance, so rustyfiles (or any program) can use it as its editor:
//!
//! ```text
//! rustypad [--new-window] [--line N] [--column N] [--encoding LABEL] [FILE[:LINE[:COL]]]...
//! rustypad --background          start hidden in the notification area (start with Windows)
//! rustypad /A FILE  /W FILE      Notepad's ANSI / Unicode switches, accepted and ignored
//! rustypad --export pdf|html [--output PATH] [--force] [--encoding LABEL] FILE...
//! ```
//!
//! `--export` is another program in one: it writes the files and ends, without a window and without
//! the running instance ([`parse_export`]). A script must hear of a mistyped option, so there an
//! unknown one is an error; elsewhere it is only logged.
//!
//! `FILE:LINE:COL` is only split when the file itself does not exist, so `C:\x.txt` stays a path.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::encoding::TextEncoding;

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

/// What `--export` writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Pdf,
    Html,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Html => "html",
        }
    }
}

/// `--export` with its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
    pub format: ExportFormat,
    pub files: Vec<String>,
    /// The file to write, or the folder for the files; without it each goes beside its document.
    pub output: Option<String>,
    /// Replaces files that are there. Without it they stay: the names are often not typed, and
    /// `index.js` must not take the place of the `index.html` beside it unasked.
    pub force: bool,
    pub encoding: Option<TextEncoding>,
}

pub const EXPORT_USAGE: &str = "usage: rustypad --export pdf|html [--output FILE|FOLDER] [--force] [--encoding LABEL] FILE...";

/// The export `args` (without the program name) ask for: `None` when there is no `--export` in them,
/// an error (in English, as the options are) when it cannot be understood. Everything after `--` is a
/// file.
pub fn parse_export(args: &[String]) -> Option<Result<Export, String>> {
    let options = args.iter().take_while(|a| *a != "--");
    options.map(|a| a.to_ascii_lowercase()).any(|a| a == "--export" || a.starts_with("--export=")).then(|| read_export(args))
}

fn read_export(args: &[String]) -> Result<Export, String> {
    let (mut format, mut files, mut output, mut force, mut encoding) = (None, Vec::new(), None, false, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--" {
            files.extend(it.by_ref().cloned());
            break;
        }
        if !a.starts_with('-') || a == "-" {
            files.push(a.trim_matches('"').to_string());
            continue;
        }
        if a.eq_ignore_ascii_case("--force") || a == "-f" {
            force = true;
            continue;
        }
        let (name, value) = match a.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value.to_string())),
            _ => (a.as_str(), None),
        };
        let name = name.to_ascii_lowercase();
        if !matches!(name.as_str(), "--export" | "--output" | "-o" | "--encoding" | "-e") {
            return Err(format!("unknown option {a}"));
        }
        let value = value.or_else(|| it.next().cloned()).filter(|v| !v.is_empty()).ok_or_else(|| format!("{name} needs a value"))?;
        match name.as_str() {
            "--export" => {
                format = Some(match value.to_ascii_lowercase().as_str() {
                    "pdf" => ExportFormat::Pdf,
                    "html" => ExportFormat::Html,
                    _ => return Err(format!("unknown format {value}: pdf or html")),
                })
            }
            "--output" | "-o" => output = Some(value),
            _ => encoding = Some(TextEncoding::from_label(&value).ok_or_else(|| format!("unknown encoding {value}"))?),
        }
    }
    let format = format.ok_or("--export needs a value")?;
    if files.is_empty() {
        return Err("no file to export".into());
    }
    Ok(Export { format, files, output, force, encoding })
}

/// Fills in `*` and `?` in the names of `files`, for shells that leave it to the program (cmd and
/// PowerShell). `list` gives the names of the files in a folder. A pattern that nothing fits stays as it
/// is, so that it is reported as a file that is not there.
pub fn expand_wildcards(files: Vec<String>, list: &dyn Fn(&Path) -> Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for file in files {
        let path = Path::new(&file);
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let mut found = Vec::new();
        if name.contains(['*', '?']) {
            let pattern = regex::escape(&name).replace("\\*", ".*").replace("\\?", ".");
            let folder = path.parent().unwrap_or(Path::new(""));
            if let Ok(pattern) = regex::Regex::new(&format!("(?is)^{pattern}$")) {
                found = list(folder).into_iter().filter(|n| pattern.is_match(n)).collect();
            }
            found.sort();
            found = found.iter().map(|n| folder.join(n).display().to_string()).collect();
        }
        if found.is_empty() { out.push(file) } else { out.extend(found) }
    }
    out
}

impl Export {
    /// Where each file's export goes, in their order. `is_dir` tells whether a path is a folder. An
    /// error when two would be the same file.
    pub fn outputs(&self, is_dir: &dyn Fn(&Path) -> bool) -> Result<Vec<PathBuf>, String> {
        let beside = |file: &str| Path::new(file).with_extension(self.format.extension());
        let outputs: Vec<PathBuf> = match self.output.as_deref() {
            None => self.files.iter().map(|f| beside(f)).collect(),
            Some(out) if out.ends_with(std::path::is_separator) || is_dir(Path::new(out)) => {
                self.files.iter().map(|f| Path::new(out).join(beside(f).file_name().unwrap_or_default())).collect()
            }
            Some(out) if self.files.len() == 1 => vec![out.into()],
            Some(out) => return Err(format!("--output must be a folder for several files, and {out} is none")),
        };
        for (i, o) in outputs.iter().enumerate() {
            if let Some(first) = outputs[..i].iter().position(|x| x == o) {
                return Err(format!("{} and {} would both be exported to {}", self.files[first], self.files[i], o.display()));
            }
        }
        Ok(outputs)
    }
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

    fn export(v: &[&str]) -> Result<Export, String> {
        parse_export(&args(v)).expect("an export")
    }

    #[test]
    fn an_export_and_its_options() {
        assert_eq!(parse_export(&args(&["--new-window", "a.txt"])), None);
        assert_eq!(parse_export(&args(&["--", "--export"])), None);
        let e = export(&["--export", "PDF", "a.md", "--output=out", "b.md", "-e", "windows-1250"]).unwrap();
        assert_eq!((e.format, e.files, e.output.as_deref()), (ExportFormat::Pdf, args(&["a.md", "b.md"]), Some("out")));
        assert_eq!(e.encoding, TextEncoding::from_label("windows-1250"));
        assert!(!e.force);
        let e = export(&["a.md", "--export=html", "-f", "--", "--b.md"]).unwrap();
        assert_eq!((e.files, e.force), (args(&["a.md", "--b.md"]), true));
        for wrong in [
            &["--export"] as &[_],
            &["--export", "docx", "a.md"],
            &["--export", "pdf"],
            &["--export", "pdf", "a.md", "--output"],
            &["--export", "pdf", "a.md", "--ouput", "x"],
            &["--export", "pdf", "a.md", "-e", "klingon"],
        ] {
            assert!(export(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn wildcards_are_filled_in() {
        let list = |folder: &Path| match folder.to_str() {
            Some("") => args(&["b.md", "A.MD", "amd", "c.txt"]),
            Some("d") => args(&["x1.md", "x12.md"]),
            _ => Vec::new(),
        };
        let expand = |v: &[&str]| expand_wildcards(args(v), &list);
        assert_eq!(expand(&["*.md", "z.md"]), args(&["A.MD", "b.md", "z.md"]));
        assert_eq!(expand(&["d/x?.md", "none*.md"]), [Path::new("d").join("x1.md").display().to_string(), "none*.md".into()]);
    }

    #[test]
    fn where_exports_go() {
        let outputs = |v: &[&str]| export(v).unwrap().outputs(&|p| p == Path::new("dir"));
        let paths = |v: &[&str]| v.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(outputs(&["--export", "pdf", "x/a.md", "b.tar.gz", "c"]).unwrap(), paths(&["x/a.pdf", "b.tar.pdf", "c.pdf"]));
        assert_eq!(outputs(&["--export", "pdf", "x/a.md", "b", "-o", "dir"]).unwrap(), paths(&["dir/a.pdf", "dir/b.pdf"]));
        assert_eq!(outputs(&["--export", "html", "x/a.md", "-o", "new/"]).unwrap(), paths(&["new/a.html"]));
        assert_eq!(outputs(&["--export", "html", "a.md", "-o", "page.htm"]).unwrap(), paths(&["page.htm"]));
        assert!(outputs(&["--export", "html", "a.md", "b.md", "-o", "page.htm"]).is_err());
        assert!(outputs(&["--export", "html", "a.md", "a.txt"]).is_err());
    }
}
