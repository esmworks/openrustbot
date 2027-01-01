//! Saved state and the live stream, kept in step.
//!
//! Every lasting change is written and broadcast while the writer lock is held, and a client subscribes
//! under the same lock. So the backlog a client reads and the live events it receives next meet without a
//! gap or a repeat.

use crate::{new_id, now_ms, search};
use engine::End;
use protocol::{Author, ChatMessage, MessageStatus, Part, Person, ServerMsg, ShareLevel, ToolStatus};
use sqlx::{Row, SqliteConnection, SqlitePool};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Mutex, broadcast};

pub type Feed = broadcast::Receiver<Arc<ServerMsg>>;

pub struct Hub {
    inner: Mutex<Inner>,
    tx: broadcast::Sender<Arc<ServerMsg>>,
    pub read: SqlitePool,
    /// Who owns each chat, bot and group, for deciding who receives a change without a query per event.
    owners: std::sync::RwLock<Owners>,
    /// The bots waiting on a card's answer.
    pub cards: crate::cards::Waiters,
    /// Where the cards of a chat's running turn show when it is not that chat, by chat (`card_place`).
    pub(crate) card_places: std::sync::Mutex<HashMap<String, String>>,
    /// Whether every bot has a computer, as on a server elsewhere; on the desktop app's own server a bot has one only
    /// when its owner gives it, as the bots work on that computer itself.
    pub every_bot_has_a_computer: std::sync::atomic::AtomicBool,
}

#[derive(Default)]
struct Owners {
    chats: HashMap<String, String>,
    bots: HashMap<String, String>,
    groups: HashMap<String, String>,
    /// The people besides the owner who are in each group chat; every group chat has an entry, which may be empty.
    members: HashMap<String, Vec<String>>,
    /// Who else may use a bot, by bot: a person's id or `*` for everyone, and how.
    shares: HashMap<String, Vec<(String, ShareLevel)>>,
    /// The team spaces, by group.
    spaces: HashMap<String, spaces::Space>,
    /// The space each bot in one is in.
    space_bots: HashMap<String, String>,
    /// Those who manage the server: the owner and the admins.
    managers: std::collections::HashSet<String>,
    /// Those invited to a bot rather than to the server (`guests`).
    guests: std::collections::HashSet<String>,
    /// The chats their owners opened to those the bot is shared with, each with its bot (`together`).
    together: HashMap<String, String>,
}

/// What a person may do with a bot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Use {
    Talk,
    Edit,
    Own,
}

impl Owners {
    /// Whether `person` owns the chat, is a member of the group chat, or has the bot whose shared chat it is. The one
    /// rule for who sees a chat.
    fn sees(&self, person: &str, chat: &str) -> bool {
        self.chats.get(chat).is_some_and(|o| o == person) || self.members.get(chat).is_some_and(|m| m.iter().any(|p| p == person)) || self.reads_together(person, chat)
    }

    /// What `person` may do with `bot`: the most of owning it, its shares and the space it is in; a guest talks with
    /// what is shared with them by name, and no more. The one rule for who uses a bot.
    fn use_of(&self, person: &str, bot: &str) -> Option<Use> {
        if self.guests.contains(person) {
            return self.reaches(person, bot).then_some(Use::Talk);
        }
        if self.bots.get(bot).is_some_and(|o| o == person) {
            return Some(Use::Own);
        }
        let shared = self
            .shares
            .get(bot)
            .into_iter()
            .flatten()
            .filter(|(p, _)| p == person || p == "*")
            .filter_map(|(_, level)| match level {
                ShareLevel::Talk => Some(Use::Talk),
                ShareLevel::Edit => Some(Use::Edit),
                ShareLevel::Unknown => None,
            })
            .max();
        shared.max(self.space_use(person, bot))
    }
}

struct Inner {
    conn: SqliteConnection,
    live: HashMap<String, Live>,
    /// Turns that ended while their end could not be saved (a full disk), with the message each ended with, how often
    /// saving it failed and whether the turn was hushed, oldest first: saved again later, so the chat stops showing the
    /// turn as running once the database takes writes.
    unsaved: Vec<(String, ChatMessage, u32, bool)>,
}

