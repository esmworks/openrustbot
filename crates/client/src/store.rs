//! A client's copy of the chats, kept by applying server events in order.
//!
//! The rules match the iPhone app's store: `hello` drops the live turns (a snapshot follows); a saved message
//! is applied once (by id), replaces the pending copy with its nonce and ends the turn that wrote it;
//! `delta` and `tool` change only the live turn they name; a `card` is kept by id and shows in the live turn
//! it belongs to.

use protocol::{Bot, BotPlace, Card, CardState, Chat, ChatMessage, ComputerState, Group, Part, Routine, ServerMsg, Task};
use std::collections::HashMap;

mod reads;
mod typing;
mod waiting;
mod writing;
pub use typing::TypingTold;

/// A turn being written now.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveTurn {
    pub turn: String,
    pub bot: String,
    pub parts: Vec<Part>,
    /// The file it is writing now.
    pub writing: Option<writing::Writing>,
    /// The bot sums the conversation up now, and writes nothing until that is done.
    pub summing_up: bool,
}

#[derive(Debug, Default)]
pub struct ChatStore {
    /// The highest `rev` applied; the next connection asks for what came after it.
    pub last_rev: Option<u64>,
    /// The oldest app version the server talks to, from its last `hello`.
    min_app: Option<String>,
    messages: HashMap<String, Vec<ChatMessage>>,
    live: HashMap<String, LiveTurn>,
    /// Messages sent from here that the server has not confirmed yet, by nonce.
    pending: Vec<ChatMessage>,
    bots: Vec<Bot>,
    groups: Vec<Group>,
    chats: Vec<Chat>,
    routines: Vec<Routine>,
    /// The person's tasks once `GET /api/tasks` was read; later events keep them current.
    tasks: Vec<Task>,
    cards: HashMap<String, Card>,
    /// Where the person keeps bots in their sidebar, by bot.
    places: HashMap<String, BotPlace>,
    /// How many times the skills bots proposed changed since this copy began; a screen that shows them reads
    /// `GET /api/skill-suggestions` again when it moves.
    suggestions_seen: u64,
    instruction_suggestions_seen: u64,
    behaviour_cases_seen: u64,
    note_suggestions_seen: u64,
    github_repos_seen: u64,
    profile_seen: u64,
    people_seen: u64,
    notice_choices_seen: u64,
    /// How many times the server said the person's connections changed; a screen that shows them reads
    /// `GET /api/connections` again when it moves.
    connections_seen: u64,
    /// The bots' computers, as the server last said; a whole state each time.
    computers: HashMap<String, ComputerState>,
    /// How much of each Claude account's usage limits is used, as the server last said, by account id.
    plans: HashMap<String, protocol::plan::PlanUsage>,
    /// The work each chat's bot left running in the background, as the server last said.
    pub(crate) background: HashMap<String, Vec<protocol::BackgroundWork>>,
    /// The goal each chat's bot goes on toward, as the server last said.
    pub(crate) goals: HashMap<String, protocol::ChatGoal>,
    /// The people's messages each chat's bot has yet to read, as the server last said.
    waiting: HashMap<String, waiting::Waiting>,
    /// Who writes in each chat now, besides the person.
    typing: typing::Typing,
    /// The lists were read from `GET /api/state` and the feed has not caught up since: they are newer than the
    /// changes it brings again from before it connected.
    catalog_fresh: bool,
    /// The server's `rev` when the feed connected, while the saved changes up to it are still coming.
    connected_at: Option<u64>,
    /// A change to the lists was passed over while the feed caught up; they are read again once it has.
    catalog_stale: bool,
    /// The person whose copy this is; empty until said.
    pub(crate) me: String,
    /// See [`ChatStore::changes`].
    pub(crate) changes: u64,
}

impl ChatStore {
    /// The version the server asks for when `mine` is older than the oldest it talks to; then the app must be
    /// updated before it works with that server.
    pub fn needs_newer_app(&self, mine: &str) -> Option<&str> {
        self.min_app.as_deref().filter(|min| older(mine, min))
    }

    /// How many times the lists, the messages, the cards or the places changed. What a view works out from them (each
    /// bot's chats in order, the cards they wait on) holds while this stays the same. A running turn's news, and the
    /// computers' and plans' states, do not count.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// Takes the lists of `GET /api/state`; later events keep them current.
    pub fn set_catalog(&mut self, bots: Vec<Bot>, groups: Vec<Group>, chats: Vec<Chat>) {
        self.changes += 1;
        self.bots = bots;
        self.groups = groups;
        self.chats = chats;
        // Newer than what the feed brings again only while it has yet to catch up for the first time, or is doing so.
        self.catalog_fresh = self.connected_at.is_some() || self.last_rev.is_none();
        self.catalog_stale = false;
    }

