//! An answer cut into the pieces a chat app takes in one message, and how far one cut off part way got, so it goes on
//! from the next piece instead of from its start.

/// Text cut into pieces of at most `max` characters, at a line break where one is near.
pub(crate) fn pieces(text: &str, max: usize) -> Vec<String> {
    pieces_in(text, max, |_| 1)
}

/// Text cut into pieces of at most `max`, each character weighing `size`, at a line break where one is near. A
/// code block cut in two is closed at the end of one piece and opened again, with its own fence line, at the start
/// of the next, so neither half shows as plain text with stray backticks.
pub(crate) fn pieces_in(text: &str, max: usize, size: impl Fn(char) -> usize) -> Vec<String> {
    // Room for the closing fence and the fence line opened again.
    const ROOM: usize = 24;
    let budget = if text.contains("```") { max.saturating_sub(ROOM) } else { max }.max(1);
    let mut out = vec![];
    let mut rest = text.trim();
    let mut open: Option<String> = None;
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
        let mut fence = open.clone();
        for line in body.lines() {
            let line = line.trim_start();
            if line.starts_with("```") {
                fence = match fence {
                    Some(_) => None,
                    None => Some(line.chars().take(16).collect()),
                };
            }
        }
        let mut piece = open.as_ref().map(|f| format!("{f}\n")).unwrap_or_default();
        piece.push_str(body);
        if fence.is_some() {
            piece.push_str("\n```");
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

/// How many pieces of a long answer went before one did not, by place and message: the answer is sent again from the next
/// piece, not from its start, so the person does not read its beginning twice. In memory only, so a restart in
/// between sends it whole again.
static PIECES_SENT: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, usize>>> = std::sync::LazyLock::new(Default::default);

/// The pieces that went already of the answer `cut` names (its place and message).
pub(crate) fn sent(cut: &str) -> usize {
    PIECES_SENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(cut).copied().unwrap_or(0)
}

/// Notes that `sent` pieces of the answer `cut` names went before one did not; `None` once it went whole.
pub(crate) fn note(cut: &str, sent: Option<usize>) {
    let mut map = PIECES_SENT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    match sent {
        Some(n) if n > 0 => {
            // Answers that never go are dropped from the chat app after a while; their counts are kept in bounds.
            if map.len() >= 1000 {
                map.clear();
            }
            map.insert(cut.to_owned(), n);
        }
        _ => {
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
    fn an_emoji_weighs_two_for_telegram() {
        let got = pieces_in(&"😀".repeat(30), 20, char::len_utf16);
        assert_eq!(got.len(), 3);
        assert!(got.iter().all(|p| p.encode_utf16().count() <= 20));
    }
}