/// The turn a chat is running.
struct Live {
    turn: String,
    bot: protocol::Bot,
    /// The project it works on ([`ChatRow::project`]).
    project: Option<std::path::PathBuf>,
    parts: Vec<Part>,
    saved_at: Instant,
    /// Its answer is no news for the person ([`Hub::hush`]).
    hushed: bool,
    /// It sums the conversation up now ([`Hub::summing_up`]).
    summing_up: bool,
}

/// A chat with what a runner needs to start its agent.
#[derive(Debug, Clone)]
pub struct ChatRow {
    pub id: String,
    pub owner: String,
    pub bot: protocol::Bot,
    pub engine: String,
    pub session_id: String,
    pub session_started: bool,
    /// The bot is in the archive, which refuses new words to it; whether the chat itself is there is
    /// [`Hub::chat_in_archive`].
    pub archived: bool,
    /// The chat's session was started again: its next turn first tells it what was said so far.
    pub handoff: bool,
    /// A group chat: its turns are run by `group_chats`, and `bot` is only the first bot added.
    pub group: bool,
    /// A guest's chat on a chat app, or a thread of one, with their name: the bot only talks there (`chatapp_guests`).
    pub guest: Option<String>,
    /// The chat is of a task with a copy of the project of its own (`task_worktrees`).
    pub worktree: Option<crate::task_worktrees::Folder>,
}

impl ChatRow {
    /// Whether the chat is of the bot's own owner, whose project the bot works on.
    pub fn of_owner(&self) -> bool {
        self.bot.owner.as_deref().is_none_or(|o| o == self.owner)
    }

    /// The project the chat's work is on: its task's own copy of it, or else the bot's project folder. None once that
    /// copy is merged or removed: what is said in the chat after that must not change the person's own folder.
    pub fn project(&self) -> Option<&std::path::Path> {
        match &self.worktree {
            Some(w) if self.of_owner() => w.open.then_some(w.dir.as_path()),
            _ => self.bot.project_dir.as_deref().filter(|d| !d.is_empty()).map(std::path::Path::new),
        }
    }
}

/// A bot's place in a group chat: its own agent session, and how much of the chat that session has been told.
#[derive(Debug, Clone)]
pub struct Seat {
    pub bot: protocol::Bot,
    pub session_id: String,
    pub session_started: bool,
    /// The change-log number of the newest message the session was told of.
    pub read_upto: u64,
}

fn inner_live_turn(live: &HashMap<String, Live>, chat: &str) -> Option<String> {
    live.get(chat).map(|l| l.turn.clone())
}

/// The owner's name until they choose one.
pub const DEFAULT_OWNER_NAME: &str = "Owner";

mod bot_gone;
mod bots;
mod cards;
mod chats;
mod group_brief;
mod group_routing;
mod group_connections;
mod group_members;
mod guests;
mod import;
mod live_words;
mod marks;
mod messages;
mod passing;
mod reads;
mod rerun;
mod spaces;
mod together;
mod turns;
mod unheld;
mod writing;
pub use messages::Who;
pub(crate) use messages::excerpt;
pub use unheld::Unheld;
use bots::{BOT_COLUMNS, bot_from};
use cards::{expire_cards, load_card};
pub(crate) use chats::group_info;
use chats::{chat_changed, insert_chat, pinned_of};
use messages::{after_last, load_message, write_message};
use turns::{bot_message, plain_text, save_parts, status_str};
pub use import::{ImportBot, ImportChat, ImportHold, ImportNote, ImportRoom, ImportRoutine, Imported, Written};

impl Hub {
    pub fn new(conn: SqliteConnection, read: SqlitePool) -> Self {
        let (tx, _) = broadcast::channel(1024);
        Hub { inner: Mutex::new(Inner { conn, live: HashMap::new(), unsaved: vec![] }), tx, read, owners: Default::default(), cards: Default::default(), card_places: Default::default(), every_bot_has_a_computer: std::sync::atomic::AtomicBool::new(true) }
    }

