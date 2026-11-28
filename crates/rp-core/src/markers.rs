//! Change markers in the line-number gutter (Notepad Pro's "markers"): which lines were added,
//! changed or removed since the file was opened or last saved.

use similar::{DiffTag, TextDiff};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Added,
    Modified,
    /// Lines were removed just above this line (the marker sits on the line after the gap).
    Removed,
}

/// Documents larger than this are not diffed (markers are simply not shown).
pub const MAX_BYTES: usize = 2_000_000;

/// (0-based line in `current`, change) for every marked line, in order.
pub fn diff(baseline: &str, current: &str) -> Vec<(usize, Change)> {
    if baseline == current || baseline.len().max(current.len()) > MAX_BYTES {
        return Vec::new();
    }
    let d = TextDiff::configure().timeout(std::time::Duration::from_millis(80)).diff_lines(baseline, current);
    let total = current.lines().count().max(1);
    let mut out = Vec::new();
    for op in d.ops() {
        let (tag, old, new) = op.as_tag_tuple();
        match tag {
            DiffTag::Equal => {}
            DiffTag::Insert => out.extend(new.map(|l| (l, Change::Added))),
            DiffTag::Delete => {
                let _ = old;
                out.push((new.start.min(total - 1), Change::Removed));
            }
            DiffTag::Replace => {
                let changed = old.len().min(new.len());
                out.extend(new.clone().take(changed).map(|l| (l, Change::Modified)));
                out.extend(new.skip(changed).map(|l| (l, Change::Added)));
            }
        }
    }
    out.sort_by_key(|(l, _)| *l);
    out.dedup_by_key(|(l, _)| *l);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn added_modified_removed() {
        assert!(diff("a\nb", "a\nb").is_empty());
        assert_eq!(diff("a\nb", "a\nx\nb"), [(1, Change::Added)]);
        assert_eq!(diff("a\nb\nc", "a\nB\nc"), [(1, Change::Modified)]);
        assert_eq!(diff("a\nb\nc", "a\nc"), [(1, Change::Removed)]);
        assert_eq!(diff("", "new"), [(0, Change::Added)]);
    }
}
