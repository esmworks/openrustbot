//! Group chats: one chat with several bots and several people. Writing `@Name` picks the bot that answers, and
//! `@everyone` (or `@herkes`) asks every bot. A message naming no bot is offered to every bot of the chat, one after
//! another in their order, each reading what those before it said: a bot answers it only when it concerns it or it has
//! something to add, and otherwise answers [`QUIET`], which nobody sees. When every bot before it stayed quiet the
//! last one answers, so a person is not left unanswered. A message naming no bot that replies to a bot's message goes
//! to that bot alone, and one that follows a bot's question has that bot answer first (`addressed`), so the bot the
//! person answers is the one that hears them, and the others spend no turn on it. A bot's answer may `@` another bot of the chat, which then
//! answers, up to [`MAX_HOPS`] bots in a row without a person's message in between.
//!
//! One runner serves the whole chat. While others are in it with the owner it runs one turn at a time, so the chat has
//! one running turn like any chat (live text, stop, and the change log all keep working), and each bot has an agent
//! session of its own in it. In a chat whose only person is its owner nobody could reach through a bot what is the
//! owner's, so there the bots have their tools and work side by side, each at a desk of its own ([`desks`]). A session
//! is told what happened since it last spoke, each message labelled with who wrote it, before the message it answers:
//! a bot's own earlier answers are left out, its session has them already.
//!
//! The chat belongs to the person who made it, and every bot works for them: the bots must be ones they may use, and
//! each runs on its own engine and model under its own instructions. The other people in the chat must not reach what
//! the owner keeps privately through a bot, so with other people in the chat a bot has none of the server's tools (no notes or
//! memory, no tables, vault, browser or computer, no other bots, tasks, routines or follow-ups) and of the owner's
//! connections only those the owner opened to the chat ([`connections`]), and its instructions leave out the owner's
//! notes. It works in a folder of the chat's own.
//! What it spends counts against the owner's limits. The engines' own file and shell tools are not confined to that
//! folder (they are not for any chat), and they run as the server's user: so a person may be in a group chat only with
//! bots they could talk to on their own (theirs, or shared with them), and a bot answers a run of turns only when the
//! person who began it may use it. A group chat then lets nobody do through a bot more than sharing already let them.

pub(crate) mod connections;
pub(crate) mod desks;
pub mod go_on;

use crate::api::{Failure, bad};
use crate::hub::{ChatRow, Seat};
use crate::runner::{Budget, Command, McpKey};
use crate::{App, tools::MAX_DEPTH};
use engine::Driver;
use protocol::quiet::is_quiet;
use protocol::{Author, ChatMessage, MessageStatus, Part};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use tokio::sync::mpsc;

/// Bots answering bots in a row, from one person's message.
pub const MAX_HOPS: u32 = MAX_DEPTH;
/// Bots a single answer may hand over to.
const HANDOVERS_PER_ANSWER: usize = 2;
/// Turns waiting at most: what comes beyond is not answered, so one person cannot pile up the owner's spending.
const QUEUE_MAX: usize = 16;
/// How many messages a session is told at most when it has missed many.
const CATCH_UP: i64 = 60;
/// The longest a message is told in a catch-up, in characters.
const TOLD_MAX: usize = 4_000;
/// People and bots one group chat holds.
pub const BOTS_MAX: usize = 8;
pub const PEOPLE_MAX: usize = 50;

/// What a bot answers to stay quiet: the answer is taken out of the chat, so nobody sees it.
pub const QUIET: &str = crate::routines::QUIET;
/// The words after `@` that ask every bot of the chat.
const EVERYONE: [&str; 6] = ["everyone", "all", "herkes", "herkese", "hepiniz", "hepinize"];

/// What every bot of a group chat is told about it, after its own instructions.
pub const RULES: &str = "You are in a group chat with several people and other bots; each message is labelled with who wrote it. \
Answer the person or bot who wrote to you. When a message names no one and is offered to every bot, answer only when it \
concerns you or you have something useful to add that the others have not said; otherwise answer with only NO_REPLY, \
which nobody sees. Do not repeat what another bot already said. To hand a question to another bot of the chat, write its \
name with an @ in your answer, as @Name; that bot answers next. Hand over only when it helps, since hand-overs stop \
after a few in a row. In this chat you have no memory or notes and none of the chat app's own tools; what you know of \
the people is only what is said here. Say so if someone asks for more.";

/// How a bot was asked to answer, which decides whether it may stay quiet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// The message names it: it answers.
    Named,
    /// The message asks every bot (`@everyone`): it answers.
    Everyone,
    /// The message names no bot: it answers when it has something to say, else [`QUIET`].
    Open,
}

/// The bots of `bots` (id and name) that `text` names with `@Name`, in the order named. A name matches without regard
/// to case, also for Turkish letters (`@ışık` and `@Işık`), must be followed by something that cannot continue a name,
/// and must not sit inside a word (an address is not a mention); of several bots whose names begin the same, the
/// longest wins.
pub fn mentioned(text: &str, bots: &[(String, String)]) -> Vec<String> {
    scan(text, bots).0
}

/// A letter as names are compared: without regard to case, also for Turkish letters.
fn fold(c: char) -> char {
    match c {
        'ı' | 'İ' | 'I' => 'i',
        _ => c.to_lowercase().next().unwrap_or(c),
    }
}

/// A bot's name as a mention reads it, so two names that read the same are one name.
fn folded(name: &str) -> String {
    name.trim().chars().map(fold).collect()
}

/// [`mentioned`], and whether `text` also asks every bot with `@everyone` or one of its other words. A bot's name wins
/// over those words, so a bot called "Herkes" is still named.
fn scan(text: &str, bots: &[(String, String)]) -> (Vec<String>, bool) {
    fn word(c: char) -> bool {
        c.is_alphanumeric() || c == '_'
    }
    let chars: Vec<char> = text.chars().map(fold).collect();
    let mut names: Vec<(Vec<char>, &str)> = bots.iter().map(|(id, name)| (name.trim().chars().map(fold).collect::<Vec<_>>(), id.as_str())).filter(|(n, _)| !n.is_empty()).collect();
    names.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
    let everyone: Vec<Vec<char>> = EVERYONE.iter().map(|w| w.chars().collect()).collect();
    let mut found: Vec<String> = vec![];
    let mut all = false;
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c == '@' && i.checked_sub(1).and_then(|j| chars.get(j)).is_none_or(|p| !word(*p)) {
            // `i` is in range, so `i + 1` is at most the length.
            let rest = chars.get(i + 1..).unwrap_or_default();
            if let Some((name, id)) = names.iter().find(|(n, _)| rest.starts_with(n) && rest.get(n.len()).is_none_or(|c| !word(*c))) {
                if !found.iter().any(|f| f == id) {
                    found.push((*id).to_owned());
                }
                i += 1 + name.len();
                continue;
            }
            if let Some(w) = everyone.iter().find(|w| rest.starts_with(w) && rest.get(w.len()).is_none_or(|c| !word(*c))) {
                all = true;
                i += 1 + w.len();
                continue;
            }
        }
        i += 1;
    }
    (found, all)
}