    /// Whether the lists should be read again from `GET /api/state`: the feed passed over some of their changes
    /// while it caught up and has caught up since. Says so once.
    pub fn take_stale_catalog(&mut self) -> bool {
        let stale = self.catalog_stale && self.connected_at.is_none();
        if stale {
            self.catalog_stale = false;
        }
        stale
    }

    /// Whether a change to the lists is one the feed brings again from before it connected, while the lists read
    /// from the server are newer. Applied, a window starting from nothing showed each bot's first face, then every
    /// later one, until the feed reached the present. A change made here (`rev` 0) always applies, and so do those
    /// a reconnect brings, which are newer than lists read long before.
    fn replayed(&mut self, rev: u64) -> bool {
        let Some(at) = self.connected_at else { return false };
        if rev >= at {
            self.connected_at = None;
            self.catalog_fresh = false;
            return false;
        }
        if rev == 0 || !self.catalog_fresh {
            return false;
        }
        self.catalog_stale = true;
        true
    }

    pub fn bots(&self) -> &[Bot] {
        &self.bots
    }

    /// Groups in sidebar order.
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    pub fn chats(&self) -> &[Chat] {
        &self.chats
    }

    /// Takes the routines of `GET /api/state`; later events keep them current.
    /// Takes `places` of `GET /api/state`.
    pub fn set_places(&mut self, places: Vec<BotPlace>) {
        self.changes += 1;
        self.places = places.into_iter().map(|p| (p.bot.clone(), p)).collect();
    }

    /// Places changed here before the server confirms them, as its event will.
    pub fn put_places(&mut self, places: Vec<BotPlace>) {
        self.changes += 1;
        for place in places {
            self.places.insert(place.bot.clone(), place);
        }
    }

    /// Where the person keeps `bot`; none for a bot never placed, which is unpinned and listed after the placed ones.
    /// The bot's computer, once the server said anything about it.
    /// The plan of `account`, `default` for the server's own sign-in.
    pub fn plan(&self, account: &str) -> Option<&protocol::plan::PlanUsage> {
        self.plans.get(account)
    }

    pub fn computer(&self, bot: &str) -> Option<&ComputerState> {
        self.computers.get(bot)
    }

    /// Takes a computer's state read from `GET /api/bots/{bot}/computer`.
    pub fn set_computer(&mut self, state: ComputerState) {
        self.computers.insert(state.bot.clone(), state);
    }

    pub fn place(&self, bot: &str) -> Option<&BotPlace> {
        self.places.get(bot)
    }

    pub fn set_routines(&mut self, routines: Vec<Routine>) {
        self.changes += 1;
        self.routines = routines;
    }

    pub fn routines(&self) -> &[Routine] {
        &self.routines
    }

    pub fn set_tasks(&mut self, tasks: Vec<Task>) {
        self.changes += 1;
        self.tasks = tasks;
    }

    pub fn tasks(&self) -> &[Task] {
        &self.tasks
    }

    pub fn skill_suggestions_changes(&self) -> u64 {
        self.suggestions_seen
    }

    pub fn instruction_suggestions_changes(&self) -> u64 {
        self.instruction_suggestions_seen
    }

    /// How many times the cases of a bot, or a run of them, changed: a bot's page that shows them reads them again.
    pub fn behaviour_cases_changes(&self) -> u64 {
        self.behaviour_cases_seen
    }

    /// Moves on when the GitHub repositories on the person's board changed, which are read again then.
    pub fn github_repos_changes(&self) -> u64 {
        self.github_repos_seen
    }

    /// Moves on when the notes suggested to the person changed, which are read again then.
    pub fn note_suggestions_changes(&self) -> u64 {
        self.note_suggestions_seen
    }

    pub fn connections_changes(&self) -> u64 {
        self.connections_seen
    }

    /// How many times the server said the person's profile changed; a client that shows it reads it again.
    pub fn profile_changes(&self) -> u64 {
        self.profile_seen
    }

    /// How many times the list of people may have changed: the server said so, or the feed connected, as what it said
    /// while this client was away is not said again. A client that shows the people reads them again.
    pub fn people_changes(&self) -> u64 {
        self.people_seen
    }

    /// How many times the server said that what the person hears of changed; a client that goes by it reads it again.
    pub fn notice_choices_changes(&self) -> u64 {
        self.notice_choices_seen
    }

