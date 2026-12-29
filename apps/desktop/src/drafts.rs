//! What is written but not sent, kept with its chat while another one is open.

/// Keeps what was written in the chat `left` (when anything was) and gives back what was kept for `to`.
pub(crate) fn swap_draft<A>(drafts: &mut std::collections::HashMap<String, (String, Vec<A>)>, left: Option<String>, to: &str, written: String, files: Vec<A>) -> (String, Vec<A>) {
    if let Some(left) = left
        && (!written.trim().is_empty() || !files.is_empty())
    {
        drafts.insert(left, (written, files));
    }
    drafts.remove(to).unwrap_or_default()
}

/// Adds `words` to the draft kept for `chat`, a chat not open now, after what it holds and `between` them; its files
/// stay.
pub(crate) fn add_to_draft<A>(drafts: &mut std::collections::HashMap<String, (String, Vec<A>)>, chat: &str, words: &str, between: &str) {
    let (draft, _) = drafts.entry(chat.to_owned()).or_insert_with(|| (String::new(), vec![]));
    let kept = draft.trim_end();
    *draft = if kept.is_empty() { words.to_owned() } else { format!("{kept}{between}{words}") };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_for_a_chat_not_open_wait_in_its_draft() {
        let mut drafts = std::collections::HashMap::new();
        add_to_draft(&mut drafts, "a", "dictated", " ");
        assert_eq!(drafts["a"], ("dictated".to_owned(), vec![]));
        drafts.insert("b".into(), ("half a thought  ".into(), vec![7]));
        add_to_draft(&mut drafts, "b", "taken back", "\n\n");
        assert_eq!(drafts["b"], ("half a thought\n\ntaken back".to_owned(), vec![7]));
        // It comes back when the chat is opened.
        assert_eq!(swap_draft(&mut drafts, None, "b", String::new(), vec![]), ("half a thought\n\ntaken back".to_owned(), vec![7]));
    }

    #[test]
    fn a_draft_stays_with_its_chat_and_comes_back_when_it_is_opened_again() {
        let mut drafts = std::collections::HashMap::new();
        assert_eq!(swap_draft(&mut drafts, Some("a".into()), "b", "half a thought".into(), vec![1]), (String::new(), vec![]));
        // Nothing written is nothing kept.
        assert_eq!(swap_draft(&mut drafts, Some("b".into()), "c", "  ".into(), vec![]), (String::new(), vec![]));
        assert_eq!(swap_draft(&mut drafts, Some("c".into()), "a", String::new(), vec![]), ("half a thought".to_owned(), vec![1]));
        assert!(drafts.is_empty());
    }
}
