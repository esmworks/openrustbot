//! How a running turn's parts grow, one way for the server that saves them and the apps that follow along, so both
//! hold the same parts. A message saved while the turn runs (the person's words, a picture the bot sent) has its place
//! among them as a [`Part::Message`]: the turn's own message is saved only at its end, after all of those, and without
//! the place the whole answer would stand under them.

use crate::Part;

/// Puts the place of the saved message `id` after what the turn wrote so far; false when nothing is written yet, so
/// the message stands before the whole turn anyway, or when it has its place.
pub fn place(parts: &mut Vec<Part>, id: &str) -> bool {
    if parts.iter().any(|p| matches!(p, Part::Message { id: i } if i == id)) {
        return false;
    }
    // A thought still open goes on after the message, and stays last, as its words are added there.
    let open = parts.iter().rev().take_while(|p| matches!(p, Part::Thought { ended_at: None, .. })).count();
    let at = parts.len() - open;
    if at == 0 {
        return false;
    }
    parts.insert(at, Part::Message { id: id.to_owned() });
    true
}

/// Adds words to the turn's answer: to the text it is writing, or as a new text after a step. A message that came in
/// the middle of a paragraph, a table or a code block does not cut it in two: the text goes on before the message until
/// the next paragraph.
pub fn add_words(parts: &mut Vec<Part>, words: &str) {
    let places = parts.iter().rev().take_while(|p| matches!(p, Part::Message { .. })).count();
    let last = parts.len().checked_sub(places + 1).and_then(|at| parts.get_mut(at));
    match last {
        Some(Part::Text { text }) if places == 0 || !words.starts_with("\n\n") || in_code(text) => text.push_str(words),
        Some(Part::Text { .. }) => parts.push(Part::Text { text: words.trim_start_matches('\n').to_owned() }),
        _ => parts.push(Part::Text { text: words.to_owned() }),
    }
}

/// Whether `text` ends inside a fenced code block.
fn in_code(text: &str) -> bool {
    text.lines().filter(|l| l.trim_start().starts_with("```") || l.trim_start().starts_with("~~~")).count() % 2 == 1
}

/// What a turn wrote before each message that came while it ran, by the message's id, and what it wrote after the last
/// of them. A place whose message is not `known` (deleted, or not read yet) divides nothing.
pub fn pieces(parts: &[Part], known: impl Fn(&str) -> bool) -> (Vec<(&str, &[Part])>, &[Part]) {
    let mut before = Vec::new();
    let mut rest = parts;
    let mut at = 0;
    while let Some(part) = rest.get(at) {
        match part {
            Part::Message { id } if known(id) => {
                let (piece, after) = rest.split_at(at);
                before.push((id.as_str(), piece));
                rest = after.get(1..).unwrap_or_default();
                at = 0;
            }
            _ => at += 1,
        }
    }
    (before, rest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ToolStatus;

    fn text(t: &str) -> Part {
        Part::Text { text: t.into() }
    }
    fn at(id: &str) -> Part {
        Part::Message { id: id.into() }
    }
    fn thought(ended_at: Option<i64>) -> Part {
        Part::Thought { text: "hm".into(), started_at: 1, ended_at }
    }

    #[test]
    fn a_message_stands_after_what_was_written_when_it_came() {
        let tool = Part::Tool { id: "t".into(), name: "Bash".into(), status: ToolStatus::Running, title: None, error: None };
        let mut parts = vec![];
        assert!(!place(&mut parts, "early"), "nothing is written, so it stands before the turn");
        add_words(&mut parts, "Looking.");
        parts.push(tool.clone());
        assert!(place(&mut parts, "picture"));
        assert!(!place(&mut parts, "picture"), "once");
        add_words(&mut parts, "Found it.");
        assert_eq!(parts, [text("Looking."), tool, at("picture"), text("Found it.")]);
    }

    #[test]
    fn a_message_does_not_cut_the_paragraph_or_the_code_being_written() {
        let mut parts = vec![text("Half a sen")];
        place(&mut parts, "m");
        add_words(&mut parts, "tence.");
        add_words(&mut parts, "\n\nThe answer to it.");
        add_words(&mut parts, " And more.");
        assert_eq!(parts, [text("Half a sentence."), at("m"), text("The answer to it. And more.")]);

        let mut parts = vec![text("```\nlet a;")];
        place(&mut parts, "m");
        add_words(&mut parts, "\n\nlet b;\n```");
        add_words(&mut parts, "\n\nDone.");
        assert_eq!(parts, [text("```\nlet a;\n\nlet b;\n```"), at("m"), text("Done.")]);
    }

    #[test]
    fn an_open_thought_goes_on_after_the_message() {
        let mut parts = vec![thought(None)];
        assert!(!place(&mut parts, "m"));
        let mut parts = vec![text("a"), thought(None)];
        assert!(place(&mut parts, "m"));
        assert_eq!(parts, [text("a"), at("m"), thought(None)]);
        let mut parts = vec![thought(Some(2))];
        assert!(place(&mut parts, "m"));
    }

    #[test]
    fn a_turn_divides_only_at_messages_that_are_there() {
        let parts = [text("a"), at("gone"), text("b"), at("m"), at("n"), text("c")];
        let (before, rest) = pieces(&parts, |id| id != "gone");
        assert_eq!(before, [("m", &parts[..3]), ("n", &parts[4..4])]);
        assert_eq!(rest, &parts[5..]);
    }
}
