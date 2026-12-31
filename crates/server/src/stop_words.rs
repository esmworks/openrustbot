//! A message that is only "stop" stops the bot's turn, as the Stop button does. From a phone, a chat app (Telegram,
//! WhatsApp) or the ask box there is no button to reach for, and a person who sees the bot going the wrong way writes
//! the word. Only while a turn runs or the chat has a goal, which may wait between two turns: at any other time the word is
//! an ordinary message for the bot. The word is kept in the chat, so the person sees what they wrote, but it is not handed
//! to the bot as a new turn.

use crate::App;
use crate::hub::ChatRow;

/// The words, in the languages of the apps, each written alone (any case, with or without "!" or ".").
const WORDS: &[&str] = &[
    "stop", "dur", "durdur", "stopp", "halt", "arrête", "arrete", "basta", "stój", "стоп", "зупинись", "停止", "停", "ストップ", "توقف",
    "रुको", "dừng", "berhenti",
];

/// Stops `chat`'s running turn and its goal when `text` is a stop word alone, without files, as the Stop button does; whether it
/// did, so the words are not handed to the bot. A script's question through the ask API is always a question.
pub(crate) async fn stopped(app: &App, chat: &ChatRow, nonce: &str, text: &str, with_files: bool) -> bool {
    if with_files || nonce.starts_with(crate::ask_api::NONCE_PREFIX) || !is_stop(text) || !at_work(app, &chat.id).await {
        return false;
    }
    crate::person_goal::stopped(app, &chat.id).await;
    app.runners.send(chat, crate::runner::Command::Stop).await;
    crate::routine_command::stop_in_chat(app, &chat.id).await;
    crate::task_checks::stop_in_chat(&chat.id);
    true
}

/// Whether a chat app's message stops the bot: "stop" or "!stop" always, as before; the other stop words only while
/// `chat` has a turn running or a goal, so at any other time they reach the bot.
pub(crate) async fn stops_chat_app(app: &App, text: &str, chat: Option<&str>) -> bool {
    if text.eq_ignore_ascii_case("!stop") || text.eq_ignore_ascii_case("stop") {
        return true;
    }
    let Some(chat) = chat else { return false };
    is_stop(text) && at_work(app, chat).await
}

/// Whether there is something to stop in `chat`: a running turn, the checks of its work, or a goal its bot goes on toward.
async fn at_work(app: &App, chat: &str) -> bool {
    app.goals.has(chat) || crate::task_checks::runs_in(chat) || app.hub.running_turn(chat).await.is_some()
}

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
