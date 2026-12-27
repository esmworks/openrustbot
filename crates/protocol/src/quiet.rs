//! The word a bot answers with when it has nothing to tell the person. The server takes such an answer out of the chat,
//! but only after it was sent to the apps as the message that ends its turn, so an app that tells of new answers has to
//! know the word too.

/// What a bot answers when it has nothing worth telling.
pub const QUIET: &str = "NO_REPLY";

/// Whether `text` is only `word`, give or take spaces and a full stop.
pub fn is_word(text: &str, word: &str) -> bool {
    text.trim().trim_end_matches('.') == word
}

/// True for an answer that is only [`QUIET`], give or take spaces and a full stop.
pub fn is_quiet(text: &str) -> bool {
    is_word(text, QUIET)
}

/// An answer's words without a [`QUIET`] under them.
pub fn without_quiet(text: &str) -> &str {
    let at = last_word(text);
    match (text.get(..at), text.get(at..)) {
        (Some(before), Some(word)) if is_quiet(word) => before.trim_end(),
        _ => text,
    }
}

/// Where the last word of `text` starts, with the space before it.
pub fn last_word(text: &str) -> usize {
    let words = text.trim_end();
    let start = words.char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(i, c)| i + c.len_utf8());
    words.get(..start).map_or(0, |before| before.trim_end().len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_quiet_word_by_itself_is_taken_off_an_answer() {
        assert!(is_quiet("NO_REPLY") && is_quiet(" NO_REPLY.\n"));
        assert!(!is_quiet("NO_REPLY ama") && !is_quiet("") && !is_quiet("no_reply"));
        assert_eq!(without_quiet("The report.\n\nNO_REPLY."), "The report.");
        assert_eq!(without_quiet("The report. "), "The report. ");
        assert_eq!(without_quiet("NO_REPLY"), "");
    }
}
