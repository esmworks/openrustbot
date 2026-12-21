//! What the bot answered in a talk, as a card below it: the voice says an answer in short and once, and this is where
//! a name, a number or a list of it can be read. It goes when the next request is made, or when it is closed.

use super::{Island, menu, pressed, quiet_button, round_button, style};
use crate::shell::X;
use crate::text::t;
use protocol::{Author, ChatMessage, Part};
use rune::{Color, El, col, row, spacer, text};

/// The most of an answer the card shows, in characters; the whole of it is in the chat.
const SHOWN: usize = 700;

/// The words of the bot's answer to the message `asked`, among the chat's messages; none when it has none.
pub(super) fn to(messages: &[ChatMessage], asked: &str) -> Option<String> {
    let at = messages.iter().position(|m| m.id == asked)?;
    let after = messages.get(at + 1..)?;
    // Up to the person's next message: what comes after that answers it.
    let mine = after.iter().take_while(|m| !matches!(m.author, Author::Person { .. })).filter(|m| m.event.is_none());
    let mut words: Vec<&str> = Vec::new();
    for part in mine.flat_map(|m| &m.parts) {
        match part {
            Part::Text { text } if !text.trim().is_empty() => words.push(text),
            // What it wrote before a step tells of the step, not the answer.
            Part::Tool { .. } => words.clear(),
            _ => {}
        }
    }
    let words = readable(&words.join("\n\n"));
    (!words.is_empty()).then_some(words)
}

/// An answer's Markdown as plain lines: a list keeps its lines, a table its cells, code goes; cut to what is shown.
fn readable(markdown: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut code = false;
    for line in markdown.lines() {
        let line = line.trim();
        if line.starts_with("```") || line.starts_with("~~~") {
            code = !code;
            continue;
        }
        let rule = !line.is_empty() && line.chars().all(|c| matches!(c, '-' | '|' | ':' | ' ' | '*' | '_'));
        if code || rule {
            continue;
        }
        // A star that starts a list's line is its mark; any other is emphasis.
        let line = line.strip_prefix("* ").map_or_else(|| line.to_owned(), |item| format!("- {item}"));
        let line = crate::actions::unlink(&line).replace(['*', '`'], "");
        let line = line.trim().trim_start_matches(['#', '>']).trim();
        let line = match line.strip_prefix('|') {
            Some(cells) => cells.split('|').map(str::trim).filter(|c| !c.is_empty()).collect::<Vec<_>>().join(" · "),
            None => line.strip_prefix("- ").map_or_else(|| line.to_owned(), |item| format!("• {item}")),
        };
        // One empty line between two parts, none at the start.
        if !line.is_empty() || lines.last().is_some_and(|l| !l.is_empty()) {
            lines.push(line);
        }
    }
    let whole = lines.join("\n").trim().to_owned();
    if whole.chars().count() <= SHOWN {
        return whole;
    }
    let cut: String = whole.chars().take(SHOWN).collect();
    let end = cut.rfind(char::is_whitespace).unwrap_or(cut.len());
    format!("{} …", cut.get(..end).unwrap_or(&cut).trim_end())
}

/// The answer's card.
pub(super) fn view(chat: &str, words: &str) -> El {
    let chat = chat.to_owned();
    let close = round_button("island-answer-close", &X, t!("island_later").into()).on_press(pressed(|st: &mut Island, _| {
        st.read = st.feed.answer.as_ref().map(|(asked, _)| asked.clone());
    }));
    let foot = row()
        .w_full()
        .center_y()
        .child(quiet_button("island-answer-open", t!("island_open").into()).on_press(pressed(move |st: &mut Island, _| st.open_in_app(chat.clone()))))
        .child(spacer())
        .child(close);
    let body = col()
        .key("island-answer")
        .w_full()
        .child(col().w_full().px(16.0).pt(14.0).pb(6.0).child(text(words.to_owned()).font(style(14.0, 400.0)).color(Color::WHITE).wrap()))
        .child(col().w_full().px(8.0).pb(8.0).child(foot));
    menu::dropped("island-answer-card", menu::MENU_WIDTH).child(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{MessageStatus, ToolStatus};

    fn message(id: &str, author: Author, parts: Vec<Part>) -> ChatMessage {
        ChatMessage {
            id: id.into(),
            chat: "c".into(),
            author,
            parts,
            created_at: 0,
            turn: None,
            client_nonce: None,
            status: MessageStatus::Done,
            error: None,
            reaction: None,
            reply_to: None,
            event: None,
        }
    }

    fn says(words: &str) -> Part {
        Part::Text { text: words.into() }
    }

    #[test]
    fn an_answer_is_what_the_bot_wrote_last_to_that_message() {
        let person = || Author::Person { id: "p".into(), name: String::new() };
        let bot = || Author::Bot { id: "b".into(), name: String::new() };
        let tool = Part::Tool { id: "t".into(), name: "read".into(), status: ToolStatus::Completed, title: None, error: None };
        let chat = [
            message("1", person(), vec![says("Any mail?")]),
            message("2", bot(), vec![says("Looking."), tool, says("Two came.")]),
            message("3", person(), vec![says("Thanks")]),
            message("4", bot(), vec![says("Any time.")]),
        ];
        assert_eq!(to(&chat, "1").as_deref(), Some("Two came."));
        assert_eq!(to(&chat, "3").as_deref(), Some("Any time."));
        assert_eq!(to(&chat, "4"), None);
        assert_eq!(to(&chat, "gone"), None);
    }

    #[test]
    fn an_answer_reads_as_plain_lines() {
        let words = "## Today\n\n- **Ada** wrote\n- [the bill](https://x.y)\n\n```sh\nls\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |";
        assert_eq!(readable(words), "Today\n\n• Ada wrote\n• the bill\n\na · b\n1 · 2");
        let long = readable(&"word ".repeat(400));
        assert!(long.ends_with("word …") && long.chars().count() <= SHOWN + 2);
    }
}
