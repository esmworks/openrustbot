//! Desks: where a group chat's bots work when the chat's owner is the only person in it. Nobody else could reach
//! through a bot what is the owner's, so there each bot has its tools, notes and connections, and the bots work side
//! by side instead of one waiting for another.
//!
//! A desk is an ordinary chat of the bot with the owner, kept out of the chat list as a thread's is, so everything a
//! turn needs (tools, cards, limits, a session that is renewed) works there as in any chat. The group chat's runner
//! asks for a turn there the way one bot asks another, waits for the answer and writes it into the group chat; a card
//! that waits for the person shows in the group chat too (`card_place`). The steps stay at the desk.
//!
//! Once another person joins, the desks close: what a turn under way still says is not written into the chat, and the
//! bots go on in the chat itself, without tools, in sessions that never saw what was read at a desk.

use super::*;
use crate::runner::{FromBot, Reply};
use futures_util::StreamExt;
use futures_util::future::BoxFuture;
use futures_util::stream::FuturesUnordered;
use std::time::Duration;
use tokio::sync::oneshot;

/// Desks of one chat at work at once: each runs an agent process of its own.
const AT_ONCE: usize = 3;
/// How long a turn may wait at a desk before the chat is told what it waits for.
pub(super) const HELD_AFTER: Duration = Duration::from_secs(4);
/// How long a closing runner waits for answers that are already written at a desk.
const LAST_WORDS: Duration = Duration::from_secs(1);

/// What a bot is told of the chat it answers from its desk, `{folder}` being the folder its bots share.
const RULES: &str = "You are one of the bots of a group chat with the person you work for; no one else reads it. You work \
here at a desk of your own, side by side with the other bots: your steps stay here, and what you write is posted in the \
group chat, where the person and the other bots read it. So write only what they should read, and finish the work before \
you answer. Each message is labelled with who wrote it. When a message names no one and is offered to every bot, answer \
only when it concerns you or you have something useful to add that the others have not said; otherwise answer with only \
NO_REPLY, which nobody sees. Do not repeat what another bot already said. To hand a question or a part of the work to \
another bot of the chat, write its name with an @ in your answer, as @Name; that bot answers next, in the chat. Hand over \
only when it helps, since hand-overs stop after a few in a row. The bots of the chat share the folder {folder}: put there \
the files another of them goes on with, and say where in your answer.";

/// Whether the chat's owner is the only person in it. When that cannot be read, no: then no bot has tools.
pub(super) async fn alone(app: &App, room: &str) -> bool {
    sqlx::query_scalar("SELECT NOT EXISTS (SELECT 1 FROM group_chat_members m JOIN people p ON p.id = m.person WHERE m.chat = ? AND p.removed_at IS NULL)")
        .bind(room)
        .fetch_one(&app.hub.read)
        .await
        .unwrap_or_else(|e| {
            tracing::error!(chat = room, "cannot read who is in a group chat: {e:#}");
            false
        })
}

/// The desks of a group chat's bots: each bot and its desk's chat.
pub(super) async fn of(app: &App, room: &str) -> anyhow::Result<Vec<(String, String)>> {
    Ok(sqlx::query_as("SELECT bot, desk FROM group_chat_bots WHERE chat = ? AND desk IS NOT NULL").bind(room).fetch_all(&app.hub.read).await?)
}

/// The desks of a group chat, those first whose bots wrote any of `words` in the chat, the latest of them foremost.
pub(crate) async fn that_wrote(app: &App, room: &str, words: &[String; 3]) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar(
        "SELECT g.desk FROM group_chat_bots g WHERE g.chat = ?1 AND g.desk IS NOT NULL
         ORDER BY (SELECT MAX(m.rev) FROM messages m WHERE m.chat = ?1 AND m.author_kind = 'bot' AND m.author_id = g.bot
                   AND (instr(m.text, ?2) > 0 OR instr(m.text, ?3) > 0 OR instr(m.text, ?4) > 0)) DESC NULLS LAST, g.rowid",
    )
    .bind(room)
    .bind(&words[0])
    .bind(&words[1])
    .bind(&words[2])
    .fetch_all(&app.hub.read)
    .await?)
}

