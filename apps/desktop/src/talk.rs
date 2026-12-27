//! The chat as the timeline draws it, built from the store.
//!
//! Building it walks and copies every message of the chat. While a reply streams, a drain brings only the running
//! turn's news many times a second, so a drain that grew nothing but the running turn rebuilds that turn's rows alone
//! and keeps the rows before it, which were built from the same messages and the same choices.

use client::ChatStore;
use opencode_kit::model::{Assistant, Message, Notice, NoticeKind, Transcript, set_user_created};
use protocol::{Author, MessageStatus};

use crate::text::t;
use crate::{Host, bubble_text, chat_marks, chat_media, find, has_words, now_ms, parts, shell};

/// The rows before the running turn are built again at least this often, for the day lines' words.
const HOUR: i64 = 3_600_000;
/// A silence this long puts the day and time over the next message again: short enough that replies some minutes apart
/// read as apart, long enough that a conversation going on is not cut into pieces.
const QUIET: i64 = 15 * 60_000;

/// What the chat shows between its messages besides them: the day and time over the first message and after a quiet
/// spell, and the line over the first new message.
pub(crate) struct Marks {
    pub(crate) now: i64,
    pub(crate) first_new: Option<String>,
}

/// Over a message a quiet spell or more after the one before it, or the first.
pub(crate) fn needs_day(before: Option<i64>, at: i64) -> bool {
    before.is_none_or(|b| at - b >= QUIET)
}

/// Where the running turn's rows start in a built transcript, and what the rows before them leave for them.
#[derive(Clone)]
pub(crate) struct Tail {
    live_at: usize,
    /// The status of the bot message just before the running turn, when the last message was a bot's.
    after: Option<MessageStatus>,
    /// More than one bot has spoken in the chat.
    many_bots: bool,
}

/// What the rows before the running turn were built from besides the chat's saved messages, which only an event that
/// is not the running turn's news changes. The same inputs and such a drain: the same rows.
#[derive(Clone, PartialEq)]
pub(crate) struct Inputs {
    chat: String,
    notes: Vec<String>,
    first_new: Option<String>,
    hour: i64,
    all: bool,
    actions: u64,
    live_words: bool,
    me: Option<String>,
}

/// A built transcript's inputs and its running turn's place.
pub(crate) struct Kept {
    inputs: Inputs,
    tail: Tail,
}

impl Host {
    /// Builds the open chat's transcript and the side chat's. `only_live`: what came since the last build was only the
    /// running turns' news, so the rows before a running turn are kept when nothing else they come from moved.
    pub(crate) fn rebuild_talk(&mut self, only_live: bool) {
        let chat = self.chat.clone().unwrap_or_default();
        let first_new = self.new_messages.over(&chat).map(str::to_owned);
        let marks = Marks { now: self.now_ms, first_new: first_new.clone() };
        let me = self.me.as_ref().map(|m| m.id.clone());
        let (all, turns) = (self.prefs.all, &self.actions);
        let open = |turn: &str| all || turns.whole(turn);
        let notes: Vec<String> = self.notes.iter().chain(self.chat_notes.of(&chat)).cloned().collect();
        let inputs = Inputs {
            chat: chat.clone(),
            notes,
            first_new,
            hour: self.now_ms / HOUR,
            all,
            actions: turns.version,
            live_words: live_words(&self.store, &chat),
            me: me.clone(),
        };
        let kept = self.talk_kept.as_ref().filter(|k| only_live && k.inputs == inputs && self.talk.session == chat);
        if let Some(kept) = kept {
            let tail = kept.tail.clone();
            self.talk.messages.truncate(tail.live_at);
            self.talk.messages.extend(live_rows(&self.store, &chat, &tail, &inputs.notes, &open));
            self.findable.messages.truncate(tail.live_at);
            self.findable.messages.extend(find::findable_rows(self.talk.messages.get(tail.live_at..).unwrap_or_default()));
        } else {
            let (talk, tail) = build(&self.store, &chat, &inputs.notes, me.as_deref(), Some(&marks), &open);
            self.talk = talk;
            self.findable = find::findable(&self.talk);
            self.talk_kept = Some(Kept { inputs, tail });
        }
        let Some(side) = &mut self.side else {
            self.side_kept = None;
            return;
        };
        let inputs = Inputs {
            chat: side.chat.clone(),
            notes: self.chat_notes.of(&side.chat).to_vec(),
            first_new: None,
            hour: 0,
            all,
            actions: turns.version,
            live_words: live_words(&self.store, &side.chat),
            me: me.clone(),
        };
        let kept = self.side_kept.as_ref().filter(|k| only_live && k.inputs == inputs && side.talk.session == side.chat);
        if let Some(kept) = kept {
            let tail = kept.tail.clone();
            side.talk.messages.truncate(tail.live_at);
            side.talk.messages.extend(live_rows(&self.store, &side.chat, &tail, &inputs.notes, &open));
        } else {
            let (talk, tail) = build(&self.store, &side.chat, &inputs.notes, me.as_deref(), None, &open);
            side.talk = talk;
            self.side_kept = Some(Kept { inputs, tail });
        }
    }
}

