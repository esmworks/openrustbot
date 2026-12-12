//! What a chat shows of a bot's turn: its words, the cards it put to the person and the files it sent. The tool calls
//! and the thinking are how it worked, so they are folded away; one press on "Tüm konuşma" under the reply opens the
//! whole turn, and the choice is kept for that turn while the app runs. A preference on this computer opens every
//! turn. The words a bot writes between its tool calls stay, each in its own bubble: in a long turn they are what the
//! person hears from it before the answer.

use protocol::Part;

/// Which parts of a turn stay when it is folded.
pub fn kept(parts: &[Part], _running: bool) -> Vec<bool> {
    parts.iter().map(|p| matches!(p, Part::Card { .. } | Part::File { .. } | Part::Text { .. })).collect()
}

/// Whether folding hides anything worth opening: a tool call, or thinking with words.
pub fn hides(parts: &[Part], running: bool) -> bool {
    let keep = kept(parts, running);
    parts.iter().zip(&keep).any(|(p, k)| {
        !k && match p {
            Part::Tool { .. } => true,
            Part::Thought { text, .. } => !text.trim().is_empty(),
            _ => false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::ToolStatus;

    fn text(t: &str) -> Part {
        Part::Text { text: t.into() }
    }
    fn tool() -> Part {
        Part::Tool { id: "t".into(), name: "Bash".into(), status: ToolStatus::Completed, title: None, error: None }
    }
    fn thought(t: &str) -> Part {
        Part::Thought { text: t.into(), started_at: 1, ended_at: Some(2) }
    }

    #[test]
    fn a_turn_without_work_is_all_answer() {
        let parts = [text("Merhaba"), Part::Card { id: "c".into() }];
        assert_eq!(kept(&parts, false), [true, true]);
        assert!(!hides(&parts, false));
    }

    #[test]
    fn work_folds_and_the_words_between_it_stay() {
        let parts = [thought("düşünüyor"), text("Bakıyorum."), tool(), text("Disk %96 dolu"), Part::Card { id: "c".into() }];
        assert_eq!(kept(&parts, false), [false, true, false, true, true]);
        assert_eq!(kept(&parts, true), [false, true, false, true, true]);
        assert!(hides(&parts, false));
    }

    #[test]
    fn a_thought_without_words_is_not_worth_opening() {
        assert!(!hides(&[thought(" "), text("Tamam")], false));
    }
}