    pub fn messages(&self, chat: &str) -> &[ChatMessage] {
        self.messages.get(chat).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn live(&self, chat: &str) -> Option<&LiveTurn> {
        self.live.get(chat)
    }

    /// The turns running now, in no order.
    pub fn live_turns(&self) -> impl Iterator<Item = &LiveTurn> {
        self.live.values()
    }

    /// How many chats have a turn running.
    pub fn working(&self) -> usize {
        self.live.len()
    }

    /// A card, as its last event left it; a `card` part names it.
    pub fn card(&self, id: &str) -> Option<&Card> {
        self.cards.get(id)
    }

    /// Every card that waits on the person for an answer, in no order; not one that waits on someone else.
    pub fn waiting_cards(&self) -> impl Iterator<Item = &Card> {
        self.cards.values().filter(|c| c.state == CardState::Pending && !self.others_to_answer(c))
    }

    /// The card that waits for an answer in the chat; what is written there answers it. A card another bot's turn
    /// shows in the chat counts as the chat's (`Card::shown_in`), after one of its own.
    pub fn waiting_card(&self, chat: &str) -> Option<&Card> {
        let waiting = || self.waiting_cards().filter(move |c| c.place() == chat);
        waiting().find(|c| c.shown_in.is_none()).or_else(|| waiting().next())
    }

    pub fn pending(&self, chat: &str) -> impl Iterator<Item = &ChatMessage> {
        self.pending.iter().filter(move |m| m.chat == chat)
    }

    /// Shows a message right away, before the server confirms it.
    pub fn add_pending(&mut self, message: ChatMessage) {
        self.changes += 1;
        self.pending.push(message);
    }

    /// The server's copy of a message it took, as its answer gave it: shown at once in place of the pending one, so a
    /// feed that missed it does not leave the message out of the chat until it is read again. The feed's copy, when
    /// it came first, is kept.
    pub fn sent(&mut self, message: ChatMessage) {
        self.changes += 1;
        if let Some(nonce) = &message.client_nonce {
            self.pending.retain(|m| m.client_nonce.as_ref() != Some(nonce));
        }
        let list = self.messages.entry(message.chat.clone()).or_default();
        if !list.iter().any(|m| m.id == message.id) {
            list.push(message);
            list.sort_by_key(|m| m.created_at);
        }
    }

    /// Forgets a pending message whose send failed.
    pub fn drop_pending(&mut self, nonce: &str) {
        self.changes += 1;
        self.pending.retain(|m| m.client_nonce.as_deref() != Some(nonce));
    }

    /// Changes the words of a message's text part as shown here, as reading it asks (a table sorted by a column); the
    /// server's copy stays as it was, and the next reading of the chat brings it back.
    pub fn reword(&mut self, chat: &str, message: &str, part: usize, text: String) {
        self.changes += 1;
        if let Some(Part::Text { text: old }) =
            self.messages.get_mut(chat).and_then(|l| l.iter_mut().find(|m| m.id == message)).and_then(|m| m.parts.get_mut(part))
        {
            *old = text;
        }
    }

    pub fn apply(&mut self, event: ServerMsg) {
        if !matches!(
            event,
            ServerMsg::TurnStarted { .. }
                | ServerMsg::Delta { .. }
                | ServerMsg::Thought { .. }
                | ServerMsg::Tool { .. }
                | ServerMsg::TurnSnapshot { .. }
                | ServerMsg::Computer { .. }
                | ServerMsg::Plan { .. }
                | ServerMsg::Background { .. }
                | ServerMsg::Goal { .. }
                | ServerMsg::Waiting { .. }
                | ServerMsg::Writing { .. }
                | ServerMsg::SummingUp { .. }
                | ServerMsg::Typing { .. }
                | ServerMsg::ChatsRead { .. }
        ) {
            self.changes += 1;
        }
        if let Some(rev) = event.rev() {
            self.last_rev = Some(self.last_rev.map_or(rev, |r| r.max(rev)));
        }
        let catalog = matches!(
            event,
            ServerMsg::Bot { .. }
                | ServerMsg::Group { .. }
                | ServerMsg::GroupDeleted { .. }
                | ServerMsg::Chat { .. }
                | ServerMsg::Routine { .. }
                | ServerMsg::RoutineDeleted { .. }
                | ServerMsg::BotUnshared { .. }
                | ServerMsg::Places { .. }
        );
        if catalog && let Some(rev) = event.rev() && self.replayed(rev) {
            return;
        }
        if let Some(rev) = event.rev()
            && self.connected_at.is_some_and(|at| rev >= at)
        {
            self.connected_at = None;
            self.catalog_fresh = false;
        }
        match event {
            ServerMsg::Bot { bot, .. } => upsert(&mut self.bots, bot, |b| b.id.clone()),
            ServerMsg::Group { group, .. } => {
                upsert(&mut self.groups, group, |g| g.id.clone());
                self.groups.sort_by_key(|g| g.position);
            }
            ServerMsg::GroupDeleted { id, .. } => self.groups.retain(|g| g.id != id),
            ServerMsg::Chat { chat, .. } => upsert(&mut self.chats, chat, |c| c.id.clone()),
            ServerMsg::Routine { routine, .. } => upsert(&mut self.routines, *routine, |r| r.id.clone()),
            ServerMsg::RoutineDeleted { id, .. } => self.routines.retain(|r| r.id != id),
            ServerMsg::Task { task, .. } => upsert(&mut self.tasks, *task, |t| t.id.clone()),
            ServerMsg::TaskDeleted { id, .. } => self.tasks.retain(|t| t.id != id),
            // The person's chats with it stay, to read.
            ServerMsg::BotUnshared { id, .. } => self.bots.retain(|b| b.id != id),
            ServerMsg::Hello { rev, min_app, .. } => {
                self.people_seen += 1;
                self.min_app = Some(min_app).filter(|v| !v.is_empty());
                self.live.clear();
                self.background.clear();
                self.goals.clear();
                self.waiting.clear();
                self.typing.clear();
                // Nothing to catch up on when this copy already has all the server saved.
                self.connected_at = (rev > self.last_rev.unwrap_or(0)).then_some(rev);
                if self.connected_at.is_none() {
                    self.catalog_fresh = false;
                }
            }
            ServerMsg::Message { message, .. } => {
                if let Some(nonce) = &message.client_nonce {
                    self.pending.retain(|m| m.client_nonce.as_ref() != Some(nonce));
                }
                if let Some(turn) = &message.turn
                    && self.live.get(&message.chat).is_some_and(|l| &l.turn == turn)
                {
                    self.live.remove(&message.chat);
                }
                let list = self.messages.entry(message.chat.clone()).or_default();
                match list.iter_mut().find(|m| m.id == message.id) {
                    Some(existing) => *existing = message,
                    None => {
                        self.typing.wrote(&message);
                        list.push(message);
                        list.sort_by_key(|m| m.created_at);
                    }
                }
            }
            ServerMsg::TurnStarted { chat, turn, bot } => {
                self.live.insert(chat, LiveTurn { turn, bot, parts: vec![], writing: None, summing_up: false });
            }
            ServerMsg::TurnSnapshot { chat, turn, bot, parts } => {
                self.live.insert(chat, LiveTurn { turn, bot, parts, writing: None, summing_up: false });
            }
            ServerMsg::TurnPlaced { chat, turn, message } => {
                if let Some(live) = self.live.get_mut(&chat).filter(|l| l.turn == turn) {
                    protocol::turn_parts::place(&mut live.parts, &message);
                }
            }
            ServerMsg::Delta { chat, turn, text } => {
                if let Some(live) = self.live.get_mut(&chat).filter(|l| l.turn == turn) {
                    live.summing_up = false;
                    close_thought(&mut live.parts);
                    protocol::turn_parts::add_words(&mut live.parts, &text);
                }
            }
            ServerMsg::Thought { chat, turn, text, at } => {
                if let Some(live) = self.live.get_mut(&chat).filter(|l| l.turn == turn) {
                    live.summing_up = false;
                    match live.parts.last_mut() {
                        Some(Part::Thought { text: t, ended_at: None, .. }) => t.push_str(&text),
                        _ => live.parts.push(Part::Thought { text, started_at: at, ended_at: None }),
                    }
                }
            }
            ServerMsg::Tool { chat, turn, id, name, status, title, error } => {
                if let Some(live) = self.live.get_mut(&chat).filter(|l| l.turn == turn) {
                    live.step_changed(&id, status);
                    close_thought(&mut live.parts);
                    let existing = live.parts.iter_mut().find_map(|p| match p {
                        Part::Tool { id: i, status: s, title: t, error: e, .. } if *i == id => Some((s, t, e)),
                        _ => None,
                    });
                    match existing {
                        Some((s, t, e)) => {
                            *s = status;
                            // A title once said stays; a later word on the call's status does not take it away.
                            if title.is_some() {
                                *t = title;
                            }
                            if error.is_some() {
                                *e = error;
                            }
                        }
                        None => {
                            // A step begun before may end while the bot sums up; a new one says that is over.
                            live.summing_up = false;
                            live.parts.push(Part::Tool { id, name, status, title, error });
                        }
                    }
                }
            }
            ServerMsg::Card { card, .. } => {
                if let Some(live) = self.live.get_mut(&card.chat).filter(|l| l.turn == card.turn) {
                    let part = Part::Card { id: card.id.clone() };
                    if !live.parts.contains(&part) {
                        live.parts.push(part);
                    }
                }
                self.cards.insert(card.id.clone(), *card);
            }
            ServerMsg::Places { places, .. } => {
                for place in places {
                    self.places.insert(place.bot.clone(), place);
                }
            }
            ServerMsg::ChatsDeleted { chats, .. } => {
                self.chats.retain(|c| !chats.contains(&c.id));
                self.cards.retain(|_, card| !chats.contains(&card.chat));
                self.pending.retain(|m| !chats.contains(&m.chat));
                for chat in &chats {
                    self.messages.remove(chat);
                    self.live.remove(chat);
                    self.background.remove(chat);
                    self.goals.remove(chat);
                    self.waiting.remove(chat);
                    self.typing.forget(chat);
                }
            }
            ServerMsg::MessagesDeleted { chat, ids, .. } => {
                if let Some(list) = self.messages.get_mut(&chat) {
                    list.retain(|m| !ids.contains(&m.id));
                }
            }
            ServerMsg::SkillSuggestionsChanged { .. } => self.suggestions_seen += 1,
            ServerMsg::InstructionSuggestionsChanged { .. } => self.instruction_suggestions_seen += 1,
            ServerMsg::BehaviourCasesChanged { .. } => self.behaviour_cases_seen += 1,
            ServerMsg::NoteSuggestionsChanged { .. } => self.note_suggestions_seen += 1,
            ServerMsg::GithubReposChanged { .. } => self.github_repos_seen += 1,
            ServerMsg::ConnectionsChanged { .. } => self.connections_seen += 1,
            ServerMsg::ProfileChanged { .. } => self.profile_seen += 1,
            ServerMsg::PeopleChanged => self.people_seen += 1,
            ServerMsg::NoticeChoicesChanged { .. } => self.notice_choices_seen += 1,
            ServerMsg::Computer { state } => self.set_computer(state),
            ServerMsg::Plan { account, plan } => {
                self.plans.insert(account, plan);
            }
            ServerMsg::Background { chat, work } => self.set_background(chat, work),
            ServerMsg::Goal { chat, goal } => self.set_goal(chat, goal),
            ServerMsg::Waiting { chat, messages, other_work } => self.set_waiting(chat, messages, other_work),
            ServerMsg::SummingUp { chat, turn, on } => self.set_summing_up(&chat, &turn, on),
            ServerMsg::Writing { chat, turn, id, path, lines, text } => self.set_writing(&chat, &turn, writing::Writing { step: id, path, lines, text }),
            ServerMsg::Typing { chat, person, on } => self.typing.set(chat, person, on, std::time::Instant::now()),
            // What the window has read is kept with it, beside what it showed.
            ServerMsg::ChatsRead { .. } | ServerMsg::Unknown => {}
        }
    }
}

/// Ends the thought the live turn is writing: the bot went on to answer or act. The server's own end time
/// comes with the saved message; until then this computer's clock stands in for it.
fn close_thought(parts: &mut [Part]) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    for p in parts {
        if let Part::Thought { ended_at: e @ None, .. } = p {
            *e = Some(now);
        }
    }
}