/// Whether a bot of the chat works at its desk now.
pub(super) async fn any_working(app: &App, room: &str) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM group_chat_bots WHERE chat = ? AND desk_working = 1)").bind(room).fetch_one(&app.hub.read).await?)
}

/// Ends the work at a desk whose bot left the chat or that others joined: its turn is stopped, and its agent, which
/// holds a key to the owner's tools, is closed (by [`Desks::post`] when a turn has to end first).
pub(super) async fn leave(app: &App, desk: &str) {
    app.runners.stop(desk).await;
    if !app.hub.running(desk).await {
        app.runners.close(desk).await;
    }
}

/// The group chat whose desk `chat` is.
pub(crate) async fn room_of(app: &App, chat: &str) -> Option<String> {
    sqlx::query_scalar("SELECT chat FROM group_chat_bots WHERE desk = ?").bind(chat).fetch_optional(&app.hub.read).await.unwrap_or_else(|e| {
        tracing::error!(chat, "cannot read whether a chat is a desk: {e:#}");
        None
    })
}

/// The group chat in which the person reads what is said at the desk `chat`; none for a chat that is no desk, and once
/// someone else would read it there too.
pub(crate) async fn read_in(app: &App, chat: &str) -> Option<String> {
    let room = room_of(app, chat).await?;
    alone(app, &room).await.then_some(room)
}

/// The folders a chat's agent works in, and what it is told of them; at a desk also the folder the group chat's bots
/// share, and how it works for that chat.
pub(crate) async fn place(app: &App, chat: &ChatRow) -> crate::project_dir::Place {
    let mut place = crate::project_dir::place(&app.config.data_dir, chat);
    let Some(room) = room_of(app, &chat.id).await else { return place };
    let shared = crate::project_dir::desks_dir(&app.config.data_dir, &room);
    if let Err(e) = tokio::fs::create_dir_all(&shared).await {
        tracing::warn!(chat = room, "cannot make the folder a group chat's bots share: {e}");
    }
    let rules = RULES.replace("{folder}", &shared.display().to_string());
    place.note = Some(match place.note {
        Some(note) => format!("{note}\n\n{rules}"),
        None => rules,
    });
    place.extra.push(shared);
    place
}

/// Tells each group chat whose bots a restart cut off at their desks that they were.
pub(crate) async fn tell_cut_off(app: &App) -> anyhow::Result<()> {
    let cut: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT g.chat, c.owner, b.name FROM group_chat_bots g JOIN chats c ON c.id = g.chat JOIN bots b ON b.id = g.bot WHERE g.desk_working = 1 ORDER BY g.rowid",
    )
    .fetch_all(&app.hub.read)
    .await?;
    if cut.is_empty() {
        return Ok(());
    }
    sqlx::query("UPDATE group_chat_bots SET desk_working = 0").execute(&mut *app.hub.writer().await).await?;
    for (room, owner, bot) in cut {
        let line = i18n::Text::with(i18n::Key::GroupBotCutOff, [("bot", bot.trim().to_owned())]).render(app.locale_of(&owner));
        app.hub.add_system_message(&room, &line).await?;
    }
    Ok(())
}

/// Writes into the group chat what a bot said at its desk in a turn the chat did not ask for: a follow-up it kept, a
/// thread's or a task's outcome, another bot's answer. The person reads none of it at the desk. An answer the chat
/// waits for (`waited_for`) is written by [`Desks::post`].
pub(crate) async fn said(app: &App, desk: &ChatRow, waited_for: bool, message: Option<&ChatMessage>) {
    let Some(message) = message.filter(|_| !waited_for) else { return };
    let Some(room) = read_in(app, &desk.id).await else { return };
    let row = match app.hub.chat(&room).await {
        Ok(Some(row)) => row,
        Ok(None) => return,
        Err(e) => return tracing::error!(chat = room, "cannot read a desk's group chat: {e:#}"),
    };
    let Some(answer) = written(app, &row, message.clone()).await else { return };
    match app.hub.add_posted(answer).await {
        // The chat's runner has the bots it names go on. Not for what words sent with an ask key led to: the turns
        // that follow would no longer be known to come from them.
        Ok(message) if message.status == MessageStatus::Done && !app.runners.asked(&desk.id) => app.runners.send(&row, Command::GroupSaid(Box::new(message))).await,
        Ok(_) => {}
        Err(e) => tracing::error!(chat = room, "cannot write a desk's answer into the group chat: {e:#}"),
    }
}

