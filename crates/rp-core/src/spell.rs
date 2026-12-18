//! The platform-independent half of spell checking (the checking itself is the system's, see
//! `rp_win::spell`): which parts of a document are prose, which flagged words to leave alone,
//! and which word was just finished (for auto-correction).
//!
//! Prose and document formats (plain text, Markdown, LaTeX, reStructuredText, AsciiDoc, Org…)
//! are checked throughout, but for what is code or markup inside them: a Markdown code block is
//! checked as code, LaTeX's commands and math are not checked. In a program, a script or a data
//! file only the comments are (and documentation strings, Python's `"""…"""`): identifiers,
//! keywords and string literals are not words, and underlining them all would make the feature
//! useless in exactly the files a developer opens most.

mod code;
mod md;
mod tex;

use std::ops::Range;

/// Documents larger than this are not checked (the check reruns after edits).
pub const MAX_BYTES: usize = 512 * 1024;

/// Whether a language is a prose or document format, checked throughout (but for the code and
/// markup in it). Formats without a language of their own in the menu (reStructuredText,
/// AsciiDoc…) have their extension as their id.
pub fn is_prose_language(id: &str) -> bool {
    matches!(
        id.to_ascii_lowercase().as_str(),
        "" | "txt"
            | "text"
            | "md"
            | "tex"
            | "rst"
            | "rest"
            | "adoc"
            | "asciidoc"
            | "org"
            | "textile"
            | "wiki"
            | "mediawiki"
            | "creole"
            | "pod"
            | "rdoc"
    )
}

/// The byte ranges of `text` to spell-check for a document in `language_id`.
pub fn prose_ranges(text: &str, language_id: &str) -> Vec<Range<usize>> {
    let mut out = Ranges::default();
    match language_id {
        "md" => md::prose(text, &mut out),
        "tex" => tex::prose(text, &mut out),
        id if is_prose_language(id) => out.push(0..text.len()),
        id => code::comments(text, id, &mut out),
    }
    out.0
}

/// Ranges in order, empty ones dropped and touching ones joined.
#[derive(Default)]
struct Ranges(Vec<Range<usize>>);

impl Ranges {
    fn push(&mut self, r: Range<usize>) {
        if r.start >= r.end {
            return;
        }
        match self.0.last_mut() {
            Some(last) if last.end == r.start => last.end = r.end,
            _ => self.0.push(r),
        }
    }
}

/// A flagged word that is better left alone: it has digits or underscores, is an abbreviation in
/// capitals, is camelCase, or is part of a URL, an e-mail address or a path.
pub fn ignorable(text: &str, range: &Range<usize>) -> bool {
    let word = &text[range.clone()];
    if word.chars().any(|c| c.is_ascii_digit() || c == '_') {
        return true;
    }
    let letters: Vec<char> = word.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() > 1 && letters.iter().all(|c| c.is_uppercase()) {
        return true;
    }
    if letters.iter().skip(1).any(|c| c.is_uppercase()) && letters.first().is_some_and(|c| c.is_lowercase()) {
        return true;
    }
    // the run of characters around the word up to a space, a bracket or a quote (so that the
    // text of a Markdown link, `[text](https://…)`, is not taken for part of its address)
    let bounds = |c: char| c.is_whitespace() || "()[]{}<>\"'`\u{201C}\u{201D}\u{2018}\u{2019}\u{AB}\u{BB}".contains(c);
    let start = text[..range.start].rfind(bounds).map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8));
    let end = text[range.end..].find(bounds).map_or(text.len(), |i| range.end + i);
    let token = &text[start..end];
    token.contains("://") || token.contains('@') || token.contains('/') || token.contains('\\') || token.starts_with("www.")
}

/// Characters that end a word as you type (auto-correction then looks at the word before them).
pub fn ends_word(c: char) -> bool {
    c.is_whitespace() || matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '"' | '\u{201D}')
}