/// Who answers a message of a person, and how: every bot of the chat in its order when it asks everyone, the bots it
/// names, or, naming none, the bot whose message it replies to (`replied`), as the person chose it by replying.
/// Otherwise every bot in its order, each free to stay quiet; when the chat's last words were a bot's question
/// (`asked`), that bot comes first and answers, since the person most likely answers it, and the others still may add
/// something, as a question mark is only a guess at who is answered. A chat of one bot has it answer.
pub fn addressed(text: &str, bots: &[(String, String)], replied: Option<&str>, asked: Option<&str>) -> Vec<(String, Ask)> {
    let (named, everyone) = scan(text, bots);
    let all = |ask| bots.iter().map(|(id, _)| (id.clone(), ask)).collect();
    // A bot taken out of the chat since it spoke leads nothing.
    let member = |bot: Option<&str>| bot.filter(|b| bots.iter().any(|(id, _)| id == b)).map(str::to_owned);
    if everyone {
        all(Ask::Everyone)
    } else if !named.is_empty() {
        named.into_iter().map(|id| (id, Ask::Named)).collect()
    } else if bots.len() == 1 {
        all(Ask::Named)
    } else if let Some(bot) = member(replied) {
        vec![(bot, Ask::Named)]
    } else if let Some(bot) = member(asked) {
        let others = bots.iter().filter(|(id, _)| *id != bot).map(|(id, _)| (id.clone(), Ask::Open)).collect::<Vec<_>>();
        std::iter::once((bot, Ask::Named)).chain(others).collect()
    } else {
        all(Ask::Open)
    }
}

/// Whether a bot's answer ends by asking something, so the person's next words most likely answer it.
fn asks(text: &str) -> bool {
    text.trim_end().ends_with(['?', '？', '؟'])
}

/// True while text streaming in may still turn out to be [`QUIET`], so it is held back.
fn may_be_quiet(text: &str) -> bool {
    QUIET.starts_with(text.trim()) || is_quiet(text)
}

fn failure(status: axum::http::StatusCode, code: protocol::ErrorCode, why: impl Into<i18n::Text>) -> Failure {
    Failure(status, code, why.into())
}

/// The bots and people a group chat is to hold, checked: the owner may use each bot and none is archived, the bots'
/// names differ, and each person is on the server. The owner is in the chat anyway, so not among the people. Gives the
/// ids, without repeats.
async fn check(app: &App, owner: &str, bots: &[String], people: &[String]) -> Result<(Vec<String>, Vec<String>), Failure> {
    use axum::http::StatusCode;
    use i18n::{Key, Text};
    let mut ids: Vec<String> = vec![];
    for id in bots {
        if !ids.contains(id) {
            ids.push(id.clone());
        }
    }
    if ids.is_empty() || ids.len() > BOTS_MAX {
        return Err(bad(Text::with(Key::GroupChatBots, [("max", BOTS_MAX.to_string())])));
    }
    let mut names: Vec<String> = vec![];
    for id in &ids {
        let found = app.hub.bot(id).await?;
        match (found, app.hub.use_of(owner, id)) {
            (Some((_, b)), Some(_)) if b.archived != Some(true) => {
                // Compared as a mention reads them: two names that read the same could not both be named.
                let name = folded(&b.name);
                if names.contains(&name) {
                    return Err(bad(Text::with(Key::GroupChatNameClash, [("name", b.name.trim().to_owned())])));
                }
                names.push(name);
            }
            _ => return Err(failure(StatusCode::NOT_FOUND, protocol::ErrorCode::NotFound, Key::NoSuchBot)),
        }
    }
    let known: Vec<(String, String)> = crate::access::people(app).await?.into_iter().map(|p| (p.id, p.name)).collect();
    let mut who: Vec<String> = vec![];
    for id in people {
        if id == owner || who.contains(id) {
            continue;
        }
        let Some((_, person)) = known.iter().find(|(k, _)| k == id) else {
            return Err(failure(StatusCode::NOT_FOUND, protocol::ErrorCode::NotFound, Key::NoSuchPersonHere));
        };
        // Each bot runs its engine's own shell as the server's user: only someone who may already talk to it alone
        // is let talk to it here.
        for bot in &ids {
            if app.hub.use_of(id, bot).is_none() {
                let name = app.hub.bot(bot).await?.map(|(_, b)| b.name).unwrap_or_default();
                return Err(failure(
                    StatusCode::FORBIDDEN,
                    protocol::ErrorCode::Forbidden,
                    Text::with(Key::GroupChatBotNotTheirs, [("person", person.clone()), ("bot", name)]),
                ));
            }
        }
        who.push(id.clone());
    }
    if who.len() > PEOPLE_MAX {
        return Err(bad(Text::with(Key::GroupChatPeople, [("max", PEOPLE_MAX.to_string())])));
    }
    Ok((ids, who))
}

/// `POST /api/group-chats`.
pub async fn create(app: &App, me: &protocol::Person, new: protocol::CreateGroupChat) -> Result<protocol::Chat, Failure> {
    let title = new.title.trim();
    if title.is_empty() || title.chars().count() > 120 {
        return Err(bad(i18n::Text::with(i18n::Key::ChatTitleLength, [("max", "120".to_owned())])));
    }
    let (bots, people) = check(app, &me.id, &new.bots, &new.people).await?;
    Ok(app.hub.create_group_chat(&me.id, title, &bots, &people).await?)
}

/// `PUT /api/chats/{chat}/members`: only the chat's owner.
pub async fn set_members(app: &App, me: &protocol::Person, chat: &ChatRow, set: protocol::SetGroupMembers) -> Result<protocol::Chat, Failure> {
    if !chat.group {
        return Err(bad(i18n::Key::NotAGroupChat));
    }
    if chat.owner != me.id {
        return Err(failure(axum::http::StatusCode::FORBIDDEN, protocol::ErrorCode::Forbidden, i18n::Key::GroupChatOwnerOnly));
    }
    let (bots, people) = check(app, &me.id, &set.bots, &set.people).await?;
    let desks = desks::of(app, &chat.id).await?;
    let seated: Vec<String> = app.hub.group_seats(&chat.id).await?.into_iter().map(|seat| seat.bot.id).filter(|bot| !bots.contains(bot)).collect();
    let left = crate::agent_records::of_leaving(app, std::slice::from_ref(&chat.id), &seated).await?;
    let made = app.hub.set_group_members(&chat.id, &bots, &people).await?;
    crate::agent_records::forget(app, left).await;
    for (bot, desk) in desks {
        if !people.is_empty() || !bots.contains(&bot) {
            desks::leave(app, &desk).await;
        }
    }
    Ok(made)
}

