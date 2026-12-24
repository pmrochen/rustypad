//! What takes a PDF's reader from one place to another: the links on its pages and the outline of its
//! headings (the bookmarks beside the pages).

use std::collections::HashMap;
use std::sync::Arc;

use pdf_writer::types::{ActionType, AnnotationType};
use pdf_writer::{Finish as _, Pdf, Rect, Ref, Str, TextStr};
use rp_core::print::{Item, Link, MM_PER_PT};

/// The room left above a place that is gone to, in points.
const ABOVE: f32 = 6.;

/// A place on a page: the page's number and the height from its bottom, in points.
type Spot = (usize, f32);

struct Heading {
    level: u8,
    title: Arc<str>,
    at: Spot,
}

/// Where everything is that is gone to, read from all the sheets before the first is written: a link
/// may lead to a later page.
pub struct Nav {
    places: HashMap<usize, Spot>,
    headings: Vec<Heading>,
}

impl Nav {
    /// `height` is the sheets', in points.
    pub fn new(sheets: &[Vec<Item>], height: f32) -> Self {
        let mut this = Self { places: HashMap::new(), headings: Vec::new() };
        for (page, sheet) in sheets.iter().enumerate() {
            let at = |y: f32| (page, (height - y / MM_PER_PT + ABOVE).min(height));
            for item in sheet {
                match item {
                    Item::Place { y, at: place } => {
                        this.places.entry(*place).or_insert(at(*y));
                    }
                    Item::Heading { y, level, title } => {
                        this.headings.push(Heading { level: *level, title: title.clone(), at: at(*y) });
                    }
                    _ => {}
                }
            }
        }
        this
    }

    /// Writes the sheet's links and gives their ids for its page.
    pub fn links(&self, pdf: &mut Pdf, sheet: &[Item], height: f32, pages: &[Ref], next: &mut impl FnMut() -> Ref) -> Vec<Ref> {
        let mut out = Vec::new();
        for item in sheet {
            let Item::Link { rect: r, to } = item else { continue };
            // (a place on a page that is not in the job leads nowhere)
            let place = match to {
                Link::Uri(_) => None,
                Link::Place(p) if self.places.contains_key(p) => self.places.get(p),
                Link::Place(_) | Link::Dead => continue,
            };
            let id = next();
            let mut link = pdf.annotation(id);
            let (x, y) = (r.x / MM_PER_PT, height - r.y / MM_PER_PT);
            link.subtype(AnnotationType::Link).rect(Rect::new(x, y - r.h / MM_PER_PT, x + r.w / MM_PER_PT, y));
            link.border(0., 0., 0., None);
            let mut action = link.action();
            match (to, place) {
                (Link::Uri(uri), _) => {
                    action.action_type(ActionType::Uri).uri(Str(uri.as_bytes()));
                }
                (_, Some(&(page, top))) => {
                    action.action_type(ActionType::GoTo).destination().page(pages[page]).xyz(0., top, None);
                }
                _ => {}
            }
            action.finish();
            link.finish();
            out.push(id);
        }
        out
    }

    /// Writes the headings as the outline and gives its id, if there are any.
    pub fn outline(&self, pdf: &mut Pdf, pages: &[Ref], next: &mut impl FnMut() -> Ref) -> Option<Ref> {
        if self.headings.is_empty() {
            return None;
        }
        let (parents, children, top) = tree(&self.headings.iter().map(|h| h.level).collect::<Vec<_>>());
        let root = next();
        let ids: Vec<Ref> = self.headings.iter().map(|_| next()).collect();
        for (i, h) in self.headings.iter().enumerate() {
            let siblings = parents[i].map_or(&top, |p| &children[p]);
            let place = siblings.partition_point(|&s| s < i);
            let mut item = pdf.outline_item(ids[i]);
            item.title(TextStr(&h.title)).parent(parents[i].map_or(root, |p| ids[p]));
            if place > 0 {
                item.prev(ids[siblings[place - 1]]);
            }
            if let Some(&n) = siblings.get(place + 1) {
                item.next(ids[n]);
            }
            if let (Some(&first), Some(&last)) = (children[i].first(), children[i].last()) {
                // (the first two levels are seen at once; negative: closed)
                let n = children[i].len() as i32;
                item.first(ids[first]).last(ids[last]).count(if parents[i].is_none() { n } else { -n });
            }
            item.dest().page(pages[h.at.0]).xyz(0., h.at.1, None);
        }
        let seen = top.len() + top.iter().map(|&t| children[t].len()).sum::<usize>();
        pdf.outline(root).first(ids[top[0]]).last(ids[top[top.len() - 1]]).count(seen as i32);
        Some(root)
    }
}

/// Each heading's parent (the last one before it of a higher level) and children, and those that have
/// no parent.
#[allow(clippy::type_complexity)]
fn tree(levels: &[u8]) -> (Vec<Option<usize>>, Vec<Vec<usize>>, Vec<usize>) {
    let (mut parents, mut children, mut top) = (Vec::new(), vec![Vec::new(); levels.len()], Vec::new());
    let mut open: Vec<usize> = Vec::new();
    for (i, level) in levels.iter().enumerate() {
        while open.last().is_some_and(|&o| levels[o] >= *level) {
            open.pop();
        }
        let parent = open.last().copied();
        parent.map_or(&mut top, |p| &mut children[p]).push(i);
        parents.push(parent);
        open.push(i);
    }
    (parents, children, top)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headings_nest_by_their_levels() {
        // (a level left out does not matter, nor a document that starts with a lower one)
        let (parents, children, top) = tree(&[3, 1, 2, 4, 2, 1]);
        assert_eq!(parents, [None, None, Some(1), Some(2), Some(1), None]);
        assert_eq!(children[1], [2, 4]);
        assert_eq!(top, [0, 1, 5]);
    }
}
