//! Emoji between the person and a bot, both ways, as in a chat app.
//!
//! The person's emoji on a bot's message is told to the bot in a turn of its own, where it may answer or stay quiet
//! with [`QUIET`]: a quiet answer is taken out of the chat. The emoji has to stay put for a moment first, so trying a
//! few in a row tells the bot once, about the last one, and putting back the one it heard of tells it nothing new.
//!
//! The bot's emoji on the person's message is left with [`NAME`] while it answers that message. A turn that only
//! reacted, with no words, leaves no empty answer behind: its message is taken out once it ends. The bot ends such a
//! turn with [`QUIET`] rather than with nothing: Claude Code asks a model that wrote nothing to write something the
//! person sees, and writes "No response requested." in the bot's name into a session opened again after it, which
//! the bot then reads as its own words.

use crate::App;
use crate::mcp::{Caller, Tool};
use crate::routines::QUIET;
use anyhow::{Context, bail};
use protocol::{ChatMessage, MessageStatus, Part};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

pub const NAME: &str = engine::REACT_TOOL;

/// How long the person's emoji stays put before the bot is told of it.
pub const WAIT: std::time::Duration = std::time::Duration::from_secs(4);

/// How much of the message reacted to the bot reads again.
const QUOTED_CHARS: usize = 2000;

/// The emoji the bots heard of are kept for this many messages; past it the oldest are forgotten, and putting one of
/// them back tells its bot again.
const TOLD_KEPT: usize = 2000;

/// The person's emoji waiting to be told, and those told, by message. In memory only: after a restart the same emoji
/// put back is told again.
#[derive(Default)]
pub struct Reactions {
    waiting: Mutex<HashMap<String, tokio::task::JoinHandle<()>>>,
    told: Mutex<HashMap<String, String>>,
}

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        // The word at the end is [`QUIET`].
        description: "Put one emoji on the person's message you are answering, as people do in a chat app: 👍 for an ok or \
                      a thanks, ❤️ 🙏 😂 🎉 for a warm, grateful, funny or happy moment, 😢 for a sad one. For a short \
                      message that needs no answer (thanks, ok, hi) you may react and then write only NO_REPLY, which the \
                      person does not see; a question or a request still gets its answer in words. React now \
                      and then, not to every message, and do not mention it. Calling it again replaces your emoji. Only while a person's message runs this turn.",
        input_schema: json!({
            "type": "object",
            "properties": { "emoji": { "type": "string", "description": "One emoji, such as 👍." } },
            "required": ["emoji"]
        }),
    }
}

/// Whether `s` reads as one emoji: short, and with no letter, digit, space or punctuation of plain text.
pub fn one_emoji(s: &str) -> bool {
    !s.is_empty() && s.chars().count() <= 8 && !s.chars().any(|c| c.is_ascii() || c.is_alphanumeric() || c.is_whitespace())
}

/// Whether the tool is offered in `caller`'s chat: the emoji shows only in the app, so not where the person talks over
/// a chat app (a guest, or the person's own chat linked to Telegram, Slack, Discord, Teams or WhatsApp), who would get
/// silence for an answer that is only an emoji; nor in a group chat.
pub async fn offered(app: &App, caller: &Caller) -> bool {
    let own = app.hub.chat(&caller.chat).await.ok().flatten().is_some_and(|c| c.guest.is_none() && !c.group);
    if !own || crate::telegram::linked(app, &caller.chat).await || crate::chatapp_out::linked(app, &caller.chat).await.is_some() {
        return false;
    }
    let whatsapp: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM whatsapp_talk WHERE chat = ?").bind(&caller.chat).fetch_optional(&app.hub.read).await.ok().flatten();
    whatsapp.is_none()
}

pub async fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let emoji = args["emoji"].as_str().map(str::trim).context("emoji is needed")?;
    if !one_emoji(emoji) {
        bail!("Give one emoji, such as 👍. None was left, so answer in words if you do not try again.");
    }
    if !offered(app, caller).await {
        bail!("Emoji show only in the app, not here; answer in words.");
    }
    if !app.runners.started_by_person(&caller.chat) {
        bail!("This turn does not answer a new message from the person, so no emoji was left.");
    }
    let Some(turn) = app.hub.running_turn(&caller.chat).await else { bail!("No turn of yours is running in this chat.") };
    // The newest message the person wrote before the turn began: what they write while it runs is answered later.
    let message: Option<String> = sqlx::query_scalar(
        "SELECT id FROM messages WHERE chat = ? AND author_kind = 'person'
           AND created_at <= (SELECT started_at FROM turns WHERE id = ?)
         ORDER BY created_at DESC, rowid DESC LIMIT 1",
    )
    .bind(&caller.chat)
    .bind(&turn)
    .fetch_optional(&app.hub.read)
    .await?;
    let Some(message) = message else { bail!("There is no message of the person's to react to.") };
    app.hub.set_reaction(&message, Some(emoji)).await?;
    Ok(format!("Left {emoji} on the person's message. If it needs no answer in words, write only {QUIET} and nothing else."))
}

