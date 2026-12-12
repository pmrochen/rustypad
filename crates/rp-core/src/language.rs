//! Which language a document is, for syntax highlighting, the status bar and the Language menu.
//!
//! The highlighter (syntect with bat's grammars, through gpui-component) matches a token against
//! grammar names and file extensions, so a language here is identified by a token it knows
//! (usually the main extension). The list below is what the Language menu offers; any other
//! extension still highlights when the grammar collection knows it (the token is then the
//! extension itself and the name is the upper-cased extension).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Language {
    /// Stored in sessions and passed to the highlighter ("rs", "py", "md"); "" is plain text.
    pub id: &'static str,
    pub name: &'static str,
    pub extensions: &'static [&'static str],
    /// Exact file names ("Makefile", "Dockerfile").
    pub file_names: &'static [&'static str],
    /// Line comment prefix, for Toggle comment ("" when the language has none).
    pub line_comment: &'static str,
    /// Block comment delimiters, used when there is no line comment.
    pub block_comment: (&'static str, &'static str),
}

const fn lang(id: &'static str, name: &'static str, extensions: &'static [&'static str], line_comment: &'static str) -> Language {
    Language { id, name, extensions, file_names: &[], line_comment, block_comment: ("", "") }
}

pub const PLAIN: Language = Language {
    id: "",
    name: "Plain text",
    extensions: &["txt", "text", "log"],
    file_names: &[],
    line_comment: "",
    block_comment: ("", ""),
};

/// The Language menu, sorted by name (plain text first).
pub static LANGUAGES: &[Language] = &[
    PLAIN,
    lang("asm", "Assembly", &["asm", "s", "nasm"], ";"),
    lang("bat", "Batch", &["bat", "cmd"], "REM "),
    lang("c", "C", &["c", "h"], "//"),
    lang("cs", "C#", &["cs", "csx"], "//"),
    lang("cpp", "C++", &["cpp", "cc", "cxx", "hpp", "hh", "hxx", "ino"], "//"),
    lang("clj", "Clojure", &["clj", "cljs", "cljc", "edn"], ";"),
    Language {
        id: "cmake",
        name: "CMake",
        extensions: &["cmake"],
        file_names: &["CMakeLists.txt"],
        line_comment: "#",
        block_comment: ("", ""),
    },
    Language { id: "css", name: "CSS", extensions: &["css"], file_names: &[], line_comment: "", block_comment: ("/*", "*/") },
    lang("csv", "CSV", &["csv", "tsv"], ""),
    lang("d", "D", &["d"], "//"),
    lang("dart", "Dart", &["dart"], "//"),
    lang("diff", "Diff", &["diff", "patch"], ""),
    Language {
        id: "dockerfile",
        name: "Dockerfile",
        extensions: &["dockerfile"],
        file_names: &["Dockerfile", "Containerfile"],
        line_comment: "#",
        block_comment: ("", ""),
    },
    lang("ex", "Elixir", &["ex", "exs"], "#"),
    lang("erl", "Erlang", &["erl", "hrl"], "%"),
    lang("fs", "F#", &["fs", "fsi", "fsx"], "//"),
    lang("f90", "Fortran", &["f90", "f95", "f03", "f", "for"], "!"),
    Language {
        id: "gitignore",
        name: "Git ignore",
        extensions: &[],
        file_names: &[".gitignore", ".dockerignore", ".ignore"],
        line_comment: "#",
        block_comment: ("", ""),
    },
    lang("go", "Go", &["go"], "//"),
    lang("graphql", "GraphQL", &["graphql", "gql"], "#"),
    lang("groovy", "Groovy", &["groovy", "gradle"], "//"),
    lang("hs", "Haskell", &["hs", "lhs"], "--"),
    Language {
        id: "html",
        name: "HTML",
        extensions: &["html", "htm", "xhtml"],
        file_names: &[],
        line_comment: "",
        block_comment: ("<!--", "-->"),
    },
    Language {
        id: "ini",
        name: "INI",
        extensions: &["ini", "cfg", "inf", "reg", "properties", "editorconfig"],
        file_names: &[".editorconfig"],
        line_comment: ";",
        block_comment: ("", ""),
    },
    lang("java", "Java", &["java"], "//"),
    lang("js", "JavaScript", &["js", "mjs", "cjs", "jsx"], "//"),
    Language {
        id: "json",
        name: "JSON",
        extensions: &["json", "jsonc", "json5", "geojson", "webmanifest"],
        file_names: &[".prettierrc", ".babelrc"],
        line_comment: "//",
        block_comment: ("", ""),
    },
    lang("jl", "Julia", &["jl"], "#"),
    lang("kt", "Kotlin", &["kt", "kts"], "//"),
    Language {
        id: "tex",
        name: "LaTeX",
        extensions: &["tex", "sty", "cls", "bib"],
        file_names: &[],
        line_comment: "%",
        block_comment: ("", ""),
    },
    lang("less", "Less", &["less"], "//"),
    lang("lisp", "Lisp", &["lisp", "lsp", "el", "scm"], ";"),
    lang("lua", "Lua", &["lua"], "--"),
    Language {
        id: "make",
        name: "Makefile",
        extensions: &["mk", "mak"],
        file_names: &["Makefile", "makefile", "GNUmakefile"],
        line_comment: "#",
        block_comment: ("", ""),
    },
    Language {
        id: "md",
        name: "Markdown",
        // (MDX, R Markdown and Quarto are Markdown with code of their own, which the preview shows as text)
        extensions: &["md", "markdown", "mdown", "mkd", "mkdn", "mdx", "rmd", "qmd"],
        file_names: &[],
        line_comment: "",
        block_comment: ("<!--", "-->"),
    },
    lang("nim", "Nim", &["nim"], "#"),
    lang("nix", "Nix", &["nix"], "#"),
    Language { id: "m", name: "Objective-C", extensions: &["m", "mm"], file_names: &[], line_comment: "//", block_comment: ("/*", "*/") },
    lang("ml", "OCaml", &["ml", "mli"], ""),
    lang("pas", "Pascal", &["pas", "pp", "dpr"], "//"),
    lang("pl", "Perl", &["pl", "pm"], "#"),
    lang("php", "PHP", &["php", "phtml"], "//"),
    lang("ps1", "PowerShell", &["ps1", "psm1", "psd1"], "#"),
    lang("proto", "Protocol Buffers", &["proto"], "//"),
    lang("py", "Python", &["py", "pyw", "pyi"], "#"),
    lang("r", "R", &["r"], "#"),
    lang("rb", "Ruby", &["rb", "rake", "gemspec"], "#"),
    lang("rs", "Rust", &["rs"], "//"),
    lang("scala", "Scala", &["scala", "sc"], "//"),
    lang("scss", "SCSS", &["scss", "sass"], "//"),
    Language {
        id: "sh",
        name: "Shell",
        extensions: &["sh", "bash", "zsh", "fish", "ksh"],
        file_names: &[".bashrc", ".zshrc", ".profile", "PKGBUILD"],
        line_comment: "#",
        block_comment: ("", ""),
    },
    lang("sql", "SQL", &["sql"], "--"),
    lang("svelte", "Svelte", &["svelte"], ""),
    lang("swift", "Swift", &["swift"], "//"),
    lang("tcl", "Tcl", &["tcl"], "#"),
    Language {
        id: "toml",
        name: "TOML",
        extensions: &["toml"],
        file_names: &["Cargo.lock", "Pipfile"],
        line_comment: "#",
        block_comment: ("", ""),
    },
    lang("ts", "TypeScript", &["ts", "mts", "cts", "tsx"], "//"),
    lang("vb", "Visual Basic", &["vb", "vbs", "bas", "frm", "cls"], "'"),
    lang("vue", "Vue", &["vue"], ""),
    Language {
        id: "xml",
        name: "XML",
        extensions: &[
            "xml", "xsd", "xsl", "xslt", "svg", "csproj", "vcxproj", "props", "targets", "resx", "xaml", "plist", "config", "manifest",
            "nuspec",
        ],
        file_names: &[],
        line_comment: "",
        block_comment: ("<!--", "-->"),
    },
    lang("yaml", "YAML", &["yaml", "yml"], "#"),
    lang("zig", "Zig", &["zig"], "//"),
];

