//! Writes THIRD_PARTY_NOTICES, the file with the licenses and copyright notices of everything that
//! is in rustypad's packages. It ships beside the program in each of them, as nearly every license
//! asks for its notice to go along with a copy.
//!
//! The crates come from Cargo.lock (what `cargo tree` gives for the four targets released), their
//! notices from their own sources in cargo's registry. What no crate says of itself (FreeType inside
//! freetype-sys, code adapted from rustyfiles, Velopack's updater…) is in `notices.toml`, with the
//! texts in `texts/`. The licenses allowed are listed there too: a crate under any other ends the run
//! with an error, so that a new dependency's license is looked at before it ships.
//!
//!   cargo run -p make-notices              write THIRD_PARTY_NOTICES
//!   cargo run -p make-notices -- --check   fail if it is not what would be written (CI)
//!   cargo run -p make-notices -- --velopack VERSION FILE...
//!       after changing VPK_VERSION in release.yml: list the crates inside Velopack's own programs
//!       (Update.exe, UpdateNix, the portable zip's rustypad.exe) in texts/velopack.txt

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

const TARGETS: [&str; 4] = ["x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc", "x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"];
/// Licenses whose texts differ between crates only in the copyright lines: printed once, with
/// everybody's lines above.
const COMMON: [&str; 6] = ["MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib"];
const RULE: &str = "================================================================================";
const THIN: &str = "--------------------------------------------------------------------------------";

#[derive(Deserialize)]
struct Config {
    /// The licenses a crate may have, the preferred ones first (of "MIT OR Apache-2.0" the first is used).
    allowed: Vec<String>,
    part: Vec<Part>,
    #[serde(default)]
    crates: BTreeMap<String, Extra>,
}

/// Something shipped that is not a crate of the app's tree.
#[derive(Deserialize)]
struct Part {
    name: String,
    license: String,
    url: String,
    about: String,
    #[serde(default)]
    copyright: Vec<String>,
    /// Names of files in `texts/`.
    #[serde(default)]
    texts: Vec<String>,
}

/// What to add for one crate to the license files at its root.
#[derive(Deserialize, Default)]
struct Extra {
    #[serde(default)]
    files: Vec<String>,
    #[serde(default)]
    note: String,
    /// Leaves out the rest of a file from this line on (the NOTICE of subsetter goes on with the
    /// licenses of its tests' fonts).
    #[serde(default)]
    until: String,
}

struct Crate {
    name: String,
    version: String,
    license: String,
    url: String,
    authors: Vec<String>,
    dir: PathBuf,
}

fn main() -> Result<()> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = here.parent().and_then(Path::parent).context("no workspace")?;
    let config: Config = toml::from_str(&read(&here.join("notices.toml"))?)?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] | ["--check"] => {
            let text = notices(root, here, &config)?;
            let file = root.join("THIRD_PARTY_NOTICES");
            if args.is_empty() {
                std::fs::write(&file, text)?;
            } else if read(&file).unwrap_or_default() != text {
                bail!("THIRD_PARTY_NOTICES is out of date: run `cargo run -p make-notices` and commit it");
            }
            Ok(())
        }
        ["--velopack", version, ref files @ ..] if !files.is_empty() => velopack(root, here, &config, version, files),
        _ => bail!("usage: make-notices [--check | --velopack VERSION FILE...]"),
    }
}

/// A text file with plain line ends (a checkout on Windows may have others).
fn read(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).with_context(|| path.display().to_string())?;
    Ok(String::from_utf8_lossy(&bytes).trim_start_matches('\u{feff}').replace("\r\n", "\n"))
}