/// The turn that `message`, which a bot wrote from its desk unasked, counts as when it names other bots.
pub(super) fn unasked(room: &ChatRow, bot: &str, message: &ChatMessage) -> Turn {
    Turn {
        bot: bot.to_owned(),
        chain: message.id.clone(),
        message: message.clone(),
        hops: super::go_on::Times::of(super::hand_over::UNASKED_HOPS),
        author: room.owner.clone(),
        ask: Ask::Named,
        renewed: false,
        again: None,
        went_on: super::go_on::Times::default(),
        budget: Budget::new(crate::tools::SENDS_IN_ALL.into()),
    }
}

/// A turn at a desk.
struct Working {
    desk: String,
    chain: String,
    /// The line at the desk that holds what the turn answers; a later one says why the turn waits.
    ask: String,
    /// Whether the chat was told why the turn waits, or need not be.
    told: bool,
    stopped: bool,
}

/// The turns running at the desks of one group chat.
#[derive(Default)]
pub(super) struct Desks {
    working: HashMap<String, Working>,
    answers: FuturesUnordered<BoxFuture<'static, (Turn, Option<ChatMessage>)>>,
}

impl Desks {
    pub(super) fn idle(&self) -> bool {
        self.answers.is_empty()
    }

    /// Which waiting turn may start now, if one may: its bot is free, and what is offered to every bot goes to one
    /// after another, as each reads what those before it said. A bot at work does not hold up the others.
    pub(super) fn next(&self, app: &App, queue: &VecDeque<Turn>) -> Option<usize> {
        // A server about to stop starts no new work.
        if *app.draining.borrow() || self.working.len() >= AT_ONCE {
            return None;
        }
        queue.iter().position(|t| {
            // Answered first by the bot the person spoke to, when they spoke to one.
            let after = t.ask == Ask::Open && (self.working.values().any(|w| w.chain == t.chain) || queue.iter().any(|q| q.chain == t.chain && q.ask != Ask::Open));
            !self.working.contains_key(&t.bot) && !after
        })
    }

    /// Starts the turn at its bot's desk. When the bot cannot answer, the chat is told why and `Err` says so.
    pub(super) async fn begin(&mut self, app: &App, room: &ChatRow, turn: Turn) -> Result<(), String> {
        let seats = app.hub.group_seats(&room.id).await.map_err(|e| format!("{e:#}"))?;
        let seat = may_answer(app, room, &seats, &turn).await?;
        // Written by someone who has left since: it does not reach the owner's tools.
        if turn.author != room.owner {
            return Err("the person who wrote has left the chat".into());
        }
        let (started, answer) = ask(app, room, seat, &seats, &turn).await.map_err(|e| format!("{e:#}"))?;
        self.working.insert(turn.bot.clone(), started);
        self.answers.push(Box::pin(async move { (turn, answer.await.ok().map(|a| a.message)) }));
        Ok(())
    }

    /// The next turn to end and its answer, none when it did not run; never ready while no desk works.
    pub(super) async fn ended(&mut self) -> (Turn, Option<ChatMessage>) {
        match self.answers.next().await {
            Some(ended) => ended,
            None => std::future::pending().await,
        }
    }

