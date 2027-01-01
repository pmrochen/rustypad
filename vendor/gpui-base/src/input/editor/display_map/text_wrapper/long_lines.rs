//! rustypad: wrapping a very long line a piece at a time, and what an edit leaves of its rows.
//!
//! Where a row ends depends only on where it starts and on the text right after that, so a line can
//! be wrapped from any row on, and a wrapping that comes to the start of a row it knows is done: the
//! rest is as it was. A line of several megabytes (a minified file, a JSON document without line
//! breaks) therefore takes a few milliseconds of each frame instead of half a second at once, and
//! typing into it wraps only what follows the cursor.

use std::{borrow::Cow, cell::Cell, ops::Range};

use gpui::Pixels;
use ropey::Rope;
use smallvec::SmallVec;
use sum_tree::Bias;

use super::{
    LineItem, estimated_rows,
    wrap_width::{MeasuredWrap, WidthRange},
};
use crate::input::RopeExt;

/// Lines from this many bytes on are wrapped in pieces.
pub(super) const LONG_LINE_BYTES: usize = 64 * 1024;

/// Bytes wrapped at a time: about four milliseconds for text that was never measured.
const PIECE_BYTES: usize = 32 * 1024;

/// Rows that end this close to the end of a piece are wrapped again with the next one: what follows
/// them could still move their end.
const PIECE_MARGIN: usize = 1024;

/// How far a long line is wrapped.
#[derive(Debug, Clone)]
pub(super) struct Partial {
    /// The wrapper's generation that the wrapped rows belong to.
    pub(super) generation: u32,
    /// The rows before this offset are wrapped; the next one starts here. Those from here on stand
    /// as estimates.
    pub(super) to: usize,
    /// The rows that start within this range were wrapped before an edit in front of them. They are
    /// right again once a newly wrapped row starts where one of them does.
    known: Range<usize>,
}

impl LineItem {
    /// A line that waits to be wrapped, with rows of `bytes_per_row` bytes until then.
    pub(super) fn estimated(
        text: &Rope,
        line_start: usize,
        len: usize,
        bytes_per_row: usize,
    ) -> Self {
        Self {
            len,
            indent: 0,
            wrapped_lines: estimated_rows(text, line_start, len, bytes_per_row),
            valid_widths: WidthRange::empty(),
            generation: 0,
            partial: None,
        }
    }

    /// This long line after its bytes `edited` were replaced, `new_len` bytes long now and starting
    /// at `line_start` of `text`: the rows before the edit, and those after it moved.
    pub(super) fn edited(
        &self,
        text: &Rope,
        line_start: usize,
        edited: Range<usize>,
        new_len: usize,
        bytes_per_row: usize,
        generation: u32,
    ) -> Self {
        let moved = |offset: usize| offset + new_len - self.len;
        let rows = &self.wrapped_lines;
        let before = rows.partition_point(|row| row.end <= edited.start);
        let after = rows
            .partition_point(|row| row.start < edited.end)
            .max(before);
        let middle = rows[..before].last().map_or(0, |row| row.end)
            ..rows.get(after).map_or(new_len, |row| moved(row.start));

        let mut wrapped_lines = SmallVec::with_capacity(rows.len() + 1);
        wrapped_lines.extend(rows[..before].iter().cloned());
        if !middle.is_empty() {
            let start = line_start + middle.start;
            wrapped_lines.extend(
                estimated_rows(text, start, middle.len(), bytes_per_row)
                    .into_iter()
                    .map(|row| middle.start + row.start..middle.start + row.end),
            );
        }
        wrapped_lines.extend(
            rows[after..]
                .iter()
                .map(|row| moved(row.start)..moved(row.end)),
        );

        let wrapped_to = match &self.partial {
            None if self.generation == generation => self.len,
            Some(partial) if partial.generation == generation => partial.to,
            _ => 0,
        };
        // The edit can change where the row before it ends, and the first row, without an
        // indentation, can look further ahead than the one after it. So can the last row that is
        // wrapped, when the edit is in the estimated ones after it.
        let wrapped_rows = rows.partition_point(|row| row.start < wrapped_to);
        let to = rows
            .get(before.min(wrapped_rows).saturating_sub(2))
            .map_or(0, |row| row.start)
            .min(wrapped_to);
        // The rows after the edited ones, whose own are only estimated. Another indentation makes
        // all rows after the first one wider or narrower.
        let known = if rows.get(after).is_some_and(|row| row.start < wrapped_to)
            && edited.start > self.indent as usize
        {
            middle.end..moved(wrapped_to)
        } else {
            0..0
        };
        Self {
            len: new_len,
            indent: self.indent,
            wrapped_lines,
            valid_widths: WidthRange::empty(),
            generation: 0,
            partial: Some(Partial {
                generation,
                to,
                known,
            }),
        }
    }