/// The person put `emoji` on message `id`, or took theirs off: the bot hears of the last one once it stays put.
pub fn changed(app: &Arc<App>, id: &str) {
    let mut waiting = app.reactions.waiting.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(earlier) = waiting.remove(id) {
        earlier.abort();
    }
    let (app2, id2) = (app.clone(), id.to_owned());
    let task = tokio::spawn(async move {
        tokio::time::sleep(app2.config.reaction_wait).await;
        app2.reactions.waiting.lock().unwrap_or_else(PoisonError::into_inner).remove(&id2);
        if let Err(e) = tell(&app2, &id2).await {
            tracing::error!(message = id2, "cannot tell a bot of the person's emoji: {e:#}");
        }
    });
    waiting.insert(id.to_owned(), task);
}

async fn tell(app: &App, id: &str) -> anyhow::Result<()> {
    let Some(message) = app.hub.message(id).await? else { return Ok(()) };
    if !matches!(message.author, protocol::Author::Bot { .. }) {
        return Ok(());
    }
    // Taking an emoji off, or putting back the one the bot heard of, tells it nothing new.
    let Some(emoji) = message.reaction.clone() else { return Ok(()) };
    {
        let mut told = app.reactions.told.lock().unwrap_or_else(PoisonError::into_inner);
        if told.get(id) == Some(&emoji) {
            return Ok(());
        }
        if told.len() >= TOLD_KEPT {
            told.clear();
        }
        told.insert(id.to_owned(), emoji.clone());
    }
    let Some(chat) = app.hub.chat(&message.chat).await? else { return Ok(()) };
    if !hears(app, &chat).await? {
        return Ok(());
    }
    let prompt = prompt(&emoji, &crate::runner::answer_text(&message), &crate::runner::write_in(app, &chat.owner));
    app.runners.send(&chat, crate::runner::Command::Reaction { prompt }).await;
    Ok(())
}

/// Whether the bot of `chat` hears of the person's emoji there: only in a person's own chat with a bot that works,
/// not where a routine is tried, a thread does its work or another bot asks.
async fn hears(app: &App, chat: &crate::hub::ChatRow) -> anyhow::Result<bool> {
    if chat.archived || chat.group || chat.guest.is_some() || chat.bot.archived == Some(true) || chat.bot.paused == Some(true) {
        return Ok(false);
    }
    if crate::routine_trials::is_trial_chat(app, &chat.id).await {
        return Ok(false);
    }
    let elsewhere: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM chats WHERE id = ? AND (from_bot IS NOT NULL OR EXISTS (SELECT 1 FROM threads WHERE threads.chat = chats.id))",
    )
    .bind(&chat.id)
    .fetch_optional(&app.hub.read)
    .await?;
    Ok(elsewhere.is_none())
}

fn prompt(emoji: &str, said: &str, language: &str) -> String {
    let said = said.trim();
    let quoted = match said.char_indices().nth(QUOTED_CHARS) {
        Some((at, _)) => format!("{}…", &said[..at]),
        None => said.to_owned(),
    };
    let quoted: Vec<String> = quoted.lines().map(|l| format!("> {l}")).collect();
    format!(
        "{language}\n\nThe person reacted with {emoji} to this message of yours:\n{}\n\nThis is only a reaction, not a request: you do \
         not have to answer. If there is nothing worth saying (thanks, approval), answer with only {QUIET} and nothing \
         else. If the reaction suggests they did not like the message, or that something in it is wrong or unclear, you \
         may briefly ask what to change or offer to put it right. Do not start any work on your own.",
        quoted.join("\n"),
    )
}

/// A turn that told the bot of the person's emoji ended: only an answer in words stays. One of only the quiet word or
/// of nothing goes, and so does one that failed or was cut: the person asked for nothing, so there is nothing to tell.
pub(crate) async fn told_ended(app: &App, message: Option<&ChatMessage>) {
    let Some(m) = message else { return };
    let text = crate::runner::answer_text(m);
    if m.status != MessageStatus::Done || text.trim().is_empty() || crate::quiet_hold::is_quiet_answer(&m.parts) {
        remove(app, m).await;
    }
}