/// `POST /api/chats/{chat}/fresh` on a group chat, by its owner only: every bot's session begins again, and is told
/// only what is said after the note left in the chat, so the bots meet anew. The messages stay to read. Refused while
/// a bot answers, so no turn under way carries the earlier talk past the note.
pub async fn start_over(app: &App, me: &protocol::Person, chat: &ChatRow) -> Result<(), Failure> {
    if chat.owner != me.id {
        return Err(failure(axum::http::StatusCode::FORBIDDEN, protocol::ErrorCode::Forbidden, i18n::Key::GroupChatOwnerOnly));
    }
    let desks = desks::of(app, &chat.id).await?;
    let mut busy = app.hub.running(&chat.id).await || desks::any_working(app, &chat.id).await?;
    for (_, desk) in &desks {
        busy |= app.hub.running(desk).await;
    }
    if busy {
        return Err(crate::api::busy(i18n::Key::ChatBusy));
    }
    for (_, desk) in &desks {
        Box::pin(crate::chats::start_over(app, me, desk)).await?;
    }
    let words = i18n::Text::from(i18n::Key::ContextReset).render(app.locale_of(&me.id));
    let note = app.hub.add_system_message(&chat.id, &words).await?;
    // Read before the writer is held: reading the bots takes the hub too.
    let seats = app.hub.group_seats(&chat.id).await?;
    let mut conn = app.hub.writer().await;
    sqlx::query("UPDATE chats SET fresh_from = ? WHERE id = ?").bind(&note.id).bind(&chat.id).execute(&mut *conn).await.map_err(anyhow::Error::from)?;
    for seat in seats {
        sqlx::query(
            "UPDATE group_chat_bots SET session_id = ?, session_started = 0, read_upto = COALESCE((SELECT rev FROM messages WHERE id = ?), read_upto)
             WHERE chat = ? AND bot = ?",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(&note.id)
        .bind(&chat.id)
        .bind(&seat.bot.id)
        .execute(&mut *conn)
        .await
        .map_err(anyhow::Error::from)?;
    }
    Ok(())
}

/// A person's message in a group chat, from the owner or a member: saved, and handed to the bots it names.
pub async fn deliver(app: &App, me: &protocol::Person, chat: &ChatRow, nonce: &str, text: &str, files: bool, reply_to: Option<&str>) -> Result<protocol::Sent, Failure> {
    if files {
        return Err(bad(i18n::Key::GroupChatNoFiles));
    }
    // A reply names a bot's message of this chat, as in a chat with one bot; it picks who answers (`addressed`).
    let quoted = match reply_to {
        Some(id) => match app.hub.message(id).await? {
            Some(m) if m.chat == chat.id && matches!(m.author, Author::Bot { .. }) => Some(protocol::Quoted { id: m.id.clone(), text: crate::hub::excerpt(&text_of(&m), 160) }),
            _ => return Err(bad(i18n::Key::ReplyBotOnly)),
        },
        None => None,
    };
    let sent = app.hub.add_person_message_with(&chat.id, me, nonce, text, &[], quoted).await?;
    if sent.created {
        app.runners.send(chat, Command::GroupSaid(Box::new(sent.message.clone()))).await;
    }
    Ok(sent)
}

/// A turn waiting to run: which bot answers which message, and how far into a run of bots answering bots it is.
#[derive(Debug)]
struct Turn {
    bot: String,
    /// The message the bot answers.
    message: ChatMessage,
    /// 0 for a person's message, one more for each bot that handed over since.
    depth: u32,
    /// The person's message the run of turns began with, so the limit is said once per run.
    chain: String,
    /// Who wrote that message: every bot of the run must be one they may use.
    author: String,
    /// How it was asked: an open turn may stay quiet.
    ask: Ask,
    /// Run again in a new session after its own could not go on, which happens once.
    renewed: bool,
    /// Which time this is that a bot goes on by itself ([`go_on`]); none for a turn someone's words started.
    again: Option<u32>,
    /// How many times the bots of the whole run of turns went on by themselves.
    went_on: go_on::Times,
    /// The messages to other bots the whole run of turns may still send, from the bots' desks.
    budget: Budget,
}

/// A bot's agent in the chat, kept between its turns.
struct Open<'a> {
    row: ChatRow,
    driver: Driver,
    _key: Option<McpKey<'a>>,
    /// The account its agent runs on.
    account: Option<String>,
    session_saved: bool,
    /// What it was told of the connections open to the chat.
    connections: String,
}

struct Running {
    turn: Turn,
    /// Text held back while it may still be [`QUIET`].
    held: String,
    /// Whether the turn's text is going out to the chat, so nothing more is held.
    shown: bool,
    /// Why the turn failed, in the engine's words, when it did.
    failed: Option<String>,
    /// Whether its answer ends saying that work is left.
    tail: go_on::Tail,
    /// Whether Stop came while it ran; its end may have been on its way already.
    stopped: bool,
}

impl Running {
    fn of(turn: Turn) -> Self {
        Running { turn, held: String::new(), shown: false, failed: None, tail: go_on::Tail::default(), stopped: false }
    }
}

pub fn boxed_run(app: Arc<App>, chat: ChatRow, rx: mpsc::UnboundedReceiver<Command>) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
    Box::pin(run(app, chat, rx))
}