fn notices(root: &Path, here: &Path, config: &Config) -> Result<String> {
    let texts = here.join("texts");
    let mut out = String::from(
        "THIRD-PARTY NOTICES\n\n\
         rustypad itself is licensed under the MIT License or the Apache License 2.0, at your option\n\
         (LICENSE_MIT, LICENSE_APACHE). It contains the work of others, listed here with their licenses and\n\
         copyright notices. One file serves every package: some of what it lists is only in the Windows or only\n\
         in the Linux ones.\n\n\
         1. Parts that are not Rust crates\n\
         2. Rust crates\n\
         3. Syntax grammars and themes\n\
         4. Rust crates in Velopack's programs\n\n\
         Made by tools/make-notices from Cargo.lock: do not edit it by hand.\n",
    );

    heading(&mut out, "1. PARTS THAT ARE NOT RUST CRATES");
    for part in &config.part {
        write!(out, "\n{THIN}\n{}\nLicense: {}\n{}\n\n{}\n", part.name, part.license, part.url, part.about.trim())?;
        if !part.copyright.is_empty() {
            write!(out, "\n{}\n", part.copyright.join("\n"))?;
        }
        for name in &part.texts {
            write!(out, "\n{}\n", tidy(&read(&texts.join(format!("{name}.txt")))?))?;
        }
    }

    heading(&mut out, "2. RUST CRATES");
    out.push_str(
        "\nEach crate's source is at https://crates.io/crates/<name>/<version>, unchanged but for those marked as\n\
         patched, whose source is in rustypad's repository (vendor/). Of several licenses offered, the one named\n\
         after \"used under\" is taken.\n",
    );
    crates_section(&mut out, &app_crates(root)?, config, &texts)?;

    heading(&mut out, "3. SYNTAX GRAMMARS AND THEMES");
    out.push_str(
        "\nThe grammars and themes in two-face, collected by bat (Copyright (c) 2018-2021 bat-developers,\n\
         https://github.com/sharkdp/bat, MIT or Apache-2.0). Those not listed come from Sublime Text's default\n\
         packages, which may be used without a notice.\n",
    );
    let mut shown = Texts::default();
    let listing = two_face::acknowledgement::listing();
    for license in listing.for_syntaxes().iter().chain(listing.for_themes()) {
        let path = license.rel_path.to_string_lossy().replace('\\', "/");
        let who = path.rsplit_once('/').map_or(path.as_str(), |(dir, _)| dir).to_string();
        let common = COMMON.iter().find(|id| common_notice(id, &license.text, &texts).is_ok_and(|n| n.is_some()));
        shown.add(&who, common.copied(), &license.text.replace("\r\n", "\n"), &texts)?;
    }
    shown.write(&mut out, &texts)?;

    heading(&mut out, "4. RUST CRATES IN VELOPACK'S PROGRAMS");
    let updater = read(&texts.join("velopack.txt"))?;
    let made_for = updater.lines().next().unwrap_or_default();
    let workflow = read(&root.join(".github/workflows/release.yml"))?;
    let vpk = workflow.lines().find_map(|l| l.trim().strip_prefix("VPK_VERSION:")).context("no VPK_VERSION")?.trim();
    ensure!(made_for == format!("Velopack {vpk}"), "texts/velopack.txt is for {made_for}, release.yml uses {vpk}: see --velopack");
    write!(out, "\n{updater}")?;
    Ok(out)
}

fn heading(out: &mut String, title: &str) {
    let _ = write!(out, "\n\n{RULE}\n{title}\n{RULE}\n");
}

/// The list of crates, then their notices and license texts.
fn crates_section(out: &mut String, crates: &[Crate], config: &Config, texts: &Path) -> Result<()> {
    let mut shown = Texts::default();
    let mut problems = Vec::new();
    out.push('\n');
    for c in crates {
        let who = format!("{} {}", c.name, c.version);
        let Some(chosen) = choose(&c.license, &config.allowed) else {
            problems.push(format!("{who}: the license \"{}\" is not allowed in notices.toml", c.license));
            continue;
        };
        let used = if chosen.join(" AND ") == c.license { String::new() } else { format!(", used under {}", chosen.join(" and ")) };
        let vendored = if c.dir.components().any(|d| d.as_os_str() == "vendor") { ", patched" } else { "" };
        writeln!(out, "{who} ({}{used}{vendored}) {}", if c.license.is_empty() { "?" } else { &c.license }, c.url)?;
        let extra = config.crates.get(&c.name);
        if let Some(note) = extra.map(|e| e.note.trim()).filter(|n| !n.is_empty()) {
            writeln!(out, "    {}", note.replace('\n', "\n    "))?;
        }
        if let Err(e) = crate_texts(&mut shown, c, &who, &chosen, extra, texts) {
            problems.push(format!("{who}: {e:#}"));
        }
    }
    ensure!(problems.is_empty(), "{}", problems.join("\n"));
    shown.write(out, texts)
}