/// The person's turn ended: an answer that only put an emoji on their message, with no words, goes.
pub(crate) async fn answer_ended(app: &App, message: Option<&ChatMessage>) {
    if let Some(m) = message
        && m.status == MessageStatus::Done
        && only_reacted(&m.parts)
    {
        remove(app, m).await;
    }
}

/// Whether `tool` is the one a bot leaves an emoji with, as an engine names it.
pub(crate) fn is_react(tool: &str) -> bool {
    tool.strip_prefix("mcp__").and_then(|t| t.strip_prefix(engine::MCP_SERVER_NAME)).and_then(|t| t.strip_prefix("__")) == Some(NAME)
}

/// The person's turn in `chat` ends with only the quiet word, `text`, after an emoji. When the emoji is all there is,
/// the word is kept unshown, for [`answer_ended`] to take the answer out by; otherwise it is left out.
pub(crate) async fn end_quietly(app: &App, chat: &str, text: &str) {
    if !app.hub.live_parts(chat).await.is_some_and(|(_, parts)| only_reacted(&parts)) {
        return;
    }
    app.hub.hush(chat).await;
    if let Err(e) = app.hub.unshown_text(chat, text).await {
        tracing::error!(chat, "cannot save a turn event: {e:#}");
    }
}

/// Whether `parts` hold an emoji left with [`NAME`] and nothing else the person reads.
fn only_reacted(parts: &[Part]) -> bool {
    let mut reacted = false;
    for part in parts {
        match part {
            // A call that was refused left nothing on the message.
            Part::Tool { name, status, .. } if is_react(name) => reacted |= *status != protocol::ToolStatus::Failed,
            Part::Text { text } if text.trim().is_empty() || protocol::quiet::is_quiet(text) => {}
            Part::Thought { .. } => {}
            _ => return false,
        }
    }
    reacted
}

/// Takes a bot's answer out of its chat, and the files nothing else uses with it.
pub(crate) async fn remove(app: &App, m: &ChatMessage) {
    match app.hub.delete_messages(&m.chat, std::slice::from_ref(&m.id)).await {
        Ok(hashes) => {
            if let Err(e) = crate::files::remove_unused(app, hashes).await {
                tracing::warn!(chat = m.chat, "cannot remove the files of a wordless answer: {e:#}");
            }
        }
        Err(e) => tracing::error!(chat = m.chat, "cannot take a wordless answer out of the chat: {e:#}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_emoji_is_told_from_words() {
        assert!(one_emoji("👍") && one_emoji("❤️") && one_emoji("👍🏽"));
        assert!(!one_emoji("") && !one_emoji("ok") && !one_emoji("👍 ok") && !one_emoji("👍👍👍👍👍👍👍👍👍"));
    }

    #[test]
    fn the_tool_names_the_quiet_word() {
        assert!(tool().description.contains(&format!("write only {QUIET},")));
    }

    #[test]
    fn only_an_emoji_with_no_words_is_a_wordless_answer() {
        let react = Part::Tool { id: "t".into(), name: format!("mcp__{}__react", engine::MCP_SERVER_NAME), status: protocol::ToolStatus::Completed, title: None, error: None };
        let words = Part::Text { text: "Rica ederim!".into() };
        let blank = Part::Text { text: "\n".into() };
        assert!(only_reacted(&[react.clone(), blank.clone()]));
        assert!(only_reacted(&[react.clone(), Part::Text { text: format!("\n{QUIET}") }]));
        assert!(!only_reacted(&[Part::Text { text: QUIET.into() }]), "a word asked for is an answer");
        assert!(!only_reacted(&[react.clone(), words]));
        let refused = Part::Tool { id: "r".into(), name: format!("mcp__{}__react", engine::MCP_SERVER_NAME), status: protocol::ToolStatus::Failed, title: None, error: None };
        assert!(!only_reacted(&[refused.clone(), Part::Text { text: QUIET.into() }]), "no emoji was left, so the answer stays");
        assert!(only_reacted(&[refused, react.clone()]), "tried again");
        assert!(!only_reacted(&[blank]));
        let other = Part::Tool { id: "u".into(), name: "Bash".into(), status: protocol::ToolStatus::Completed, title: None, error: None };
        assert!(!only_reacted(&[react, other]));
    }

    #[test]
    fn the_prompt_quotes_the_message_and_offers_quiet() {
        let p = prompt("👎", "Line one\nLine two", "Write in Turkish.");
        assert!(p.starts_with("Write in Turkish.") && p.contains("reacted with 👎") && p.contains("> Line one\n> Line two") && p.contains(QUIET));
    }
}