async fn run(app: Arc<App>, room: ChatRow, mut rx: mpsc::UnboundedReceiver<Command>) {
    let mut open: HashMap<String, Open<'_>> = HashMap::new();
    let mut queue: VecDeque<Turn> = VecDeque::new();
    let mut running: Option<Running> = None;
    let mut said_limit: Option<String> = None;
    // The person's messages some bot has answered, so the last bot offered one of them knows whether it is left to it.
    let mut spoke: std::collections::HashSet<String> = std::collections::HashSet::new();
    // The bot whose question was the chat's last words, until a person writes: it answers the next message first.
    // Kept here alone, so a restart forgets it and that message goes to every bot as before.
    let mut asked: Option<String> = None;
    // The turns running at the bots' desks, when the owner is alone in the chat.
    let mut desks = desks::Desks::default();
    // Keeps the running turn to its bot's limit on one turn.
    let mut watch = crate::turn_limit::Watch::default();
    let idle = app.config.idle_close;
    loop {
        if running.is_none() && desks.idle() && queue.is_empty() {
            spoke.clear();
        }
        if running.is_none()
            && !queue.is_empty()
            && let alone = desks::alone(&app, &room.id).await
            && let Some(mut turn) = if alone { desks.next(&app, &queue).and_then(|i| queue.remove(i)) } else if desks.idle() { queue.pop_front() } else { None }
        {
            // The last bot offered a message every bot before it let pass answers it: a person is not left unanswered.
            if turn.ask == Ask::Open && !spoke.contains(&turn.chain) && !queue.iter().any(|t| t.chain == turn.chain && t.ask == Ask::Open) {
                turn.ask = Ask::Named;
            }
            if alone {
                let bot = turn.bot.clone();
                if let Err(why) = desks.begin(&app, &room, turn).await {
                    tracing::info!(chat = room.id, bot, "a bot does not answer at its desk in the group chat: {why}");
                }
                continue;
            }
            match begin(&app, &room, &mut open, &turn).await {
                Ok(()) => running = Some(Running::of(turn)),
                Err(why) => {
                    tracing::info!(chat = room.id, bot = turn.bot, "a bot does not answer in the group chat: {why}");
                    // The next bot in line answers now; nothing else would wake the loop for it.
                    continue;
                }
            }
        }
        tokio::select! {
            cmd = rx.recv() => match cmd {
                Some(Command::GroupSaid(message)) => {
                    if let Author::Bot { id: bot, .. } = &message.author {
                        asked = asks(&text_of(&message)).then(|| bot.clone());
                        hand_over(&app, &room, &desks::unasked(&room, bot, &message), &message, &mut queue, &mut said_limit).await;
                    }
                    let Author::Person { id: author, .. } = &message.author else { continue };
                    // The person speaking takes the floor: a bot still waiting only to see whether it has something
                    // to say about an earlier message reads it with this one instead.
                    queue.retain(|t| t.ask != Ask::Open);
                    let bots = bots_of(&app, &room.id).await;
                    let text = text_of(&message);
                    let replied = match &message.reply_to {
                        Some(q) => match app.hub.message(&q.id).await {
                            Ok(Some(m)) => match m.author {
                                Author::Bot { id, .. } => Some(id),
                                _ => None,
                            },
                            // Gone since: the message goes to whom it would without the reply.
                            Ok(None) => None,
                            Err(e) => {
                                tracing::error!(chat = room.id, "cannot read the message a reply names: {e:#}");
                                None
                            }
                        },
                        None => None,
                    };
                    // A bot whose share was taken back since leads nothing: the message goes as if to no one, so
                    // some bot still answers it.
                    let usable = |bot: Option<String>| bot.filter(|b| app.hub.use_of(author, b).is_some());
                    let (replied, asked) = (usable(replied), usable(asked.take()));
                    let (budget, went_on) = (Budget::new(crate::tools::SENDS_IN_ALL.into()), go_on::Times::default());
                    let to = addressed(&text, &bots, replied.as_deref(), asked.as_deref());
                    // Work a bot was to go on with by itself waits behind the message, and is left when that is for it.
                    let mut left: VecDeque<Turn>;
                    (left, queue) = std::mem::take(&mut queue).into_iter().partition(|t| t.again.is_some());
                    left.retain(|t| !to.iter().any(|(bot, ask)| *bot == t.bot && *ask != Ask::Open));
                    for (bot, ask) in to {
                        // A share taken back since the person joined: that bot no longer answers them.
                        if app.hub.use_of(author, &bot).is_none() {
                            continue;
                        }
                        if !enqueue(&app, &room, &mut queue, Turn { bot, chain: message.id.clone(), message: (*message).clone(), depth: 0, author: author.clone(), ask, renewed: false, again: None, went_on: went_on.clone(), budget: budget.clone() }).await {
                            break;
                        }
                    }
                    queue.append(&mut left);
                }
                Some(Command::Stop) => {
                    // What is stopped is not followed by the turns it would have started.
                    queue.clear();
                    desks.stop(&app, &room.id).await;
                    crate::cards::skip_approvals(&app, &room.id).await;
                    if let Some(r) = &mut running {
                        r.stopped = true;
                        if let Some(o) = open.get_mut(&r.turn.bot) && let Err(e) = o.driver.stop().await {
                            tracing::warn!(chat = room.id, "stop failed: {e:#}");
                        }
                    }
                }
                Some(Command::Close) | None => {
                    desks.last_words(&app, &room).await;
                    for (_, mut o) in open.drain() {
                        o.driver.close().await;
                    }
                    return;
                }
                // A group chat has no "continue", and its bots are read again at every turn.
                Some(_) => {}
            },
            event = next_event(&mut open, running.as_ref()), if running.is_some() => {
                let Some(r) = running.as_mut() else { continue };
                let Some(o) = open.get_mut(&r.turn.bot) else { running = None; continue };
                let event = match event {
                    Some(event) => watch.pass(&app, &o.row, &mut o.driver, event).await,
                    None => None,
                };
                let event = match event {
                    Some(event) => hold(&app, &o.row, r, event).await,
                    None => None,
                };
                let event = match event {
                    Some(event) => r.tail.pass(&app, &o.row, event).await,
                    None => None,
                };
                if let Some(engine::Event::Ended(engine::End::Failed(why))) = &event {
                    r.failed = Some(why.clone());
                }
                if let Some(event) = &event {
                    crate::plan::heard(&app, &o.row, o.account.as_deref(), event).await;
                }
                let goes_on = r.tail.more && !r.stopped;
                let again = if goes_on { go_on::next(&app, &room, &r.turn, &queue).await } else { None };
                if let Some(event) = event
                    && let Some(message) = crate::runner::apply(&app, &o.row, event).await
                {
                    let Some(done) = running.take() else { continue };
                    match message {
                        Some(message) if message.status == MessageStatus::Done => {
                            if !done.shown && is_quiet(&done.held) {
                                // The bot let the message pass: its answer leaves the chat.
                                match app.hub.delete_messages(&room.id, std::slice::from_ref(&message.id)).await {
                                    Ok(hashes) => {
                                        if let Err(e) = crate::files::remove_unused(&app, hashes).await {
                                            tracing::warn!(chat = room.id, "cannot remove a quiet answer's files: {e:#}");
                                        }
                                    }
                                    Err(e) => tracing::error!(chat = room.id, "cannot take a quiet answer out of the chat: {e:#}"),
                                }
                            } else {
                                asked = asks(&text_of(&message)).then(|| done.turn.bot.clone());
                                spoke.insert(done.turn.chain.clone());
                                hand_over(&app, &room, &done.turn, &message, &mut queue, &mut said_limit).await;
                                // Its answer to a later message says itself whether work is left.
                                queue.retain(|t| t.again.is_none() || t.bot != done.turn.bot || t.chain == done.turn.chain);
                                if goes_on {
                                    go_on::after(&app, &room, &done.turn, &text_of(&message), again, &mut queue).await;
                                }
                            }
                        }
                        Some(message) => {
                            if let Some(trouble) = done.failed.as_deref().and_then(crate::turn_trouble::session_cannot_go_on)
                                && let Some(again) = renew(&app, &room, done, &message, trouble).await
                            {
                                queue.push_front(again);
                            }
                        }
                        None => {}
                    }
                }
                if !o.session_saved && o.driver.session_started() {
                    match app.hub.mark_seat_started(&room.id, &o.row.bot.id, &o.row.session_id).await {
                        Ok(()) => o.session_saved = true,
                        Err(e) => tracing::error!(chat = room.id, "cannot save that a session started: {e:#}"),
                    }
                }
            }
            (turn, answer) = desks.ended(), if !desks.idle() => {
                if let Some(message) = desks.post(&app, &room, &turn, answer).await && message.status == MessageStatus::Done {
                    asked = asks(&text_of(&message)).then(|| turn.bot.clone());
                    spoke.insert(turn.chain.clone());
                    hand_over(&app, &room, &turn, &message, &mut queue, &mut said_limit).await;
                }
            }
            _ = tokio::time::sleep(desks::HELD_AFTER), if desks.untold() => desks.tell_held(&app, &room).await,
            _ = tokio::time::sleep(idle), if running.is_none() && !open.is_empty() => {
                for o in open.values_mut() {
                    o.driver.close().await;
                }
                // Each is made again for its next turn, but one whose session could not be saved is known only here.
                open.retain(|_, o| !o.session_saved && crate::runner_leave::only_here(&o.driver));
            }
            // Which bot asked last is known only here, so it answers first; without that a new runner does as well.
            _ = tokio::time::sleep(idle), if running.is_none() && desks.idle() && queue.is_empty() && open.is_empty() && asked.is_none() => {
                if app.runners.leave(&room.id, &mut rx).await {
                    return;
                }
            }
        }
    }
}