fn live_words(store: &ChatStore, chat: &str) -> bool {
    store.live(chat).is_some_and(|l| has_words(&l.parts))
}

/// The store as a `session-view` transcript. A person's message becomes a user message; a bot message and
/// the live turn become an assistant message keyed by the turn, so the streamed turn and its saved message
/// are one row.
///
/// The timeline takes everything between two prompts as one turn, names no bot and reports only the turn's
/// last error. A line between two bot messages ends the first one's steps, so its error shows; such a line
/// starts a bot message that follows another's (a routine's run, a continued turn, another bot), and every bot
/// message in a chat with more than one bot, where it names the bot. Someone else's message starts with
/// their name.
#[cfg(test)]
pub(crate) fn transcript(store: &ChatStore, chat: &str, notes: &[String], me: Option<&str>, marks: Option<&Marks>, open: &dyn Fn(&str) -> bool) -> Transcript {
    build(store, chat, notes, me, marks, open).0
}

/// `transcript`, with where its running turn's rows start.
fn build(store: &ChatStore, chat: &str, notes: &[String], me: Option<&str>, marks: Option<&Marks>, open: &dyn Fn(&str) -> bool) -> (Transcript, Tail) {
    let saved: Vec<&protocol::ChatMessage> = store.messages(chat).iter().chain(store.pending(chat)).collect();
    let row = store.chats().iter().find(|c| c.id == chat);
    // A chat not listed yet names every bot once more than one has spoken in it.
    let mut bots: Vec<&str> = saved.iter().filter_map(|m| match &m.author {
        Author::Bot { id, .. } => Some(id.as_str()),
        _ => None,
    }).collect();
    bots.sort_unstable();
    bots.dedup();
    let many_bots = bots.len() > 1;
    let mut messages = Vec::new();
    // The status of the bot message just before, when the last message was a bot's.
    let mut after = None;
    let mut before = None;
    // The routine runs whose line is drawn, so a run's later steps draw no line of their own.
    let mut runs_shown = Vec::new();
    let live_words = live_words(store, chat);
    for (at, m) in saved.iter().enumerate() {
        if let Some(marks) = marks {
            // Over the day too, which belongs to the message under it.
            if marks.first_new.as_deref() == Some(m.id.as_str()) {
                let words = format!("{}new", session_view::HOST_PART);
                messages.push(Message::Notice(Notice { id: crate::new_messages::LINE.into(), kind: NoticeKind::Text(words) }));
            }
            if needs_day(before, m.created_at) {
                let words = format!("{}day:{}", session_view::HOST_PART, shell::day_label(m.created_at, marks.now));
                messages.push(Message::Notice(Notice { id: format!("day-{}", m.id), kind: NoticeKind::Text(words) }));
            }
        }
        before = Some(m.created_at);
        // What happened rather than what was said: a line between the messages, the run's instructions included.
        if m.event.is_some() {
            if let Some(words) = chat_marks::line(chat, m, &mut runs_shown) {
                messages.push(Message::Notice(Notice { id: format!("mark-{}", m.id), kind: NoticeKind::Text(words) }));
            }
            after = None;
            continue;
        }
        match &m.author {
            Author::Bot { id: bot, name } => {
                let (error, completed) = match m.status {
                    MessageStatus::Interrupted => (Some(t!("main_turn_cut").to_owned()), Some(m.created_at)),
                    MessageStatus::Failed => (Some(m.error.clone().unwrap_or_else(|| t!("main_turn_failed").into())), Some(m.created_at)),
                    MessageStatus::Stopped => (Some(t!("main_turn_stopped").to_owned()), Some(m.created_at)),
                    _ => (None, Some(m.created_at)),
                };
                let id = m.turn.clone().unwrap_or_else(|| m.id.clone());
                label(&mut messages, row, many_bots, &id, bot, name, after);
                let mut turn = Assistant {
                    id: id.clone(),
                    created: m.created_at,
                    completed: completed.into(),
                    agent: Some(name.as_str().into()),
                    parts: chat_media::with_named(chat, parts(&m.parts, store, Some(m.created_at), open(&id))).into(),
                    ..Default::default()
                };
                turn.set_error(error);
                messages.push(Message::Assistant(turn));
                if has_words(&m.parts) && answered_after(saved.get(at + 1..).unwrap_or_default(), live_words) {
                    let words = format!("{}{chat}:{id}", session_view::HOST_FOOTER);
                    messages.push(Message::Notice(Notice { id: format!("reply-{}", m.id), kind: NoticeKind::Text(words) }));
                }
                after = Some(m.status);
            }
            // The server speaking in a group chat, such as that the bots stopped handing over to each other.
            Author::System => {
                messages.push(Message::Notice(Notice { id: format!("system-{}", m.id), kind: NoticeKind::Text(bubble_text(&m.parts)) }));
                after = None;
            }
            author => {
                set_user_created(&m.id, m.created_at);
                let text = match author {
                    Author::Person { id, name } if me.is_some_and(|me| me != id) => format!("{name}:\n{}", bubble_text(&m.parts)),
                    _ => bubble_text(&m.parts),
                };
                messages.push(Message::User { id: m.id.clone(), text: text.into() });
                after = None;
            }
        }
    }
    let tail = Tail { live_at: messages.len(), after, many_bots };
    messages.extend(live_rows(store, chat, &tail, notes, open));
    (Transcript::new(chat.to_owned(), messages), tail)
}