/// Collects a crate's notices: the files at its root that belong to the licenses chosen, and those
/// named in notices.toml.
fn crate_texts(shown: &mut Texts, c: &Crate, who: &str, chosen: &[String], extra: Option<&Extra>, texts: &Path) -> Result<()> {
    let mut names: Vec<String> = std::fs::read_dir(&c.dir)?
        .filter_map(|e| Some(e.ok()?).filter(|e| e.path().is_file())?.file_name().into_string().ok())
        .filter(|n| {
            let n = n.to_lowercase();
            ["license", "licence", "unlicense", "copying", "copyright", "notice"].iter().any(|p| n.starts_with(p))
        })
        .collect();
    names.sort();
    let offered: BTreeSet<String> = ids(&c.license).into_iter().collect();
    let mut found: BTreeSet<String> = BTreeSet::new();
    for name in &names {
        let mut text = read(&c.dir.join(name))?;
        if let Some(end) = extra.filter(|e| !e.until.is_empty()).and_then(|e| text.find(&format!("\n{}", e.until))) {
            text.truncate(end);
        }
        let mut of = Vec::new();
        for id in COMMON {
            if common_notice(id, &text, texts)?.is_some() {
                of.push(id.to_string());
            }
        }
        if of.is_empty() {
            of.extend(by_name(name, &text));
        }
        if !of.is_empty() && !of.iter().any(|id| chosen.contains(id)) && of.iter().all(|id| offered.contains(id)) {
            continue; // the text of a license offered but not used
        }
        let common = of.iter().find(|id| chosen.contains(id)).and_then(|id| COMMON.iter().find(|c| *c == id)).copied();
        found.extend(of);
        shown.add(who, common, &text, texts)?;
    }
    for name in extra.map(|e| e.files.as_slice()).unwrap_or_default() {
        shown.add(who, None, &read(&c.dir.join(name))?, texts)?;
    }
    for id in chosen {
        if found.contains(id) || (names.len() == 1 && found.is_empty()) {
            continue;
        }
        // no file for it in the crate: the license's text, and whom the crate names as its authors
        ensure!(COMMON.contains(&id.as_str()), "no text of {id} in the crate");
        let by = if c.authors.is_empty() { String::new() } else { format!(", by {}", c.authors.join(", ")) };
        let notice = format!("(no copyright notice in the crate{by})");
        shown.common.entry(id.clone()).or_default().entry(notice).or_default().insert(who.to_string());
    }
    Ok(())
}

/// The license a file is about when its text is none of the common ones.
fn by_name(name: &str, text: &str) -> Option<String> {
    let (name, head) = (name.to_lowercase(), words(text).into_iter().take(40).map(|w| w.0).collect::<Vec<_>>().join(" "));
    let is = |n: &str, t: &str| name.contains(n) || head.contains(t);
    let id = if name.contains("llvm") {
        "Apache-2.0 WITH LLVM-exception"
    } else if is("gplv2", "gnu general public license") {
        "GPL-2.0-only"
    } else if head.contains("mozilla public license") {
        "MPL-2.0"
    } else if is("cc0", "cc0 1 0 universal") {
        "CC0-1.0"
    } else if is("unlicense", "free and unencumbered software") {
        "Unlicense"
    } else if is("boost", "boost software license") {
        "BSL-1.0"
    } else if head.contains("unicode license v3") {
        "Unicode-3.0"
    } else if head.contains("community data license agreement permissive version 2 0") {
        "CDLA-Permissive-2.0"
    } else if is("0bsd", "zero clause bsd") {
        "0BSD"
    } else if name.contains("apache") || head.contains("apache license version 2 0") {
        "Apache-2.0"
    } else if name.contains("mit") {
        "MIT"
    } else if name.contains("zlib") {
        "Zlib"
    } else {
        return None;
    };
    Some(id.to_string())
}

/// The licenses named in an expression ("A OR B", "A/B", "(A OR B) AND C").
fn ids(expression: &str) -> Vec<String> {
    let spaced = expression.replace('/', " OR ").replace(['(', ')'], " ").replace(" WITH ", "\u{1}");
    spaced.split_whitespace().filter(|t| !matches!(*t, "OR" | "AND")).map(|t| t.replace('\u{1}', " WITH ")).collect()
}