/// Holds back the text of a turn while it may still be [`QUIET`], and lets it out, all held text at once, as
/// soon as it cannot be or something else of the turn shows. The end of the turn passes as it is: what is held then is
/// only the quiet answer, or text the turn's end must still carry, which goes out first.
async fn hold(app: &App, row: &ChatRow, r: &mut Running, event: engine::Event) -> Option<engine::Event> {
    use engine::Event;
    if r.shown {
        return Some(event);
    }
    match event {
        Event::Text(t) => {
            r.held.push_str(&t);
            if may_be_quiet(&r.held) {
                return None;
            }
            r.shown = true;
            Some(Event::Text(std::mem::take(&mut r.held)))
        }
        Event::TakenBack(t) => {
            r.held.truncate(r.held.strip_suffix(t.as_str()).map_or(r.held.len(), str::len));
            None
        }
        Event::Ended(end) => {
            if !(r.held.is_empty() || is_quiet(&r.held) && matches!(end, engine::End::Done)) {
                r.shown = true;
                let _ = crate::runner::apply(app, row, Event::Text(std::mem::take(&mut r.held))).await;
            }
            Some(Event::Ended(end))
        }
        Event::Thought(_) | Event::ToolStarted { .. } if !r.held.is_empty() => {
            r.shown = true;
            let _ = crate::runner::apply(app, row, Event::Text(std::mem::take(&mut r.held))).await;
            Some(event)
        }
        other => Some(other),
    }
}

/// The next event of the running turn's agent; never ready when nothing runs.
async fn next_event(open: &mut HashMap<String, Open<'_>>, running: Option<&Running>) -> Option<engine::Event> {
    match running.and_then(|r| open.get_mut(&r.turn.bot)) {
        Some(o) => o.driver.next_event().await,
        None => std::future::pending().await,
    }
}

async fn bots_of(app: &App, chat: &str) -> Vec<(String, String)> {
    match app.hub.group_seats(chat).await {
        Ok(seats) => seats.into_iter().map(|s| (s.bot.id, s.bot.name)).collect(),
        Err(e) => {
            tracing::error!(chat, "cannot read the bots of a group chat: {e:#}");
            vec![]
        }
    }
}

fn text_of(m: &ChatMessage) -> String {
    words_of(&m.parts)
}

