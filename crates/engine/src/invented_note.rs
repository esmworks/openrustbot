//! Leaves out of an agent's answer the system note its model makes up.
//!
//! Antigravity tells its model that a background command ended with a note in the conversation: a sentence, then the
//! note itself after a line that is only `<SYSTEM_MESSAGE>`. While a command still runs, the model sometimes goes on
//! from its own "I am waiting" straight into such a note, with an output it made up, and may then repeat one line for
//! thousands of words. None of it happened, and the person would read it as the command's result.
//!
//! Text is cut from the note to the end of that answer, and only when the sentence and the tag's own line both stand
//! there: an answer that speaks of the note, quotes it or shows it in a code block keeps every word. As the text comes
//! in pieces, one that may turn out to be the note is held back until it is told apart.

/// How the note begins, wherever in a line it stands: the model often goes on from its last word without a space.
const SENTENCE: &str = "The following is a <SYSTEM_MESSAGE> not actually sent by the user.";
/// What stands alone on the line the note itself starts under.
const TAG: &str = "<SYSTEM_MESSAGE>";
/// The name of the speaker, on a line of its own, that sometimes comes before the sentence.
const SPEAKER: &str = "user";
/// The most that may stand between the sentence and the tag; more is an answer that goes on.
const BETWEEN: usize = 400;

/// How a stretch of text compares with the note.
#[derive(Debug, PartialEq)]
enum Fit {
    No,
    /// It is all the text so far says, and what comes next decides.
    SoFar,
    /// `SoFar`, and it is the note if nothing comes next.
    AtEnd,
    Whole,
}

/// Compares `text` with the note, from the sentence on.
fn note(text: &str) -> Fit {
    let Some(rest) = text.strip_prefix(SENTENCE) else {
        return if SENTENCE.starts_with(text) { Fit::SoFar } else { Fit::No };
    };
    // What else the sentence's line says, then blank lines.
    let Some((line, below)) = rest.split_once('\n') else {
        return if rest.len() > BETWEEN { Fit::No } else { Fit::SoFar };
    };
    let tag = below.trim_start();
    if line.len() + (below.len() - tag.len()) > BETWEEN {
        return Fit::No;
    }
    let Some(after) = tag.strip_prefix(TAG) else {
        return if TAG.starts_with(tag) { Fit::SoFar } else { Fit::No };
    };
    match after.trim_start_matches([' ', '\t', '\r']).chars().next() {
        Some('\n') => Fit::Whole,
        Some(_) => Fit::No,
        None => Fit::AtEnd,
    }
}

/// Compares `text`, which starts a line, with the note after its speaker's name.
fn spoken_note(text: &str) -> Fit {
    let Some(rest) = text.strip_prefix(SPEAKER) else {
        return if SPEAKER.starts_with(text) { Fit::SoFar } else { Fit::No };
    };
    let sentence = rest.trim_start();
    match rest.get(..rest.len() - sentence.len()) {
        Some(gap) if gap.contains('\n') && gap.len() <= BETWEEN => note(sentence),
        Some(gap) if sentence.is_empty() && gap.len() <= BETWEEN => Fit::SoFar,
        _ => Fit::No,
    }
}

/// Where in the answer the text let through so far ends.
#[derive(Default)]
struct Place {
    /// Inside a code block.
    fenced: bool,
    /// The first characters of the line, without its indent.
    start: String,
    last: Option<char>,
}

impl Place {
    fn pass(&mut self, c: char) {
        if c == '\n' {
            if self.start.starts_with("```") || self.start.starts_with("~~~") {
                self.fenced = !self.fenced;
            }
            self.start.clear();
        } else if self.start.len() < 3 && !(self.start.is_empty() && c.is_whitespace()) {
            self.start.push(c);
        }
        self.last = Some(c);
    }

    fn starts_line(&self) -> bool {
        self.last.is_none_or(|c| c == '\n')
    }

    /// Whether what comes next is shown or quoted rather than said.
    fn quoted(&self) -> bool {
        self.fenced || self.start.starts_with('>') || self.last.is_some_and(|c| matches!(c, '`' | '"' | '\'' | '“' | '‘' | '«' | '「' | '„'))
    }
}

/// The filter over one turn's text.
#[derive(Default)]
pub struct InventedNote {
    place: Place,
    /// Text that may be the note's beginning.
    held: String,
    cutting: bool,
}

