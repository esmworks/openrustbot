//! An answer cut into the pieces a chat app takes in one message, and how far one cut off part way got, so it goes on
//! from the next piece instead of from its start.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{LazyLock, Mutex, PoisonError};

/// Characters of a code block's language kept when it is opened again in the next piece.
const LANGUAGE_KEPT: usize = 13;

/// Text cut into pieces of at most `max` characters, at a line break where one is near.
pub(crate) fn pieces(text: &str, max: usize) -> Vec<String> {
    pieces_in(text, max, |_| 1)
}

/// The start of `text`, each character weighing `size`, as much of it as weighs at most `max`: for a message that is
/// not cut into pieces, such as a question with buttons.
pub(crate) fn head(text: &str, max: usize, size: impl Fn(char) -> usize) -> String {
    let mut used = 0;
    text.chars()
        .take_while(|&c| {
            used += size(c);
            used <= max
        })
        .collect()
}

/// A code block's opening fence: how many backticks open it, and the fence line written again when the block goes on
/// in the next piece.
struct Fence {
    ticks: usize,
    line: String,
}

impl Fence {
    /// The fence `line` opens, if it opens one: three backticks or more, and none in the words after them, as Markdown
    /// has it, so inline code at the start of a line is not taken for a code block.
    fn opened_by(line: &str) -> Option<Fence> {
        let (ticks, after) = backticks(line);
        let language: String = after.trim().chars().take(LANGUAGE_KEPT).collect();
        (ticks >= 3 && !after.contains('`')).then(|| Fence { ticks, line: format!("{}{language}", "`".repeat(ticks)) })
    }

    /// Whether `line` closes this block: as many backticks or more, and nothing after them. A shorter run, or one with a
    /// language after it, is the block's own text, as in a Markdown example shown inside a four-backtick block.
    fn closed_by(&self, line: &str) -> bool {
        let (ticks, after) = backticks(line);
        ticks >= self.ticks && after.trim().is_empty()
    }

    fn close(&self) -> String {
        "`".repeat(self.ticks)
    }
}

/// The backticks that start `line` after its indent, and the rest of it.
fn backticks(line: &str) -> (usize, &str) {
    let line = line.trim_start();
    let after = line.trim_start_matches('`');
    (line.len() - after.len(), after)
}

/// Text cut into pieces of at most `max`, each character weighing `size`, at a line break where one is near. A
/// code block cut in two is closed at the end of one piece and opened again, with its own fence line, at the start
/// of the next, so neither half shows as plain text with stray backticks.
pub(crate) fn pieces_in(text: &str, max: usize, size: impl Fn(char) -> usize) -> Vec<String> {
    // Room for the closing fence and the fence line opened again, as long as the longest fence; never more than half a
    // piece, so a line of many backticks does not leave the words no room.
    let ticks = text.lines().map(|l| backticks(l).0).filter(|&t| t >= 3).max();
    let room = ticks.map_or(0, |t| (2 * t + 2 + LANGUAGE_KEPT).min(max / 2));
    let budget = max.saturating_sub(room).max(1);
    let mut out = vec![];
    let mut rest = text.trim();
    let mut open: Option<Fence> = None;
    while !rest.is_empty() {
        let mut used = 0;
        let mut end = rest.len();
        for (i, c) in rest.char_indices() {
            used += size(c);
            if used > budget {
                end = i;
                break;
            }
        }
        if end == 0 {
            end = rest.chars().next().map_or(rest.len(), char::len_utf8);
        }
        let cut = if end == rest.len() {
            end
        } else {
            rest[..end].rfind('\n').filter(|&i| i > end / 2).unwrap_or(end)
        };
        let body = rest[..cut].trim_end();
        let mut piece = open.as_ref().map(|f| format!("{}\n", f.line)).unwrap_or_default();
        let mut fence = open;
        for line in body.lines() {
            fence = match fence {
                Some(f) if f.closed_by(line) => None,
                Some(f) => Some(f),
                None => Fence::opened_by(line),
            };
        }
        piece.push_str(body);
        if let Some(f) = &fence {
            piece.push('\n');
            piece.push_str(&f.close());
        }
        if !body.is_empty() {
            out.push(piece);
        }
        rest = &rest[cut..];
        // Inside a code block the next line keeps its indent.
        rest = if fence.is_some() { rest.strip_prefix('\n').unwrap_or(rest) } else { rest.trim_start() };
        open = fence;
    }
    out
}

/// Of a long answer that went part way, by place and message: how many pieces went before one did not, and a digest
/// of those pieces. The answer is sent again from the next piece, not from its start, so the person does not read its
/// beginning twice; only while its first pieces are still the ones that went, so a changed answer is not sent with a
/// part left out. In memory only, so a restart in between sends it whole again.
static PIECES_SENT: LazyLock<Mutex<HashMap<String, (u64, usize)>>> = LazyLock::new(Default::default);