/// The word that ends right before `at` (letters and apostrophes inside a word), if any.
pub fn word_before(text: &str, at: usize) -> Option<Range<usize>> {
    let at = at.min(text.len());
    let is_word = |c: char| c.is_alphabetic() || c == '\'' || c == '\u{2019}';
    let start = text[..at].char_indices().rev().take_while(|(_, c)| is_word(*c)).last().map(|(i, _)| i)?;
    // (an apostrophe at either end is a quote, not part of the word)
    let word = text[start..at].trim_matches(['\'', '\u{2019}']);
    if word.is_empty() {
        return None;
    }
    let lead = text[start..at].len() - text[start..at].trim_start_matches(['\'', '\u{2019}']).len();
    Some(start + lead..start + lead + word.len())
}

/// Whether `at` lies in the prose of a document (for auto-correction while typing). `text` needs
/// to hold only what comes before `at` (and from the start of the document, for a block comment
/// or a code block that opened on an earlier line).
pub fn is_prose_at(text: &str, language_id: &str, at: usize) -> bool {
    if is_prose_language(language_id) && !matches!(language_id, "md" | "tex") {
        return true;
    }
    prose_ranges(text, language_id).iter().any(|r| r.start <= at && at <= r.end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pieces<'a>(text: &'a str, lang: &str) -> Vec<&'a str> {
        prose_ranges(text, lang).into_iter().map(|r| &text[r]).collect()
    }

    #[test]
    fn plain_text_is_checked_whole() {
        assert_eq!(pieces("Hello wrold", ""), ["Hello wrold"]);
        assert_eq!(pieces("# Title", "md"), ["# Title"]);
        assert!(pieces("", "").is_empty());
    }

    #[test]
    fn document_formats_are_checked_throughout() {
        for id in ["", "rst", "adoc", "org", "TXT"] {
            assert_eq!(pieces("Some \"quoted\" text # here", id), ["Some \"quoted\" text # here"], "{id}");
        }
    }

    #[test]
    fn code_is_checked_in_comments_only() {
        let rust = "let x = \"helo world\"; // a coment\n/* blok */ let y = 'c';";
        assert_eq!(pieces(rust, "rs"), [" a coment", " blok "]);
        let py = "x = 'singel' # note\n";
        assert_eq!(pieces(py, "py"), [" note"]);
        // a comment marker inside a string is no comment
        let js = "let u = \"http://exmple.com\"; let s = '/* no */'; // yes";
        assert_eq!(pieces(js, "js"), [" yes"]);
        let esc = r#"s = "a \"quoted\" // wrd" // end"#;
        assert_eq!(pieces(esc, "rs"), [" end"]);
        // a character literal holding a quote opens no string; a lifetime is no quote
        let c = "if (c == '\"') { // quoet\n";
        assert_eq!(pieces(c, "c"), [" quoet"]);
        let life = "fn f<'a>(s: &'a str) {} // lifetyme";
        assert_eq!(pieces(life, "rs"), [" lifetyme"]);
        assert_eq!(pieces("/* a /* b */ c */ x", "rs"), [" a /* b */ c "]);
        // languages without comments, and unknown ones: nothing
        assert!(pieces("some \"text\" here", "csv").is_empty());
        assert!(pieces("some \"text\" here", "xyz").is_empty());
    }

    #[test]
    fn each_language_has_its_comments() {
        assert_eq!(pieces("SELECT 1; -- lne\n/* blk */", "sql"), [" lne", " blk "]);
        assert_eq!(pieces("x = 1 --[[ long\ncoment ]] -- short", "lua"), [" long\ncoment ", " short"]);
        assert_eq!(pieces("let x = (*) 2 3 (* note (* inner *) *)", "ml"), [" note (* inner *) "]);
        assert_eq!(pieces("f x = x -- lne\n{- blk -}", "hs"), [" lne", " blk "]);
        assert_eq!(pieces("<# help #>\n$a = 1 # lne", "ps1"), [" help ", " lne"]);
        assert_eq!(pieces("<p>text</p><!-- note -->", "html"), [" note "]);
        assert_eq!(pieces("a { color: red; } /* why */", "css"), [" why "]);
        // Batch: REM only as a command, :: at the start of a line
        assert_eq!(pieces("REM first\necho REMOVE\n@rem second\n:: third", "bat"), [" first", " second", " third"]);
        assert_eq!(pieces("x = 1 ' note\nRem old", "vb"), [" note", " old"]);
        // the shell's # starts a comment only at the start of a word
        assert_eq!(pieces("echo $# a#b ${#x} # real", "sh"), [" real"]);
        // INI: only at the start of a line
        assert_eq!(pieces("; top\nkey = a;b # c", "ini"), [" top"]);
        // YAML: an apostrophe in a plain value is no quote
        assert_eq!(pieces("title: Don't stop # yes\nurl: 'a#b'", "yaml"), [" yes"]);
        // Ruby's =begin … =end, Perl's POD
        assert_eq!(pieces("x = 1\n=begin\ndocs\n=end\n", "rb"), ["\ndocs\n"]);
        assert_eq!(pieces("my $n = $#a;\n=head1 NAME\n\nText\n=cut\n", "pl"), ["1 NAME\n\nText\n"]);
        // a language without a syntax of its own here: the Language menu's comment
        assert_eq!(pieces("x := 1 % note", "erl"), [" note"]);
    }

    #[test]
    fn docstrings_are_documentation() {
        let py = "def f():\n    \"\"\"Retrun it.\"\"\"\n    s = \"\"\"not # this\"\"\"\n    return r'''raw''' # end";
        assert_eq!(pieces(py, "py"), ["Retrun it.", " end"]);
        let ex = "@doc \"\"\"\nAdds numbrs.\n\"\"\"\ndef add(a, b), do: a + b";
        assert_eq!(pieces(ex, "ex"), ["\nAdds numbrs.\n"]);
        // in Kotlin a triple-quoted string is only a string, read to its end
        assert_eq!(pieces("val s = \"\"\"a // b\n\"\"\" // c", "kt"), [" c"]);
    }

    #[test]
    fn markdown_skips_code_and_markup() {
        let md = "# Titel\n\nSome `codde` and <span class=\"x\">html</span> [lnk](https://exmple.com/a_b \"t\").\n\n\
                  ```rust\nlet idnt = 1; // a coment\n```\n\n```\nraw outptu\n```\n\nEnd.\n";
        let got = pieces(md, "md").concat();
        for w in ["Titel", "Some", "and", "html", "[lnk]", "a coment", "End."] {
            assert!(got.contains(w), "{w} in {got:?}");
        }
        for w in ["codde", "span", "class", "exmple", "idnt", "outptu"] {
            assert!(!got.contains(w), "{w} in {got:?}");
        }
        // an indented code block after a paragraph; a list's continuation is prose
        let md = "Para.\n\n    codde here\n\nAfter.\n\n- item\n\n    more txt\n";
        let got = pieces(md, "md").concat();
        assert!(!got.contains("codde") && got.contains("After.") && got.contains("more txt"), "{got:?}");
        // the front matter is YAML: its comments only
        assert_eq!(pieces("---\ntitle: Hi\n# nte\n---\nBody\n", "md"), [" nte", "Body\n"]);
        // a reference definition's address
        assert_eq!(pieces("[ref]: https://x.org/y \"T\"\nText", "md"), ["[ref]", "\nText"]);
        // an HTML comment is prose, <pre> is not
        assert_eq!(pieces("<!-- nte -->\n<pre>codde</pre> ok", "md"), ["<!-- nte -->\n", " ok"]);
        // a comparison is no tag
        assert_eq!(pieces("if a<b and c>d", "md"), ["if a<b and c>d"]);
    }

    #[test]
    fn latex_skips_commands_and_math() {
        let tex = "\\documentclass{article}\n\\usepackage[utf8]{inputenc}\n\\begin{document}\n\
                   \\section{Introdution} Text with $x^2 + yz$ and \\emph{wrod}.\n\
                   \\begin{figure}[htbp] \\includegraphics[width=5cm]{plot} \\caption{A captoin} \\label{fig:one}\n\
                   \\begin{verbatim}\nverbtm\n\\end{verbatim}\n% a coment\n\\end{document}\n";
        let got = pieces(tex, "tex").concat();
        for w in ["Introdution", "Text with", "wrod", "A captoin", "a coment"] {
            assert!(got.contains(w), "{w} in {got:?}");
        }
        for w in ["documentclass", "article", "utf8", "inputenc", "document", "section", "yz", "htbp", "width", "plot", "fig", "verbtm"] {
            assert!(!got.contains(w), "{w} in {got:?}");
        }
    }

    #[test]
    fn any_text_gives_ranges_in_order_on_character_boundaries() {
        let samples = [
            "",
            "'",
            "\"",
            "`",
            "\\",
            "$",
            "%",
            "<",
            "[",
            "](",
            "/*",
            "(*",
            "{-",
            "--[[",
            "#[",
            "<#",
            "<!--",
            "\"\"\"",
            "'''",
            "```",
            "\\begin{",
            "\\verb",
            "\\begin{verbatim}",
            "$$ x",
            "---\na: 1",
            "=begin",
            "=pod",
            "REM",
            "'\\",
            "'ż'",
            "'\\u{1F600}'",
            "zażółć // gęślą jaźń /* ü */ \"ą\" 'ę' # ł ; ó % ś -- ź\n\tżółw `ć` <ń> [ę](ą) \\ąę{ó} $ś$ '''ł''' \"\"\"ó\n",
        ];
        let ids = crate::language::LANGUAGES.iter().map(|l| l.id).chain(["rst", "xyz"]);
        for id in ids {
            for text in samples {
                let ranges = prose_ranges(text, id);
                let mut last = 0;
                for r in &ranges {
                    assert!(last <= r.start && r.start < r.end && r.end <= text.len(), "{id}: {text:?} {ranges:?}");
                    assert!(text.is_char_boundary(r.start) && text.is_char_boundary(r.end), "{id}: {text:?} {ranges:?}");
                    last = r.end;
                }
                for at in (0..=text.len()).filter(|&i| text.is_char_boundary(i)) {
                    is_prose_at(&text[..at], id, at);
                }
            }
            // and any two of them one after the other
            for a in samples {
                for b in samples {
                    let text = format!("{a}{b}");
                    for r in prose_ranges(&text, id) {
                        assert!(r.start < r.end && text.is_char_boundary(r.start) && text.is_char_boundary(r.end), "{id}: {text:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn some_words_are_left_alone() {
        let t = "HTTP url2 snake_case camelCase https://exmple.com/x user@exmple.com C:\\fodler fine";
        let find = |w: &str| {
            let s = t.find(w).unwrap();
            s..s + w.len()
        };
        for w in ["HTTP", "url2", "snake_case", "camelCase", "exmple", "fodler"] {
            assert!(ignorable(t, &find(w)), "{w}");
        }
        assert!(!ignorable(t, &find("fine")));
    }

    #[test]
    fn link_text_is_not_part_of_its_address() {
        let t = "[recieve](https://exmple.com) (see https://exmple.com)";
        let s = t.find("recieve").unwrap();
        assert!(!ignorable(t, &(s..s + 7)));
        let s = t.rfind("exmple").unwrap();
        assert!(ignorable(t, &(s..s + 6)));
    }

    #[test]
    fn the_word_just_typed() {
        assert_eq!(word_before("the teh ", 7), Some(4..7));
        assert_eq!(word_before("don't ", 5), Some(0..5));
        assert_eq!(word_before("'quoted' ", 8), Some(1..7));
        assert_eq!(word_before("a1 ", 2), None);
        assert_eq!(word_before("zażółć", "zażółć".len()), Some(0.."zażółć".len()));
    }

    #[test]
    fn prose_while_typing() {
        let t = "let a = 1; // teh";
        assert!(is_prose_at(t, "rs", t.len()));
        assert!(!is_prose_at(t, "rs", 4));
        assert!(is_prose_at("anything", "", 3));
        // a string is not prose
        let t = "let s = \"teh";
        assert!(!is_prose_at(t, "rs", t.len() - 3));
        // a block comment opened on an earlier line
        let t = "/* first\nsecond teh";
        assert!(is_prose_at(t, "c", t.len() - 3));
        // a Markdown code block
        let t = "Text\n```py\nx = teh";
        assert!(!is_prose_at(t, "md", t.len() - 3));
        assert!(is_prose_at("Text teh", "md", 5));
    }
}
