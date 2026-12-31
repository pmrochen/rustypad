//! What rustypad's build makes before the compiler runs: the commit and its time for the About page, the list of
//! UI languages (`src/i18n.rs`), and the resources of rustypad.exe.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    stamp();
    fs::write(out.join("locales.rs"), locales("locales".as_ref())).expect("the list of UI languages");
    if env::var("CARGO_CFG_WINDOWS").is_ok() {
        resources(&out.join("rustypad.rc"));
    }
}

/// Runs this again when `path` changes.
fn watch(path: &Path) {
    println!("cargo:rerun-if-changed={}", path.display());
}

/// `RUSTYPAD_COMMIT`, the commit built ("a1b2c3d", with a "+" when files differ from it), and `RUSTYPAD_BUILT`, its
/// time in seconds since 1970. A source archive has no history: "unknown", and the time of the build.
fn stamp() {
    // (`describe` with every tag left out names the commit itself)
    let commit = git("describe --always --exclude=* --abbrev=7 --dirty=+").unwrap_or_else(|| String::from("unknown"));
    let time = git("show --no-patch --format=%ct HEAD").unwrap_or_else(|| now().to_string());
    println!("cargo:rustc-env=RUSTYPAD_COMMIT={commit}");
    println!("cargo:rustc-env=RUSTYPAD_BUILT={time}");
    // HEAD says which branch is checked out, its log grows with every commit and pull. (A file that is not there
    // would run this at every build.)
    for name in ["HEAD", "logs/HEAD"] {
        if let Some(file) = git(&format!("rev-parse --git-path {name}")).map(PathBuf::from).filter(|f| f.exists()) {
            watch(&file);
        }
    }
}

fn now() -> u64 {
    std::time::UNIX_EPOCH.elapsed().map_or(0, |since| since.as_secs())
}

/// What git answers in one line. `None` without git, or outside a repository. It leaves the index alone, which
/// another git may be writing.
fn git(command: &str) -> Option<String> {
    let answer = std::process::Command::new("git").env("GIT_OPTIONAL_LOCKS", "0").args(command.split(' ')).output().ok()?;
    let line = String::from_utf8(answer.stdout).ok()?.trim().to_owned();
    (answer.status.success() && !line.is_empty()).then_some(line)
}

/// The source of `LOCALES`: each language's code with its JSON file, by code. `_source.json` is not a language.
fn locales(folder: &Path) -> String {
    watch(folder);
    let mut languages = BTreeMap::new();
    for file in fs::read_dir(folder).expect("the locales folder") {
        let file = fs::canonicalize(file.expect("a file of the locales folder").path()).expect("its whole path");
        watch(&file);
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if let Some(code) = name.strip_suffix(".json").filter(|code| *code != "_source") {
            languages.insert(code.to_owned(), format!("({code:?}, include_str!({file:?})),"));
        }
    }
    // (static: a constant's text would be in the program once for each use)
    format!("pub static LOCALES: [(&str, &str); {}] = [{}];", languages.len(), languages.into_values().collect::<String>())
}

/// The icon and the details that Explorer and the Task Manager show, written to `script` and compiled into the
/// program. Icon 1 is the one GPUI gives its windows, and the notification area shows.
fn resources(script: &Path) {
    let icon = Path::new("assets/rustypad.ico");
    watch(icon);
    let icon = env::current_dir().expect("the crate's folder").join(icon).display().to_string().replace('\\', "/");
    let version = env!("CARGO_PKG_VERSION");
    let numbers = [env!("CARGO_PKG_VERSION_MAJOR"), env!("CARGO_PKG_VERSION_MINOR"), env!("CARGO_PKG_VERSION_PATCH"), "0"].join(",");
    let details: String = [
        ("ProductName", "rustypad"),
        ("ProductVersion", version),
        ("FileDescription", "rustypad"),
        ("FileVersion", version),
        ("InternalName", "rustypad"),
        ("OriginalFilename", "rustypad.exe"),
        ("CompanyName", "rustypad"),
        ("LegalCopyright", "MIT or Apache-2.0 License"),
    ]
    .iter()
    .map(|(name, value)| format!("VALUE \"{name}\", \"{value}\"\n"))
    .collect();
    // (0x40004: a program for Windows, 1: an application; 0409 and 1200: the details are in US English, in Unicode)
    let text = format!(
        "1 ICON \"{icon}\"\n\
         1 VERSIONINFO FILEVERSION {numbers} PRODUCTVERSION {numbers} FILEOS 0x40004 FILETYPE 1 {{\n\
         BLOCK \"StringFileInfo\" {{ BLOCK \"040904B0\" {{\n{details}}} }}\n\
         BLOCK \"VarFileInfo\" {{ VALUE \"Translation\", 0x0409, 1200 }}\n}}\n"
    );
    fs::write(script, text).expect("the resource script");
    // Checking the Windows code on Linux needs no resource compiler: the program is then without them.
    if let Err(missing) = embed_resource::compile(script, embed_resource::NONE).manifest_optional() {
        println!("cargo:warning=rustypad.exe has no icon and no version: {missing}");
    }
}