fn words_of(parts: &[Part]) -> String {
    parts
        .iter()
        .filter_map(|p| match p {
            Part::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// After a bot's answer: the bots it names answer next, unless that is too many bots answering bots in a row.
async fn hand_over(app: &App, room: &ChatRow, done: &Turn, answer: &ChatMessage, queue: &mut VecDeque<Turn>, said_limit: &mut Option<String>) {
    let (named, everyone) = handed_to(&text_of(answer), &bots_of(app, &room.id).await, &done.bot);
    if named.is_empty() {
        return;
    }
    if done.depth + 1 > MAX_HOPS {
        if said_limit.as_deref() != Some(done.chain.as_str()) {
            *said_limit = Some(done.chain.clone());
            let note = format!("The bots handed the conversation to each other {MAX_HOPS} times in a row, so no bot answers now. Write a message to go on.");
            if let Err(e) = app.hub.add_system_message(&room.id, &note).await {
                tracing::error!(chat = room.id, "cannot say that the hand-overs stopped: {e:#}");
            }
        }
        return;
    }
    for bot in named {
        if app.hub.use_of(&done.author, &bot).is_none() {
            continue;
        }
        // A bot already waiting to answer reads this answer then, and now has to answer.
        if let Some(waiting) = queue.iter_mut().find(|t| t.bot == bot && (t.again.is_none() || t.chain == done.chain)) {
            waiting.ask = Ask::Named;
            continue;
        }
        if !done.went_on.hands_over() {
            go_on::tell_left(app, room, done).await;
            return;
        }
        let ask = if everyone { Ask::Everyone } else { Ask::Named };
        if !enqueue(app, room, queue, Turn { bot, message: answer.clone(), depth: done.depth + 1, chain: done.chain.clone(), author: done.author.clone(), ask, renewed: false, again: None, went_on: done.went_on.clone(), budget: done.budget.clone() }).await {
            return;
        }
    }
}

/// The bots an answer of bot `from` hands over to, and whether it asked every bot: those it names, or the others for
/// `@everyone`, at most [`HANDOVERS_PER_ANSWER`] either way. `@everyone` hands over as naming the others would, so to
/// no more of them: an answer that only quotes a person's `@everyone` does not set every bot of the chat going.
fn handed_to(text: &str, bots: &[(String, String)], from: &str) -> (Vec<String>, bool) {
    let (named, everyone) = scan(text, bots);
    let named = if everyone { bots.iter().map(|(id, _)| id.clone()).collect() } else { named };
    (named.into_iter().filter(|b| b != from).take(HANDOVERS_PER_ANSWER).collect(), everyone)
}

/// Queues a turn unless [`QUEUE_MAX`] wait already; then the chat is told and `false` (the callers stop at the first,
/// so one message or answer says it once).
async fn enqueue(app: &App, room: &ChatRow, queue: &mut VecDeque<Turn>, turn: Turn) -> bool {
    if queue.len() >= QUEUE_MAX {
        let note = format!("{QUEUE_MAX} answers are already waiting, so the bots do not answer this one. Write again once they are done.");
        if let Err(e) = app.hub.add_system_message(&room.id, &note).await {
            tracing::error!(chat = room.id, "cannot say that the queue is full: {e:#}");
        }
        return false;
    }
    queue.push_back(turn);
    true
}

/// The seat of the bot that is to answer, unless it cannot now: then the chat is told why, and `Err` says so.
async fn may_answer<'s>(app: &App, room: &ChatRow, seats: &'s [Seat], turn: &Turn) -> Result<&'s Seat, String> {
    // A turn that waited while the owner started the chat over answers what came before the note: it would carry the
    // earlier talk into the new sessions, so it does not run.
    if fresh(app, &room.id).await.is_some_and(|(_, at)| turn.message.created_at < at) {
        return Err("the chat was started over after its message".into());
    }
    let Some(seat) = seats.iter().find(|s| s.bot.id == turn.bot) else { return Err("the bot is no longer in the chat".into()) };
    let bot = &seat.bot;
    // The owner may have lost the bot since it was added.
    let why = if bot.archived == Some(true) {
        Some("is archived")
    } else if bot.paused == Some(true) {
        Some("is paused")
    } else if app.hub.use_of(&room.owner, &bot.id).is_none() {
        Some("is no longer shared with the owner of this chat")
    } else if app.hub.use_of(&turn.author, &bot.id).is_none() {
        // The person whose message began the run may have lost the bot while the turn waited.
        Some("is no longer shared with the person who wrote")
    } else {
        None
    };
    if let Some(why) = why {
        let _ = app.hub.add_system_message(&room.id, &format!("{} {why}, so it does not answer.", bot.name)).await;
        return Err(format!("the bot {why}"));
    }
    Ok(seat)
}

/// Starts the turn: reads the bot again (it may have changed), opens its agent if it is not open, tells it what it
/// missed. When it cannot answer the chat is told why, and `Err` says so.
async fn begin<'a>(app: &'a App, room: &ChatRow, open: &mut HashMap<String, Open<'a>>, turn: &Turn) -> Result<(), String> {
    let seats = app.hub.group_seats(&room.id).await.map_err(|e| format!("{e:#}"))?;
    let seat = may_answer(app, room, &seats, turn).await?;
    let bot = &seat.bot;
    let row = ChatRow {
        id: room.id.clone(),
        owner: room.owner.clone(),
        bot: bot.clone(),
        engine: bot.engine.clone().unwrap_or_default(),
        session_id: seat.session_id.clone(),
        session_started: seat.session_started,
        archived: false,
        handoff: false,
        group: true,
        guest: None,
    };
    let connections = connections::rules(&connections::open_to(app, &room.id, &room.owner, &bot.id).await);
    // The agent is made again when its bot or session changed since it was opened, or the connections open to the chat.
    if open.get(&bot.id).is_some_and(|o| o.row.bot != row.bot || o.row.session_id != row.session_id || o.connections != connections) && let Some(mut old) = open.remove(&bot.id) {
        old.driver.close().await;
    }
    if !open.contains_key(&bot.id) {
        let account = crate::turn_trouble::account_now(app, &row).await;
        let (driver, key) = crate::runner::make_driver_with(app, &row, &crate::runner::Plan { account: account.clone(), ..Default::default() }).await;
        open.insert(bot.id.clone(), Open { account, session_saved: row.session_started, row: row.clone(), driver, _key: key, connections });
    }
    let o = open.get_mut(&bot.id).ok_or_else(|| "the bot's agent could not be opened".to_owned())?;
    o.row = row;
    let (prompt, upto) = prompt(app, room, seat, &seats, turn, Session::Seat).await.map_err(|e| format!("{e:#}"))?;
    let mut prompt = crate::clock::with(app, &o.row, "", prompt).await;
    if matches!(o.driver, Driver::Agent(_)) && seat.session_started {
        prompt = connections::as_now(&prompt, &o.connections);
    }
    // An agent that cannot open its session again starts a new one that has to be told the chat.
    if matches!(o.driver, Driver::Agent(_)) && !o.driver.is_open() && seat.session_started {
        o.driver.set_recap(recap(app, &room.id, &bot.id).await);
    }
    match crate::runner::start(app, &o.row, &mut o.driver, &prompt, false, false, &[]).await {
        Ok(()) => {
            if let Err(e) = app.hub.set_seat_cursor(&room.id, &bot.id, upto).await {
                tracing::error!(chat = room.id, "cannot save what a session was told: {e:#}");
            }
            Ok(())
        }
        Err(_) => Err("the turn did not start".into()),
    }
}

fn label(author: &Author) -> Option<String> {
    match author {
        Author::Person { name, .. } | Author::Bot { name, .. } => Some(name.clone()),
        _ => None,
    }
}

fn told(text: &str) -> String {
    // The others in the chat must not have the agent read pictures off the server's disk.
    let text = engine::pictures::defused(text.trim());
    let text = text.as_str();
    if text.chars().count() <= TOLD_MAX { text.to_owned() } else { format!("{}…", text.chars().take(TOLD_MAX).collect::<String>()) }
}

/// Which of a bot's sessions is told the chat: the one it has in the chat itself, or the one at its desk, told up to
/// `upto`, that remembers what it said from there unless it is `new`.
#[derive(Clone, Copy)]
enum Session {
    Seat,
    Desk { upto: u64, new: bool },
}

impl Session {
    /// Whether the bot's own message `m` was written in this session, which then knows it. What was said from a desk
    /// is brought into the chat, so no turn of the chat holds it.
    fn wrote(self, m: &ChatMessage) -> bool {
        match self {
            Session::Seat => m.turn.is_some(),
            Session::Desk { new, .. } => !new && m.turn.is_none(),
        }
    }
}