/// The language with this id (also accepts any extension or name, case-insensitively).
pub fn by_id(id: &str) -> Option<&'static Language> {
    if id.is_empty() {
        return Some(&LANGUAGES[0]);
    }
    LANGUAGES.iter().find(|l| l.id.eq_ignore_ascii_case(id) || l.name.eq_ignore_ascii_case(id)).or_else(|| by_extension(id))
}

pub fn by_extension(ext: &str) -> Option<&'static Language> {
    let ext = ext.trim_start_matches('.');
    LANGUAGES.iter().find(|l| l.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext)))
}

/// Detects the language of a document from its file name and, failing that, its first line
/// (a shebang, an XML declaration, a JSON value). The result is a language id ("" = plain text).
pub fn detect(file_name: Option<&str>, first_line: &str) -> String {
    if let Some(name) = file_name {
        let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
        if let Some(l) = LANGUAGES.iter().find(|l| l.file_names.iter().any(|f| f.eq_ignore_ascii_case(base))) {
            return l.id.into();
        }
        if let Some((_, ext)) = base.rsplit_once('.') {
            if let Some(l) = by_extension(ext) {
                return l.id.into();
            }
            if !ext.is_empty() && ext.len() <= 12 && ext.chars().all(|c| c.is_ascii_alphanumeric()) {
                // not in the menu, but the grammar collection may know it
                return ext.to_ascii_lowercase();
            }
        }
    }
    detect_from_content(first_line).unwrap_or_default()
}

