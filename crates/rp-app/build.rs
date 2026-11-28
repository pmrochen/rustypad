//! Build-time pieces of rustypad.exe:
//! * the commit and time shown next to the version (About page), as rustyfiles does;
//! * `locales/<code>.json` embedded as `LOCALES` (files starting with "_" are not locales);
//! * on Windows, the icon and version resource (`rustypad.rc`, with the crate's real version).

fn build_info() {
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .arg("--no-optional-locks")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let hash = git(&["rev-parse", "--short=7", "HEAD"]).unwrap_or_else(|| "unknown".into());
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
    let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let secs = git(&["log", "-1", "--format=%ct"]).and_then(|s| s.parse().ok()).unwrap_or_else(now);
    println!("cargo:rustc-env=RUSTYPAD_COMMIT={hash}{}", if dirty { "+" } else { "" });
    println!("cargo:rustc-env=RUSTYPAD_BUILT={secs}");
    if let Some(dir) = git(&["rev-parse", "--git-dir"]) {
        println!("cargo:rerun-if-changed={dir}/HEAD");
    }
    if let Some(common) = git(&["rev-parse", "--git-common-dir"]) {
        let branch = git(&["symbolic-ref", "-q", "HEAD"]);
        for f in std::iter::once("packed-refs".to_string()).chain(branch) {
            let path = format!("{common}/{f}");
            if std::path::Path::new(&path).exists() {
                println!("cargo:rerun-if-changed={path}");
            }
        }
    }
}

fn locales() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("locales");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut found: Vec<(String, std::path::PathBuf)> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|p| {
            let code = p.file_stem()?.to_str()?.to_string();
            (!code.starts_with('_')).then_some((code, p))
        })
        .collect();
    found.sort();
    // a `static`, not a `const`: a const would be copied into every place that uses it
    let mut out = String::from("pub static LOCALES: &[(&str, &str)] = &[\n");
    for (code, path) in &found {
        println!("cargo:rerun-if-changed={}", path.display());
        out += &format!("    ({code:?}, include_str!({:?})),\n", path.display().to_string());
    }
    out += "];\n";
    let dest = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("locales.rs");
    std::fs::write(dest, out).expect("write locales.rs");
}

fn main() {
    build_info();
    locales();
    println!("cargo:rerun-if-changed=rustypad.rc");
    println!("cargo:rerun-if-changed=assets/rustypad.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        // The .rc says 0.1.0 as a placeholder: the version resource gets the crate's real version.
        let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
        let ver = std::env::var("CARGO_PKG_VERSION").unwrap();
        let nums: Vec<u32> = ver.split(['.', '-', '+']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
        let commas = format!("{},{},{},0", nums.first().unwrap_or(&0), nums.get(1).unwrap_or(&0), nums.get(2).unwrap_or(&0));
        let text = std::fs::read_to_string(dir.join("rustypad.rc"))
            .expect("read .rc")
            .replace("0,1,0,0", &commas)
            .replace("\"0.1.0\"", &format!("\"{ver}\""))
            .replace("\"assets/", &format!("\"{}/assets/", dir.display().to_string().replace('\\', "/")));
        let copy = out.join("rustypad.rc");
        std::fs::write(&copy, text).expect("write .rc");
        // (cross-checking from Linux has no resource compiler: the resource is then left out)
        if let Err(e) = embed_resource::compile(&copy, embed_resource::NONE).manifest_optional() {
            println!("cargo:warning=no Windows resources: {e}");
        }
    }
}