/// The licenses to use of an expression: of each choice the one that comes first in `allowed`.
/// `None` when it cannot be met with those allowed.
fn choose(expression: &str, allowed: &[String]) -> Option<Vec<String>> {
    fn split<'a>(text: &'a str, by: &str) -> Vec<&'a str> {
        let (mut depth, mut from, mut parts) = (0, 0, Vec::new());
        for (i, c) in text.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ if depth == 0 && i >= from && text[i..].starts_with(by) => {
                    parts.push(&text[from..i]);
                    from = i + by.len();
                }
                _ => {}
            }
        }
        parts.push(&text[from..]);
        parts
    }
    let rank = |id: &String| allowed.iter().position(|a| a == id);
    let text = expression.trim();
    let text = &text.replace('/', " OR ");
    let either = split(text, " OR ");
    if either.len() > 1 {
        let met = either.iter().filter_map(|e| choose(e, allowed));
        return met.min_by_key(|ids| ids.iter().filter_map(rank).max());
    }
    let both = split(text, " AND ");
    if both.len() > 1 {
        let mut all = Vec::new();
        for part in both {
            all.extend(choose(part, allowed)?);
        }
        all.dedup();
        return Some(all);
    }
    let text = text.trim();
    match text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
        Some(inner) => choose(inner, allowed),
        None => allowed.iter().find(|a| *a == text).map(|a| vec![a.clone()]),
    }
}

/// The license texts to print, each once, with whom it is for.
#[derive(Default)]
struct Texts {
    /// license → copyright lines → crates
    common: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    /// a text's words → the text and its crates
    own: BTreeMap<String, (String, BTreeSet<String>)>,
}

impl Texts {
    fn add(&mut self, who: &str, common: Option<&str>, text: &str, texts: &Path) -> Result<()> {
        if let Some(id) = common
            && let Some(notice) = common_notice(id, text, texts)?
        {
            self.common.entry(id.to_string()).or_default().entry(notice).or_default().insert(who.to_string());
            return Ok(());
        }
        let key: Vec<String> = words(text).into_iter().map(|w| w.0).collect();
        self.own.entry(key.join(" ")).or_insert_with(|| (tidy(text), BTreeSet::new())).1.insert(who.to_string());
        Ok(())
    }

    fn write(&self, out: &mut String, texts: &Path) -> Result<()> {
        for (id, notices) in &self.common {
            write!(out, "\n{THIN}\n{id}, for each of the following:\n\n")?;
            let mut by_crate: Vec<_> = notices.iter().map(|(notice, who)| (list(who), notice)).collect();
            by_crate.sort();
            for (who, notice) in by_crate {
                writeln!(out, "{who}")?;
                for line in notice.lines() {
                    writeln!(out, "    {line}")?;
                }
            }
            write!(out, "\n{}\n", tidy(&read(&texts.join(format!("{id}.txt")))?))?;
        }
        let mut own: Vec<_> = self.own.values().map(|(text, who)| (list(who), text)).collect();
        own.sort();
        for (who, text) in own {
            write!(out, "\n{THIN}\n{who}:\n\n{text}\n")?;
        }
        Ok(())
    }
}

fn list(who: &BTreeSet<String>) -> String {
    who.iter().map(String::as_str).collect::<Vec<_>>().join(", ")
}

/// A text's words in small letters, with where they are: two copies of a license differ in line
/// breaks, quotes and comment signs.
fn words(text: &str) -> Vec<(String, std::ops::Range<usize>)> {
    let (mut words, mut start) = (Vec::new(), None);
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_alphanumeric(), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                words.push((text[s..i].to_lowercase(), s..i));
                start = None;
            }
            _ => {}
        }
    }
    words
}