/// The rows after the saved messages: the running turn, under the line naming its bot where it needs one, then the
/// notes.
fn live_rows(store: &ChatStore, chat: &str, tail: &Tail, notes: &[String], open: &dyn Fn(&str) -> bool) -> Vec<Message> {
    let mut rows = Vec::new();
    if let Some(live) = store.live(chat) {
        let row = store.chats().iter().find(|c| c.id == chat);
        let name = store.bots().iter().find(|b| b.id == live.bot).map_or(live.bot.as_str(), |b| b.name.as_str());
        label(&mut rows, row, tail.many_bots, &live.turn, &live.bot, name, tail.after);
        rows.push(Message::Assistant(Assistant {
            id: live.turn.clone(),
            created: now_ms(),
            agent: Some(live.bot.as_str().into()),
            parts: parts(&live.parts, store, None, open(&live.turn)).into(),
            ..Default::default()
        }));
    }
    for (i, note) in notes.iter().enumerate() {
        rows.push(Message::Notice(Notice { id: format!("note-{i}"), kind: NoticeKind::Text(note.clone()) }));
    }
    rows
}

/// The line over a bot's message: its bot's name where that is not plain from the chat (in a group, between two bots,
/// or another bot's words in this bot's chat), else whether it continues a cut answer or is a new reply after one that
/// failed or was stopped, so that one's error stays under it. After a reply that ended well the next one follows with
/// no line, as one sender's messages do in a chat: a "new reply" over each of them only made the chat busy.
/// The chat's own bot needs no name over its every answer.
fn label(rows: &mut Vec<Message>, row: Option<&protocol::Chat>, many_bots: bool, id: &str, bot: &str, name: &str, after: Option<MessageStatus>) {
    let named = match row {
        Some(c) => c.group.is_some() || c.from_bot.is_some() || c.bot != bot,
        // A chat not listed yet names every bot once more than one has spoken in it.
        None => many_bots,
    };
    let words = if named {
        chat_marks::who(bot, name)
    } else {
        match after {
            Some(MessageStatus::Interrupted) => t!("main_notice_continued").to_owned(),
            Some(MessageStatus::Failed | MessageStatus::Stopped) => t!("main_notice_new_reply").to_owned(),
            Some(_) | None => return,
        }
    };
    rows.push(Message::Notice(Notice { id: format!("from-{id}"), kind: NoticeKind::Text(words) }));
}