fn digest(pieces: &[String]) -> u64 {
    let mut hasher = DefaultHasher::new();
    pieces.hash(&mut hasher);
    hasher.finish()
}

/// How many of `pieces`, the answer `cut` names (its place and message), went already.
pub(crate) fn sent(cut: &str, pieces: &[String]) -> usize {
    match PIECES_SENT.lock().unwrap_or_else(PoisonError::into_inner).get(cut) {
        Some(&(went, n)) if pieces.get(..n).is_some_and(|first| digest(first) == went) => n,
        _ => 0,
    }
}

/// Notes that the first `sent` of `pieces`, the answer `cut` names, went before one did not; `None` once it went whole.
pub(crate) fn note(cut: &str, pieces: &[String], sent: Option<usize>) {
    let mut map = PIECES_SENT.lock().unwrap_or_else(PoisonError::into_inner);
    match sent.and_then(|n| pieces.get(..n)).filter(|first| !first.is_empty()) {
        Some(first) => {
            // Answers that never go are dropped from the chat app after a while; their counts are kept in bounds.
            if map.len() >= 1000 {
                map.clear();
            }
            map.insert(cut.to_owned(), (digest(first), first.len()));
        }
        None => {
            map.remove(cut);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_is_cut_at_line_breaks() {
        let text = format!("{}\n{}", "a".repeat(30), "b".repeat(30));
        assert_eq!(pieces(&text, 40), vec!["a".repeat(30), "b".repeat(30)]);
        assert_eq!(pieces(&"ç".repeat(25), 10).len(), 3);
        assert!(pieces("  ", 10).is_empty());
    }

    #[test]
    fn a_code_block_cut_in_two_is_closed_and_opened_again() {
        let code: Vec<String> = (0..20).map(|i| format!("    line {i:02}")).collect();
        let text = format!("Here:\n```rust\n{}\n```\nDone.", code.join("\n"));
        let got = pieces(&text, 120);
        assert!(got.len() > 1, "{got:?}");
        for piece in &got {
            assert!(piece.chars().count() <= 120, "{piece:?}");
            assert_eq!(piece.matches("```").count() % 2, 0, "every piece closes what it opens: {piece:?}");
        }
        assert!(got[1].starts_with("```rust\n    line"), "the second piece opens the block again, indent kept: {:?}", got[1]);
        let joined = got.join("\n");
        for line in &code {
            assert!(joined.contains(line.as_str()), "{line} is kept");
        }
    }

    #[test]
    fn a_fence_inside_a_longer_one_is_the_blocks_own_text() {
        let lines: Vec<String> = (0..20).map(|i| format!("line {i:02}")).collect();
        let text = format!("Write it so:\n````md\n```rust\nfn a() {{}}\n```\n{}\n````\nDone.", lines.join("\n"));
        let got = pieces(&text, 80);
        assert!(got.len() > 2, "{got:?}");
        for piece in &got {
            assert!(piece.chars().count() <= 80, "{piece:?}");
        }
        for piece in got.iter().skip(1).take(got.len() - 2) {
            assert!(piece.starts_with("````md\n") && piece.ends_with("\n````"), "the outer block goes on in each piece: {piece:?}");
        }
        assert!(got[0].contains("```rust\nfn a() {}\n```\n") && got[0].ends_with("\n````"), "the inner block stays text of the outer: {got:?}");
        assert!(got.last().is_some_and(|p| p.starts_with("````md\n") && p.ends_with("line 19\n````\nDone.")), "{got:?}");
        // Inline code at the start of a line opens no block.
        assert_eq!(pieces("```x``` is inline\nmore", 100), vec!["```x``` is inline\nmore"]);
    }

    #[test]
    fn an_emoji_weighs_two_for_telegram() {
        let got = pieces_in(&"😀".repeat(30), 20, char::len_utf16);
        assert_eq!(got.len(), 3);
        assert!(got.iter().all(|p| p.encode_utf16().count() <= 20));
        assert_eq!(head(&"😀".repeat(30), 21, char::len_utf16), "😀".repeat(10));
        assert_eq!(head("short", 21, char::len_utf16), "short");
    }

    #[test]
    fn a_cut_off_answer_goes_on_only_while_its_start_is_the_same() {
        let cut = "test:a_cut_off_answer_goes_on";
        let first: Vec<String> = ["one", "two", "three"].map(String::from).to_vec();
        note(cut, &first, Some(2));
        assert_eq!(sent(cut, &first), 2);
        let end_changed: Vec<String> = ["one", "two", "three, in other words"].map(String::from).to_vec();
        assert_eq!(sent(cut, &end_changed), 2, "the pieces that went are the same");
        let start_changed: Vec<String> = ["one, and more", "two", "three"].map(String::from).to_vec();
        assert_eq!(sent(cut, &start_changed), 0, "what went is not these pieces: it goes whole");
        assert_eq!(sent(cut, &first[..1]), 0, "fewer pieces than went");
        note(cut, &first, None);
        assert_eq!(sent(cut, &first), 0);
    }
}
