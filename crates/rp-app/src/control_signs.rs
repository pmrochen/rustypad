//! Signs for the characters that would spoil a line: a form feed (old source files have them between their
//! parts), a vertical tab and a next-line character (U+0085). DirectWrite begins a new line at each, so the rest
//! of the editor's line was drawn over its start (GPUI replaces only U+2028 and U+2029).
//!
//! Each gets a small sign, ␌, ␋ or ␤, as one of the editor's inlay hints: these are drawn between the
//! characters without being part of the text, and the editor draws what is before and after one apart, which is
//! what keeps the rest of the line in its place.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::component::input::{EditorState, InlayHintProvider};
use gpui_kit::{App, AppContext as _, Task, Window};
use lsp_types::{InlayHint, InlayHintKind, InlayHintLabel, Position};
use ropey::{LineType, Rope};

/// A binary file can have any number of them, and the editor wraps the lines with a sign again at once (20,000 took
/// some seconds), which is slow for a line with one: only so many signs, in lines of so many bytes together, and none
/// in a very long line. What comes after them is drawn as it comes.
const MAX_SIGNS: usize = 2_000;
const MAX_BYTES: usize = 128 * 1024;
const MAX_LINE: usize = 16 * 1024;

/// Gives an editor the signs.
pub fn in_editor(editor: &mut EditorState) {
    editor.lsp_mut().inlay_hint_provider = Some(Rc::new(Signs::default()));
}

#[derive(Default)]
struct Signs {
    /// The editor has some. A text without any, as nearly all are, is then left alone.
    shown: Rc<Cell<bool>>,
}

impl InlayHintProvider for Signs {
    fn inlay_hints(&self, text: &Rope, _: Range<usize>, _: &mut Window, cx: &mut App) -> Task<anyhow::Result<Vec<InlayHint>>> {
        let (text, shown) = (text.clone(), self.shown.clone());
        let found = cx.background_spawn(async move { find(&text) });
        cx.spawn(async move |_| {
            let signs = found.await;
            // (an error leaves the editor as it is, without drawing it again after each pause in typing)
            if signs.is_empty() && !shown.replace(false) {
                anyhow::bail!("no signs, as before");
            }
            shown.set(!signs.is_empty());
            Ok(signs.into_iter().map(|(at, sign)| hint(at, sign)).collect())
        })
    }
}

fn hint(position: Position, sign: &'static str) -> InlayHint {
    InlayHint {
        position,
        label: InlayHintLabel::String(sign.into()),
        // (the cursor after the character is drawn after its sign)
        kind: Some(InlayHintKind::PARAMETER),
        text_edits: None,
        tooltip: None,
        padding_left: None,
        padding_right: None,
        data: None,
    }
}

/// The places after these characters, each with its sign.
fn find(text: &Rope) -> Vec<(Position, &'static str)> {
    let mut out = Vec::new();
    let (mut start, mut last_line, mut bytes) = (0, None, 0);
    for chunk in text.chunks() {
        for (i, byte) in chunk.bytes().enumerate() {
            // (U+0085 is C2 85; a chunk never ends within a character)
            let sign = match byte {
                0x0b => "␋",
                0x0c => "␌",
                0x85 if chunk.as_bytes()[i - 1] == 0xc2 => "␤",
                _ => continue,
            };
            let after = start + i + 1;
            let line = text.byte_to_line_idx(after, LineType::LF);
            let from = text.line_to_byte_idx(line, LineType::LF);
            let long = text.line(line, LineType::LF).len();
            if long > MAX_LINE {
                continue;
            }
            if last_line.replace(line) != Some(line) {
                bytes += long;
                if bytes > MAX_BYTES {
                    return out;
                }
            }
            let column = text.byte_to_char_idx(after) - text.byte_to_char_idx(from);
            out.push((Position::new(line as u32, column as u32), sign));
            if out.len() == MAX_SIGNS {
                return out;
            }
        }
        start += chunk.len();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_are_after_their_characters() {
        let at = |text: &str| find(&Rope::from_str(text)).into_iter().map(|(p, sign)| (p.line, p.character, sign)).collect::<Vec<_>>();
        assert_eq!(at("zażółć\u{c}b\n\u{b}c\u{85}d"), [(0, 7, "␌"), (1, 1, "␋"), (1, 3, "␤")]);
        // (other characters whose last byte is 85: "Å", "…" has it in the middle)
        assert_eq!(at("Å … \u{2005} \t\r"), []);
        assert_eq!(at(&"\u{c}\n".repeat(MAX_SIGNS + 5)).len(), MAX_SIGNS);
        let binary = format!("{}\u{b}\n", "x".repeat(1023)).repeat(1000);
        assert_eq!(at(&binary).len(), 127);
        assert_eq!(at(&format!("{}\u{c}x\n\u{c}", "x".repeat(MAX_LINE))), [(1, 1, "␌")]);
        // (over more than one of the rope's chunks)
        let long = format!("{}\n{}\u{c}x", "ą".repeat(5000), "ą".repeat(3000));
        assert_eq!(at(&long), [(1, 3001, "␌")]);
    }
}