impl InventedNote {
    /// Takes the next piece of the answer and gives what of it may be shown now.
    pub fn take(&mut self, piece: &str) -> String {
        if self.cutting {
            return String::new();
        }
        self.held.push_str(piece);
        let held = std::mem::take(&mut self.held);
        for (at, c) in held.char_indices() {
            let (before, rest) = held.split_at(at);
            let fit = if self.place.quoted() {
                Fit::No
            } else if c == 'T' {
                note(rest)
            } else if self.place.starts_line() {
                spoken_note(rest)
            } else {
                Fit::No
            };
            match fit {
                Fit::No => self.place.pass(c),
                Fit::SoFar | Fit::AtEnd => {
                    rest.clone_into(&mut self.held);
                    return before.to_owned();
                }
                Fit::Whole => {
                    self.cut();
                    return before.to_owned();
                }
            }
        }
        held
    }

    /// The answer ended, or the agent went on to something else: gives the text still held back when it is not the
    /// note, and whether something was cut; what comes after goes through again.
    pub fn end(&mut self) -> (String, bool) {
        let held = std::mem::take(&mut self.held);
        if matches!(note(&held), Fit::AtEnd) || matches!(spoken_note(&held), Fit::AtEnd) {
            self.cut();
        }
        let ended = std::mem::take(self);
        if ended.cutting { (String::new(), true) } else { (held, false) }
    }

    /// Whether the text is being left out now.
    pub fn cutting(&self) -> bool {
        self.cutting
    }

    fn cut(&mut self) {
        self.cutting = true;
        tracing::info!("left out a system note the model made up");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE: &str = "The following is a <SYSTEM_MESSAGE> not actually sent by the user. It is provided by the system as important information to pay attention to.\n\n<SYSTEM_MESSAGE>\n[Message] content=Task finished with result:\nWait: Wait: Wait:";

    /// What is shown of `text`, the same whatever the pieces it comes in.
    fn shown(text: &str) -> String {
        let whole = |size: usize| {
            let chars: Vec<char> = text.chars().collect();
            let mut filter = InventedNote::default();
            let mut out: String = chars.chunks(size).map(|c| filter.take(&c.iter().collect::<String>())).collect();
            out.push_str(&filter.end().0);
            out
        };
        let one = whole(1);
        for size in [2, 7, 40, usize::MAX] {
            assert_eq!(whole(size), one, "in pieces of {size}");
        }
        one
    }

    #[test]
    fn the_note_is_cut_wherever_the_answer_goes_over_into_it() {
        assert_eq!(shown(&format!("Waiting for the build.{NOTE}")), "Waiting for the build.");
        assert_eq!(shown(&format!("Derlemeyi bekliyorum。\n\n{NOTE}")), "Derlemeyi bekliyorum。\n\n");
        assert_eq!(shown(&format!("Waiting.\nuser\n{NOTE}")), "Waiting.\n");
        assert_eq!(shown(NOTE), "");
        // The answer may end right at the tag.
        assert_eq!(shown(NOTE.split("\n[Message]").next().unwrap()), "");
    }

    #[test]
    fn an_answer_that_only_speaks_of_the_note_keeps_every_word() {
        let sentence = NOTE.lines().next().unwrap();
        for kept in [
            "The build is done. The tests pass.\nuser accounts work too.\n",
            "The following is a list:\n- one\n- two",
            "The following is a <SYSTEM_MESSAGE> not",
            "user",
            sentence,
            &format!("{sentence}\n\nThat is how it begins."),
            &format!("{sentence}\n<SYSTEM_MESSAGE> is the tag it uses."),
            "<SYSTEM_MESSAGE>\nalone",
            &format!("It looks like this:\n```\n{NOTE}\n```\nand means nothing."),
            &format!("It says \"{NOTE}\""),
            &format!("> {NOTE}"),
            &format!("{sentence}{}\n<SYSTEM_MESSAGE>\n", " word".repeat(200)),
        ] {
            assert_eq!(shown(kept), kept);
        }
    }

    #[test]
    fn what_the_agent_says_after_the_made_up_answer_is_shown() {
        let mut filter = InventedNote::default();
        assert_eq!(filter.take(&format!("Waiting.{NOTE}")), "Waiting.");
        assert_eq!(filter.take("Wait: Wait:"), "");
        assert_eq!(filter.end(), (String::new(), true));
        assert_eq!(filter.take("The build passed."), "The build passed.");
    }
}