    /// Whether the start of this long line is wrapped already, which is all that a frame needs of
    /// it at once.
    pub(super) fn has_first_piece(&self, generation: u32) -> bool {
        self.partial
            .as_ref()
            .is_some_and(|partial| partial.generation == generation && partial.to > 0)
    }

    /// Wrap the next piece of this long line, which starts at `line_start` of `text`. Returns
    /// whether that was the last one.
    ///
    /// `indent` tells `wrap_line` that it gets the middle of a line, and with how many characters of
    /// indentation its rows are drawn.
    pub(super) fn wrap_piece(
        &mut self,
        text: &Rope,
        line_start: usize,
        wrap_width: Pixels,
        generation: u32,
        indent: &Cell<Option<usize>>,
        wrap_line: &mut dyn FnMut(&str, Pixels, usize) -> MeasuredWrap,
    ) -> bool {
        let partial = self
            .partial
            .take()
            .filter(|partial| partial.generation == generation)
            .unwrap_or(Partial {
                generation,
                to: 0,
                known: 0..0,
            });
        let from = partial.to;
        let mut size = PIECE_BYTES;
        // The offsets where rows start after `from`, and whether the line ends within the piece.
        let (starts, whole) = loop {
            let end = if self.len - from > size {
                text.clip_offset(line_start + from + size, Bias::Left) - line_start
            } else {
                self.len
            };
            let whole = end == self.len;
            let piece = Cow::<str>::from(text.slice(line_start + from..line_start + end));
            indent.set((from > 0).then_some(self.indent as usize));
            let boundaries = wrap_line(&piece, wrap_width, line_start + from).boundaries;
            indent.set(None);
            let kept = if whole {
                boundaries.len()
            } else {
                let limit = piece.len().saturating_sub(PIECE_MARGIN);
                boundaries.partition_point(|boundary| boundary.ix <= limit)
            };
            if kept == 0 && !whole {
                // Rows longer than the piece.
                size *= 2;
                continue;
            }
            if from == 0 {
                self.indent = boundaries
                    .first()
                    .map_or(0, |boundary| boundary.next_indent);
            }
            let starts: Vec<usize> = boundaries[..kept]
                .iter()
                .map(|boundary| from + boundary.ix)
                .collect();
            break (starts, whole);
        };

        let rows = &self.wrapped_lines;
        let known_row = |start: usize| {
            partial
                .known
                .contains(&start)
                .then(|| rows.binary_search_by_key(&start, |row| row.start).ok())
                .flatten()
        };
        let met = starts
            .iter()
            .enumerate()
            .find_map(|(ix, &start)| known_row(start).map(|row| (ix, row)));

        let mut wrapped_lines =
            SmallVec::<[Range<usize>; 1]>::with_capacity(rows.len() + starts.len() + 1);
        wrapped_lines.extend(
            rows[..rows.partition_point(|row| row.start < from)]
                .iter()
                .cloned(),
        );
        let mut start = from;
        for &end in &starts[..met.map_or(starts.len(), |(ix, _)| ix + 1)] {
            wrapped_lines.push(start..end);
            start = end;
        }
        let wrapped_to = if let Some((_, row)) = met {
            wrapped_lines.extend(rows[row..].iter().cloned());
            partial.known.end
        } else if whole {
            wrapped_lines.push(start..self.len);
            self.len
        } else {
            // The old rows from there on, the first one cut, still give about the line's height.
            let rest = rows.partition_point(|row| row.end <= start);
            wrapped_lines.extend(rows[rest..].iter().cloned());
            if let Some(row) = wrapped_lines.iter_mut().find(|row| row.end > start && row.start < start)
            {
                row.start = start;
            }
            start
        };
        self.wrapped_lines = wrapped_lines;
        self.valid_widths = WidthRange::empty();
        if wrapped_to >= self.len {
            self.generation = generation;
            return true;
        }
        self.generation = 0;
        self.partial = Some(Partial {
            generation,
            to: wrapped_to,
            known: if met.is_some() { 0..0 } else { partial.known },
        });
        false
    }
}
