//! Works out how a file is indented (tabs, or 2 / 4 / 8 spaces), as Notepad Pro's indent guides
//! and VS Code's `detectIndentation` do.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Indentation {
    pub tabs: bool,
    /// Columns per level.
    pub width: u8,
}

/// `None` when the text has too few indented lines to tell.
pub fn detect(text: &str) -> Option<Indentation> {
    let (mut tab_lines, mut space_lines) = (0usize, 0usize);
    // how often each step between consecutive space indents occurs
    let mut steps = [0usize; 9];
    let mut prev = 0usize;
    for line in text.lines().take(10_000) {
        if line.trim().is_empty() {
            continue;
        }
        let lead = &line[..line.len() - line.trim_start().len()];
        if lead.starts_with('\t') {
            tab_lines += 1;
            continue;
        }
        let n = lead.chars().take_while(|c| *c == ' ').count();
        if n > 0 {
            space_lines += 1;
        }
        let step = n.abs_diff(prev);
        if (2..=8).contains(&step) {
            steps[step] += 1;
        }
        prev = n;
    }
    if tab_lines + space_lines < 2 {
        return None;
    }
    if tab_lines > space_lines {
        return Some(Indentation { tabs: true, width: 4 });
    }
    let width = [2usize, 4, 8, 3, 6, 5, 7].into_iter().max_by_key(|w| (steps[*w], usize::from(*w == 4)))?;
    (steps[width] > 0).then_some(Indentation { tabs: false, width: width as u8 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_and_tabs() {
        assert_eq!(detect("a\n  b\n    c\n  d\n"), Some(Indentation { tabs: false, width: 2 }));
        assert_eq!(detect("a\n    b\n        c\n    d\n"), Some(Indentation { tabs: false, width: 4 }));
        assert_eq!(detect("a\n\tb\n\t\tc\n"), Some(Indentation { tabs: true, width: 4 }));
        assert_eq!(detect("plain\ntext\n"), None);
    }
}