fn detect_from_content(first_line: &str) -> Option<String> {
    let l = first_line.trim_start_matches('\u{feff}').trim();
    if let Some(shebang) = l.strip_prefix("#!") {
        let prog = shebang.split_whitespace().map(|w| w.rsplit('/').next().unwrap_or(w)).find(|w| *w != "env")?;
        let id = match prog.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.') {
            "python" => "py",
            "node" | "deno" | "bun" => "js",
            "ruby" => "rb",
            "perl" => "pl",
            "php" => "php",
            "lua" => "lua",
            "pwsh" | "powershell" => "ps1",
            "bash" | "sh" | "zsh" | "dash" | "ksh" | "fish" => "sh",
            _ => return None,
        };
        return Some(id.into());
    }
    if l.starts_with("<?xml") {
        return Some("xml".into());
    }
    if l.to_ascii_lowercase().starts_with("<!doctype html") || l.starts_with("<html") {
        return Some("html".into());
    }
    None
}

/// The name the status bar shows for a language id.
pub fn display_name(id: &str) -> String {
    match by_id(id) {
        Some(l) => l.name.into(),
        None => id.to_ascii_uppercase(),
    }
}

/// The sections of the Language menu, in the order they are shown, each under a heading. Plain
/// text stands alone above them; inside a section the languages keep the order of [`LANGUAGES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Data,
    Web,
    Scripting,
    Systems,
    Applications,
    Functional,
    Tools,
}

impl Category {
    pub const ALL: [Category; 7] = [
        Category::Data,
        Category::Web,
        Category::Scripting,
        Category::Systems,
        Category::Applications,
        Category::Functional,
        Category::Tools,
    ];
}

/// The section of the Language menu a language is in (`None` for plain text and for languages
/// that are not in the menu).
pub fn category(id: &str) -> Option<Category> {
    use Category::*;
    Some(match id {
        "csv" | "ini" | "json" | "tex" | "md" | "proto" | "sql" | "toml" | "xml" | "yaml" => Data,
        "css" | "graphql" | "html" | "js" | "less" | "php" | "scss" | "svelte" | "ts" | "vue" => Web,
        "jl" | "lua" | "pl" | "py" | "r" | "rb" | "tcl" => Scripting,
        "asm" | "c" | "cpp" | "d" | "f90" | "go" | "nim" | "m" | "pas" | "rs" | "swift" | "zig" => Systems,
        "cs" | "dart" | "groovy" | "java" | "kt" | "scala" | "vb" => Applications,
        "clj" | "ex" | "erl" | "fs" | "hs" | "lisp" | "ml" => Functional,
        "bat" | "cmake" | "diff" | "dockerfile" | "gitignore" | "make" | "nix" | "ps1" | "sh" => Tools,
        _ => return None,
    })
}

/// Languages the preview pane can render.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewKind {
    Markdown,
    Csv,
    Tsv,
    Json,
}

pub fn preview_kind(id: &str, file_name: Option<&str>) -> Option<PreviewKind> {
    let ext = file_name.and_then(|n| n.rsplit_once('.')).map(|(_, e)| e.to_ascii_lowercase());
    match id {
        "md" => Some(PreviewKind::Markdown),
        "csv" if ext.as_deref() == Some("tsv") => Some(PreviewKind::Tsv),
        "csv" => Some(PreviewKind::Csv),
        "json" => Some(PreviewKind::Json),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn by_extension_and_file_name() {
        assert_eq!(detect(Some("C:\\src\\main.rs"), ""), "rs");
        assert_eq!(detect(Some("/x/Makefile"), ""), "make");
        assert_eq!(detect(Some("notes.TXT"), ""), "");
        assert_eq!(detect(Some("x.HPP"), ""), "cpp");
        assert_eq!(detect(Some("weird.hcl"), ""), "hcl", "unknown extensions still go to the highlighter");
    }

    #[test]
    fn by_content() {
        assert_eq!(detect(None, "#!/usr/bin/env python3"), "py");
        assert_eq!(detect(Some("script"), "#!/bin/bash"), "sh");
        assert_eq!(detect(None, "<?xml version=\"1.0\"?>"), "xml");
        assert_eq!(detect(None, "hello"), "");
    }

    #[test]
    fn names() {
        assert_eq!(display_name("rs"), "Rust");
        assert_eq!(display_name(""), "Plain text");
        assert_eq!(display_name("hcl"), "HCL");
    }

    #[test]
    fn the_menu_is_sorted_and_ids_are_unique() {
        let names: Vec<_> = LANGUAGES[1..].iter().map(|l| l.name.to_lowercase()).collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(names, sorted);
        let mut ids: Vec<_> = LANGUAGES.iter().map(|l| l.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), LANGUAGES.len());
    }

    #[test]
    fn every_language_of_the_menu_has_a_section() {
        assert_eq!(category(""), None);
        for l in &LANGUAGES[1..] {
            assert!(category(l.id).is_some(), "{} has no section", l.name);
        }
    }

    #[test]
    fn preview_kinds() {
        assert_eq!(preview_kind("md", Some("a.md")), Some(PreviewKind::Markdown));
        for name in ["a.mkdn", "b.mdx", "c.Rmd", "d.qmd"] {
            assert_eq!(detect(Some(name), ""), "md", "{name}");
        }
        assert_eq!(preview_kind("csv", Some("a.tsv")), Some(PreviewKind::Tsv));
        assert_eq!(preview_kind("rs", None), None);
    }
}