    /// Writes the answer from a desk into the chat, and gives it as written; none when there is nothing to write.
    pub(super) async fn post(&mut self, app: &App, room: &ChatRow, turn: &Turn, answer: Option<ChatMessage>) -> Option<ChatMessage> {
        let done = self.working.remove(&turn.bot)?;
        let marked = sqlx::query("UPDATE group_chat_bots SET desk_working = 0 WHERE chat = ? AND bot = ?").bind(&room.id).bind(&turn.bot).execute(&mut *app.hub.writer().await).await;
        if let Err(e) = marked {
            tracing::error!(chat = room.id, "cannot save that a desk is done: {e:#}");
        }
        let seated = of(app, &room.id).await.is_ok_and(|desks| desks.iter().any(|(_, d)| *d == done.desk));
        if !seated || !alone(app, &room.id).await {
            app.runners.close(&done.desk).await;
            return None;
        }
        let answer = match answer {
            Some(answer) => written(app, room, answer).await?,
            None if done.stopped => return None,
            None => {
                let name = app.hub.bot(&turn.bot).await.ok().flatten().map(|(_, b)| b.name.trim().to_owned()).unwrap_or_default();
                let line = i18n::Text::with(i18n::Key::GroupBotCutOff, [("bot", name)]).render(app.locale_of(&room.owner));
                crate::posted::done(&room.id, Author::System, vec![Part::Text { text: line }])
            }
        };
        match app.hub.add_posted(answer).await {
            Ok(message) => Some(message).filter(|m| matches!(m.author, Author::Bot { .. })),
            Err(e) => {
                tracing::error!(chat = room.id, "cannot write a desk's answer into the group chat: {e:#}");
                None
            }
        }
    }

    /// Stops every turn at work, those the chat did not ask for ([`said`]) with them, and those that only wait to start.
    pub(super) async fn stop(&mut self, app: &App, room: &str) {
        for w in self.working.values_mut() {
            w.stopped = true;
            if !app.hub.running(&w.desk).await {
                app.runners.close(&w.desk).await;
            }
        }
        let desks = of(app, room).await.unwrap_or_else(|e| {
            tracing::error!(chat = room, "cannot read a group chat's desks: {e:#}");
            self.working.values().map(|w| (String::new(), w.desk.clone())).collect()
        });
        for (_, desk) in desks {
            if app.hub.running(&desk).await {
                app.runners.stop(&desk).await;
            }
        }
    }

    /// Whether the chat may still have to be told why a turn waits.
    pub(super) fn untold(&self) -> bool {
        self.working.values().any(|w| !w.told)
    }

    /// Tells the chat what a turn that has not started waits for (its account at its limit), in the words the desk was
    /// told in, which the person does not read there.
    pub(super) async fn tell_held(&mut self, app: &App, room: &ChatRow) {
        for w in self.working.values_mut().filter(|w| !w.told) {
            w.told = true;
            if app.hub.running(&w.desk).await {
                continue;
            }
            let last = match app.hub.group_messages_after(&w.desk, 0, 1).await {
                Ok(last) => last.into_iter().next().map(|(_, m)| m),
                Err(e) => {
                    tracing::warn!(chat = w.desk, "cannot read why a desk waits: {e:#}");
                    None
                }
            };
            if let Some(m) = last.filter(|m| m.author == Author::System && m.id != w.ask)
                && let Err(e) = app.hub.add_system_message(&room.id, &text_of(&m)).await
            {
                tracing::error!(chat = room.id, "cannot say why a bot does not answer yet: {e:#}");
            }
        }
    }

    /// Writes the answers that are done into the chat before its runner closes.
    pub(super) async fn last_words(&mut self, app: &App, room: &ChatRow) {
        while !self.idle() {
            let Ok((turn, answer)) = tokio::time::timeout(LAST_WORDS, self.ended()).await else { return };
            // One that did not run is told of by the next start.
            if answer.is_some() {
                self.post(app, room, &turn, answer).await;
            }
        }
    }
}

