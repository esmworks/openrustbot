//! A message that is only "stop" stops the bot's turn, as the Stop button does. From a phone, a chat app (Telegram,
//! WhatsApp) or the ask box there is no button to reach for, and a person who sees the bot going the wrong way writes
//! the word. Only while a turn runs: at any other time the word is an ordinary message for the bot. The word is kept
//! in the chat, so the person sees what they wrote, but it is not handed to the bot as a new turn.

/// The words, in the languages of the apps, each written alone (any case, with or without "!" or ".").
const WORDS: &[&str] = &[
    "stop", "dur", "durdur", "stopp", "halt", "arrête", "arrete", "basta", "stój", "стоп", "зупинись", "停止", "停", "ストップ", "توقف",
    "रुको", "dừng", "berhenti",
];

/// Whether `text` is one of the stop words and nothing else.
pub fn is_stop(text: &str) -> bool {
    let word = text.trim().trim_end_matches(['!', '.', '！', '。']).trim().to_lowercase();
    WORDS.contains(&word.as_str())
}

#[cfg(test)]
mod tests {
    use super::is_stop;

    #[test]
    fn only_the_word_alone_stops() {
        for yes in ["stop", "Stop!", " DUR ", "dur.", "Durdur", "停止", "стоп"] {
            assert!(is_stop(yes), "{yes}");
        }
        for no in ["stop the music", "durum ne", "", "!", "don't stop", "dur bir dakika"] {
            assert!(!is_stop(no), "{no}");
        }
    }
}
