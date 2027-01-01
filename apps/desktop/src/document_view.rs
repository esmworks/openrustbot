//! A Markdown file drawn as the page it describes, as a bot's reply is: shown as it is written, a report's tables are
//! rows of pipes and its links whole addresses. One that can't be read so is left to the page of its plain words.

use std::sync::Arc;

use rune::{El, ScrollSpec, col};
use session_view::palette::Pal;

use crate::Host;

/// The most of a file drawn, in bytes: all of it is laid out at once, and a longer one would scroll in jerks.
const DOCUMENT_MAX: usize = 256 * 1024;
/// The widest its lines run, past which the eye loses the next one's start.
const LINE_W: f32 = 820.0;
const MARGIN: f32 = 24.0;

/// A Markdown file's words.
pub fn words(bytes: Vec<u8>) -> anyhow::Result<Arc<str>> {
    anyhow::ensure!(bytes.len() <= DOCUMENT_MAX, "the file is too large to draw here");
    let words = String::from_utf8(bytes)?;
    // The mark some programs start a file with would hide its first heading.
    let words = words.trim_start_matches('\u{feff}');
    anyhow::ensure!(!words.trim().is_empty(), "the file holds no words");
    Ok(words.into())
}

/// The file's page, in a place `width` wide.
pub fn view(p: &Pal, words: &Arc<str>, width: f32) -> El {
    let room = (width - 2.0 * MARGIN).clamp(0.0, LINE_W);
    // Keyed by the file, so another one starts at its top.
    col()
        .key(format!("document-{:x}", words.as_ptr() as usize))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(
            col().key("document-page").w_full().items_center().padding(MARGIN).child(
                // One selection, so a drag runs from a paragraph into the next.
                col()
                    .key("document-words")
                    .w(room)
                    .selection_group(true)
                    .child(session_view::style::markdown_document::<Host>(p, words, room)),
            ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_broken_at_its_writers_width_runs_on_and_one_broken_on_purpose_does_not() {
        use rune_kit::markdown::{Block, parse_with};
        let blocks = parse_with("one\ntwo  \nthree\\\nfour\n\nfive", session_view::style::DOCUMENT_DIALECT);
        let [Block::Para(first), Block::Para(second)] = blocks.as_slice() else { panic!("{blocks:?}") };
        assert_eq!((first.text.as_str(), second.text.as_str()), ("one two\nthree\nfour", "five"));
    }

    #[test]
    fn a_file_that_is_no_page_is_left_to_its_plain_words() {
        assert_eq!(words("\u{feff}# Plan".into()).ok().as_deref(), Some("# Plan"));
        assert!(words(b" \n".to_vec()).is_err());
        assert!(words(vec![0xff, 0xfe, 0x41, 0x00]).is_err());
        assert!(words(vec![b'a'; DOCUMENT_MAX + 1]).is_err());
    }
}