/// Has the bot answer the turn's message at its desk; the answer comes on what this gives.
async fn ask(app: &App, room: &ChatRow, seat: &Seat, seats: &[Seat], turn: &Turn) -> anyhow::Result<(Working, oneshot::Receiver<crate::bot_answers::Answer>)> {
    let (desk, upto) = desk_of(app, room, &seat.bot).await?;
    // A session that begins now is told the chat since it was last started over, its own words with it.
    let new = !desk.session_started || desk.handoff;
    let from = fresh(app, &room.id).await.map_or(0, |(rev, _)| rev);
    let session = Session::Desk { upto: if new { from } else { upto.max(from) }, new };
    let (text, upto) = prompt(app, room, seat, seats, turn, session).await?;
    let words = text_of(&turn.message);
    let text = crate::memory_recall::with(app, &desk, true, &words, text).await;
    // A line of the server's, not a message of the person's: those are answered again when a start finds them
    // unanswered, and here nobody would read the answer.
    let line = app.hub.add_system_message(&desk.id, &format!("{}: {}", label(&turn.message.author).unwrap_or_default(), super::files::shown(&turn.message))).await?;
    sqlx::query("UPDATE group_chat_bots SET desk_upto = ?, desk_working = 1 WHERE chat = ? AND bot = ?")
        .bind(i64::try_from(upto)?)
        .bind(&room.id)
        .bind(&seat.bot.id)
        .execute(&mut *app.hub.writer().await)
        .await?;
    let (tx, answer) = oneshot::channel();
    let asked = crate::asked_words::among(app, std::slice::from_ref(&turn.chain)).await;
    // One step deep whatever the hand-overs before it, which the chat counts itself.
    let from = FromBot { bot: protocol::Bot::default(), chat: room.id.clone(), depth: 1, budget: turn.budget.clone(), reply: Reply::Wait(tx), owed: vec![], marks: crate::turn_info::Marks { asked, shared: false } };
    app.runners.send(&desk, Command::FromBot { prompt: text, from: Box::new(from) }).await;
    Ok((Working { desk: desk.id, chain: turn.chain.clone(), ask: line.id, told: false, stopped: false }, answer))
}

/// The bot's desk in the chat, made when it has none, and how far its session was told the chat.
async fn desk_of(app: &App, room: &ChatRow, bot: &protocol::Bot) -> anyhow::Result<(ChatRow, u64)> {
    let (desk, upto): (Option<String>, i64) = sqlx::query_as("SELECT desk, desk_upto FROM group_chat_bots WHERE chat = ? AND bot = ?").bind(&room.id).bind(&bot.id).fetch_one(&app.hub.read).await?;
    if let Some(desk) = desk
        && let Some(row) = app.hub.chat(&desk).await?
    {
        return Ok((row, u64::try_from(upto)?));
    }
    // Named after the bot, as the chat shows its desks at work by name.
    let made = protocol::Chat { id: crate::new_id(), title: bot.name.trim().to_owned(), bot: bot.id.clone(), thread_of: Some(room.id.clone()), ..Default::default() };
    let made = app.hub.add_chat(&room.owner, made).await?;
    sqlx::query("UPDATE group_chat_bots SET desk = ?, desk_upto = 0 WHERE chat = ? AND bot = ?").bind(&made.id).bind(&room.id).bind(&bot.id).execute(&mut *app.hub.writer().await).await?;
    let row = app.hub.chat(&made.id).await?.ok_or_else(|| anyhow::anyhow!("the desk is gone"))?;
    Ok((row, 0))
}

/// An answer from a desk as the group chat holds it: its words, files and the cards that only show; the steps, the
/// thoughts and the cards that already showed in the chat are left out. None for one that says nothing.
async fn written(app: &App, room: &ChatRow, answer: ChatMessage) -> Option<ChatMessage> {
    let last = answer.parts.iter().rev().find_map(|p| match p {
        Part::Text { text } if !text.trim().is_empty() => Some(text.as_str()),
        _ => None,
    });
    if answer.status == MessageStatus::Done && last.is_some_and(is_quiet) {
        return None;
    }
    let mut parts = vec![];
    for part in answer.parts {
        let kept = match &part {
            Part::Text { text } => !text.trim().is_empty(),
            Part::File { .. } | Part::Replies { .. } => true,
            Part::Card { id } => app.hub.card(id).await.ok().flatten().is_some_and(|c| c.spec.shows_only()),
            _ => false,
        };
        if kept {
            parts.push(part);
        }
    }
    if parts.is_empty() && answer.status != MessageStatus::Failed {
        return None;
    }
    Some(ChatMessage { status: answer.status, error: answer.error, ..crate::posted::done(&room.id, answer.author, parts) })
}