/// What the bot's session is told: who is in the chat, what came since it last spoke (not its own words, which it has),
/// and the message it answers. Also the number of the newest message it is told of. At its desk the bot has the owner's
/// tools, so there it is not told what people wrote who have left the chat since.
async fn prompt(app: &App, room: &ChatRow, seat: &Seat, seats: &[Seat], turn: &Turn, session: Session) -> anyhow::Result<(String, u64)> {
    let after = match session {
        Session::Seat => seat.read_upto,
        Session::Desk { upto, .. } => upto,
    };
    let missed = app.hub.group_messages_after(&room.id, after, CATCH_UP + 1).await?;
    let cut = missed.len() as i64 > CATCH_UP;
    let upto = missed.last().map_or(after, |(rev, _)| *rev);
    let mut lines: Vec<String> = vec![];
    for (_, m) in missed.iter().skip(usize::from(cut)) {
        let own = matches!(&m.author, Author::Bot { id, .. } if *id == seat.bot.id);
        let left = matches!((session, &m.author), (Session::Desk { .. }, Author::Person { id, .. }) if *id != room.owner);
        if m.id == turn.message.id || left || own && session.wrote(m) {
            continue;
        }
        let (Some(who), text) = (if own { Some("You".to_owned()) } else { label(&m.author) }, text_of(m)) else { continue };
        if text.trim().is_empty() {
            continue;
        }
        lines.push(format!("{who}: {}", told(&text)));
    }
    let people = app.hub.group_people(&room.id).await?;
    let mut out = format!(
        "[Group chat. People: {}. Bots: {}.]\n",
        people.join(", "),
        seats.iter().map(|s| if s.bot.id == seat.bot.id { format!("{} (you)", s.bot.name) } else { s.bot.name.clone() }).collect::<Vec<_>>().join(", ")
    );
    if matches!(session, Session::Seat) {
        out.push_str(go_on::REMINDER);
    }
    if !lines.is_empty() {
        out.push_str(if cut { "Since you last spoke (earlier messages left out):\n" } else { "Since you last spoke:\n" });
        out.push_str(&lines.join("\n"));
        out.push_str("\n\n");
    } else {
        out.push('\n');
    }
    let from = label(&turn.message.author).unwrap_or_else(|| "Someone".into());
    let said = told(&text_of(&turn.message));
    let replying = replying_to(app, seat, turn).await;
    out.push_str(&match (turn.again, turn.ask) {
        (Some(times), _) => go_on::asked(times, &from, &said),
        (None, Ask::Named) => format!("{from} writes to you{replying}: {said}"),
        (None, Ask::Everyone) => format!("{from} writes to every bot of the chat, you too{replying}: {said}"),
        // One paragraph with the message: an agent reads the last paragraph as what it is asked.
        (None, Ask::Open) => format!(
            "{from} writes to the chat, naming no one{replying} (answer only if it concerns you or you have something to add that was not said yet; otherwise answer with only {QUIET}): {said}"
        ),
    });
    // A line begins with a name a person chose, which `told` does not look at: what the files header would start is
    // turned aside in the whole text.
    Ok((engine::pictures::defused(&out), upto))
}

/// The words that tell a bot which bot's message the person's message replies to, with its start, so the bot knows
/// what is answered even when it is far back; nothing when the message replies to none, or to one gone since.
async fn replying_to(app: &App, seat: &Seat, turn: &Turn) -> String {
    let Some(q) = &turn.message.reply_to else { return String::new() };
    let whose = match app.hub.message(&q.id).await {
        Ok(Some(m)) => match &m.author {
            Author::Bot { id, .. } if *id == seat.bot.id => "your message".to_owned(),
            author => match label(author) {
                Some(name) => format!("{name}'s message"),
                None => return String::new(),
            },
        },
        Ok(None) => return String::new(),
        Err(e) => {
            tracing::error!(chat = turn.message.chat, "cannot read the message a reply names: {e:#}");
            return String::new();
        }
    };
    format!(", replying to {whose} \"{}\"", told(&q.text))
}

/// The chat as a session that remembers none of it is told, its own words marked.
async fn recap(app: &App, chat: &str, bot: &str) -> Option<String> {
    // Only what was said since the chat was last started over, as a session is told then.
    let after = fresh(app, chat).await.map_or(0, |(rev, _)| rev);
    let said = app.hub.group_messages_after(chat, after, 40).await.ok()?;
    let lines: Vec<String> = said
        .iter()
        .filter_map(|(_, m)| {
            let text = text_of(m);
            let who = match &m.author {
                Author::Bot { id, .. } if id == bot => "You".to_owned(),
                other => label(other)?,
            };
            (!text.trim().is_empty()).then(|| format!("{who}: {}", told(&text)))
        })
        .collect();
    (!lines.is_empty()).then(|| engine::pictures::defused(&lines.join("\n\n")))
}

/// The note the chat was last started over at, if it was: its change-log number and when it was written.
async fn fresh(app: &App, chat: &str) -> Option<(u64, i64)> {
    let found: Option<(i64, i64)> = sqlx::query_as("SELECT m.rev, m.created_at FROM chats c JOIN messages m ON m.id = c.fresh_from WHERE c.id = ?")
        .bind(chat)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(|e| tracing::error!(chat, "cannot read where a group chat was started over: {e:#}"))
        .ok()
        .flatten();
    found.map(|(rev, at)| (u64::try_from(rev).unwrap_or(0), at))
}

