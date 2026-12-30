//! The chat as the timeline draws it, built from the store.
//!
//! Building it walks and copies every message of the chat. While a reply streams, a drain brings only the running
//! turn's news many times a second, so a drain that grew nothing but the running turn rebuilds that turn's rows alone
//! and keeps the rows before it, which were built from the same messages and the same choices.

use client::ChatStore;
use opencode_kit::model::{Assistant, Message, Notice, NoticeKind, Transcript, set_user_created};
use protocol::{Author, MessageStatus};

use crate::text::t;
use crate::{Host, bubble_text, chat_marks, chat_media, find, has_words, now_ms, parts, shell, turn_pieces};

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
    /// The running turn's pieces before its last, which stand among the saved messages.
    live_earlier: u64,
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
            live_earlier: turn_pieces::earlier(&self.store, &chat),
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
            live_earlier: turn_pieces::earlier(&self.store, &side.chat),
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
    has_words(turn_pieces::running(store, chat).1)
}

/// The store as a `session-view` transcript. A person's message becomes a user message; a bot message and
/// the live turn become an assistant message keyed by the turn, so the streamed turn and its saved message
/// are one row. A turn that messages came in the middle of is drawn in pieces around them (`turn_pieces`).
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
    let laid = turn_pieces::laid(store, chat);
    let saved: Vec<&protocol::ChatMessage> = laid.iter().map(|m| &**m).chain(store.pending(chat)).collect();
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
    // Over a turn's piece when the message after it is the first new one, so not a second time over that message.
    let mut first_new = marks.and_then(|m| m.first_new.as_deref());
    for (at, m) in saved.iter().enumerate() {
        if let Some(marks) = marks {
            // Over the day too, which belongs to the message under it.
            if first_new.take_if(|id| *id == m.id).is_some() {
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
                let turn = turn_pieces::turn(&id);
                let drawn = chat_media::with_named(chat, parts(&m.parts, store, Some(m.created_at), open(turn)));
                // A piece of a turn may hold only folded steps, as between two pictures: it draws nothing. A turn that
                // draws nothing at all keeps its last row, for the button that opens its steps.
                let goes_on = saved.get(at + 1).is_some_and(|next| next.id == m.id);
                let shown = || messages.iter().any(|x| matches!(x, Message::Assistant(a) if turn_pieces::turn(&a.id) == turn));
                if drawn.is_empty() && error.is_none() && (goes_on || (turn != id && shown())) {
                    continue;
                }
                label(&mut messages, row, many_bots, &id, bot, name, after);
                let mut turn = Assistant {
                    id: id.clone(),
                    created: m.created_at,
                    completed: completed.into(),
                    agent: Some(name.as_str().into()),
                    parts: drawn.into(),
                    ..Default::default()
                };
                turn.set_error(error);
                messages.push(Message::Assistant(turn));
                if has_words(&m.parts) && answered_after(saved.get(at + 1..).unwrap_or_default(), live_words) {
                    let words = format!("{}{chat}:{id}", session_view::HOST_FOOTER);
                    messages.push(Message::Notice(Notice { id: format!("reply-{id}"), kind: NoticeKind::Text(words) }));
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
        let (before, last) = turn_pieces::running(store, chat);
        let id = turn_pieces::row(&live.turn, before.len());
        label(&mut rows, row, tail.many_bots, &id, &live.bot, name, tail.after);
        rows.push(Message::Assistant(Assistant {
            id,
            created: now_ms(),
            agent: Some(live.bot.as_str().into()),
            parts: parts(last, store, None, open(&live.turn)).into(),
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

    fn wrote(id: &str, author: Author, at: i64, parts: Vec<protocol::Part>) -> ServerMsg {
        let turn = (id == "answer").then(|| "t".to_owned());
        ServerMsg::Message { rev: at as u64, message: protocol::ChatMessage { created_at: at, turn, parts, ..said(id, author, MessageStatus::Done) }, about: None, hushed: false }
    }

    /// The chat as read from top to bottom: whose each row is and its words, a piece by its row.
    fn read(store: &ChatStore, marks: Option<&Marks>) -> Vec<String> {
        use opencode_kit::model::Part;
        let words = |p: &Part| match p {
            Part::Text { text } => text.with_str(|t| if t.starts_with(session_view::HOST_PART) { "(file)".to_owned() } else { t.to_owned() }),
            _ => "?".to_owned(),
        };
        let rows = build(store, "c", &[], Some("me"), marks, &|_| false).0.messages;
        rows.iter()
            .filter_map(|m| match m {
                Message::User { id, .. } => Some(format!("me {id}")),
                Message::Assistant(a) => Some(format!("{}: {}", a.id, a.parts.iter().map(words).collect::<Vec<_>>().join(" | "))),
                Message::Notice(n) if n.id == crate::new_messages::LINE => Some("new".into()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn what_comes_while_a_bot_works_stands_where_it_came_while_it_runs_and_after() {
        crate::text::for_tests();
        let mut store = ChatStore::default();
        let me = || Author::Person { id: "me".into(), name: "Ben".into() };
        let bot = || Author::Bot { id: "b".into(), name: "Claude".into() };
        let words = |t: &str| protocol::Part::Text { text: t.into() };
        let place = |m: &str| ServerMsg::TurnPlaced { chat: "c".into(), turn: "t".into(), message: m.into() };
        let step = |id: &str| ServerMsg::Tool { chat: "c".into(), turn: "t".into(), id: id.into(), name: "Bash".into(), status: protocol::ToolStatus::Running, title: None, error: None };
        let picture = || vec![protocol::Part::File { id: "f".into(), name: "a.png".into(), mime: "image/png".into(), size: 1 }];
        store.apply(wrote("ask", me(), 1, vec![words("go")]));
        store.apply(ServerMsg::TurnStarted { chat: "c".into(), turn: "t".into(), bot: "b".into() });
        store.apply(delta("Starting."));
        store.apply(step("s1"));
        for (at, id) in [(2, "p1"), (3, "p2")] {
            store.apply(wrote(id, bot(), at, picture()));
            store.apply(place(id));
            store.apply(step("s2"));
        }
        store.apply(delta("Look at"));
        store.apply(wrote("also", me(), 4, vec![words("and this")]));
        store.apply(place("also"));
        let earlier = turn_pieces::earlier(&store, "c");
        store.apply(delta(" these."));
        assert_ne!(turn_pieces::earlier(&store, "c"), earlier, "the sentence goes on over the person's words, among the rows kept");
        store.apply(delta("\n\nDoing that too."));
        let expected = ["me ask", "t: Starting.", "p1: (file)", "p2: (file)", "t~2: Look at these.", "me also", "t~3: Doing that too."];
        assert_eq!(read(&store, None), expected);

        // Saved, the turn reads the same, and so it does for an app that was not there while it ran.
        let parts = store.live("c").unwrap().parts.clone();
        store.apply(wrote("answer", bot(), 5, parts));
        assert!(store.live("c").is_none());
        assert_eq!(read(&store, None), expected);
        // The line of what is new stands over the words that came before the first new picture.
        let marks = Marks { now: 2 * HOUR, first_new: Some("p1".into()) };
        assert_eq!(read(&store, Some(&marks))[..4], ["me ask", "new", "t: Starting.", "p1: (file)"]);
        // A deleted message leaves its turn whole there.
        store.apply(ServerMsg::MessagesDeleted { rev: 9, chat: "c".into(), ids: vec!["also".into()] });
        assert_eq!(read(&store, None)[4..], ["t~2: Look at these. | Doing that too."]);
    }

    #[test]
    fn words_written_after_the_answers_last_leave_no_empty_reply_under_them() {
        crate::text::for_tests();
        let mut store = ChatStore::default();
        let me = Author::Person { id: "me".into(), name: "Ben".into() };
        let bot = Author::Bot { id: "b".into(), name: "Claude".into() };
        store.apply(wrote("late", me, 1, vec![protocol::Part::Text { text: "one more".into() }]));
        let parts = vec![protocol::Part::Text { text: "Done.".into() }, protocol::Part::Message { id: "late".into() }];
        store.apply(wrote("answer", bot, 2, parts));
        assert_eq!(read(&store, None), ["t: Done.", "me late"]);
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
