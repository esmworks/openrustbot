//! The server's fallback model: when a bot's own account or model cannot answer a turn, that one turn runs on
//! another model (`provider/model`, on the bot owner's key for the provider) in a session of its own, told what was
//! said so far. The chat's own engine and session are never changed: the next turn goes back to the bot's own.

use crate::App;
use crate::hub::ChatRow;

/// Where the fallback's agent keeps its files, inside the chat's private folder, apart from the chat's own agent's:
/// both could be codezal, and each keeps its session in its own folder.
pub const PRIVATE_SUB: &str = "fallback";

/// `chat` as the fallback run sees it: on codezal and `model`, in a new session that has not started, and without the
/// accounts of the bot's own engine. Nothing of the stored chat changes.
pub fn row_for(chat: &ChatRow, model: &str) -> ChatRow {
    let mut bot = chat.bot.clone();
    bot.model = Some(model.to_owned());
    bot.engine = Some("codezal".into());
    bot.account = None;
    bot.backup_accounts = vec![];
    ChatRow { engine: "codezal".into(), session_id: uuid::Uuid::new_v4().to_string(), session_started: false, handoff: false, bot, ..chat.clone() }
}

/// The chat as the fallback run sees it and the prompt it is given (the recent exchange, then the prompt), or why the
/// fallback cannot run: its model is badly written, or the bot's owner has no key for its provider.
pub async fn prepare(app: &App, chat: &ChatRow, model: &str, plain: &str, person: bool) -> Result<(ChatRow, String), String> {
    if let Some(why) = engine::codezal::model_problem(model) {
        return Err(why);
    }
    let row = row_for(chat, model);
    crate::runner::codezal_provider(app, &row, model).await?;
    Ok((row, told(app, chat, plain, person).await))
}

/// The prompt a run beside the chat's own session is given: the recent exchange, then `plain`.
pub(crate) async fn told(app: &App, chat: &ChatRow, plain: &str, person: bool) -> String {
    let text = crate::runner_recap::with_handoff(app, &chat.id, person, plain).await;
    // A new session: it is told the person's profile and notes, which its prompt leaves to the turns.
    crate::turn_context::before(crate::turn_context::block(app, chat).await.as_deref(), &text)
}

/// Checks a model written in the server settings.
pub fn check_setting(model: &str) -> Result<(), String> {
    match engine::codezal::model_problem(model) {
        Some(why) => Err(why),
        None => Ok(()),
    }
}

/// What a turn answered by the fallback model was asked and answered, for the chat's own session.
pub(crate) fn turn_note(asked: &str, answer: Option<&protocol::ChatMessage>) -> String {
    let said: Vec<&str> = answer
        .map(|m| m.parts.iter().filter_map(|p| if let protocol::Part::Text { text } = p { Some(text.as_str()) } else { None }).collect())
        .unwrap_or_default();
    let said = if said.is_empty() { "(no answer)".to_owned() } else { crate::hub::excerpt(&said.join("\n"), 4000) };
    format!("Asked: {}\nAnswered: {said}", crate::hub::excerpt(asked, 2000))
}

/// How many of the fallback's turns the chat's own session is told, the latest; a long outage keeps no more.
const MISSED_TURNS: usize = 5;

pub(crate) fn keep_missed(missed: &mut Vec<String>, note: String) {
    missed.push(note);
    if missed.len() > MISSED_TURNS {
        missed.remove(0);
    }
}

/// Tells the chat's own session what the fallback model answered while it could not.
pub(crate) fn missed_note(missed: &[String]) -> String {
    format!(
        "While your session could not answer, another model answered in this chat; you have not seen it. What was asked and \
         answered, oldest first:\n\n{}\n\nThe chat goes on:",
        missed.join("\n\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fallback_runs_in_a_session_of_its_own_and_leaves_the_chat_as_it_is() {
        let chat = ChatRow {
            id: "c1".into(),
            owner: "p1".into(),
            bot: protocol::Bot { id: "b1".into(), model: Some("sonnet".into()), account: Some("a".into()), backup_accounts: vec!["b".into()], ..Default::default() },
            engine: "claude".into(),
            session_id: "main-session".into(),
            session_started: true,
            archived: false,
            handoff: false,
            group: false,
            guest: None,
            worktree: None,
        };
        let row = row_for(&chat, "openai/gpt-5");
        assert_eq!((row.engine.as_str(), row.bot.model.as_deref()), ("codezal", Some("openai/gpt-5")));
        assert_ne!(row.session_id, "main-session");
        assert!(!row.session_started);
        assert_eq!((row.bot.account, row.bot.backup_accounts), (None, vec![]));
        assert_eq!(row.id, "c1", "its turn is the chat's own turn");
        // The stored chat is not what changed.
        assert_eq!((chat.engine.as_str(), chat.session_id.as_str(), chat.session_started), ("claude", "main-session", true));
        assert_eq!(chat.bot.account.as_deref(), Some("a"));
    }

    #[test]
    fn a_fallback_model_must_name_a_provider() {
        assert!(check_setting("openai/gpt-5").is_ok());
        assert!(check_setting("gpt-5").is_err());
        assert!(check_setting("nowhere/model").is_err());
    }
}