/// A bot's session in the chat that cannot go on (gone, or grown too long for its model) is replaced by a new one,
/// told the chat since it was last started over, as far as a catch-up tells; else every later turn of the bot fails
/// the same way. The chat is told. The turn comes back to run again once when it had done nothing but fail, its
/// failed answer taken out.
async fn renew(app: &App, room: &ChatRow, done: Running, failed: &ChatMessage, trouble: crate::turn_trouble::SessionTrouble) -> Option<Turn> {
    let turn = done.turn;
    // A turn already run again in a new session that fails the same way is left failed: its next session would too.
    if turn.renewed {
        return None;
    }
    let from = fresh(app, &room.id).await.map_or(0, |(rev, _)| rev);
    let mut conn = app.hub.writer().await;
    let renewed = sqlx::query("UPDATE group_chat_bots SET session_id = ?, session_started = 0, read_upto = ? WHERE chat = ? AND bot = ?")
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(i64::try_from(from).unwrap_or(0))
        .bind(&room.id)
        .bind(&turn.bot)
        .execute(&mut *conn)
        .await;
    drop(conn);
    if let Err(e) = renewed {
        tracing::error!(chat = room.id, bot = turn.bot, "cannot give a bot of a group chat a new session: {e:#}");
        return None;
    }
    let name = app.hub.bot(&turn.bot).await.ok().flatten().map(|(_, b)| b.name.trim().to_owned()).unwrap_or_default();
    let line = trouble.line(&name, app.locale_of(&room.owner));
    if let Err(e) = app.hub.add_system_message(&room.id, &line).await {
        tracing::error!(chat = room.id, "cannot say that a bot's session was renewed: {e:#}");
    }
    if failed.parts.iter().any(|p| matches!(p, Part::Tool { .. })) {
        // It acted before it failed: run again, it would act twice.
        return None;
    }
    match app.hub.delete_messages(&room.id, std::slice::from_ref(&failed.id)).await {
        Ok(hashes) => {
            if let Err(e) = crate::files::remove_unused(app, hashes).await {
                tracing::warn!(chat = room.id, "cannot remove a failed answer's files: {e:#}");
            }
        }
        Err(e) => tracing::error!(chat = room.id, "cannot take a failed answer out of the chat: {e:#}"),
    }
    Some(Turn { renewed: true, ..turn })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bots(names: &[&str]) -> Vec<(String, String)> {
        names.iter().enumerate().map(|(i, n)| (format!("b{i}"), (*n).to_owned())).collect()
    }

    #[test]
    fn a_mention_names_the_bot_in_the_order_written() {
        let b = bots(&["Ada", "Kodcu"]);
        assert_eq!(mentioned("@Kodcu bak, sonra @Ada söylesin", &b), ["b1", "b0"]);
        assert_eq!(mentioned("@ada @ADA @Ada", &b), ["b0"]);
        assert_eq!(mentioned("merhaba", &b), Vec::<String>::new());
    }

    #[test]
    fn a_name_is_not_a_mention_inside_a_word_or_an_address() {
        let b = bots(&["Ada"]);
        assert!(mentioned("@Adam geldi", &b).is_empty());
        assert!(mentioned("yaz ada@example.com adresine", &b).is_empty());
        assert_eq!(mentioned("(@Ada), bakar mısın?", &b), ["b0"]);
        assert_eq!(mentioned("@Ada, @Ada.", &b), ["b0"]);
    }

    #[test]
    fn names_with_spaces_and_turkish_letters_match_and_the_longest_wins() {
        let b = bots(&["Ayşe Hanım", "Ayşe", "Işık"]);
        assert_eq!(mentioned("@ayşe hanım nasılsın", &b), ["b0"]);
        assert_eq!(mentioned("@Ayşe nasılsın", &b), ["b1"]);
        assert_eq!(mentioned("@ışık ve @IŞIK", &b), ["b2"]);
    }

    #[test]
    fn a_message_naming_no_bot_is_offered_to_every_bot_and_everyone_asks_them_all() {
        let two = bots(&["Ada", "Kodcu"]);
        assert_eq!(addressed("selam", &bots(&["Ada"]), None, None), [("b0".to_owned(), Ask::Named)]);
        assert_eq!(addressed("selam", &two, None, None), [("b0".to_owned(), Ask::Open), ("b1".to_owned(), Ask::Open)]);
        assert_eq!(addressed("@Kodcu selam", &two, None, None), [("b1".to_owned(), Ask::Named)]);
        for text in ["@herkes selam", "@Everyone hi", "selam @hepiniz.", "@ALL"] {
            assert_eq!(addressed(text, &two, None, None), [("b0".to_owned(), Ask::Everyone), ("b1".to_owned(), Ask::Everyone)], "{text}");
        }
        assert_eq!(addressed("@herkesin işi", &two, None, None)[0].1, Ask::Open);
        // A bot's name wins over the word for everyone.
        assert_eq!(addressed("@herkes bak", &bots(&["Ada", "Herkes"]), None, None), [("b1".to_owned(), Ask::Named)]);
    }

    #[test]
    fn names_that_a_mention_reads_the_same_are_one_name() {
        assert_eq!(folded(" Işık "), folded("işik"));
        assert_eq!(folded("IŞIK"), folded("ışık"));
        assert_ne!(folded("Ada"), folded("Adam"));
    }

    #[test]
    fn an_answer_hands_over_to_two_bots_at_most_even_for_everyone() {
        let b = bots(&["Ada", "Kodcu", "Işık", "Deniz"]);
        assert_eq!(handed_to("@herkes bakın", &b, "b0"), (vec!["b1".to_owned(), "b2".to_owned()], true));
        assert_eq!(handed_to("@Deniz @Işık @Kodcu", &b, "b0"), (vec!["b3".to_owned(), "b2".to_owned()], false));
        assert_eq!(handed_to("@Ada kendine", &b, "b0"), (vec![], false));
    }

    #[test]
    fn only_the_quiet_word_is_a_quiet_answer() {
        assert!(may_be_quiet("") && may_be_quiet(" NO_") && may_be_quiet("NO_REPLY.") && !may_be_quiet("No,"));
    }

    #[test]
    fn a_reply_goes_to_the_bot_replied_to_and_a_question_has_its_bot_answer_first() {
        let three = bots(&["Ada", "Kodcu", "Işık"]);
        let open = |id: &str| (id.to_owned(), Ask::Open);
        assert_eq!(addressed("evet", &three, Some("b1"), None), [("b1".to_owned(), Ask::Named)]);
        assert_eq!(addressed("evet", &three, None, Some("b2")), [("b2".to_owned(), Ask::Named), open("b0"), open("b1")]);
        // The reply picks the bot even after another bot's question.
        assert_eq!(addressed("evet", &three, Some("b0"), Some("b2")), [("b0".to_owned(), Ask::Named)]);
        // A name or everyone wins over both.
        assert_eq!(addressed("@Işık sen bak", &three, Some("b0"), Some("b1")), [("b2".to_owned(), Ask::Named)]);
        assert_eq!(addressed("@herkes", &three, Some("b0"), None).len(), 3);
        // A bot no longer in the chat leads nothing.
        assert_eq!(addressed("evet", &three, Some("gone"), Some("gone")), [open("b0"), open("b1"), open("b2")]);
    }

    #[test]
    fn an_answer_asks_when_it_ends_with_a_question_mark() {
        assert!(asks("Hangi gün uygun?") && asks("Which one?  \n") && asks("どれ？") && asks("أي واحد؟"));
        assert!(!asks("Tamam.") && !asks("Neden? Çünkü öyle.") && !asks(""));
    }
}