fn upsert<T>(list: &mut Vec<T>, item: T, id: impl Fn(&T) -> String) {
    let key = id(&item);
    match list.iter_mut().find(|x| id(x) == key) {
        Some(existing) => *existing = item,
        None => list.push(item),
    }
}


/// Whether version `a` comes before `b`, both `major.minor.patch` (missing parts are 0, a `-pre` or `+build` tail
/// is left out). A version that cannot be read is never older, so a strange one does not lock the app out.
pub fn older(a: &str, b: &str) -> bool {
    fn parts(v: &str) -> Option<Vec<u64>> {
        v.trim().trim_start_matches('v').split(['-', '+']).next()?.split('.').map(|n| n.parse().ok()).collect()
    }
    let (Some(mut a), Some(mut b)) = (parts(a), parts(b)) else { return false };
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a < b
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Author, MessageStatus, ToolStatus};

    fn bot_msg(id: &str, turn: &str, text: &str, at: i64) -> ChatMessage {
        ChatMessage {
            id: id.into(),
            chat: "c".into(),
            author: Author::Bot { id: "b".into(), name: "Claude".into() },
            parts: vec![Part::Text { text: text.into() }],
            created_at: at,
            turn: Some(turn.into()),
            client_nonce: None,
            status: MessageStatus::Done,
            error: None,
            reaction: None,
            reply_to: None,
            event: None,
        }
    }

    #[test]
    fn a_message_the_server_took_shows_though_the_feed_missed_it() {
        let mut s = ChatStore::default();
        let mut mine = bot_msg("m1", "t", "Selam", 5);
        mine.turn = None;
        mine.author = Author::Person { id: "p".into(), name: "Ada".into() };
        mine.client_nonce = Some("n1".into());
        s.add_pending(ChatMessage { id: "pending".into(), ..mine.clone() });
        s.sent(mine.clone());
        assert_eq!(s.pending("c").count(), 0);
        assert_eq!(s.messages("c").iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["m1"]);
        // The feed brings it later: one copy still.
        s.apply(ServerMsg::Message { rev: 9, message: mine.clone(), about: None, hushed: false });
        s.sent(mine);
        assert_eq!(s.messages("c").len(), 1);
    }

    #[test]
    fn a_thought_grows_until_the_answer_ends_it_and_the_next_one_starts_apart() {
        let mut s = ChatStore::default();
        s.apply(ServerMsg::TurnStarted { chat: "c".into(), turn: "t".into(), bot: "b".into() });
        let thought = |text: &str, at| ServerMsg::Thought { chat: "c".into(), turn: "t".into(), text: text.into(), at };
        s.apply(thought("Selam ", 10));
        s.apply(thought("diyor.", 11));
        let parts = &s.live("c").unwrap().parts;
        assert_eq!(parts, &[Part::Thought { text: "Selam diyor.".into(), started_at: 10, ended_at: None }]);
        s.apply(ServerMsg::Delta { chat: "c".into(), turn: "t".into(), text: "Merhaba".into() });
        s.apply(thought("Bitti.", 20));
        let parts = &s.live("c").unwrap().parts;
        assert!(matches!(parts[0], Part::Thought { ended_at: Some(_), .. }));
        assert_eq!(parts[1], Part::Text { text: "Merhaba".into() });
        assert_eq!(parts[2], Part::Thought { text: "Bitti.".into(), started_at: 20, ended_at: None });
    }

    #[test]
    fn a_failed_step_keeps_why_it_failed() {
        let mut s = ChatStore::default();
        s.apply(ServerMsg::TurnStarted { chat: "c".into(), turn: "t".into(), bot: "b".into() });
        let tool = |status, error: Option<&str>| ServerMsg::Tool {
            chat: "c".into(),
            turn: "t".into(),
            id: "x".into(),
            name: "Bash".into(),
            status,
            title: Some("ls".into()),
            error: error.map(Into::into),
        };
        s.apply(tool(ToolStatus::Running, None));
        s.apply(tool(ToolStatus::Failed, Some("ls: nope: No such file")));
        assert!(matches!(&s.live("c").unwrap().parts[0],
            Part::Tool { status: ToolStatus::Failed, error: Some(e), .. } if e == "ls: nope: No such file"));
    }

    #[test]
    fn live_turn_streams_then_gives_way_to_the_saved_message() {
        let mut s = ChatStore::default();
        s.apply(ServerMsg::TurnStarted { chat: "c".into(), turn: "t".into(), bot: "b".into() });
        s.apply(ServerMsg::Delta { chat: "c".into(), turn: "t".into(), text: "Mer".into() });
        let tool = |status, title: Option<&str>| ServerMsg::Tool {
            chat: "c".into(),
            turn: "t".into(),
            id: "x".into(),
            name: "Bash".into(),
            status,
            title: title.map(Into::into),
            error: None,
        };
        s.apply(tool(ToolStatus::Running, None));
        s.apply(tool(ToolStatus::Running, Some("Checking the disk space")));
        s.apply(tool(ToolStatus::Completed, None));
        s.apply(ServerMsg::Delta { chat: "c".into(), turn: "t".into(), text: "haba".into() });
        assert_eq!(s.live("c").unwrap().parts.len(), 3);
        assert!(matches!(&s.live("c").unwrap().parts[1],
            Part::Tool { status: ToolStatus::Completed, title: Some(t), .. } if t == "Checking the disk space"));
        s.apply(ServerMsg::Message { rev: 5, message: bot_msg("m", "t", "Merhaba", 1), about: None, hushed: false });
        assert!(s.live("c").is_none());
        assert_eq!(s.messages("c").len(), 1);
        assert_eq!(s.last_rev, Some(5));
    }

    #[test]
    fn a_card_shows_in_its_turn_and_waits_until_answered() {
        let mut s = ChatStore::default();
        s.apply(ServerMsg::TurnStarted { chat: "c".into(), turn: "t".into(), bot: "b".into() });
        let mut card = Card {
            id: "k".into(),
            chat: "c".into(),
            turn: "t".into(),
            bot: "b".into(),
            spec: protocol::CardSpec::Question { questions: vec![] },
            state: CardState::Pending,
            answer: None,
            created_at: 1,
            answered_at: None,
            review: None,
            shown_in: None,
            by_server: false,
        };
        s.apply(ServerMsg::Card { rev: 2, card: Box::new(card.clone()) });
        assert_eq!(s.live("c").unwrap().parts, [Part::Card { id: "k".into() }]);
        assert_eq!(s.waiting_card("c").map(|c| c.id.as_str()), Some("k"));
        card.state = CardState::Answered;
        s.apply(ServerMsg::Card { rev: 3, card: Box::new(card) });
        assert_eq!(s.live("c").unwrap().parts.len(), 1, "shown once");
        assert!(s.waiting_card("c").is_none());
        assert_eq!(s.last_rev, Some(3));
    }

    #[test]
    fn a_card_asked_between_bots_waits_where_it_shows() {
        let mut s = ChatStore::default();
        s.apply(ServerMsg::TurnStarted { chat: "between".into(), turn: "t".into(), bot: "b".into() });
        let card = |id: &str, chat: &str, shown_in: Option<&str>| Card {
            id: id.into(),
            chat: chat.into(),
            turn: "t".into(),
            bot: "b".into(),
            spec: protocol::CardSpec::Question { questions: vec![] },
            state: CardState::Pending,
            answer: None,
            created_at: 1,
            answered_at: None,
            review: None,
            shown_in: shown_in.map(Into::into),
            by_server: false,
        };
        s.apply(ServerMsg::Card { rev: 2, card: Box::new(card("k", "between", Some("main"))) });
        assert_eq!(s.waiting_card("main").map(|c| c.id.as_str()), Some("k"));
        assert!(s.waiting_card("between").is_none(), "nobody reads the chat between the bots");
        s.apply(ServerMsg::Card { rev: 3, card: Box::new(card("own", "main", None)) });
        assert_eq!(s.waiting_card("main").map(|c| c.id.as_str()), Some("own"), "the chat's own card first");
    }

    #[test]
    fn a_message_seen_twice_is_kept_once_and_confirms_the_pending_copy() {
        let mut s = ChatStore::default();
        let mut mine = bot_msg("local", "t", "hi", 1);
        mine.author = Author::Person { id: "p".into(), name: "Ada".into() };
        mine.turn = None;
        mine.client_nonce = Some("n".into());
        s.add_pending(mine.clone());
        assert_eq!(s.pending("c").count(), 1);
        let mut saved = mine.clone();
        saved.id = "m1".into();
        s.apply(ServerMsg::Message { rev: 1, message: saved.clone(), about: None, hushed: false });
        s.apply(ServerMsg::Message { rev: 1, message: saved, about: None, hushed: false });
        assert_eq!(s.pending("c").count(), 0);
        assert_eq!(s.messages("c").len(), 1);
    }

    #[test]
    fn hello_drops_the_live_turn_and_a_snapshot_restores_it() {
        let mut s = ChatStore::default();
        s.apply(ServerMsg::TurnStarted { chat: "c".into(), turn: "t".into(), bot: "b".into() });
        s.apply(ServerMsg::Delta { chat: "c".into(), turn: "t".into(), text: "abc".into() });
        s.apply(ServerMsg::Hello { rev: 3, min_app: "0.1.0".into(), server_version: "0.1.0".into() });
        assert!(s.live("c").is_none());
        s.apply(ServerMsg::TurnSnapshot { chat: "c".into(), turn: "t".into(), bot: "b".into(), parts: vec![Part::Text { text: "abcdef".into() }] });
        s.apply(ServerMsg::Delta { chat: "c".into(), turn: "t".into(), text: "g".into() });
        assert_eq!(s.live("c").unwrap().parts, vec![Part::Text { text: "abcdefg".into() }]);
    }

    #[test]
    fn another_bots_answer_during_a_turn_leaves_the_live_turn() {
        let mut s = ChatStore::default();
        s.apply(ServerMsg::TurnStarted { chat: "c".into(), turn: "t".into(), bot: "b".into() });
        s.apply(ServerMsg::Delta { chat: "c".into(), turn: "t".into(), text: "Soruyorum".into() });
        let mut answer = bot_msg("a", "t", "Bora's answer", 1);
        answer.turn = None;
        answer.author = Author::Bot { id: "bora".into(), name: "Bora".into() };
        s.apply(ServerMsg::Message { rev: 6, message: answer, about: None, hushed: false });
        assert_eq!(s.live("c").unwrap().parts, vec![Part::Text { text: "Soruyorum".into() }]);
        assert_eq!(s.messages("c").len(), 1);
    }

    #[test]
    fn a_delta_of_another_turn_is_ignored() {
        let mut s = ChatStore::default();
        s.apply(ServerMsg::TurnStarted { chat: "c".into(), turn: "t2".into(), bot: "b".into() });
        s.apply(ServerMsg::Delta { chat: "c".into(), turn: "t1".into(), text: "old".into() });
        assert!(s.live("c").unwrap().parts.is_empty());
    }

    #[test]
    fn catalog_follows_bot_group_and_chat_events() {
        let mut s = ChatStore::default();
        let bot = Bot { id: "b".into(), name: "Ada".into(), group: Some("g".into()), ..Default::default() };
        s.apply(ServerMsg::Group { rev: 1, group: Group { id: "g".into(), name: "İş".into(), position: 1, ..Default::default() } });
        s.apply(ServerMsg::Group { rev: 2, group: Group { id: "h".into(), name: "Ev".into(), position: 0, ..Default::default() } });
        s.apply(ServerMsg::Bot { rev: 3, bot: bot.clone() });
        s.apply(ServerMsg::Chat { rev: 4, chat: Chat { id: "c".into(), title: "Ada".into(), bot: "b".into(), ..Default::default() } });
        assert_eq!(s.groups().iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["h", "g"]);
        s.apply(ServerMsg::Bot { rev: 5, bot: Bot { group: None, ..bot } });
        s.apply(ServerMsg::GroupDeleted { rev: 6, id: "g".into() });
        assert_eq!(s.bots().len(), 1);
        assert_eq!(s.bots()[0].group, None);
        assert_eq!(s.groups().len(), 1);
        assert_eq!(s.chats().len(), 1);
        assert_eq!(s.last_rev, Some(6));
    }

    #[test]
    fn deleted_chats_leave_with_their_messages_and_live_turn() {
        let mut s = ChatStore::default();
        for id in ["c", "d"] {
            s.apply(ServerMsg::Chat { rev: 1, chat: Chat { id: id.into(), title: "Ada".into(), bot: "b".into(), ..Default::default() } });
        }
        s.apply(ServerMsg::Message { rev: 2, message: bot_msg("m", "t", "Merhaba", 1), about: None, hushed: false });
        s.apply(ServerMsg::TurnStarted { chat: "c".into(), turn: "u".into(), bot: "b".into() });
        s.apply(ServerMsg::Background { chat: "c".into(), work: vec![protocol::BackgroundWork { id: "w".into(), what: "make".into(), since: Some(1) }] });
        s.apply(ServerMsg::ChatsDeleted { rev: 3, person: "p".into(), chats: vec!["c".into()] });
        assert_eq!(s.chats().iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["d"]);
        assert!(s.messages("c").is_empty() && s.live("c").is_none());
        assert!(s.background.is_empty());
        assert_eq!(s.last_rev, Some(3));
    }

    fn kahya(avatar: &str) -> Bot {
        Bot { id: "b".into(), name: "Kahya".into(), avatar: Some(avatar.into()), ..Default::default() }
    }

    #[test]
    fn an_app_older_than_the_server_asks_for_is_told_to_update() {
        assert!(older("0.9.3", "0.10.0"));
        assert!(older("0.37", "0.37.1"));
        assert!(!older("0.37.0", "0.37.0"));
        assert!(!older("1.0.0-beta", "0.99.0"));
        assert!(!older("dev", "9.0.0"));
        let mut s = ChatStore::default();
        assert_eq!(s.needs_newer_app("0.1.0"), None);
        s.apply(ServerMsg::Hello { rev: 0, min_app: "0.40.0".into(), server_version: "0.40.0".into() });
        assert_eq!(s.needs_newer_app("0.39.2"), Some("0.40.0"));
        assert_eq!(s.needs_newer_app("0.40.0"), None);
    }

    fn hello(rev: u64) -> ServerMsg {
        ServerMsg::Hello { rev, min_app: "0.1.0".into(), server_version: "0.1.0".into() }
    }

    #[test]
    fn the_feed_bringing_the_past_again_leaves_the_bots_read_from_the_server() {
        let mut s = ChatStore::default();
        s.set_catalog(vec![kahya("object:mascot-mint")], vec![], vec![]);
        s.apply(hello(5));
        // The bot's first face, from long before the lists were read.
        s.apply(ServerMsg::Bot { rev: 1, bot: kahya("object:chat") });
        assert_eq!(s.bots()[0].avatar.as_deref(), Some("object:mascot-mint"));
        assert!(!s.take_stale_catalog(), "read again only once caught up");
        // A change made here applies at once.
        s.apply(ServerMsg::Bot { rev: 0, bot: kahya("object:mascot-bell") });
        assert_eq!(s.bots()[0].avatar.as_deref(), Some("object:mascot-bell"));
        s.apply(ServerMsg::Bot { rev: 5, bot: kahya("object:mascot-moon") });
        assert_eq!(s.bots()[0].avatar.as_deref(), Some("object:mascot-moon"));
        assert!(s.take_stale_catalog());
        assert!(!s.take_stale_catalog(), "said once");
    }

    #[test]
    fn a_reconnect_brings_the_missed_changes_over_lists_read_long_before() {
        let mut s = ChatStore::default();
        s.set_catalog(vec![kahya("object:mascot-mint")], vec![], vec![]);
        s.apply(hello(2));
        s.apply(ServerMsg::Bot { rev: 2, bot: kahya("object:mascot-mint") });
        // The feed dropped; meanwhile the bot changed twice.
        s.apply(hello(4));
        s.apply(ServerMsg::Bot { rev: 3, bot: kahya("object:mascot-bell") });
        assert_eq!(s.bots()[0].avatar.as_deref(), Some("object:mascot-bell"));
        assert!(!s.take_stale_catalog());
    }

    #[test]
    fn without_lists_read_the_feed_builds_them() {
        let mut s = ChatStore::default();
        s.apply(hello(3));
        s.apply(ServerMsg::Bot { rev: 1, bot: kahya("object:chat") });
        assert_eq!(s.bots()[0].avatar.as_deref(), Some("object:chat"));
    }
}