/// Whether a bot's reply with words comes in `later` (or runs now, `live_words`) before the person writes again: the
/// timeline then draws the turn's footer under that reply, not under the message before `later`.
fn answered_after(later: &[&protocol::ChatMessage], live_words: bool) -> bool {
    for m in later {
        match &m.author {
            _ if m.event.is_some() => {}
            Author::Bot { .. } if has_words(&m.parts) => return true,
            Author::Bot { .. } | Author::System => {}
            _ => return false,
        }
    }
    live_words
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::ServerMsg;

    fn said(id: &str, author: Author, status: MessageStatus) -> protocol::ChatMessage {
        protocol::ChatMessage {
            id: id.into(),
            chat: "c".into(),
            author,
            parts: vec![protocol::Part::Text { text: id.into() }],
            created_at: 1,
            turn: None,
            client_nonce: None,
            status,
            error: None,
            reaction: None,
            reply_to: None,
            event: None,
        }
    }

    /// The rows as drawn, but for the running turn's start, which is the time it is built at, and its parts' build
    /// stamps, which count every build.
    fn shown(mut rows: Vec<Message>) -> String {
        let mut parts = Vec::new();
        for row in &mut rows {
            if let Message::Assistant(a) = row {
                a.created = 0;
                parts.push(format!("{:?}", std::mem::take(&mut a.parts).iter().collect::<Vec<_>>()));
            }
        }
        format!("{rows:?} {parts:?}")
    }

    fn delta(text: &str) -> ServerMsg {
        ServerMsg::Delta { chat: "c".into(), turn: "t".into(), text: text.into() }
    }

    #[test]
    fn a_running_turns_news_rebuilds_its_rows_as_a_whole_build_would() {
        crate::text::for_tests();
        let mut store = ChatStore::default();
        let me = Author::Person { id: "me".into(), name: "Ben".into() };
        let bot = Author::Bot { id: "b".into(), name: "Claude".into() };
        for m in [said("ask", me.clone(), MessageStatus::Done), said("cut", bot, MessageStatus::Interrupted)] {
            store.add_pending(m);
        }
        store.apply(ServerMsg::TurnStarted { chat: "c".into(), turn: "t".into(), bot: "b".into() });
        // The turn's first words draw the footer under the reply before it, so they are among what a build is kept
        // by (`Inputs::live_words`); the words after them change only the turn's own rows.
        assert!(!live_words(&store, "c"));
        store.apply(delta("Hel"));
        assert!(live_words(&store, "c"));
        let notes = vec!["a note".to_owned()];
        let marks = Marks { now: 2 * HOUR, first_new: None };
        let (before, tail) = build(&store, "c", &notes, Some("me"), Some(&marks), &|_| false);
        for news in [delta("lo"), delta(" there")] {
            store.apply(news);
            let mut patched = before.messages.clone();
            patched.truncate(tail.live_at);
            patched.extend(live_rows(&store, "c", &tail, &notes, &|_| false));
            let (whole, _) = build(&store, "c", &notes, Some("me"), Some(&marks), &|_| false);
            assert_eq!(shown(patched), shown(whole.messages));
        }
    }
}