/// What a file says beside the text of a common license: its copyright lines. `None` when it is
/// not that license, or says so much more that it has to be printed whole.
fn common_notice(id: &str, text: &str, texts: &Path) -> Result<Option<String>> {
    let template = read(&texts.join(format!("{id}.txt")))?;
    // Apache's title and appendix ("Copyright [yyyy]…") are written in several ways: only its terms count
    let terms = |t: &str| {
        let from = t.find("1. Definitions").unwrap_or(0);
        let to = t.find("END OF TERMS").unwrap_or(t.len());
        t[from..to.max(from)].to_string()
    };
    let template = if id == "Apache-2.0" { terms(&template) } else { template };
    let (body, file) = (words(&template), words(text));
    let Some(at) = file.windows(body.len()).position(|w| w.iter().zip(&body).all(|(a, b)| a.0 == b.0)) else { return Ok(None) };
    let line = |l: &str| l.trim().trim_start_matches(['/', '*', '#', '=', '-', '>', ' ']).trim_end().to_string();
    // the last word's punctuation is not part of what follows the license
    let after = text[file[at + body.len() - 1].1.end..].trim_start_matches(['.', '"', ')', '*', '/']);
    let rest: Vec<String> = text[..file[at].1.start].lines().chain(after.lines()).map(line).filter(|l| !l.is_empty()).collect();
    let copyright = |l: &String| {
        let l = l.to_lowercase();
        (l.starts_with("copyright") || l.starts_with("(c)") || l.starts_with('©')) && !l.contains("yyyy") && !l.contains("copyright notice")
    };
    if id == "Apache-2.0" {
        return Ok((words(&rest.join(" ")).len() < 260).then(|| rest.into_iter().filter(copyright).collect::<Vec<_>>().join("\n")));
    }
    let title = |l: &String| {
        let l = words(l).into_iter().map(|w| w.0).filter(|w| !matches!(w.as_str(), "the" | "a" | "s")).collect::<Vec<_>>().join(" ");
        ["mit license", "mit license mit", "isc license", "isc license isc", "license", "license mit", "zlib license"].contains(&l.as_str())
            || l.starts_with("bsd 2 clause")
            || l.starts_with("bsd 3 clause")
            || l.is_empty()
    };
    let rest: Vec<String> = rest.into_iter().filter(|l| !title(l)).collect();
    Ok((rest.len() <= 12).then(|| rest.join("\n")))
}

/// Without trailing spaces and empty lines around.
fn tidy(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    let from = lines.iter().position(|l| !l.is_empty()).unwrap_or(0);
    let to = lines.iter().rposition(|l| !l.is_empty()).map_or(from, |i| i + 1);
    lines[from..to].join("\n").replace('\u{c}', "")
}

fn run(command: &mut Command) -> Result<String> {
    let out = command.output().with_context(|| format!("{command:?}"))?;
    ensure!(out.status.success(), "{command:?}: {}", String::from_utf8_lossy(&out.stderr));
    Ok(String::from_utf8(out.stdout)?)
}

/// The crates of the app's tree on every system released, rustypad's own left out: what is built into
/// the program, and the macros that wrote code for it. Not what the macros use themselves, which also
/// depends on the system this runs on, nor what only build scripts and tests use.
fn app_crates(root: &Path) -> Result<Vec<Crate>> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut used = BTreeSet::new();
    for target in TARGETS {
        for (edges, all) in [("normal,no-proc-macro", true), ("normal", false)] {
            let args = ["tree", "--locked", "-p", "rp-app", "-e", edges, "--prefix", "none", "-f", "{p}", "--target", target];
            for line in run(Command::new(&cargo).current_dir(root).args(args))?.lines().filter(|l| all || l.contains("(proc-macro)")) {
                let mut parts = line.split(' ');
                if let (Some(name), Some(version)) = (parts.next(), parts.next()) {
                    used.insert((name.to_string(), version.trim_start_matches('v').to_string()));
                }
            }
        }
    }
    let metadata = run(Command::new(&cargo).current_dir(root).args(["metadata", "--locked", "--format-version", "1"]))?;
    let metadata: serde_json::Value = serde_json::from_str(&metadata)?;
    let members = metadata["workspace_members"].as_array().context("no members")?;
    let packages = metadata["packages"].as_array().context("no packages")?;
    let mut crates: Vec<Crate> = packages
        .iter()
        .filter(|p| !members.contains(&p["id"]))
        .filter_map(|p| {
            let text = |key: &str| p[key].as_str().unwrap_or_default().to_string();
            let c = Crate {
                name: text("name"),
                version: text("version"),
                license: text("license"),
                url: text("repository"),
                authors: p["authors"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect(),
                dir: Path::new(&text("manifest_path")).parent()?.to_path_buf(),
            };
            used.contains(&(c.name.clone(), c.version.clone())).then_some(c)
        })
        .collect();
    crates.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    Ok(crates)
}

