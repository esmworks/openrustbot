//! An answer that ends with [`QUIET`] has nothing to report, and is taken out of the chat; a routine run's also with the
//! short notes the bot wrote between its steps on the way there ([`is_quiet_answer`]), as a quiet run leaves nothing.
//! While it streams in, the apps would show the word first: a word that may still be it is held back here, and goes out
//! once it cannot be, or with whatever the bot does next. Under a real answer, or under any words outside a routine's
//! run, which may be all the person was to hear, only the word goes.

use crate::chatapp_out::more_than_a_note;
use crate::group_chats::is_quiet;
use crate::routines::QUIET;
use engine::{End, Event};
use protocol::Part;

/// Whether an answer says there is nothing to report: its last words are only [`QUIET`], and before them it gave the
/// person nothing but notes on the way.
pub(crate) fn is_quiet_answer(parts: &[Part]) -> bool {
    let said = |p: &Part| matches!(p, Part::Text { text } if !text.trim().is_empty());
    let Some(last) = parts.iter().rposition(said) else { return false };
    matches!(parts.get(last), Some(Part::Text { text }) if is_quiet(text)) && !parts.iter().enumerate().any(|(i, p)| i != last && gives(p))
}

/// Whether [`QUIET`], written after `parts`, makes the whole answer a quiet one. Right after words of the same piece it
/// does not: those were said to the person.
pub(crate) fn quiet_after(parts: &[Part]) -> bool {
    let same_piece = matches!(parts.last(), Some(Part::Text { text }) if !text.trim().is_empty());
    !same_piece && !parts.iter().any(gives)
}

/// Whether a part is something the person was given: a file, answers to pick from, or more words than a note on the way.
fn gives(part: &Part) -> bool {
    match part {
        Part::Text { text } => more_than_a_note(text),
        Part::File { .. } | Part::Replies { .. } => true,
        _ => false,
    }
}

/// The running turn of `chat` ends with only the quiet word, `text`. When that makes its whole answer a quiet one, the
/// word is kept unshown, for the turn's end to take the answer out by, and the phones are not told of it; under a real
/// answer, a card that shows something or, outside a routine's `run`, any words, the word is left out.
pub(crate) async fn end_quietly(app: &crate::App, chat: &str, text: &str, run: bool) {
    let Some((turn, parts)) = app.hub.live_parts(chat).await else { return };
    let spoke = parts.iter().any(|p| matches!(p, Part::Text { text } if !text.trim().is_empty()));
    if !quiet_after(&parts) || (spoke && !run) {
        return;
    }
    for part in &parts {
        if let Part::Card { id } = part
            && app.hub.card(id).await.ok().flatten().is_some_and(|c| c.spec.shows_only())
        {
            return;
        }
    }
    app.push.hush(&turn);
    if let Err(e) = app.hub.unshown_text(chat, text).await {
        tracing::error!(chat, "cannot save a turn event: {e:#}");
    }
}

/// An answer's words without a [`QUIET`] under them.
pub(crate) fn without_quiet(text: &str) -> &str {
    let at = last_word(text);
    match (text.get(..at), text.get(at..)) {
        (Some(before), Some(word)) if is_quiet(word) => before.trim_end(),
        _ => text,
    }
}

/// Where the last word of `text` starts, with the space before it.
fn last_word(text: &str) -> usize {
    let words = text.trim_end();
    let start = words.char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(i, c)| i + c.len_utf8());
    words.get(..start).map_or(0, |before| before.trim_end().len())
}

/// Whether `text` is only `word`, give or take spaces and a full stop.
pub(crate) fn is_word(text: &str, word: &str) -> bool {
    text.trim().trim_end_matches('.') == word
}

/// What a turn whose answer may end with a word nobody is to see holds back: [`QUIET`], or another ([`QuietHold::of`]).
/// A new one holds from the turn's first words.
pub(crate) struct QuietHold {
    word: &'static str,
    /// Whether the text coming in starts a word, which may be the quiet one.
    at_word: bool,
    held: String,
}