    /// The single writer connection, for the modules that keep their own tables (notes). Held briefly.
    pub(crate) async fn writer(&self) -> tokio::sync::MappedMutexGuard<'_, SqliteConnection> {
        tokio::sync::MutexGuard::map(self.inner.lock().await, |i| &mut i.conn)
    }

    /// Reads who owns what, once at start; later changes keep it current.
    pub async fn load_owners(&self) -> anyhow::Result<()> {
        let mut owners = Owners::default();
        for (table, map) in [("chats", &mut owners.chats), ("bots", &mut owners.bots), ("groups", &mut owners.groups)] {
            for r in sqlx::query(&format!("SELECT id, owner FROM {table}")).fetch_all(&self.read).await? {
                map.insert(r.get(0), r.get(1));
            }
        }
        for r in sqlx::query("SELECT id FROM chats WHERE group_chat = 1").fetch_all(&self.read).await? {
            owners.members.insert(r.get(0), vec![]);
        }
        for r in sqlx::query("SELECT chat, person FROM group_chat_members").fetch_all(&self.read).await? {
            owners.members.entry(r.get(0)).or_default().push(r.get(1));
        }
        for r in sqlx::query("SELECT bot, person, level FROM bot_shares").fetch_all(&self.read).await? {
            owners.shares.entry(r.get(0)).or_default().push((r.get(1), ShareLevel::parse(r.get(2))));
        }
        for r in sqlx::query("SELECT id, bot FROM chats WHERE together = 1").fetch_all(&self.read).await? {
            owners.together.insert(r.get(0), r.get(1));
        }
        spaces::load(&self.read, &mut owners).await?;
        *self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner) = owners;
        Ok(())
    }

    /// Sends a message that keeps no place in the feed's order (it carries a whole state, not a change) to those
    /// `shows` lets see it.
    pub fn announce(&self, msg: ServerMsg) {
        let _ = self.tx.send(Arc::new(msg));
    }

    /// Whether `person` receives `msg`. The one place the access rule for the live feed lives.
    pub fn shows(&self, person: &str, msg: &ServerMsg) -> bool {
        let owners = self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        let is = |map: &HashMap<String, String>, id: &str| map.get(id).is_some_and(|o| o == person);
        match msg {
            ServerMsg::Message { message, .. } => owners.sees(person, &message.chat),
            ServerMsg::TurnStarted { chat, .. }
            | ServerMsg::Delta { chat, .. }
            | ServerMsg::Thought { chat, .. }
            | ServerMsg::Tool { chat, .. }
            | ServerMsg::TurnPlaced { chat, .. }
            | ServerMsg::TurnSnapshot { chat, .. }
            | ServerMsg::Background { chat, .. }
            | ServerMsg::Goal { chat, .. }
            | ServerMsg::Waiting { chat, .. }
            | ServerMsg::Writing { chat, .. }
            | ServerMsg::SummingUp { chat, .. }
            | ServerMsg::MessagesDeleted { chat, .. } => owners.sees(person, chat),
            // Not to the one who writes: their other devices would show them writing to themselves.
            ServerMsg::Typing { chat, person: writer, .. } => writer.id != person && owners.sees(person, chat),
            ServerMsg::Chat { chat, .. } => owners.sees(person, &chat.id),
            ServerMsg::Card { card, .. } => owners.sees(person, &card.chat),
            ServerMsg::Places { person: whose, .. }
            | ServerMsg::ChatsDeleted { person: whose, .. }
            | ServerMsg::Task { person: whose, .. }
            | ServerMsg::TaskDeleted { person: whose, .. }
            | ServerMsg::SkillSuggestionsChanged { person: whose, .. }
            | ServerMsg::InstructionSuggestionsChanged { person: whose, .. }
            | ServerMsg::BehaviourCasesChanged { person: whose, .. }
            | ServerMsg::NoteSuggestionsChanged { person: whose, .. }
            | ServerMsg::GithubReposChanged { person: whose, .. }
            | ServerMsg::ConnectionsChanged { person: whose, .. }
            | ServerMsg::ProfileChanged { person: whose, .. }
            | ServerMsg::ChatsRead { person: whose, .. }
            | ServerMsg::NoticeChoicesChanged { person: whose } => whose == person,
            ServerMsg::Bot { bot, .. } => owners.use_of(person, &bot.id).is_some(),
            // Only an id, and only for those who may no longer use the bot.
            ServerMsg::BotUnshared { id, .. } => owners.use_of(person, id).is_none(),
            ServerMsg::Group { group, .. } => owners.sees_group(person, &group.id),
            // Sent when a group is deleted and when a person stops seeing a space: to those who do not see it now.
            ServerMsg::GroupDeleted { id, .. } => !owners.sees_group(person, id),
            // A routine is its bot's owner's.
            ServerMsg::Routine { routine, .. } => is(&owners.bots, &routine.bot),
            // A bot's computer shows the sites its owner is signed in to: only the owner sees it.
            ServerMsg::Computer { state } => is(&owners.bots, &state.bot),
            // A plan of a person's own key goes to that person alone; the logins' plans go to everyone
            // but the guests, who are not told how the server pays.
            ServerMsg::Plan { account, .. } => protocol::plan::plan_owner(account).map_or_else(|| !owners.guests.contains(person), |owner| owner == person),
            // The group is gone from the map by now; only its owner had it, and an unknown id harms nobody.
            ServerMsg::RoutineDeleted { .. } | ServerMsg::Hello { .. } => true,
            // Everyone on the server may read who else is on it.
            ServerMsg::PeopleChanged => true,
            ServerMsg::Unknown => false,
        }
    }

    /// The owner, with one bot and one chat on a new database. The bot wears the app's own green figure, as a bot made
    /// in the apps is given one, rather than the drawn face kept only for bots from before the figures. It becomes the
    /// owner's assistant once their app comes (`assistant`).
    pub async fn ensure_owner(&self, script: bool) -> anyhow::Result<Person> {
        let mut inner = self.inner.lock().await;
        let conn = &mut inner.conn;
        if let Some(row) = sqlx::query("SELECT id, name FROM people WHERE role = 'owner' ORDER BY created_at LIMIT 1").fetch_optional(&mut *conn).await? {
            return Ok(Person { id: row.get(0), name: row.get(1) });
        }
        let now = now_ms();
        let person = Person { id: new_id(), name: DEFAULT_OWNER_NAME.into() };
        let (bot, chat) = (new_id(), new_id());
        let engine = if script { "script" } else { "claude" };
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;
        sqlx::query("INSERT INTO people (id, name, created_at, role) VALUES (?, ?, ?, 'owner')")
            .bind(&person.id)
            .bind(&person.name)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO bots (id, owner, name, engine, avatar, created_at) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(&bot)
            .bind(&person.id)
            .bind(crate::assistant::FIRST_NAME)
            .bind(engine)
            .bind(crate::assistant::FACE)
            .bind(now)
            .execute(&mut *tx)
            .await?;
        sqlx::query("INSERT INTO chats (id, owner, bot, title, session_id, created_at) VALUES (?, ?, ?, 'Claude', ?, ?)")
            .bind(&chat)
            .bind(&person.id)
            .bind(&bot)
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(now)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(person)
    }

    pub async fn person(&self, id: &str) -> anyhow::Result<Option<Person>> {
        let row = sqlx::query("SELECT id, name FROM people WHERE id = ?").bind(id).fetch_optional(&self.read).await?;
        Ok(row.map(|r| Person { id: r.get(0), name: r.get(1) }))
    }

    /// The sealed key and the endpoint a person gave for a model provider.
    pub async fn provider_key(&self, owner: &str, provider: &str) -> anyhow::Result<Option<(Vec<u8>, Option<String>)>> {
        let row = sqlx::query("SELECT sealed, base_url FROM provider_keys WHERE owner = ? AND provider = ?")
            .bind(owner)
            .bind(provider)
            .fetch_optional(&self.read)
            .await?;
        Ok(row.map(|r| (r.get(0), r.get(1))))
    }

    /// Every provider key a person gave: the sealed key and the endpoint, by provider.
    pub async fn provider_keys(&self, owner: &str) -> anyhow::Result<HashMap<String, (Vec<u8>, Option<String>)>> {
        let rows = sqlx::query("SELECT provider, sealed, base_url FROM provider_keys WHERE owner = ?").bind(owner).fetch_all(&self.read).await?;
        Ok(rows.into_iter().map(|r| (r.get(0), (r.get(1), r.get(2)))).collect())
    }

    /// Sets or replaces a person's key for a provider; `sealed` is already sealed for this owner and provider.
    pub async fn put_provider_key(&self, owner: &str, provider: &str, sealed: &[u8], base_url: Option<&str>) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        sqlx::query(
            "INSERT INTO provider_keys (owner, provider, sealed, base_url, updated_at) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (owner, provider) DO UPDATE SET sealed = excluded.sealed, base_url = excluded.base_url,
             updated_at = excluded.updated_at",
        )
        .bind(owner)
        .bind(provider)
        .bind(sealed)
        .bind(base_url)
        .bind(now_ms())
        .execute(&mut inner.conn)
        .await?;
        Ok(())
    }

    /// Forgets a person's key for a provider; false when there was none.
    pub async fn delete_provider_key(&self, owner: &str, provider: &str) -> anyhow::Result<bool> {
        let mut inner = self.inner.lock().await;
        let done = sqlx::query("DELETE FROM provider_keys WHERE owner = ? AND provider = ?")
            .bind(owner)
            .bind(provider)
            .execute(&mut inner.conn)
            .await?;
        Ok(done.rows_affected() > 0)
    }

    /// Sends a change written with [`write_event`] to the connected clients, once it is committed.
    pub(crate) fn publish(&self, event: ServerMsg) {
        let _ = self.tx.send(Arc::new(event));
    }

    /// Whether `person` may see what happens in `chat`. The one place the access rule lives.
    pub async fn can_see(&self, person: &str, chat: &str) -> bool {
        self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner).sees(person, chat)
    }

    /// Whether the chat is a group chat.
    pub fn is_group_chat(&self, chat: &str) -> bool {
        self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner).members.contains_key(chat)
    }

    /// The live feed alone, for a follower inside the server that reads none of the saved changes: the change log
    /// only grows, and reading it whole holds up every write.
    pub fn feed(&self) -> Feed {
        self.tx.subscribe()
    }

    /// `hello`, the saved changes after `since`, and the turns running now, followed by the live feed.
    ///
    /// Only the last rev, the running turns and the feed are taken under the writer's lock. The changes up to that
    /// rev are read after it is let go, from the readers' pool: an app catching up from the start reads the whole log,
    /// and every write (each word of a running reply included) waited on that before. Every change up to the rev was
    /// committed before it was taken, so the readers see it; one after it is sent after the feed was joined, so it
    /// comes through the feed. A change of the log in between (a message's older entries dropped, a chat deleted) also
    /// writes a change after the rev, which comes through the feed.
    pub async fn subscribe(&self, since: Option<u64>) -> anyhow::Result<(Vec<ServerMsg>, Feed)> {
        let (rev, running, feed) = {
            let mut inner = self.inner.lock().await;
            let rev = current_rev(&mut inner.conn).await?;
            let running: Vec<ServerMsg> = inner
                .live
                .iter()
                .flat_map(|(chat, live)| passing::whole(chat, live))
                .collect();
            (rev, running, self.tx.subscribe())
        };
        let mut out = vec![ServerMsg::Hello {
            rev,
            min_app: protocol::MIN_APP.into(),
            server_version: env!("CARGO_PKG_VERSION").into(),
        }];
        let rows = sqlx::query("SELECT payload FROM events WHERE rev > ? AND rev <= ? ORDER BY rev")
            .bind(since.unwrap_or(0) as i64)
            .bind(rev as i64)
            .fetch_all(&self.read)
            .await?;
        for row in rows {
            out.push(serde_json::from_str(row.get::<&str, _>(0))?);
        }
        out.extend(running);
        Ok((out, feed))
    }
}

/// Writes a change-log entry whose payload needs its own `rev`. The caller commits and broadcasts.
pub(crate) async fn write_event(
    tx: &mut SqliteConnection,
    chat: Option<&str>,
    person: Option<&str>,
    make: impl FnOnce(u64) -> ServerMsg,
) -> anyhow::Result<ServerMsg> {
    let rev: i64 = sqlx::query_scalar("INSERT INTO events (chat, person, payload, created_at) VALUES (?, ?, '', ?) RETURNING rev")
        .bind(chat)
        .bind(person)
        .bind(now_ms())
        .fetch_one(&mut *tx)
        .await?;
    let event = make(rev as u64);
    sqlx::query("UPDATE events SET payload = ? WHERE rev = ?").bind(serde_json::to_string(&event)?).bind(rev).execute(&mut *tx).await?;
    Ok(event)
}

async fn current_rev(conn: &mut SqliteConnection) -> anyhow::Result<u64> {
    let rev: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(rev), 0) FROM events").fetch_one(conn).await?;
    Ok(rev as u64)
}