/// Velopack's programs are Rust programs too, and nobody lists what is in them: the crates are read
/// from the source paths the compiler leaves in a program (for its panic messages), so a crate that
/// leaves none is not found. Their sources are downloaded from crates.io.
fn velopack(root: &Path, here: &Path, config: &Config, version: &str, files: &[&str]) -> Result<()> {
    let mut found = BTreeSet::new();
    for file in files {
        let bytes = std::fs::read(file).with_context(|| file.to_string())?;
        let text = String::from_utf8_lossy(&bytes);
        for piece in text.split("index.crates.io-").skip(1) {
            let Some(folder) = piece.split(['/', '\\']).nth(1) else { continue };
            // name-1.2.3: the version starts at the first dash before a digit that a dot follows
            let dash = folder.match_indices('-').map(|(i, _)| i).find(|&i| {
                let v = &folder[i + 1..];
                v.split('.').count() >= 3 && v.split('.').next().is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            });
            if let Some(dash) = dash {
                found.insert((folder[..dash].to_string(), folder[dash + 1..].to_string()));
            }
        }
    }
    ensure!(!found.is_empty(), "no crates found in {files:?}");
    let work = root.join("target/make-notices");
    std::fs::create_dir_all(&work)?;
    let mut crates = Vec::new();
    for (name, version) in found {
        let dir = work.join(format!("{name}-{version}"));
        if !dir.join("Cargo.toml").exists() {
            let archive = work.join(format!("{name}-{version}.crate"));
            let url = format!("https://static.crates.io/crates/{name}/{name}-{version}.crate");
            run(Command::new("curl").args(["-fsSL", "-o"]).arg(&archive).arg(url))?;
            run(Command::new("tar").arg("-xzf").arg(&archive).arg("-C").arg(&work))?;
        }
        let manifest: toml::Table = toml::from_str(&read(&dir.join("Cargo.toml"))?)?;
        let package = manifest["package"].as_table().context("no package")?;
        let text = |key: &str| package.get(key).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let authors = package.get("authors").and_then(|a| a.as_array()).into_iter().flatten();
        let authors = authors.filter_map(|a| a.as_str().map(String::from)).collect();
        crates.push(Crate { license: text("license"), url: text("repository"), authors, name, version, dir });
    }
    let mut out = format!(
        "Velopack {version}\n\n\
         The programs that install and update rustypad (Update.exe and the installer on Windows, UpdateNix in the\n\
         AppImage) are Velopack's (MIT, see 1.) and built from these Rust crates, as far as the programs name them.\n"
    );
    crates_section(&mut out, &crates, config, &here.join("texts"))?;
    std::fs::write(here.join("texts/velopack.txt"), out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allowed() -> Vec<String> {
        ["MIT", "Apache-2.0", "ISC", "Unicode-3.0"].map(String::from).to_vec()
    }

    #[test]
    fn chooses_the_first_license_allowed() {
        let chosen = |e: &str| choose(e, &allowed()).map(|c| c.join("+"));
        assert_eq!(chosen("Apache-2.0 OR MIT").as_deref(), Some("MIT"));
        assert_eq!(chosen("MIT/Apache-2.0").as_deref(), Some("MIT"));
        assert_eq!(chosen("Apache-2.0 OR GPL-2.0-only").as_deref(), Some("Apache-2.0"));
        assert_eq!(chosen("(MIT OR Apache-2.0) AND Unicode-3.0").as_deref(), Some("MIT+Unicode-3.0"));
        assert_eq!(chosen("Apache-2.0 AND ISC").as_deref(), Some("Apache-2.0+ISC"));
        assert_eq!(chosen("GPL-3.0-only"), None);
        assert_eq!(chosen("MIT AND GPL-3.0-only"), None);
        assert_eq!(chosen(""), None);
    }

    #[test]
    fn finds_the_copyright_lines_of_a_common_license() {
        let texts = Path::new(env!("CARGO_MANIFEST_DIR")).join("texts");
        let mit = read(&texts.join("MIT.txt")).unwrap();
        let file = format!("The MIT License (MIT)\n\nCopyright (c) 2020 Somebody\n\n{}", mit.replace('\n', " "));
        assert_eq!(common_notice("MIT", &file, &texts).unwrap().as_deref(), Some("Copyright (c) 2020 Somebody"));
        assert_eq!(common_notice("ISC", &file, &texts).unwrap(), None);
        let apache = read(&texts.join("Apache-2.0.txt")).unwrap();
        assert_eq!(common_notice("Apache-2.0", &apache, &texts).unwrap().as_deref(), Some(""));
        let filled = apache.replace("[yyyy] [name of copyright owner]", "2024 Somebody");
        assert_eq!(common_notice("Apache-2.0", &filled, &texts).unwrap().as_deref(), Some("Copyright 2024 Somebody"));
    }
}
