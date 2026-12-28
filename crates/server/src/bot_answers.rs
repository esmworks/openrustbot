//! Where a bot's answer to another bot goes: back to the tool that waits for it, or into the asking bot's chat as a new
//! message, which it reads in a turn of its own.
//!
//! A bot asked for something may give the work to a third one and end its turn before that one is done. What it writes
//! then says only that the work was passed on; the result reaches it later, in the chat the two bots talk in, which the
//! person does not read. So a message that wants an answer carries the chats an answer is owed to, nearest first: the
//! asking bot's own, then those the asking bot's turn itself answers to. The turn that reads the third bot's answer
//! still owes its own to the first, and gives it on. A routine's question and a group's are over with their first
//! answer, so nothing more is owed to them.

use crate::App;
use crate::hub::ChatRow;
use crate::mcp::Caller;
use crate::runner::{Command, FromBot, Reply, Runners, answer_text, write_in};
use crate::tools::ASK_WAIT;
use anyhow::bail;

/// What the tool that waits for a bot's answer gets.
#[derive(Debug)]
pub struct Answer {
    pub message: protocol::ChatMessage,
    /// The answering turn gave work to another bot, whose answer comes later. Told with the message, as the chat's
    /// next turn may have begun by the time it is read.
    pub more_follows: bool,
}

impl Runners {
    /// The chats an answer to a message sent from `chat`'s turn is owed to, when one is wanted. Work given away so that
    /// its answer comes later is noted on the turn, for [`later_note`].
    pub(crate) fn owes(&self, chat: &str, reply: &Reply) -> Vec<String> {
        if matches!(reply, Reply::None) {
            return vec![];
        }
        let mut turns = self.turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut last = self.last_turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut owed = vec![chat.to_owned()];
        // The last turn is a copy of the running one, made as it began, and is what is left once that one ended.
        if let Some(info) = turns.get(chat).or_else(|| last.get(chat)) {
            owed.extend(info.owed.iter().cloned());
        }
        if matches!(reply, Reply::Message) {
            for info in [turns.get_mut(chat), last.get_mut(chat)].into_iter().flatten() {
                info.passed_work = true;
            }
        }
        owed
    }

    fn passed_work(&self, chat: &str) -> bool {
        self.last_turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).is_some_and(|t| t.passed_work)
    }
}

/// What the asking bot is told beside an answer of the bot called `name`, when that one gave work to another bot:
/// without it, the asking bot takes the work for done, or asks for it again.
fn later_note(more_follows: bool, name: &str) -> String {
    if !more_follows {
        return String::new();
    }
    format!(
        " {name} gave some of this work to another bot: what comes of it reaches you in this chat later, as a new \
         message, so do not ask for it again or do it yourself."
    )
}

/// The tool `bot_ask`: hands the message over and waits for the answer.
pub(crate) async fn bot_ask(app: &App, caller: &Caller, args: &serde_json::Value) -> anyhow::Result<String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let (to, _waiting) = crate::tools::hand_over(app, caller, args, Reply::Wait(tx)).await?;
    match tokio::time::timeout(ASK_WAIT, rx).await {
        Ok(Ok(Answer { message: answer, more_follows })) => {
            let text = answer_text(&answer);
            // This chat shows that the answer came, which opens it in place; the person does not read the chat in
            // which the two bots talk, so the bot asking passes on what matters in its own answer.
            if let Err(e) = app.hub.mark_bot_answer(&caller.chat, &to, &answer.chat).await {
                tracing::warn!(chat = caller.chat, "cannot show a bot's answer: {e:#}");
            }
            let later = later_note(more_follows, &to.name);
            Ok(format!("{text}\n\n(The person has not read this answer; pass on what matters of it.{later})"))
        }
        Ok(Err(_)) => bail!("{} stopped before it answered.", to.name),
        Err(_) => bail!(
            "{} did not answer within {} minutes. It still has your message, so do not send it again or give the work to another bot: \
             it answers in its chat with you, which bot_chats_read shows with bot set to it. Go on with what you can, and say what is still to come.",
            to.name,
            ASK_WAIT.as_secs() / 60
        ),
    }
}

/// Gives a bot the answer to its message: back to the tool that waits, or into its chat as a new message.
pub(crate) async fn deliver(app: &App, chat: &ChatRow, from: Box<FromBot>, answer: protocol::ChatMessage) {
    let more_follows = app.runners.passed_work(&chat.id);
    match from.reply {
        Reply::None => {}
        Reply::Wait(tx) => {
            let _ = tx.send(Answer { message: answer, more_follows });
        }
        Reply::Message => {
            let back = match app.hub.chat(&from.chat).await {
                Ok(Some(back)) if !back.archived => back,
                _ => return,
            };
            let text = answer_text(&answer);
            // The chat asking shows that the answer came, and opens it in place; the person does not read the chat in
            // which the two bots talk, so the turn below passes on what matters of it.
            if let Err(e) = app.hub.mark_bot_answer(&back.id, &chat.bot, &chat.id).await {
                tracing::error!(chat = back.id, "cannot show a bot's answer: {e:#}");
                return;
            }
            let owed: Vec<String> = from.owed.into_iter().skip(1).collect();
            // The chat the reading turn's own answer goes on to, unless it is gone.
            let onward = match owed.first() {
                Some(next) => app.hub.chat(next).await.ok().flatten().filter(|c| !c.archived),
                None => None,
            };
            let who_reads = match &onward {
                Some(next) => format!(
                    "The person does not read this chat. What you write now goes to {}, which asked you for this work \
                     and waits for what comes of it: write the result in full, not that it came.",
                    next.bot.name
                ),
                None => "The person has not read it: tell them what matters of it.".to_owned(),
            };
            let prompt = format!(
                "The answer of the bot {} to your message. {who_reads}{} {}\n\n{text}",
                chat.bot.name,
                later_note(more_follows, &chat.bot.name),
                write_in(app, &back.owner)
            );
            let (chat_to, reply, owed) = match onward {
                Some(next) => (next.id, Reply::Message, owed),
                None => (chat.id.clone(), Reply::None, vec![]),
            };
            // The answer's turn stays at the answering turn's depth, so bots writing back and forth still stop.
            let from = FromBot { bot: chat.bot.clone(), chat: chat_to, depth: from.depth, budget: from.budget, reply, owed, marks: from.marks };
            app.runners.send(&back, Command::FromBot { prompt, from: Box::new(from) }).await;
        }
    }
}