impl Default for QuietHold {
    fn default() -> Self {
        QuietHold::of(QUIET)
    }
}

/// What to do with an event of such a turn.
#[derive(Debug, PartialEq)]
pub(crate) enum Pass {
    /// Held back for now.
    Hold,
    /// Text held back that goes out first, shown or, when the turn ends quietly with it, kept unshown; then the event.
    Go { held: Option<(String, bool)>, event: Event },
}

impl QuietHold {
    pub(crate) fn of(word: &'static str) -> Self {
        QuietHold { word, at_word: true, held: String::new() }
    }

    pub(crate) fn pass(&mut self, event: Event) -> Pass {
        match event {
            Event::Text(t) => {
                let mut text = std::mem::take(&mut self.held);
                text.push_str(&t);
                let at = last_word(&text);
                let word = text.get(at..).unwrap_or_default();
                let starts = self.at_word || word.starts_with(char::is_whitespace);
                if starts && (self.word.starts_with(word.trim()) || is_word(word, self.word)) {
                    self.held = text.split_off(at);
                }
                if text.is_empty() {
                    return Pass::Hold;
                }
                self.at_word = text.ends_with(char::is_whitespace);
                Pass::Go { held: None, event: Event::Text(text) }
            }
            // Words taken back before they went out are only forgotten here; of the others, only what went out is told.
            // What comes in their place is a new beginning, which may be the quiet word again.
            Event::TakenBack(mut t) => {
                if let Some(left) = self.held.strip_suffix(t.as_str()) {
                    self.held.truncate(left.len());
                    return Pass::Hold;
                }
                if let Some(out) = t.strip_suffix(self.held.as_str()).map(str::len) {
                    t.truncate(out);
                    self.held.clear();
                }
                self.at_word = true;
                Pass::Go { held: None, event: Event::TakenBack(t) }
            }
            // What the engine tells of the turn apart from its parts (its usage just before the end, a notice) leaves
            // the words held as they are.
            event @ (Event::Usage(_) | Event::Spent(_) | Event::Plan(_) | Event::Trouble(_) | Event::Notice(_)) => Pass::Go { held: None, event },
            event => {
                // What follows the bot's next step starts a piece of its own.
                self.at_word = true;
                let held = std::mem::take(&mut self.held);
                let quiet = matches!(event, Event::Ended(End::Done)) && is_word(&held, self.word);
                Pass::Go { held: (!held.is_empty()).then_some((held, !quiet)), event }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> Event {
        Event::Text(t.into())
    }

    #[test]
    fn a_quiet_answer_is_never_shown_and_others_are_shown_once_they_cannot_be_quiet() {
        let mut h = QuietHold::default();
        assert_eq!(h.pass(text("NO_")), Pass::Hold);
        assert_eq!(h.pass(text("REPLY\n")), Pass::Hold);
        // Its usage comes just before the end, and does not let it out.
        let used = Event::Usage(engine::Usage::default());
        assert_eq!(h.pass(used.clone()), Pass::Go { held: None, event: used });
        assert_eq!(h.pass(Event::Ended(End::Done)), Pass::Go { held: Some(("NO_REPLY\n".into(), false)), event: Event::Ended(End::Done) });

        assert_eq!(QuietHold::default().pass(text("No")), Pass::Go { held: None, event: text("No") });
        let mut h = QuietHold::default();
        assert_eq!(h.pass(text("NO")), Pass::Hold);
        assert_eq!(h.pass(text("NE found")), Pass::Go { held: None, event: text("NONE found") });
        assert_eq!(h.pass(text(" today")), Pass::Go { held: None, event: text(" today") });

        // Words taken back are forgotten while held, and taken out once shown; the message comes anew either way.
        let back = |t: &str| Event::TakenBack(t.into());
        let mut h = QuietHold::default();
        assert_eq!(h.pass(text("NO_RE")), Pass::Hold);
        assert_eq!(h.pass(back("NO_RE")), Pass::Hold);
        assert_eq!(h.pass(text("Two mails")), Pass::Go { held: None, event: text("Two mails") });
        assert_eq!(h.pass(back("Two mails")), Pass::Go { held: None, event: back("Two mails") });
        assert_eq!(h.pass(text("NO_REPLY")), Pass::Hold);
        let mut h = QuietHold::default();
        h.pass(text("NONE found"));

        // After a step, the next words are held again; a stopped turn shows what was held.
        let step = Event::ToolEnded { id: "t".into(), failed: false };
        assert_eq!(h.pass(step.clone()), Pass::Go { held: None, event: step });
        assert_eq!(h.pass(text("NO_REPLY")), Pass::Hold);
        assert_eq!(h.pass(Event::Ended(End::Stopped)), Pass::Go { held: Some(("NO_REPLY".into(), true)), event: Event::Ended(End::Stopped) });
    }

    #[test]
    fn the_quiet_word_under_other_words_is_held_too() {
        let mut h = QuietHold::default();
        assert_eq!(h.pass(text("Nothing new.\n\nNO_")), Pass::Go { held: None, event: text("Nothing new.") });
        assert_eq!(h.pass(text("REPLY")), Pass::Hold);
        assert_eq!(h.pass(Event::Ended(End::Done)), Pass::Go { held: Some(("\n\nNO_REPLY".into(), false)), event: Event::Ended(End::Done) });

        // More words after it: it was only spoken of. Every character goes out, in order.
        let mut h = QuietHold::default();
        let mut out = String::new();
        for t in ["Answer ", "NO_REPLY", " or", " NOTHING", "NO_REPLY", " N"] {
            if let Pass::Go { event: Event::Text(t), .. } = h.pass(text(t)) {
                out.push_str(&t);
            }
        }
        assert_eq!(out, "Answer NO_REPLY or NOTHINGNO_REPLY");
        assert_eq!(h.pass(Event::Ended(End::Done)), Pass::Go { held: Some((" N".into(), true)), event: Event::Ended(End::Done) });

        // Taken back with the words before it, only what went out is told.
        let mut h = QuietHold::default();
        h.pass(text("Two mails NO"));
        assert_eq!(h.pass(Event::TakenBack("Two mails NO".into())), Pass::Go { held: None, event: Event::TakenBack("Two mails".into()) });
        assert_eq!(h.pass(text("NO_REPLY")), Pass::Hold);
    }

    #[test]
    fn notes_on_the_way_make_no_answer_but_a_report_or_a_file_does() {
        let say = |t: &str| Part::Text { text: t.into() };
        let step = || Part::Tool { id: "t".into(), name: "Read".into(), status: protocol::ToolStatus::Completed, title: None, error: None };
        let word = || say("\n\nNO_REPLY");
        assert!(is_quiet_answer(&[word()]));
        assert!(is_quiet_answer(&[say("Looking at the file."), step(), say("Written."), step(), word()]));
        assert!(!is_quiet_answer(&[say("First.\n\nSecond."), step(), word()]), "a report is kept");
        assert!(!is_quiet_answer(&[say("Nothing new.\n\nNO_REPLY")]) && !is_quiet_answer(&[word(), step(), say("Done.")]) && !is_quiet_answer(&[step()]));

        assert!(quiet_after(&[]) && quiet_after(&[say("Looking."), step()]) && quiet_after(&[say("Looking."), step(), say("\n\n")]));
        assert!(!quiet_after(&[Part::Replies { options: vec!["Yes".into()] }]), "answers to pick from are for the person");
        assert!(!quiet_after(&[step(), say("Nothing new.")]) && !quiet_after(&[say(&"long ".repeat(60)), step()]));

        assert_eq!(without_quiet("The report.\n\nNO_REPLY."), "The report.");
        assert_eq!(without_quiet("The report. "), "The report. ");
        assert_eq!(without_quiet("NO_REPLY"), "");
    }
}
