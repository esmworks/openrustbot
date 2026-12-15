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

/// A running turn's parts are saved at most this often while text streams; tool events save at once.
const SAVE_EVERY: Duration = Duration::from_secs(1);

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
    card_places: std::sync::Mutex<HashMap<String, String>>,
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
}

/// What a person may do with a bot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Use {
    Talk,
    Edit,
    Own,
}

impl Owners {
    /// Whether `person` owns the chat or is a member of the group chat. The one rule for who sees a chat.
    fn sees(&self, person: &str, chat: &str) -> bool {
        self.chats.get(chat).is_some_and(|o| o == person) || self.members.get(chat).is_some_and(|m| m.iter().any(|p| p == person))
    }

    /// What `person` may do with `bot`: the most of owning it, its shares and the space it is in. The one rule for
    /// who uses a bot.
    fn use_of(&self, person: &str, bot: &str) -> Option<Use> {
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
    /// Turns that ended while their end could not be saved (a full disk), with the message each ended with and how
    /// often saving it failed, oldest first: saved again later, so the chat stops showing the turn as running once
    /// the database takes writes.
    unsaved: Vec<(String, ChatMessage, u32)>,
}

/// How many times the end of a turn is tried before it is given up (a restart closes its turn).
const UNSAVED_TRIES: u32 = 150;

/// The turn a chat is running.
struct Live {
    turn: String,
    bot: protocol::Bot,
    parts: Vec<Part>,
    saved_at: Instant,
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
    pub archived: bool,
    /// The chat's session was started again: its next turn first tells it what was said so far.
    pub handoff: bool,
    /// A group chat: its turns are run by `group_chats`, and `bot` is only the first bot added.
    pub group: bool,
    /// A guest's chat on a chat app, or a thread of one, with their name: the bot only talks there (`chatapp_guests`).
    pub guest: Option<String>,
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

/// How many of a group chat's messages a person gets when they are added to it.
const HISTORY_FOR_NEW_MEMBER: i64 = 300;

fn inner_live_turn(live: &HashMap<String, Live>, chat: &str) -> Option<String> {
    live.get(chat).map(|l| l.turn.clone())
}

/// The owner's name until they choose one.
pub const DEFAULT_OWNER_NAME: &str = "Owner";

mod import;
mod marks;
mod rerun;
mod unheld;
mod spaces;
pub use unheld::Unheld;
pub use import::{ImportBot, ImportChat, ImportNote, ImportRoom, ImportRoutine, Imported, Written};

const BOT_COLUMNS: &str = "b.id, b.name, b.group_id, b.avatar, b.instructions, b.model, b.engine, b.archived_at, b.manager, b.owner,
    (SELECT json_group_array(json_object('person', NULLIF(s.person, '*'), 'level', s.level)) FROM bot_shares s WHERE s.bot = b.id),
    b.color, b.description, b.paused_at, b.effort, b.browser, b.computer, b.computer_image, b.approval,
    (SELECT json_group_array(pattern) FROM (SELECT pattern FROM approval_rules WHERE bot = b.id AND kind = 'allow' ORDER BY position)),
    (SELECT json_group_array(pattern) FROM (SELECT pattern FROM approval_rules WHERE bot = b.id AND kind = 'ask' ORDER BY position)),
    b.project_dir, b.voice,
    b.instructions_url, b.instructions_checked_at, b.instructions_error, b.instructions_pending, b.reports_to, b.reviewer,
    b.account, b.backup_accounts, b.browser_profile, b.locked_dirs,
    (SELECT json_group_array(pattern) FROM (SELECT pattern FROM approval_rules WHERE bot = b.id AND kind = 'block' ORDER BY position)),
    b.folder_only";

/// A bot from the thirty-five columns of [`BOT_COLUMNS`], starting at `at`.
fn bot_from(r: &sqlx::sqlite::SqliteRow, at: usize, every_computer: bool) -> protocol::Bot {
    protocol::Bot {
        id: r.get(at),
        name: r.get(at + 1),
        group: r.get(at + 2),
        avatar: r.get(at + 3),
        instructions: r.get(at + 4),
        model: r.get(at + 5),
        engine: Some(r.get(at + 6)),
        archived: r.get::<Option<i64>, _>(at + 7).map(|_| true),
        manager: (r.get::<i64, _>(at + 8) != 0).then_some(true),
        owner: Some(r.get(at + 9)),
        shares: serde_json::from_str(r.get::<&str, _>(at + 10)).unwrap_or_default(),
        color: r.get(at + 11),
        description: r.get(at + 12),
        paused: r.get::<Option<i64>, _>(at + 13).map(|_| true),
        effort: r.get(at + 14),
        browser: (r.get::<i64, _>(at + 15) != 0).then_some(true),
        computer: (every_computer || r.get::<i64, _>(at + 16) != 0).then_some(true),
        computer_image: r.get::<Option<String>, _>(at + 17).filter(|i| !i.is_empty()),
        approval: Some(r.get::<String, _>(at + 18)).filter(|a| a == "ask" || a == "plan"),
        allow_rules: serde_json::from_str(r.get::<&str, _>(at + 19)).unwrap_or_default(),
        ask_rules: serde_json::from_str(r.get::<&str, _>(at + 20)).unwrap_or_default(),
        project_dir: r.get::<Option<String>, _>(at + 21).filter(|d| !d.is_empty()),
        voice: r.get::<Option<String>, _>(at + 22).filter(|v| !v.is_empty()),
        instructions_doc: r.get::<Option<String>, _>(at + 23).filter(|u| !u.is_empty()).map(|url| protocol::InstructionsDoc {
            url,
            checked_at: r.get(at + 24),
            error: r.get(at + 25),
            pending: r.get(at + 26),
        }),
        reports_to: r.get::<Option<String>, _>(at + 27).filter(|m| !m.is_empty()),
        reviewer: r.get::<Option<String>, _>(at + 28).filter(|m| !m.is_empty()),
        account: r.get::<Option<String>, _>(at + 29).filter(|a| !a.is_empty()),
        backup_accounts: serde_json::from_str(r.get::<&str, _>(at + 30)).unwrap_or_default(),
        browser_profile: r.get::<Option<String>, _>(at + 31).filter(|p| !p.is_empty()),
        locked_dirs: serde_json::from_str(r.get::<&str, _>(at + 32)).unwrap_or_default(),
        block_rules: serde_json::from_str(r.get::<&str, _>(at + 33)).unwrap_or_default(),
        folder_only: r.get::<i64, _>(at + 34) != 0,
    }
}

impl Hub {
    fn every_computer(&self) -> bool {
        self.every_bot_has_a_computer.load(std::sync::atomic::Ordering::Relaxed)
    }
}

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
            | ServerMsg::TurnSnapshot { chat, .. }
            | ServerMsg::MessagesDeleted { chat, .. } => owners.sees(person, chat),
            ServerMsg::Chat { chat, .. } => owners.sees(person, &chat.id),
            ServerMsg::Card { card, .. } => owners.sees(person, &card.chat),
            ServerMsg::Places { person: whose, .. }
            | ServerMsg::ChatsDeleted { person: whose, .. }
            | ServerMsg::Task { person: whose, .. }
            | ServerMsg::TaskDeleted { person: whose, .. }
            | ServerMsg::SkillSuggestionsChanged { person: whose, .. }
            | ServerMsg::ConnectionsChanged { person: whose, .. }
            | ServerMsg::ProfileChanged { person: whose, .. } => whose == person,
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
            // A plan of a person's own key goes to that person alone; the logins' plans go to everyone.
            ServerMsg::Plan { account, .. } => protocol::plan::plan_owner(account).is_none_or(|owner| owner == person),
            // The group is gone from the map by now; only its owner had it, and an unknown id harms nobody.
            ServerMsg::RoutineDeleted { .. } | ServerMsg::Hello { .. } => true,
            ServerMsg::Unknown => false,
        }
    }

    /// The owner, with one bot and one chat on a new database. The bot wears the app's own green figure, as a bot made
    /// in the apps is given one, rather than the drawn face kept only for bots from before the figures.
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
        sqlx::query("INSERT INTO bots (id, owner, name, engine, avatar, created_at) VALUES (?, ?, 'Claude', ?, 'object:mascot-forest', ?)")
            .bind(&bot)
            .bind(&person.id)
            .bind(engine)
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

    /// The chats a person may see: their own, and the group chats they are in.
    pub async fn chats(&self, person: &str) -> anyhow::Result<Vec<protocol::Chat>> {
        let rows = sqlx::query(&format!("SELECT {CHAT_COLUMNS} FROM chats WHERE owner = ? OR id IN (SELECT chat FROM group_chat_members WHERE person = ?) ORDER BY created_at, rowid"))
            .bind(person)
            .bind(person)
            .fetch_all(&self.read)
            .await?;
        let mut out = Vec::with_capacity(rows.len());
        let mut conn = self.read.acquire().await?;
        for r in &rows {
            let mut chat = chat_from(r, None);
            if r.get::<i64, _>(10) != 0 {
                chat.group = group_info(&mut conn, &chat.id).await?;
            }
            out.push(chat);
        }
        let inner = self.inner.lock().await;
        for chat in &mut out {
            chat.running_turn = inner.live.get(&chat.id).map(|l| l.turn.clone());
        }
        Ok(out)
    }

    /// What `person` may do with `bot`; none when it is neither theirs nor shared with them.
    pub fn use_of(&self, person: &str, bot: &str) -> Option<Use> {
        self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner).use_of(person, bot)
    }

    /// Replaces who a bot is shared with. Those who lose it learn so; their chats with it stay.
    pub async fn set_shares(&self, bot: &str, shares: &[(String, ShareLevel)]) -> anyhow::Result<protocol::Bot> {
        let mut inner = self.inner.lock().await;
        let now = now_ms();
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        sqlx::query("DELETE FROM bot_shares WHERE bot = ?").bind(bot).execute(&mut *tx).await?;
        for (person, level) in shares {
            sqlx::query("INSERT INTO bot_shares (bot, person, level, created_at) VALUES (?, ?, ?, ?)")
                .bind(bot)
                .bind(person)
                .bind(level.as_str())
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        let row = sqlx::query(&format!("SELECT b.owner, {BOT_COLUMNS} FROM bots b WHERE b.id = ?")).bind(bot).fetch_one(&mut *tx).await?;
        let owner: String = row.get(0);
        let updated = bot_from(&row, 1, self.every_computer());
        let shown = write_event(&mut tx, None, Some(&owner), |rev| ServerMsg::Bot { rev, bot: updated.clone() }).await?;
        let gone = write_event(&mut tx, None, Some(&owner), |rev| ServerMsg::BotUnshared { rev, id: bot.to_owned() }).await?;
        tx.commit().await?;
        self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner).shares.insert(bot.to_owned(), shares.to_vec());
        let _ = self.tx.send(Arc::new(shown));
        let _ = self.tx.send(Arc::new(gone));
        Ok(updated)
    }

    /// A bot with its owner.
    pub async fn bot(&self, id: &str) -> anyhow::Result<Option<(String, protocol::Bot)>> {
        let row = sqlx::query(&format!("SELECT b.owner, {BOT_COLUMNS} FROM bots b WHERE b.id = ?"))
            .bind(id)
            .fetch_optional(&self.read)
            .await?;
        Ok(row.map(|r| (r.get(0), bot_from(&r, 1, self.every_computer()))))
    }

    pub fn bot_owner(&self, id: &str) -> Option<String> {
        self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner).bots.get(id).cloned()
    }

    pub fn group_owner(&self, id: &str) -> Option<String> {
        self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner).groups.get(id).cloned()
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

    /// The chats of a person's bots that run on `engine`.
    pub async fn engine_chats(&self, owner: &str, engine: &str) -> anyhow::Result<Vec<String>> {
        Ok(sqlx::query_scalar("SELECT c.id FROM chats c JOIN bots b ON b.id = c.bot WHERE b.owner = ? AND b.engine = ?")
            .bind(owner)
            .bind(engine)
            .fetch_all(&self.read)
            .await?)
    }

    /// Every chat of a bot that runs on `engine`, whoever owns the bot.
    pub async fn chats_on_engine(&self, engine: &str) -> anyhow::Result<Vec<String>> {
        Ok(sqlx::query_scalar("SELECT c.id FROM chats c JOIN bots b ON b.id = c.bot WHERE b.engine = ?").bind(engine).fetch_all(&self.read).await?)
    }

    pub async fn chat(&self, id: &str) -> anyhow::Result<Option<ChatRow>> {
        let row = sqlx::query(&format!(
            "SELECT c.id, c.owner, c.session_id, c.session_started, c.handoff, c.group_chat,
                 (SELECT g.name FROM guest_chats g WHERE g.chat IN (c.id, c.thread_of) LIMIT 1), {BOT_COLUMNS}
             FROM chats c JOIN bots b ON b.id = c.bot WHERE c.id = ?"
        ))
        .bind(id)
        .fetch_optional(&self.read)
        .await?;
        Ok(row.map(|r| {
            let bot = bot_from(&r, 7, self.every_computer());
            ChatRow {
                id: r.get(0),
                owner: r.get(1),
                session_id: r.get(2),
                session_started: r.get::<i64, _>(3) != 0,
                handoff: r.get::<i64, _>(4) != 0,
                group: r.get::<i64, _>(5) != 0,
                guest: r.get(6),
                engine: bot.engine.clone().unwrap_or_default(),
                archived: bot.archived == Some(true),
                bot,
            }
        }))
    }

    /// The chats that are threads of `parents`, so a deleted chat takes its threads along.
    pub async fn thread_chats_of(&self, parents: &[String]) -> anyhow::Result<Vec<String>> {
        let list = serde_json::to_string(parents)?;
        Ok(sqlx::query_scalar("SELECT id FROM chats WHERE thread_of IN (SELECT value FROM json_each(?))").bind(list).fetch_all(&self.read).await?)
    }

    /// The chats of one bot.
    pub async fn bot_chats(&self, bot: &str) -> anyhow::Result<Vec<String>> {
        Ok(sqlx::query_scalar("SELECT id FROM chats WHERE bot = ?").bind(bot).fetch_all(&self.read).await?)
    }

    /// `person`'s main chat with `bot`: the first of their own, never one a routine runs in, a task is worked on in,
    /// or another bot, a meeting or a thread opened. One they put in the archive is taken only when all are there.
    /// None when they have no chat of their own with it.
    pub async fn main_chat(&self, person: &str, bot: &str) -> anyhow::Result<Option<String>> {
        Ok(sqlx::query_scalar(
            "SELECT c.id FROM chats c WHERE c.owner = ? AND c.bot = ? AND c.routine IS NULL AND c.task IS NULL AND c.meeting IS NULL AND c.thread_of IS NULL AND c.from_bot IS NULL AND c.group_chat = 0
               AND c.id NOT IN (SELECT chat FROM routines)
             ORDER BY c.archived_at IS NOT NULL, c.created_at, c.rowid
             LIMIT 1",
        )
        .bind(person)
        .bind(bot)
        .fetch_optional(&self.read)
        .await?)
    }

    /// The chats "delete the other chats" removes from `person`'s chats with `bot`: all but its main chat, the first
    /// of their own that the apps open for the bot, and never one a routine runs in or a task is worked on in. None when the person has no
    /// chat of their own with it to keep.
    pub async fn other_chats(&self, person: &str, bot: &str) -> anyhow::Result<Vec<String>> {
        let Some(kept) = self.main_chat(person, bot).await? else { return Ok(vec![]) };
        Ok(sqlx::query_scalar(
            "SELECT id FROM chats WHERE owner = ? AND bot = ? AND id != ? AND routine IS NULL AND task IS NULL AND meeting IS NULL AND thread_of IS NULL AND group_chat = 0
               AND id NOT IN (SELECT chat FROM routines)
               AND id NOT IN (SELECT chat FROM routine_runs WHERE chat IS NOT NULL AND status IN ('running', 'waiting'))
             ORDER BY created_at",
        )
        .bind(person)
        .bind(bot)
        .bind(&kept)
        .fetch_all(&self.read)
        .await?)
    }

    /// Deletes `person`'s chats `ids` with all they hold: messages, turns, cards, their search entries and saved
    /// changes, and the files sent in them that no other message has. Their runners are closed first. Returns
    /// the content hashes of the files deleted, whose bytes the caller removes once no file has them.
    pub async fn delete_chats(&self, person: &str, ids: &[String]) -> anyhow::Result<Vec<String>> {
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let list = serde_json::to_string(ids)?;
        // Only the person's own chats, whatever was asked.
        let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM chats WHERE owner = ? AND id IN (SELECT value FROM json_each(?))")
            .bind(person)
            .bind(&list)
            .fetch_all(&mut *tx)
            .await?;
        let list = serde_json::to_string(&ids)?;
        let in_list = "(SELECT value FROM json_each(?))";
        let files_of = |chats: &str| {
            format!(
                "SELECT DISTINCT json_extract(p.value, '$.id') FROM messages m, json_each(m.parts) p
                 WHERE m.chat {chats} {in_list} AND json_extract(p.value, '$.kind') = 'file'"
            )
        };
        let sent: Vec<String> = sqlx::query_scalar(&files_of("IN")).bind(&list).fetch_all(&mut *tx).await?;
        let elsewhere: Vec<String> = sqlx::query_scalar(&files_of("NOT IN")).bind(&list).fetch_all(&mut *tx).await?;
        let gone: Vec<String> = sent.into_iter().filter(|f| !elsewhere.contains(f)).collect();
        let hashes: Vec<String> = sqlx::query_scalar(&format!("DELETE FROM files WHERE owner = ? AND id IN {in_list} RETURNING sha256"))
            .bind(person)
            .bind(serde_json::to_string(&gone)?)
            .fetch_all(&mut *tx)
            .await?;
        // The members of a group chat that goes lose it too.
        let members: Vec<(String, String)> = sqlx::query_as(&format!("SELECT person, chat FROM group_chat_members WHERE chat IN {in_list}")).bind(&list).fetch_all(&mut *tx).await?;
        sqlx::query(&format!("DELETE FROM messages_fts WHERE message IN (SELECT id FROM messages WHERE chat IN {in_list})"))
            .bind(&list)
            .execute(&mut *tx)
            .await?;
        sqlx::query(&format!("DELETE FROM threads WHERE parent IN {in_list} OR chat IN {in_list}")).bind(&list).bind(&list).execute(&mut *tx).await?;
        for table in ["cards", "events", "chats"] {
            let column = if table == "chats" { "id" } else { "chat" };
            sqlx::query(&format!("DELETE FROM {table} WHERE {column} IN {in_list}")).bind(&list).execute(&mut *tx).await?;
        }
        let mut events = vec![write_event(&mut tx, None, Some(person), |rev| ServerMsg::ChatsDeleted { rev, person: person.into(), chats: ids.clone() }).await?];
        let mut told: Vec<&str> = members.iter().map(|(p, _)| p.as_str()).collect();
        told.sort_unstable();
        told.dedup();
        for whose in told {
            let gone: Vec<String> = members.iter().filter(|(p, _)| p == whose).map(|(_, c)| c.clone()).collect();
            events.push(write_event(&mut tx, None, Some(whose), |rev| ServerMsg::ChatsDeleted { rev, person: whose.into(), chats: gone }).await?);
        }
        tx.commit().await?;
        for id in &ids {
            inner.live.remove(id);
        }
        drop(inner);
        {
            let mut owners = self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            for id in &ids {
                owners.chats.remove(id);
                owners.members.remove(id);
            }
        }
        for event in events {
            let _ = self.tx.send(Arc::new(event));
        }
        Ok(hashes)
    }

    /// When `bot` was paused; none while it works.
    pub async fn paused_at(&self, bot: &str) -> anyhow::Result<Option<i64>> {
        Ok(sqlx::query_scalar("SELECT paused_at FROM bots WHERE id = ?").bind(bot).fetch_optional(&self.read).await?.flatten())
    }

    /// What people wrote in `chat` since `since` that nothing has answered yet, oldest first: who wrote it, and its
    /// parts. Words written after the last turn started are unanswered; a turn cut by a restart is closed when the
    /// server starts again, after words that waited behind it, so its message does not count as their answer. Only a
    /// bot's message answers: the server's own lines (a retry, an account resting, a mark) answer nothing.
    pub async fn unanswered_since(&self, chat: &str, since: i64) -> anyhow::Result<Vec<(String, Vec<Part>)>> {
        let rows = sqlx::query(
            "SELECT author_id, parts FROM messages WHERE chat = ? AND author_kind = 'person' AND created_at >= ?
               AND created_at > COALESCE((SELECT MAX(created_at) FROM messages WHERE chat = ? AND author_kind = 'bot' AND status != 'interrupted'), 0)
               AND created_at > COALESCE((SELECT MAX(started_at) FROM turns WHERE chat = ?), 0)
             ORDER BY created_at, rowid",
        )
        .bind(chat)
        .bind(since)
        .bind(chat)
        .bind(chat)
        .fetch_all(&self.read)
        .await?;
        Ok(rows.iter().map(|r| (r.get(0), serde_json::from_str(r.get::<&str, _>(1)).unwrap_or_default())).collect())
    }

    /// The words of the last message a person wrote in `chat`; empty when there is none.
    pub async fn last_person_text(&self, chat: &str) -> anyhow::Result<String> {
        let parts: Option<String> = sqlx::query_scalar(
            "SELECT parts FROM messages WHERE chat = ? AND author_kind = 'person' ORDER BY created_at DESC, rowid DESC LIMIT 1",
        )
        .bind(chat)
        .fetch_optional(&self.read)
        .await?;
        Ok(parts.map(|p| plain_text(&serde_json::from_str::<Vec<Part>>(&p).unwrap_or_default())).unwrap_or_default())
    }

    /// Whether a file still has these bytes.
    pub async fn file_bytes_used(&self, sha256: &str) -> anyhow::Result<bool> {
        // EXISTS stops at the first row; a count reads every file with these bytes.
        Ok(sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM files WHERE sha256 = ?)").bind(sha256).fetch_one(&self.read).await?)
    }

    /// Makes a bot and its first chat.
    pub async fn create_bot(&self, owner: &str, new: &protocol::CreateBot, engine: &str) -> anyhow::Result<protocol::Created> {
        let mut inner = self.inner.lock().await;
        let now = now_ms();
        let bot = protocol::Bot {
            id: new_id(),
            name: new.name.clone(),
            group: new.group.clone(),
            avatar: new.avatar.clone(),
            color: new.color.clone(),
            description: new.description.clone(),
            instructions: new.instructions.clone(),
            model: new.model.clone(),
            engine: Some(engine.into()),
            owner: Some(owner.into()),
            ..Default::default()
        };
        let chat = protocol::Chat { id: new_id(), title: bot.name.clone(), bot: bot.id.clone(), ..Default::default() };
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        sqlx::query(
            "INSERT INTO bots (id, owner, name, engine, group_id, avatar, color, description, instructions, model, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&bot.id)
        .bind(owner)
        .bind(&bot.name)
        .bind(engine)
        .bind(&bot.group)
        .bind(&bot.avatar)
        .bind(&bot.color)
        .bind(&bot.description)
        .bind(&bot.instructions)
        .bind(&bot.model)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        insert_chat(&mut tx, owner, &chat, now).await?;
        let e1 = write_event(&mut tx, None, Some(owner), |rev| ServerMsg::Bot { rev, bot: bot.clone() }).await?;
        let e2 = write_event(&mut tx, Some(&chat.id), Some(owner), |rev| ServerMsg::Chat { rev, chat: chat.clone() }).await?;
        tx.commit().await?;
        {
            let mut owners = self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            owners.bots.insert(bot.id.clone(), owner.into());
            owners.chats.insert(chat.id.clone(), owner.into());
        }
        let _ = self.tx.send(Arc::new(e1));
        let _ = self.tx.send(Arc::new(e2));
        Ok(protocol::Created { bot, chat })
    }

    /// Changes the fields given; an empty string clears an optional field.
    pub async fn update_bot(&self, id: &str, change: &protocol::UpdateBot) -> anyhow::Result<protocol::Bot> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let clear = |v: &Option<String>| v.as_ref().map(|s| if s.is_empty() { None } else { Some(s.clone()) });
        if let Some(name) = &change.name {
            sqlx::query("UPDATE bots SET name = ? WHERE id = ?").bind(name).bind(id).execute(&mut *tx).await?;
        }
        for (column, value) in [
            ("group_id", clear(&change.group)),
            ("avatar", clear(&change.avatar)),
            ("color", clear(&change.color)),
            ("description", clear(&change.description)),
            ("instructions", clear(&change.instructions)),
            ("model", clear(&change.model)),
            ("effort", clear(&change.effort)),
        ] {
            if let Some(value) = value {
                sqlx::query(&format!("UPDATE bots SET {column} = ? WHERE id = ?")).bind(value).bind(id).execute(&mut *tx).await?;
            }
        }
        // Another engine cannot resume the sessions of the one before: each chat gets a new session id, and its
        // next turn starts that session, told what was said so far, since the messages stay and the person goes on
        // from them.
        if let Some(engine) = &change.engine {
            let before: String = sqlx::query_scalar("SELECT engine FROM bots WHERE id = ?").bind(id).fetch_one(&mut *tx).await?;
            if &before != engine {
                sqlx::query("UPDATE bots SET engine = ? WHERE id = ?").bind(engine).bind(id).execute(&mut *tx).await?;
                let chats: Vec<String> = sqlx::query_scalar("SELECT id FROM chats WHERE bot = ?").bind(id).fetch_all(&mut *tx).await?;
                for chat in chats {
                    sqlx::query("UPDATE chats SET session_id = ?, session_started = 0, handoff = 1 WHERE id = ?")
                        .bind(uuid::Uuid::new_v4().to_string())
                        .bind(&chat)
                        .execute(&mut *tx)
                        .await?;
                }
                // The bot's seats in group chats have sessions of their own; a new one is told the chat again.
                let seats: Vec<String> = sqlx::query_scalar("SELECT chat FROM group_chat_bots WHERE bot = ?").bind(id).fetch_all(&mut *tx).await?;
                for chat in seats {
                    sqlx::query("UPDATE group_chat_bots SET session_id = ?, session_started = 0, read_upto = 0 WHERE chat = ? AND bot = ?")
                        .bind(uuid::Uuid::new_v4().to_string())
                        .bind(&chat)
                        .bind(id)
                        .execute(&mut *tx)
                        .await?;
                }
            }
        }
        if let Some(manager) = change.manager {
            sqlx::query("UPDATE bots SET manager = ? WHERE id = ?").bind(manager).bind(id).execute(&mut *tx).await?;
            // A manager reports to no one; a bot that stops being one has no team.
            let (column, value) = if manager { ("id", id) } else { ("reports_to", id) };
            sqlx::query(&format!("UPDATE bots SET reports_to = NULL WHERE {column} = ?")).bind(value).execute(&mut *tx).await?;
        }
        if let Some(manager) = &change.reports_to {
            sqlx::query("UPDATE bots SET reports_to = ? WHERE id = ?").bind(Some(manager.as_str()).filter(|m| !m.is_empty())).bind(id).execute(&mut *tx).await?;
        }
        if let Some(reviewer) = &change.reviewer {
            sqlx::query("UPDATE bots SET reviewer = ? WHERE id = ?").bind(Some(reviewer.as_str()).filter(|r| !r.is_empty())).bind(id).execute(&mut *tx).await?;
        }
        if let Some(account) = &change.account {
            sqlx::query("UPDATE bots SET account = ? WHERE id = ?").bind(Some(account.as_str()).filter(|a| !a.is_empty())).bind(id).execute(&mut *tx).await?;
        }
        if let Some(backups) = &change.backup_accounts {
            sqlx::query("UPDATE bots SET backup_accounts = ? WHERE id = ?").bind(serde_json::to_string(backups)?).bind(id).execute(&mut *tx).await?;
        }
        if let Some(browser) = change.browser {
            sqlx::query("UPDATE bots SET browser = ? WHERE id = ?").bind(browser).bind(id).execute(&mut *tx).await?;
        }
        if let Some(url) = &change.instructions_url {
            // Another document starts afresh: nothing of the last one's waits or is remembered.
            let kept = Some(url.trim()).filter(|u| !u.is_empty());
            sqlx::query(
                "UPDATE bots SET instructions_url = ?1, instructions_checked_at = NULL, instructions_error = NULL,
                     instructions_pending = NULL, instructions_doc_hash = NULL
                 WHERE id = ?2 AND instructions_url IS NOT ?1",
            )
            .bind(kept)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        }
        if let Some(voice) = &change.voice {
            let kept = Some(voice.trim()).filter(|v| !v.is_empty());
            sqlx::query("UPDATE bots SET voice = ? WHERE id = ?").bind(kept).bind(id).execute(&mut *tx).await?;
        }
        if let Some(computer) = change.computer {
            sqlx::query("UPDATE bots SET computer = ? WHERE id = ?").bind(computer).bind(id).execute(&mut *tx).await?;
        }
        if let Some(image) = &change.computer_image {
            sqlx::query("UPDATE bots SET computer_image = ? WHERE id = ?").bind(image.trim()).bind(id).execute(&mut *tx).await?;
        }
        if let Some(profile) = &change.browser_profile {
            let kept = Some(profile.trim()).filter(|p| !p.is_empty() && *p != protocol::SHARED_BROWSER_PROFILE);
            sqlx::query("UPDATE bots SET browser_profile = ? WHERE id = ?").bind(kept).bind(id).execute(&mut *tx).await?;
        }
        // The agents keep their sessions by the folder they ran in, so a session cannot go on in another one: the owner's
        // own chats with the bot, which run in its project folder, start a new session and are told the chat again.
        if let Some(list) = &change.locked_dirs {
            sqlx::query("UPDATE bots SET locked_dirs = ? WHERE id = ?").bind(serde_json::to_string(list)?).bind(id).execute(&mut *tx).await?;
        }
        if let Some(folder_only) = change.folder_only {
            sqlx::query("UPDATE bots SET folder_only = ? WHERE id = ?").bind(folder_only).bind(id).execute(&mut *tx).await?;
        }
        if let Some(dir) = clear(&change.project_dir) {
            let before: Option<String> = sqlx::query_scalar("SELECT project_dir FROM bots WHERE id = ?").bind(id).fetch_one(&mut *tx).await?;
            if before.filter(|d| !d.is_empty()) != dir {
                sqlx::query("UPDATE bots SET project_dir = ? WHERE id = ?").bind(&dir).bind(id).execute(&mut *tx).await?;
                let chats: Vec<String> = sqlx::query_scalar(
                    "SELECT c.id FROM chats c JOIN bots b ON b.id = c.bot WHERE c.bot = ? AND c.owner = b.owner AND c.group_chat = 0 AND c.session_started = 1",
                )
                .bind(id)
                .fetch_all(&mut *tx)
                .await?;
                for chat in chats {
                    sqlx::query("UPDATE chats SET session_id = ?, session_started = 0, handoff = 1 WHERE id = ?")
                        .bind(uuid::Uuid::new_v4().to_string())
                        .bind(&chat)
                        .execute(&mut *tx)
                        .await?;
                }
            }
        }
        if let Some(approval) = &change.approval {
            sqlx::query("UPDATE bots SET approval = ? WHERE id = ?").bind(approval).bind(id).execute(&mut *tx).await?;
        }
        for (kind, rules) in [("allow", &change.allow_rules), ("ask", &change.ask_rules), ("block", &change.block_rules)] {
            let Some(rules) = rules else { continue };
            sqlx::query("DELETE FROM approval_rules WHERE bot = ? AND kind = ?").bind(id).bind(kind).execute(&mut *tx).await?;
            for (position, rule) in rules.iter().enumerate() {
                sqlx::query("INSERT OR IGNORE INTO approval_rules (bot, kind, pattern, position) VALUES (?, ?, ?, ?)")
                    .bind(id)
                    .bind(kind)
                    .bind(rule)
                    .bind(position as i64)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        if let Some(paused) = change.paused {
            // Paused again, it keeps when it was first paused.
            sqlx::query("UPDATE bots SET paused_at = CASE WHEN ? THEN COALESCE(paused_at, ?) END WHERE id = ?")
                .bind(paused)
                .bind(now_ms())
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        if let Some(archived) = change.archived {
            sqlx::query("UPDATE bots SET archived_at = ? WHERE id = ?")
                .bind(archived.then(now_ms))
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        let row = sqlx::query(&format!("SELECT b.owner, {BOT_COLUMNS} FROM bots b WHERE b.id = ?")).bind(id).fetch_one(&mut *tx).await?;
        let owner: String = row.get(0);
        let bot = bot_from(&row, 1, self.every_computer());
        let mut events = vec![write_event(&mut tx, None, Some(&owner), |rev| ServerMsg::Bot { rev, bot: bot.clone() }).await?];
        // Into a space or out of one, the bot opens to people or closes to them: those who may no longer use it hear so.
        if change.group.is_some() {
            events.push(write_event(&mut tx, None, Some(&owner), |rev| ServerMsg::BotUnshared { rev, id: id.to_owned() }).await?);
        }
        tx.commit().await?;
        if change.group.is_some() {
            self.placed(id, bot.group.as_deref());
        }
        for e in events {
            let _ = self.tx.send(Arc::new(e));
        }
        Ok(bot)
    }

    pub async fn create_group(&self, owner: &str, name: &str, position: Option<i64>) -> anyhow::Result<protocol::Group> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let position = match position {
            Some(p) => p,
            None => sqlx::query_scalar("SELECT COALESCE(MAX(position), -1) + 1 FROM groups WHERE owner = ?")
                .bind(owner)
                .fetch_one(&mut *tx)
                .await?,
        };
        let group = protocol::Group { id: new_id(), name: name.into(), position, ..Default::default() };
        sqlx::query("INSERT INTO groups (id, owner, name, position, created_at) VALUES (?, ?, ?, ?, ?)")
            .bind(&group.id)
            .bind(owner)
            .bind(&group.name)
            .bind(group.position)
            .bind(now_ms())
            .execute(&mut *tx)
            .await?;
        let event = write_event(&mut tx, None, Some(owner), |rev| ServerMsg::Group { rev, group: group.clone() }).await?;
        tx.commit().await?;
        self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner).groups.insert(group.id.clone(), owner.into());
        let _ = self.tx.send(Arc::new(event));
        Ok(group)
    }

    pub async fn update_group(&self, id: &str, change: &protocol::EditGroup) -> anyhow::Result<protocol::Group> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        if let Some(name) = &change.name {
            sqlx::query("UPDATE groups SET name = ? WHERE id = ?").bind(name).bind(id).execute(&mut *tx).await?;
        }
        if let Some(position) = change.position {
            sqlx::query("UPDATE groups SET position = ? WHERE id = ?").bind(position).bind(id).execute(&mut *tx).await?;
        }
        let owner: String = sqlx::query_scalar("SELECT owner FROM groups WHERE id = ?").bind(id).fetch_one(&mut *tx).await?;
        let group = spaces::group_row(&mut tx, id).await?;
        let event = write_event(&mut tx, None, Some(&owner), |rev| ServerMsg::Group { rev, group: group.clone() }).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(group)
    }

    /// Where `person` keeps bots in their sidebar.
    pub async fn places(&self, person: &str) -> anyhow::Result<Vec<protocol::BotPlace>> {
        let rows = sqlx::query("SELECT bot, pinned, position FROM bot_places WHERE person = ? ORDER BY position")
            .bind(person)
            .fetch_all(&self.read)
            .await?;
        Ok(rows.iter().map(|r| protocol::BotPlace { bot: r.get(0), pinned: r.get::<i64, _>(1) != 0, position: r.get(2) }).collect())
    }

    /// Keeps `places` for `person`, in one change; bots not named keep theirs.
    pub async fn set_places(&self, person: &str, places: &[protocol::BotPlace]) -> anyhow::Result<Vec<protocol::BotPlace>> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        for place in places {
            sqlx::query(
                "INSERT INTO bot_places (person, bot, pinned, position) VALUES (?, ?, ?, ?)
                 ON CONFLICT (person, bot) DO UPDATE SET pinned = excluded.pinned, position = excluded.position",
            )
            .bind(person)
            .bind(&place.bot)
            .bind(place.pinned as i64)
            .bind(place.position)
            .execute(&mut *tx)
            .await?;
        }
        let event =
            write_event(&mut tx, None, Some(person), |rev| ServerMsg::Places { rev, person: person.into(), places: places.to_vec() }).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(places.to_vec())
    }

    /// Removes a group; its bots become ungrouped, each with a `bot` event.
    pub async fn delete_group(&self, id: &str) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let owner: String = sqlx::query_scalar("SELECT owner FROM groups WHERE id = ?").bind(id).fetch_one(&mut *tx).await?;
        let rows = sqlx::query(&format!("SELECT {BOT_COLUMNS} FROM bots b WHERE b.group_id = ?")).bind(id).fetch_all(&mut *tx).await?;
        sqlx::query("UPDATE bots SET group_id = NULL WHERE group_id = ?").bind(id).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM groups WHERE id = ?").bind(id).execute(&mut *tx).await?;
        let mut events = Vec::new();
        for r in &rows {
            let bot = protocol::Bot { group: None, ..bot_from(r, 0, self.every_computer()) };
            let owner = bot.owner.clone().unwrap_or_else(|| owner.clone());
            events.push(write_event(&mut tx, None, Some(&owner), |rev| ServerMsg::Bot { rev, bot: bot.clone() }).await?);
            // A space's bots go back to their owners' own lists, closed to the space's members.
            events.push(write_event(&mut tx, None, Some(&owner), |rev| ServerMsg::BotUnshared { rev, id: bot.id.clone() }).await?);
        }
        events.push(write_event(&mut tx, None, Some(&owner), |rev| ServerMsg::GroupDeleted { rev, id: id.into() }).await?);
        tx.commit().await?;
        self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner).groups.remove(id);
        self.space_gone(id);
        for e in events {
            let _ = self.tx.send(Arc::new(e));
        }
        Ok(())
    }

    /// Opens another chat with a bot; it gets a new agent session.
    pub async fn create_chat(&self, owner: &str, bot: &str, title: &str) -> anyhow::Result<protocol::Chat> {
        self.add_chat(owner, protocol::Chat { id: new_id(), title: title.into(), bot: bot.into(), ..Default::default() }).await
    }

    /// Saves a new chat and announces it.
    pub async fn add_chat(&self, owner: &str, chat: protocol::Chat) -> anyhow::Result<protocol::Chat> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        insert_chat(&mut tx, owner, &chat, now_ms()).await?;
        let event = write_event(&mut tx, Some(&chat.id), Some(owner), |rev| ServerMsg::Chat { rev, chat: chat.clone() }).await?;
        tx.commit().await?;
        self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner).chats.insert(chat.id.clone(), owner.into());
        let _ = self.tx.send(Arc::new(event));
        Ok(chat)
    }

    /// Makes a group chat for `owner` with `bots` (at least one) and `people`, which the caller has checked. Each bot
    /// gets a session of its own.
    pub async fn create_group_chat(&self, owner: &str, title: &str, bots: &[String], people: &[String]) -> anyhow::Result<protocol::Chat> {
        let Some(first_bot) = bots.first() else { anyhow::bail!("a group chat needs a bot") };
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let (id, now) = (new_id(), now_ms());
        sqlx::query("INSERT INTO chats (id, owner, bot, title, session_id, created_at, group_chat) VALUES (?, ?, ?, ?, ?, ?, 1)")
            .bind(&id)
            .bind(owner)
            .bind(first_bot)
            .bind(title)
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(now)
            .execute(&mut *tx)
            .await?;
        for bot in bots {
            sqlx::query("INSERT INTO group_chat_bots (chat, bot, session_id, added_at) VALUES (?, ?, ?, ?)")
                .bind(&id)
                .bind(bot)
                .bind(uuid::Uuid::new_v4().to_string())
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        for person in people {
            sqlx::query("INSERT INTO group_chat_members (chat, person, added_at) VALUES (?, ?, ?)").bind(&id).bind(person).bind(now).execute(&mut *tx).await?;
        }
        let (chat, event) = chat_changed(&mut tx, &id, None).await?;
        tx.commit().await?;
        {
            let mut owners = self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            owners.chats.insert(id.clone(), owner.into());
            owners.members.insert(id, people.to_vec());
        }
        let _ = self.tx.send(Arc::new(event));
        Ok(chat)
    }

    /// Sets who is in a group chat, which the caller has checked. A bot that stays keeps its session; one that is
    /// added starts with a new one. A person added gets the chat's messages, as the feed only brings them what is
    /// written after they come; a person removed is told the chat is gone.
    pub async fn set_group_members(&self, chat: &str, bots: &[String], people: &[String]) -> anyhow::Result<protocol::Chat> {
        let mut inner = self.inner.lock().await;
        let running_turn = inner_live_turn(&inner.live, chat);
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let now = now_ms();
        let had_bots: Vec<String> = sqlx::query_scalar("SELECT bot FROM group_chat_bots WHERE chat = ?").bind(chat).fetch_all(&mut *tx).await?;
        for bot in had_bots.iter().filter(|b| !bots.contains(b)) {
            sqlx::query("DELETE FROM group_chat_bots WHERE chat = ? AND bot = ?").bind(chat).bind(bot).execute(&mut *tx).await?;
        }
        for bot in bots.iter().filter(|b| !had_bots.contains(b)) {
            sqlx::query("INSERT INTO group_chat_bots (chat, bot, session_id, added_at) VALUES (?, ?, ?, ?)")
                .bind(chat)
                .bind(bot)
                .bind(uuid::Uuid::new_v4().to_string())
                .bind(now)
                .execute(&mut *tx)
                .await?;
        }
        let had: Vec<String> = sqlx::query_scalar("SELECT person FROM group_chat_members WHERE chat = ?").bind(chat).fetch_all(&mut *tx).await?;
        let removed: Vec<&String> = had.iter().filter(|p| !people.contains(p)).collect();
        let added: Vec<&String> = people.iter().filter(|p| !had.contains(p)).collect();
        for person in &removed {
            sqlx::query("DELETE FROM group_chat_members WHERE chat = ? AND person = ?").bind(chat).bind(person).execute(&mut *tx).await?;
        }
        for person in &added {
            sqlx::query("INSERT INTO group_chat_members (chat, person, added_at) VALUES (?, ?, ?)").bind(chat).bind(person).bind(now).execute(&mut *tx).await?;
        }
        let (made, event) = chat_changed(&mut tx, chat, running_turn).await?;
        let mut events = vec![event];
        if !added.is_empty() {
            let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM (SELECT id, created_at, rowid FROM messages WHERE chat = ? ORDER BY created_at DESC, rowid DESC LIMIT ?) ORDER BY created_at, rowid")
                .bind(chat)
                .bind(HISTORY_FOR_NEW_MEMBER)
                .fetch_all(&mut *tx)
                .await?;
            for id in ids {
                let message = load_message(&mut tx, &id).await?;
                events.push(write_event(&mut tx, Some(chat), None, |rev| ServerMsg::Message { rev, message }).await?);
            }
        }
        for person in &removed {
            let gone = vec![chat.to_owned()];
            events.push(write_event(&mut tx, None, Some(person), |rev| ServerMsg::ChatsDeleted { rev, person: (*person).clone(), chats: gone }).await?);
        }
        tx.commit().await?;
        self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner).members.insert(chat.to_owned(), people.to_vec());
        for event in events {
            let _ = self.tx.send(Arc::new(event));
        }
        Ok(made)
    }

    /// The bots of a group chat with each one's session, in the order they were added.
    pub async fn group_seats(&self, chat: &str) -> anyhow::Result<Vec<Seat>> {
        let rows = sqlx::query("SELECT bot, session_id, session_started, read_upto FROM group_chat_bots WHERE chat = ? ORDER BY added_at, rowid").bind(chat).fetch_all(&self.read).await?;
        let mut seats = vec![];
        for r in rows {
            let id: String = r.get(0);
            if let Some((_, bot)) = self.bot(&id).await? {
                seats.push(Seat { bot, session_id: r.get(1), session_started: r.get::<i64, _>(2) != 0, read_upto: r.get::<i64, _>(3) as u64 });
            }
        }
        Ok(seats)
    }

    /// The names of the people in a group chat, the owner first.
    pub async fn group_people(&self, chat: &str) -> anyhow::Result<Vec<String>> {
        let mut conn = self.read.acquire().await?;
        let info = group_info(&mut conn, chat).await?.ok_or_else(|| anyhow::anyhow!("not a group chat"))?;
        Ok(std::iter::once(info.owner).chain(info.people).map(|p| p.name).collect())
    }

    /// Notes that a bot's session in a group chat exists now, for the session `session` only.
    pub async fn mark_seat_started(&self, chat: &str, bot: &str, session: &str) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        sqlx::query("UPDATE group_chat_bots SET session_started = 1 WHERE chat = ? AND bot = ? AND session_id = ?").bind(chat).bind(bot).bind(session).execute(&mut inner.conn).await?;
        Ok(())
    }

    /// Notes how far a bot's session in a group chat has been told the chat.
    pub async fn set_seat_cursor(&self, chat: &str, bot: &str, upto: u64) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        sqlx::query("UPDATE group_chat_bots SET read_upto = ? WHERE chat = ? AND bot = ?").bind(upto as i64).bind(chat).bind(bot).execute(&mut inner.conn).await?;
        Ok(())
    }

    /// A group chat's messages after change-log number `after`, oldest first, up to `limit` of the newest: the number,
    /// the message, and its words.
    pub async fn group_messages_after(&self, chat: &str, after: u64, limit: i64) -> anyhow::Result<Vec<(u64, ChatMessage)>> {
        let rows: Vec<(i64, String)> = sqlx::query_as(
            "SELECT * FROM (SELECT m.rev, e.payload FROM messages m JOIN events e ON e.rev = m.rev WHERE m.chat = ? AND m.rev > ? ORDER BY m.rev DESC LIMIT ?) ORDER BY 1",
        )
        .bind(chat)
        .bind(after as i64)
        .bind(limit)
        .fetch_all(&self.read)
        .await?;
        let mut out = vec![];
        for (rev, payload) in rows {
            if let ServerMsg::Message { message, .. } = serde_json::from_str(&payload)? {
                out.push((rev as u64, message));
            }
        }
        Ok(out)
    }

    /// Saves a note from the server in a group chat, such as why bots stopped handing work to each other.
    pub async fn add_system_message(&self, chat: &str, text: &str) -> anyhow::Result<ChatMessage> {
        let mut inner = self.inner.lock().await;
        let mut message = ChatMessage {
            id: new_id(),
            chat: chat.into(),
            author: Author::System,
            parts: vec![Part::Text { text: text.into() }],
            created_at: now_ms(),
            turn: None,
            client_nonce: None,
            status: MessageStatus::Done,
            error: None,
            reaction: None,
            reply_to: None,
            event: None,
        };
        self.commit_message(&mut inner, &mut message).await?;
        Ok(message)
    }

    /// A member leaves a group chat: it is gone for them, as when the owner removes them.
    pub async fn leave_group_chat(&self, chat: &str, person: &str) -> anyhow::Result<()> {
        let people: Vec<String> = self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner).members.get(chat).cloned().unwrap_or_default().into_iter().filter(|p| p != person).collect();
        let bots: Vec<String> = sqlx::query_scalar("SELECT bot FROM group_chat_bots WHERE chat = ?").bind(chat).fetch_all(&self.read).await?;
        self.set_group_members(chat, &bots, &people).await?;
        Ok(())
    }

    /// Tells clients a chat again, after something it shows changed (its thread ended, or its place in the list);
    /// gives it as they now have it.
    pub async fn chat_touched(&self, id: &str) -> anyhow::Result<protocol::Chat> {
        let mut inner = self.inner.lock().await;
        let running_turn = inner.live.get(id).map(|l| l.turn.clone());
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let (chat, event) = chat_changed(&mut tx, id, running_turn).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(chat)
    }

    /// A saved message as clients last got it; `None` when there is no such message.
    pub async fn message(&self, id: &str) -> anyhow::Result<Option<ChatMessage>> {
        let mut inner = self.inner.lock().await;
        let found: Option<String> = sqlx::query_scalar("SELECT id FROM messages WHERE id = ?").bind(id).fetch_optional(&mut inner.conn).await?;
        match found {
            Some(id) => Ok(Some(load_message(&mut inner.conn, &id).await?)),
            None => Ok(None),
        }
    }

    /// Whether a turn of `chat` is running now.
    pub async fn running(&self, chat: &str) -> bool {
        self.inner.lock().await.live.contains_key(chat)
    }

    /// Whether a bot answered message `id` of `chat`: a bot's message was saved after it.
    pub async fn answered(&self, chat: &str, id: &str) -> anyhow::Result<bool> {
        // EXISTS stops at the first reply; a count read every bot message of the chat after it, in a long chat each time
        // a message is deleted or taken back.
        let answered: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM messages m, messages after
             WHERE m.id = ? AND after.chat = ? AND after.author_kind = 'bot'
               AND (after.created_at > m.created_at OR (after.created_at = m.created_at AND after.id > m.id)))",
        )
        .bind(id)
        .bind(chat)
        .fetch_one(&self.read)
        .await?;
        Ok(answered)
    }

    /// Puts `emoji` on message `id`, or takes the one there off: the person's on a bot's message, the bot's on the
    /// person's. Clients get the message again.
    pub async fn set_reaction(&self, id: &str, emoji: Option<&str>) -> anyhow::Result<ChatMessage> {
        let mut inner = self.inner.lock().await;
        let mut message = load_message(&mut inner.conn, id).await?;
        message.reaction = emoji.map(str::to_owned);
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let event = write_event(&mut tx, Some(&message.chat), None, |rev| ServerMsg::Message { rev, message: message.clone() }).await?;
        let ServerMsg::Message { rev, .. } = event else { unreachable!() };
        // The message's earlier entries in the change log go: a client catching up gets it once, as it is now.
        sqlx::query(
            "DELETE FROM events WHERE chat = ? AND rev <> ? AND json_extract(payload, '$.type') = 'message'
               AND json_extract(payload, '$.message.id') = ?",
        )
        .bind(&message.chat)
        .bind(rev as i64)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE messages SET rev = ? WHERE id = ?").bind(rev as i64).bind(id).execute(&mut *tx).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(message)
    }

    /// Deletes messages of `chat`, with their search rows and their entries in the change log, so a client catching
    /// up from the start never gets them. A pin on one of them goes too. What the bot already read stays in its
    /// session.
    pub async fn delete_messages(&self, chat: &str, ids: &[String]) -> anyhow::Result<Vec<String>> {
        let mut inner = self.inner.lock().await;
        let running_turn = inner.live.get(chat).map(|l| l.turn.clone());
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let (events, hashes) = delete_messages_in(&mut tx, chat, ids, running_turn).await?;
        tx.commit().await?;
        for event in events {
            let _ = self.tx.send(Arc::new(event));
        }
        Ok(hashes)
    }

    /// Message `id` and every message of its chat after it, oldest first.
    pub async fn messages_from(&self, chat: &str, id: &str) -> anyhow::Result<Vec<String>> {
        Ok(sqlx::query_scalar(
            "SELECT later.id FROM messages m, messages later
             WHERE m.id = ? AND later.chat = ?
               AND (later.created_at > m.created_at OR (later.created_at = m.created_at AND later.id >= m.id))
             ORDER BY later.created_at, later.id",
        )
        .bind(id)
        .bind(chat)
        .fetch_all(&self.read)
        .await?)
    }

    /// Starts the chat's agent session again with nothing of what was said before it, not even told: its next turn
    /// stands on its own. The messages stay in the chat.
    pub async fn fresh_session(&self, chat: &str) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        sqlx::query("UPDATE chats SET session_id = ?, session_started = 0, handoff = 0 WHERE id = ?")
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(chat)
            .execute(&mut inner.conn)
            .await?;
        Ok(())
    }

    /// Gives the chat's agent a new session, to be told the recent conversation by the turn that starts it; the id
    /// of the new session.
    pub async fn renew_session(&self, chat: &str) -> anyhow::Result<String> {
        let mut inner = self.inner.lock().await;
        let id = uuid::Uuid::new_v4().to_string();
        sqlx::query("UPDATE chats SET session_id = ?, session_started = 0, handoff = 1 WHERE id = ?").bind(&id).bind(chat).execute(&mut inner.conn).await?;
        Ok(id)
    }

    /// Takes back the person's message `id` and everything after it, and starts the chat's agent session again,
    /// since the session would otherwise still remember what was taken back. Its next turn is told what is left.
    pub async fn rewind(&self, chat: &str, id: &str) -> anyhow::Result<Vec<String>> {
        let ids = self.messages_from(chat, id).await?;
        let mut inner = self.inner.lock().await;
        let running_turn = inner.live.get(chat).map(|l| l.turn.clone());
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let (events, hashes) = delete_messages_in(&mut tx, chat, &ids, running_turn).await?;
        sqlx::query("UPDATE chats SET session_id = ?, session_started = 0, handoff = 1 WHERE id = ?")
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(chat)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        for event in events {
            let _ = self.tx.send(Arc::new(event));
        }
        Ok(hashes)
    }

    /// The chat's next turn told its new session what was said; later turns need not.
    pub async fn handed_off(&self, chat: &str) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        sqlx::query("UPDATE chats SET handoff = 0 WHERE id = ?").bind(chat).execute(&mut inner.conn).await?;
        Ok(())
    }

    /// The person's and the bots' words in `chat`, oldest first, the last `limit` of them: who wrote, and what. A
    /// chat started over gives only what came after its note; the server's own notes are no one's words.
    pub async fn handoff_lines(&self, chat: &str, limit: i64) -> anyhow::Result<Vec<(Who, String)>> {
        let rows: Vec<(String, i64, Option<String>, String, String)> = sqlx::query_as(
            "SELECT m.author_kind, COALESCE(m.author_id = c.bot, 0), b.name, m.text, m.parts FROM (
                SELECT author_kind, author_id, text, parts, created_at, id FROM messages WHERE chat = ? AND author_kind <> 'system'
                  AND (text <> '' OR (author_kind = 'bot' AND author_id = (SELECT bot FROM chats WHERE id = ?) AND parts LIKE '%\"kind\":\"tool\"%'))
                  AND rowid > COALESCE((SELECT m.rowid FROM chats c JOIN messages m ON m.id = c.fresh_from WHERE c.id = ?), 0)
                ORDER BY created_at DESC, id DESC LIMIT ?
             ) m JOIN chats c ON c.id = ?
             LEFT JOIN bots b ON m.author_kind = 'bot' AND b.id = m.author_id
             ORDER BY m.created_at, m.id",
        )
        .bind(chat)
        .bind(chat)
        .bind(chat)
        .bind(limit)
        .bind(chat)
        .fetch_all(&self.read)
        .await?;
        Ok(rows
            .into_iter()
            .map(|(kind, own, name, text, parts)| {
                let who = match kind.as_str() {
                    "bot" if own != 0 => Who::Me,
                    "bot" => Who::Bot(name.unwrap_or_default()),
                    _ => Who::Person,
                };
                // What the chat's own bot did is part of what it said: a new session would otherwise not know a file was
                // changed. Said first, so a long answer cut short keeps it.
                let steps = if who == Who::Me { crate::handoff_steps::told(&serde_json::from_str::<Vec<Part>>(&parts).unwrap_or_default()) } else { None };
                let text = match steps {
                    Some(steps) if text.trim().is_empty() => steps,
                    Some(steps) => format!("{steps}\n{text}"),
                    None => text,
                };
                (who, text)
            })
            .collect())
    }

    /// A new chat with `bot` for `owner` holding copies of `chat`'s messages up to and including `id`, with a session
    /// of its own that its first turn tells what was said. Files in the bot's folder are the bot's, shared by both.
    pub async fn fork(&self, owner: &str, chat: &str, id: &str, title: &str) -> anyhow::Result<protocol::Chat> {
        let mut inner = self.inner.lock().await;
        let bot: String = sqlx::query_scalar("SELECT bot FROM chats WHERE id = ?").bind(chat).fetch_one(&mut inner.conn).await?;
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT earlier.id FROM messages m, messages earlier
             WHERE m.id = ? AND earlier.chat = ?
               AND (earlier.created_at < m.created_at OR (earlier.created_at = m.created_at AND earlier.id <= m.id))
             ORDER BY earlier.created_at, earlier.id",
        )
        .bind(id)
        .bind(chat)
        .fetch_all(&mut inner.conn)
        .await?;
        let mut copies = Vec::new();
        for old in &ids {
            let mut m = load_message(&mut inner.conn, old).await?;
            m.id = new_id();
            m.client_nonce = None;
            m.reply_to = None;
            copies.push(m);
        }
        let made = protocol::Chat { id: new_id(), title: title.into(), bot, ..Default::default() };
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        insert_chat(&mut tx, owner, &made, now_ms()).await?;
        sqlx::query("UPDATE chats SET handoff = 1 WHERE id = ?").bind(&made.id).execute(&mut *tx).await?;
        let mut events = vec![write_event(&mut tx, Some(&made.id), Some(owner), |rev| ServerMsg::Chat { rev, chat: made.clone() }).await?];
        for mut m in copies {
            m.chat = made.id.clone();
            events.push(write_message(&mut tx, &m).await?.1);
        }
        tx.commit().await?;
        self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner).chats.insert(made.id.clone(), owner.into());
        for event in events {
            let _ = self.tx.send(Arc::new(event));
        }
        Ok(made)
    }

    /// Pins message `message` of `chat` over it, or unpins when none is given; a chat holds one pin.
    pub async fn set_pin(&self, chat: &str, message: Option<&str>) -> anyhow::Result<protocol::Chat> {
        let mut inner = self.inner.lock().await;
        let running_turn = inner.live.get(chat).map(|l| l.turn.clone());
        let pinned = match message {
            Some(id) => {
                let text: String = sqlx::query_scalar("SELECT text FROM messages WHERE id = ? AND chat = ?").bind(id).bind(chat).fetch_one(&mut inner.conn).await?;
                Some(serde_json::to_string(&protocol::Quoted { id: id.into(), text: excerpt(&text, 160) })?)
            }
            None => None,
        };
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        sqlx::query("UPDATE chats SET pinned = ? WHERE id = ?").bind(pinned).bind(chat).execute(&mut *tx).await?;
        let (made, event) = chat_changed(&mut tx, chat, running_turn).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(made)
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
                .map(|(chat, live)| ServerMsg::TurnSnapshot {
                    chat: chat.clone(),
                    turn: live.turn.clone(),
                    bot: live.bot.id.clone(),
                    parts: live.parts.clone(),
                })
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

    /// Saves a person's message. With a nonce seen before in this chat it returns the saved one and
    /// `created: false`, so a retried send never starts a second turn.
    pub async fn add_person_message(&self, chat: &str, person: &Person, nonce: &str, text: &str) -> anyhow::Result<protocol::Sent> {
        self.add_person_message_with(chat, person, nonce, text, &[], None).await
    }

    /// A person's message with the files sent with it, after its text.
    pub async fn add_person_message_with(
        &self,
        chat: &str,
        person: &Person,
        nonce: &str,
        text: &str,
        files: &[protocol::FileInfo],
        reply_to: Option<protocol::Quoted>,
    ) -> anyhow::Result<protocol::Sent> {
        let mut inner = self.inner.lock().await;
        let existing = sqlx::query("SELECT id, rev FROM messages WHERE chat = ? AND client_nonce = ?")
            .bind(chat)
            .bind(nonce)
            .fetch_optional(&mut inner.conn)
            .await?;
        if let Some(row) = existing {
            let id: String = row.get(0);
            let rev: i64 = row.get(1);
            let message = load_message(&mut inner.conn, &id).await?;
            return Ok(protocol::Sent { message, rev: rev as u64, created: false });
        }
        let mut message = ChatMessage {
            id: new_id(),
            chat: chat.into(),
            author: Author::Person { id: person.id.clone(), name: person.name.clone() },
            parts: (!text.is_empty())
                .then(|| Part::Text { text: text.into() })
                .into_iter()
                .chain(files.iter().map(|f| Part::File { id: f.id.clone(), name: f.name.clone(), mime: f.mime.clone(), size: f.size }))
                .collect(),
            created_at: now_ms(),
            turn: None,
            client_nonce: Some(nonce.into()),
            status: MessageStatus::Done,
            error: None,
            reaction: None,
            reply_to,
            event: None,
        };
        let rev = self.commit_message(&mut inner, &mut message).await?;
        // Writing in a chat put away or out of the list brings it back to the list.
        let back = sqlx::query("UPDATE chats SET archived_at = NULL, snoozed_until = NULL WHERE id = ? AND owner = ? AND (archived_at IS NOT NULL OR snoozed_until IS NOT NULL)")
            .bind(chat)
            .bind(&person.id)
            .execute(&mut inner.conn)
            .await?;
        if back.rows_affected() > 0 {
            let running_turn = inner.live.get(chat).map(|l| l.turn.clone());
            let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
            let (_, event) = chat_changed(&mut tx, chat, running_turn).await?;
            tx.commit().await?;
            let _ = self.tx.send(Arc::new(event));
        }
        Ok(protocol::Sent { message, rev, created: true })
    }

    /// Saves a message another bot wrote into `chat` (a question, or an answer coming back).
    pub async fn add_bot_message(&self, chat: &str, author: &protocol::Bot, text: &str) -> anyhow::Result<ChatMessage> {
        let mut inner = self.inner.lock().await;
        let mut message = ChatMessage {
            id: new_id(),
            chat: chat.into(),
            author: Author::Bot { id: author.id.clone(), name: author.name.clone() },
            parts: vec![Part::Text { text: text.into() }],
            created_at: now_ms(),
            turn: None,
            client_nonce: None,
            status: MessageStatus::Done,
            error: None,
            reaction: None,
            reply_to: None,
            event: None,
        };
        self.commit_message(&mut inner, &mut message).await?;
        Ok(message)
    }

    /// A message of the bot's with one file in it, such as a picture it took.
    pub async fn add_bot_file(&self, chat: &str, author: &protocol::Bot, file: &protocol::FileInfo) -> anyhow::Result<ChatMessage> {
        let mut inner = self.inner.lock().await;
        let mut message = ChatMessage {
            id: new_id(),
            chat: chat.into(),
            author: Author::Bot { id: author.id.clone(), name: author.name.clone() },
            parts: vec![Part::File { id: file.id.clone(), name: file.name.clone(), mime: file.mime.clone(), size: file.size }],
            created_at: now_ms(),
            turn: None,
            client_nonce: None,
            status: MessageStatus::Done,
            error: None,
            reaction: None,
            reply_to: None,
            event: None,
        };
        self.commit_message(&mut inner, &mut message).await?;
        Ok(message)
    }

    /// The chat in which `from` writes to `bot` for `owner`, made on first use.
    pub async fn exchange_chat(&self, owner: &str, bot: &protocol::Bot, from: &protocol::Bot) -> anyhow::Result<ChatRow> {
        let found: Option<String> = sqlx::query_scalar("SELECT id FROM chats WHERE owner = ? AND bot = ? AND from_bot = ?")
            .bind(owner)
            .bind(&bot.id)
            .bind(&from.id)
            .fetch_optional(&self.read)
            .await?;
        let id = match found {
            Some(id) => id,
            None => {
                let mut inner = self.inner.lock().await;
                // Two bots of the person may have made it at once; the writer sees the other's row.
                let made: Option<String> = sqlx::query_scalar("SELECT id FROM chats WHERE owner = ? AND bot = ? AND from_bot = ?")
                    .bind(owner)
                    .bind(&bot.id)
                    .bind(&from.id)
                    .fetch_optional(&mut inner.conn)
                    .await?;
                if let Some(id) = made {
                    drop(inner);
                    return self.chat(&id).await?.ok_or_else(|| anyhow::anyhow!("the chat {id} is gone"));
                }
                let chat = protocol::Chat {
                    id: new_id(),
                    title: format!("From {}", from.name),
                    bot: bot.id.clone(),
                    from_bot: Some(from.id.clone()),
                    ..Default::default()
                };
                let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
                insert_chat(&mut tx, owner, &chat, now_ms()).await?;
                let event = write_event(&mut tx, Some(&chat.id), Some(owner), |rev| ServerMsg::Chat { rev, chat: chat.clone() }).await?;
                tx.commit().await?;
                self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner).chats.insert(chat.id.clone(), owner.into());
                let _ = self.tx.send(Arc::new(event));
                chat.id
            }
        };
        self.chat(&id).await?.ok_or_else(|| anyhow::anyhow!("the chat {id} is gone"))
    }

    /// The latest messages of a person's chats with a bot, oldest first: chat title, author name, text, time.
    pub async fn recent_messages(&self, owner: &str, bot: &str, limit: i64) -> anyhow::Result<Vec<(String, String, String, i64)>> {
        let rows: Vec<(String, Option<String>, String, i64)> = sqlx::query_as(
            "SELECT c.title, COALESCE(p.name, b.name), m.text, m.created_at FROM messages m JOIN chats c ON c.id = m.chat
             LEFT JOIN people p ON m.author_kind = 'person' AND p.id = m.author_id
             LEFT JOIN bots b ON m.author_kind = 'bot' AND b.id = m.author_id
             WHERE c.owner = ? AND c.bot = ? ORDER BY m.created_at DESC, m.id DESC LIMIT ?",
        )
        .bind(owner)
        .bind(bot)
        .bind(limit)
        .fetch_all(&self.read)
        .await?;
        Ok(rows.into_iter().rev().map(|(title, who, text, at)| (title, who.unwrap_or_else(|| "?".into()), text, at)).collect())
    }

    /// Opens a turn: saved as running, so a restart finds and closes it.
    pub async fn start_turn(&self, chat: &ChatRow) -> anyhow::Result<String> {
        let mut inner = self.inner.lock().await;
        let turn = new_id();
        sqlx::query("INSERT INTO turns (id, chat, bot, status, started_at) VALUES (?, ?, ?, 'running', ?)")
            .bind(&turn)
            .bind(&chat.id)
            .bind(&chat.bot.id)
            .bind(now_ms())
            .execute(&mut inner.conn)
            .await?;
        inner.live.insert(
            chat.id.clone(),
            Live { turn: turn.clone(), bot: chat.bot.clone(), parts: vec![], saved_at: Instant::now() },
        );
        let _ = self.tx.send(Arc::new(ServerMsg::TurnStarted { chat: chat.id.clone(), turn: turn.clone(), bot: chat.bot.id.clone() }));
        Ok(turn)
    }

    /// Notes that the agent created its session, so a later process resumes it instead of creating it again.
    /// Saved only once the agent says so: a turn that failed before that must not leave a session to resume
    /// that never existed.
    /// Only for the session the agent ran: a chat whose bot moved to another engine meanwhile has a new one.
    pub async fn mark_session_started(&self, chat: &str, session: &str) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        sqlx::query("UPDATE chats SET session_started = 1 WHERE id = ? AND session_id = ?")
            .bind(chat)
            .bind(session)
            .execute(&mut inner.conn)
            .await?;
        Ok(())
    }

    /// The id of the chat's running turn, if one runs.
    pub async fn running_turn(&self, chat: &str) -> Option<String> {
        self.inner.lock().await.live.get(chat).map(|l| l.turn.clone())
    }

    pub async fn text(&self, chat: &str, text: &str) -> anyhow::Result<()> {
        self.add_text(chat, text, true).await
    }

    /// Adds to the running turn's answer without sending it to the apps: words that the turn's end takes out again.
    pub async fn unshown_text(&self, chat: &str, text: &str) -> anyhow::Result<()> {
        self.add_text(chat, text, false).await
    }

    async fn add_text(&self, chat: &str, text: &str, shown: bool) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        let Inner { conn, live, .. } = &mut *inner;
        let Some(l) = live.get_mut(chat) else { return Ok(()) };
        close_thought(&mut l.parts, now_ms());
        match l.parts.last_mut() {
            Some(Part::Text { text: t }) => t.push_str(text),
            _ => l.parts.push(Part::Text { text: text.into() }),
        }
        if shown {
            let _ = self.tx.send(Arc::new(ServerMsg::Delta { chat: chat.into(), turn: l.turn.clone(), text: text.into() }));
        }
        if l.saved_at.elapsed() >= SAVE_EVERY {
            save_parts(conn, l).await?;
        }
        Ok(())
    }

    /// Saves what the chat's running turn has written so far, which text saves only now and then: the server is
    /// stopping, and the next start shows the cut turn with what was saved.
    pub async fn save_live(&self, chat: &str) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        let Inner { conn, live, .. } = &mut *inner;
        let Some(l) = live.get_mut(chat) else { return Ok(()) };
        save_parts(conn, l).await
    }

    /// Adds to the thought the bot is writing, or starts one after an answer or a tool call. Saved as often as
    /// text, since a model can think at length.
    pub async fn thought(&self, chat: &str, text: &str) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        let Inner { conn, live, .. } = &mut *inner;
        let Some(l) = live.get_mut(chat) else { return Ok(()) };
        let at = now_ms();
        match l.parts.last_mut() {
            Some(Part::Thought { text: t, ended_at: None, .. }) => t.push_str(text),
            _ => l.parts.push(Part::Thought { text: text.into(), started_at: at, ended_at: None }),
        }
        let _ = self.tx.send(Arc::new(ServerMsg::Thought { chat: chat.into(), turn: l.turn.clone(), text: text.into(), at }));
        if l.saved_at.elapsed() >= SAVE_EVERY {
            save_parts(conn, l).await?;
        }
        Ok(())
    }

    pub async fn tool(&self, chat: &str, id: &str, name: Option<&str>, status: ToolStatus) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        let Inner { conn, live, .. } = &mut *inner;
        let Some(l) = live.get_mut(chat) else { return Ok(()) };
        close_thought(&mut l.parts, now_ms());
        let existing = l.parts.iter_mut().find_map(|p| match p {
            Part::Tool { id: i, name, status: s, title, error } if i == id => Some((name.clone(), s, title.clone(), error.clone())),
            _ => None,
        });
        let (name, title, error) = match existing {
            Some((n, s, title, error)) => {
                *s = status;
                (n, title, error)
            }
            None => {
                let n = name.unwrap_or("tool").to_owned();
                l.parts.push(Part::Tool { id: id.into(), name: n.clone(), status, title: None, error: None });
                (n, None, None)
            }
        };
        let msg = ServerMsg::Tool { chat: chat.into(), turn: l.turn.clone(), id: id.into(), name, status, title, error };
        let _ = self.tx.send(Arc::new(msg));
        save_parts(conn, l).await
    }

    /// Keeps why the tool call `id` of the running turn failed; the step's end, which comes next, tells the clients.
    pub async fn tool_error(&self, chat: &str, id: &str, why: &str) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        let Some(l) = inner.live.get_mut(chat) else { return Ok(()) };
        if let Some(Part::Tool { error, .. }) = l.parts.iter_mut().find(|p| matches!(p, Part::Tool { id: i, .. } if i == id)) {
            *error = Some(why.to_owned());
        }
        Ok(())
    }

    /// Keeps what the bot said it does with the tool call `id` of the running turn, and tells the clients.
    pub async fn tool_title(&self, chat: &str, id: &str, title: &str) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        let Inner { conn, live, .. } = &mut *inner;
        let Some(l) = live.get_mut(chat) else { return Ok(()) };
        let Some((name, status, error)) = l.parts.iter_mut().find_map(|p| match p {
            Part::Tool { id: i, name, status, title: t, error } if i == id => {
                *t = Some(title.to_owned());
                Some((name.clone(), *status, error.clone()))
            }
            _ => None,
        }) else {
            return Ok(());
        };
        let title = Some(title.to_owned());
        let msg = ServerMsg::Tool { chat: chat.into(), turn: l.turn.clone(), id: id.into(), name, status, title, error };
        let _ = self.tx.send(Arc::new(msg));
        save_parts(conn, l).await
    }

    /// Closes the running turn with the bot's message.
    /// Closes the chat's running turn and returns its saved message; `None` when no turn ran.
    /// What the chat's running turn wrote so far, its words only.
    pub async fn live_text(&self, chat: &str) -> String {
        let inner = self.inner.lock().await;
        inner.live.get(chat).map_or_else(String::new, |l| {
            l.parts.iter().filter_map(|p| if let Part::Text { text } = p { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("\n")
        })
    }

    /// Whether the chat's running turn has shown nothing the person reads as an answer: no words, step, file, card or
    /// reply buttons, only thoughts if anything.
    pub async fn live_said_nothing(&self, chat: &str) -> bool {
        let inner = self.inner.lock().await;
        inner.live.get(chat).is_some_and(|l| {
            l.parts.iter().all(|p| match p {
                Part::Text { text } => text.trim().is_empty(),
                Part::Thought { .. } => true,
                _ => false,
            })
        })
    }

    pub async fn end_turn(&self, chat: &str, end: &End) -> anyhow::Result<Option<ChatMessage>> {
        let mut inner = self.inner.lock().await;
        let Some(live) = inner.live.remove(chat) else { return Ok(None) };
        let (status, error) = match end {
            End::Done => (MessageStatus::Done, None),
            End::Stopped => (MessageStatus::Stopped, None),
            End::Failed(e) => (MessageStatus::Failed, Some(e.clone())),
        };
        // A bot's private line never stays in what it wrote, whoever reads the chat (`canary`).
        let parts = live
            .parts
            .into_iter()
            .map(|p| match p {
                Part::Text { text } if crate::canary::has_any(&text) => Part::Text { text: crate::canary::scrub(&text) },
                Part::Thought { text, started_at, ended_at } if crate::canary::has_any(&text) => Part::Thought { text: crate::canary::scrub(&text), started_at, ended_at },
                Part::Tool { id, name, status, title: Some(t), error } if crate::canary::has_any(&t) => Part::Tool { id, name, status, title: Some(crate::canary::scrub(&t)), error },
                other => other,
            })
            .collect();
        let message = bot_message(chat, &live.turn, &live.bot, parts, status, error);
        self.save_unsaved(&mut inner).await;
        if let Err(e) = self.close_turn(&mut inner, &live.turn, &message).await {
            inner.unsaved.push((live.turn, message, 1));
            return Err(e.context("the end of the turn is kept to be saved again"));
        }
        // Nobody waits for an answer once the turn is over. The turn is saved by now, so a failure here is only
        // logged: a card left pending is closed at the next start.
        self.cards.expire_chat(chat);
        match expire_cards(&mut inner.conn, Some(chat)).await {
            Ok(events) => {
                for event in events {
                    let _ = self.tx.send(Arc::new(event));
                }
            }
            Err(e) => tracing::error!(chat, "cannot close the turn's cards: {e:#}"),
        }
        Ok(Some(message))
    }

    /// Saves the ends of turns that could not be saved when they ended. Whether none is left unsaved.
    pub async fn save_unsaved_ends(&self) -> bool {
        let mut inner = self.inner.lock().await;
        self.save_unsaved(&mut inner).await;
        inner.unsaved.is_empty()
    }

    /// Each end is tried on its own, so one that can never be saved holds back no other; it is given up after
    /// [`UNSAVED_TRIES`], and the next start closes its turn as interrupted.
    async fn save_unsaved(&self, inner: &mut Inner) {
        let mut left = vec![];
        for (turn, message, tries) in std::mem::take(&mut inner.unsaved) {
            match self.close_turn(inner, &turn, &message).await {
                Ok(()) => tracing::info!(turn, "saved the end of a turn that could not be saved before"),
                Err(e) if tries + 1 >= UNSAVED_TRIES => tracing::error!(turn, "giving up saving the end of a turn: {e:#}"),
                Err(e) => {
                    tracing::warn!(turn, "the end of a turn still cannot be saved: {e:#}");
                    left.push((turn, message, tries + 1));
                }
            }
        }
        inner.unsaved = left;
    }

    /// Turns a previous run left running end as interrupted, each with the bot message written so far.
    pub async fn interrupt_leftover_turns(&self) -> anyhow::Result<usize> {
        let mut inner = self.inner.lock().await;
        let rows = sqlx::query(
            "SELECT t.id, t.chat, t.parts, b.id, b.name FROM turns t JOIN bots b ON b.id = t.bot WHERE t.status = 'running'",
        )
        .fetch_all(&mut inner.conn)
        .await?;
        for row in &rows {
            let turn: String = row.get(0);
            let chat: String = row.get(1);
            let parts: Vec<Part> = serde_json::from_str(row.get::<&str, _>(2)).unwrap_or_default();
            let bot = protocol::Bot { id: row.get(3), name: row.get(4), ..Default::default() };
            let message = bot_message(&chat, &turn, &bot, parts, MessageStatus::Interrupted, None);
            self.close_turn(&mut inner, &turn, &message).await?;
        }
        for event in expire_cards(&mut inner.conn, None).await? {
            let _ = self.tx.send(Arc::new(event));
        }
        Ok(rows.len())
    }

    /// Shows a card in the chat's running turn, where the turn's parts have reached. A card that waits for an
    /// answer is refused while another waits in the chat.
    pub async fn add_card(&self, chat: &str, spec: protocol::CardSpec) -> anyhow::Result<protocol::Card> {
        self.add_card_in(chat, spec, false).await
    }

    /// Shows an approval card. Several may wait at once (an agent may ask about steps side by side), and each is the
    /// agent's own request, so one waiting card does not refuse the next.
    pub async fn add_approval_card(&self, chat: &str, spec: protocol::CardSpec) -> anyhow::Result<protocol::Card> {
        self.add_card_in(chat, spec, true).await
    }

    /// Has the cards of `chat`'s running turn show in `place`, or with `None` in `chat` itself again.
    pub fn set_card_place(&self, chat: &str, place: Option<String>) {
        let mut places = self.card_places.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match place.filter(|p| p != chat) {
            Some(place) => places.insert(chat.to_owned(), place),
            None => places.remove(chat),
        };
    }

    /// Where the cards of `chat`'s running turn show, when somewhere else.
    pub fn card_place(&self, chat: &str) -> Option<String> {
        self.card_places.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(chat).cloned()
    }

    async fn add_card_in(&self, chat: &str, spec: protocol::CardSpec, parallel: bool) -> anyhow::Result<protocol::Card> {
        use protocol::CardState;
        // Only a card that waits for the person goes where they read; one that only shows stays with its turn.
        let shown_in = if spec.shows_only() { None } else { self.card_place(chat) };
        let mut inner = self.inner.lock().await;
        let Inner { conn, live, .. } = &mut *inner;
        let Some(l) = live.get_mut(chat) else {
            anyhow::bail!("This chat runs no turn now, so a card cannot show. Say it in your reply instead.");
        };
        // A status and a page are only shown; nothing waits for the person.
        let state = if spec.shows_only() { CardState::Shown } else { CardState::Pending };
        if state == CardState::Pending && !parallel {
            let waiting: Option<String> = sqlx::query_scalar("SELECT id FROM cards WHERE chat = ? AND turn = ? AND state = 'pending'")
                .bind(chat)
                .bind(&l.turn)
                .fetch_optional(&mut *conn)
                .await?;
            if let Some(id) = waiting {
                anyhow::bail!("Card {id} still waits for the person. Wait for it with wait_for_card before asking again.");
            }
        }
        let card = protocol::Card {
            id: new_id(),
            chat: chat.into(),
            turn: l.turn.clone(),
            bot: l.bot.id.clone(),
            spec,
            state,
            answer: None,
            created_at: now_ms(),
            answered_at: None,
            review: None,
            shown_in,
        };
        let asker = Author::Bot { id: l.bot.id.clone(), name: l.bot.name.clone() };
        let mut tx = sqlx::Connection::begin(&mut *conn).await?;
        sqlx::query("INSERT INTO cards (id, chat, turn, bot, spec, state, created_at, shown_in) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(&card.id)
            .bind(chat)
            .bind(&card.turn)
            .bind(&card.bot)
            .bind(serde_json::to_string(&card.spec)?)
            .bind(card_state_str(state))
            .bind(card.created_at)
            .bind(&card.shown_in)
            .execute(&mut *tx)
            .await?;
        let event = write_event(&mut tx, Some(chat), None, |rev| ServerMsg::Card { rev, card: Box::new(card.clone()) }).await?;
        // With the card, so a card is never saved without its place in the turn.
        let mut parts = l.parts.clone();
        parts.push(Part::Card { id: card.id.clone() });
        sqlx::query("UPDATE turns SET parts = ? WHERE id = ?").bind(serde_json::to_string(&parts)?).bind(&l.turn).execute(&mut *tx).await?;
        tx.commit().await?;
        l.parts = parts;
        l.saved_at = Instant::now();
        // Before anyone can see it, so an answer always finds the one waiting.
        if state == CardState::Pending {
            self.cards.open(&card.id, chat);
        }
        let _ = self.tx.send(Arc::new(event));
        // Where it shows, as a message of the bot that asked, after the card so a client has the card it draws.
        if let Some(place) = &card.shown_in {
            let mut message = ChatMessage {
                id: new_id(),
                chat: place.clone(),
                author: asker,
                parts: vec![Part::Card { id: card.id.clone() }],
                created_at: now_ms(),
                turn: None,
                client_nonce: None,
                status: MessageStatus::Done,
                error: None,
                reaction: None,
                reply_to: None,
                event: None,
            };
            if let Err(e) = self.commit_message(&mut inner, &mut message).await {
                tracing::error!(chat = place, card = card.id, "cannot show a card where the person reads: {e:#}");
            }
        }
        Ok(card)
    }

    /// Puts the answers the bot offers under its reply in the chat's running turn, in place of any it offered before;
    /// false when no turn runs there.
    pub async fn set_replies(&self, chat: &str, options: Vec<String>) -> anyhow::Result<bool> {
        let mut inner = self.inner.lock().await;
        let Inner { live, conn, .. } = &mut *inner;
        let Some(l) = live.get_mut(chat) else { return Ok(false) };
        let mut parts: Vec<Part> = l.parts.iter().filter(|p| !matches!(p, Part::Replies { .. })).cloned().collect();
        parts.push(Part::Replies { options });
        sqlx::query("UPDATE turns SET parts = ? WHERE id = ?").bind(serde_json::to_string(&parts)?).bind(&l.turn).execute(&mut *conn).await?;
        l.parts = parts;
        l.saved_at = Instant::now();
        Ok(true)
    }

    /// Changes what a status card of the chat says.
    pub async fn update_status_card(&self, chat: &str, id: &str, spec: protocol::CardSpec) -> anyhow::Result<protocol::Card> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let Some(mut card) = load_card(&mut tx, id).await?.filter(|c| c.chat == chat) else {
            anyhow::bail!("No card {id} in this chat.");
        };
        if !matches!(card.spec, protocol::CardSpec::Status { .. }) {
            anyhow::bail!("Card {id} is not a status card.");
        }
        sqlx::query("UPDATE cards SET spec = ? WHERE id = ?").bind(serde_json::to_string(&spec)?).bind(id).execute(&mut *tx).await?;
        card.spec = spec;
        let event = write_event(&mut tx, Some(chat), None, |rev| ServerMsg::Card { rev, card: Box::new(card.clone()) }).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(card)
    }

    /// Writes the reviewer's line on a card that still waits, and tells the apps. `None` when it no longer waits: the
    /// person answered first, and a line then would only be noise.
    pub async fn set_card_review(&self, id: &str, note: &str) -> anyhow::Result<Option<protocol::Card>> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let changed = sqlx::query("UPDATE cards SET review = ? WHERE id = ? AND state = 'pending'").bind(note).bind(id).execute(&mut *tx).await?;
        if changed.rows_affected() == 0 {
            return Ok(None);
        }
        let card = load_card(&mut tx, id).await?.ok_or_else(|| anyhow::anyhow!("the card that was just changed is gone"))?;
        let event = write_event(&mut tx, Some(&card.chat), None, |rev| ServerMsg::Card { rev, card: Box::new(card.clone()) }).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(Some(card))
    }

    /// Closes a waiting card as `state`, keeping `answer`. `None` when it no longer waits: answered from another
    /// device, or its turn ended.
    pub async fn settle_card(
        &self,
        id: &str,
        state: protocol::CardState,
        answer: Option<&protocol::CardAnswer>,
    ) -> anyhow::Result<Option<protocol::Card>> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let now = now_ms();
        let done = sqlx::query("UPDATE cards SET state = ?, answer = ?, answered_at = ? WHERE id = ? AND state = 'pending'")
            .bind(card_state_str(state))
            .bind(answer.map(serde_json::to_string).transpose()?)
            .bind(now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        if done.rows_affected() == 0 {
            return Ok(None);
        }
        let card = load_card(&mut tx, id).await?.ok_or_else(|| anyhow::anyhow!("the card that was just changed is gone"))?;
        let event = write_event(&mut tx, Some(&card.chat), None, |rev| ServerMsg::Card { rev, card: Box::new(card.clone()) }).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(Some(card))
    }

    pub async fn card(&self, id: &str) -> anyhow::Result<Option<protocol::Card>> {
        let mut conn = self.read.acquire().await?;
        load_card(&mut conn, id).await
    }

    /// Every card that waits for an answer in the chat's running turn.
    pub async fn waiting_cards(&self, chat: &str) -> anyhow::Result<Vec<protocol::Card>> {
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT c.id FROM cards c JOIN turns t ON t.id = c.turn AND t.status = 'running' WHERE c.chat = ? AND c.state = 'pending'",
        )
        .bind(chat)
        .fetch_all(&self.read)
        .await?;
        let mut out = vec![];
        for id in ids {
            out.extend(self.card(&id).await?);
        }
        Ok(out)
    }

    /// The card that waits for an answer in the chat, if one does: one of its running turn's, or one another bot's
    /// turn shows here ([`protocol::Card::shown_in`]), the chat's own first. A card shown elsewhere still counts in its
    /// own chat, where an app that does not know `shown_in` sends the words that answer it. A card left pending by a
    /// turn that is over (its closing failed) waits for nobody.
    pub async fn waiting_card(&self, chat: &str) -> anyhow::Result<Option<protocol::Card>> {
        let id: Option<String> = sqlx::query_scalar(
            "SELECT c.id FROM cards c JOIN turns t ON t.id = c.turn AND t.status = 'running'
              WHERE (c.chat = ?1 OR c.shown_in = ?1) AND c.state = 'pending' ORDER BY c.chat != ?1, c.created_at LIMIT 1",
        )
            .bind(chat)
            .fetch_optional(&self.read)
            .await?;
        match id {
            Some(id) => self.card(&id).await,
            None => Ok(None),
        }
    }

    /// Saves a message with its change-log entry in one transaction, then broadcasts it. It is dated after the chat's
    /// last message (see [`after_last`]).
    async fn commit_message(&self, inner: &mut Inner, message: &mut ChatMessage) -> anyhow::Result<u64> {
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        after_last(&mut tx, message).await?;
        let (rev, event) = write_message(&mut tx, message).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(rev)
    }

    /// Ends a turn with its bot message in one transaction, so a turn is never closed without its message.
    async fn close_turn(&self, inner: &mut Inner, turn: &str, message: &ChatMessage) -> anyhow::Result<()> {
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let mut message = message.clone();
        after_last(&mut tx, &mut message).await?;
        let message = &message;
        sqlx::query("UPDATE turns SET status = ?, parts = ?, error = ?, ended_at = ? WHERE id = ?")
            .bind(status_str(message.status))
            .bind(serde_json::to_string(&message.parts)?)
            .bind(&message.error)
            .bind(now_ms())
            .bind(turn)
            .execute(&mut *tx)
            .await?;
        let (_, event) = write_message(&mut tx, message).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(())
    }
}

/// Dates a new message no earlier than just after the chat's last one: a clock that was set ahead and then put right
/// would otherwise sort what is written now above what was written before. Copies and imports keep their own times.
async fn after_last(tx: &mut SqliteConnection, message: &mut ChatMessage) -> anyhow::Result<()> {
    let last: Option<i64> = sqlx::query_scalar("SELECT max(created_at) FROM messages WHERE chat = ?").bind(&message.chat).fetch_one(&mut *tx).await?;
    if let Some(last) = last {
        message.created_at = message.created_at.max(last + 1);
    }
    Ok(())
}

/// Writes a message, its change-log entry and its search row. The caller commits and broadcasts.
async fn write_message(tx: &mut SqliteConnection, message: &ChatMessage) -> anyhow::Result<(u64, ServerMsg)> {
    let event = write_event(tx, Some(&message.chat), None, |rev| ServerMsg::Message { rev, message: message.clone() }).await?;
    let ServerMsg::Message { rev, .. } = event else { unreachable!() };
    let rev = rev as i64;
    let text = plain_text(&message.parts);
    let (kind, author) = match &message.author {
        Author::Person { id, .. } => ("person", id.clone()),
        Author::Bot { id, .. } => ("bot", id.clone()),
        Author::System => ("system", String::new()),
        Author::Unknown => anyhow::bail!("a message needs an author"),
    };
    sqlx::query(
        "INSERT INTO messages (id, chat, author_kind, author_id, parts, text, status, error, turn, client_nonce, created_at, rev)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&message.id)
    .bind(&message.chat)
    .bind(kind)
    .bind(author)
    .bind(serde_json::to_string(&message.parts)?)
    .bind(&text)
    .bind(status_str(message.status))
    .bind(&message.error)
    .bind(&message.turn)
    .bind(&message.client_nonce)
    .bind(message.created_at)
    .bind(rev)
    .execute(&mut *tx)
    .await?;
    if !text.is_empty() {
        sqlx::query("INSERT INTO messages_fts (folded, message) VALUES (?, ?)")
            .bind(search::indexed(&text))
            .bind(&message.id)
            .execute(&mut *tx)
            .await?;
    }
    Ok((rev as u64, event))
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

async fn insert_chat(tx: &mut SqliteConnection, owner: &str, chat: &protocol::Chat, now: i64) -> anyhow::Result<()> {
    sqlx::query("INSERT INTO chats (id, owner, bot, title, session_id, created_at, from_bot, routine, task, meeting, thread_of) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(&chat.id)
        .bind(owner)
        .bind(&chat.bot)
        .bind(&chat.title)
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(now)
        .bind(&chat.from_bot)
        .bind(&chat.routine)
        .bind(&chat.task)
        .bind(&chat.meeting)
        .bind(&chat.thread_of)
        .execute(&mut *tx)
        .await?;
    Ok(())
}

/// The chat as clients get it, read again after a change, and its change-log entry. The caller commits and
/// broadcasts.
async fn chat_changed(tx: &mut SqliteConnection, id: &str, running_turn: Option<String>) -> anyhow::Result<(protocol::Chat, ServerMsg)> {
    let r = sqlx::query(&format!("SELECT {CHAT_COLUMNS}, owner FROM chats WHERE id = ?")).bind(id).fetch_one(&mut *tx).await?;
    let mut chat = chat_from(&r, running_turn);
    if r.get::<i64, _>(10) != 0 {
        chat.group = group_info(&mut *tx, id).await?;
    }
    let owner: String = r.get(CHAT_COLUMN_COUNT);
    let event = write_event(tx, Some(id), Some(&owner), |rev| ServerMsg::Chat { rev, chat: chat.clone() }).await?;
    Ok((chat, event))
}

/// What the clients read of a chat, from [`CHAT_COLUMNS`]; the group is added by the caller, whose own columns follow.
const CHAT_COLUMNS: &str = "id, title, bot, from_bot, routine, task, pinned, meeting, thread_of, (SELECT status FROM threads t WHERE t.chat = chats.id), group_chat, icon, on_top, snoozed_until, archived_at";
/// How many columns [`CHAT_COLUMNS`] has.
const CHAT_COLUMN_COUNT: usize = 15;

fn chat_from(r: &sqlx::sqlite::SqliteRow, running_turn: Option<String>) -> protocol::Chat {
    protocol::Chat {
        id: r.get(0),
        title: r.get(1),
        bot: r.get(2),
        running_turn,
        from_bot: r.get(3),
        routine: r.get(4),
        task: r.get(5),
        pinned: pinned_of(r.get(6)),
        meeting: r.get(7),
        thread_of: r.get(8),
        thread_status: r.get::<Option<String>, _>(9).map(|t| crate::threads::status_of(&t)),
        group: None,
        icon: r.get(11),
        on_top: r.get::<i64, _>(12) != 0,
        snoozed_until: r.get(13),
        archived: r.get::<Option<i64>, _>(14).is_some(),
    }
}

/// Who is in a group chat, as its members see it; none for a chat that is not one.
pub(crate) async fn group_info(conn: &mut SqliteConnection, chat: &str) -> anyhow::Result<Option<protocol::GroupInfo>> {
    let Some(owner) = sqlx::query("SELECT p.id, p.name FROM chats c JOIN people p ON p.id = c.owner WHERE c.id = ? AND c.group_chat = 1")
        .bind(chat)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };
    let owner = protocol::Person { id: owner.get(0), name: owner.get(1) };
    let bots = sqlx::query("SELECT b.id, b.name, b.avatar, b.color FROM group_chat_bots g JOIN bots b ON b.id = g.bot WHERE g.chat = ? ORDER BY g.added_at, g.rowid")
        .bind(chat)
        .fetch_all(&mut *conn)
        .await?
        .iter()
        .map(|r| protocol::GroupBot { id: r.get(0), name: r.get(1), avatar: r.get(2), color: r.get(3) })
        .collect();
    let people = sqlx::query("SELECT p.id, p.name FROM group_chat_members m JOIN people p ON p.id = m.person WHERE m.chat = ? AND p.removed_at IS NULL ORDER BY m.added_at, m.rowid")
        .bind(chat)
        .fetch_all(&mut *conn)
        .await?
        .iter()
        .map(|r| protocol::Person { id: r.get(0), name: r.get(1) })
        .collect();
    Ok(Some(protocol::GroupInfo { owner, bots, people }))
}

/// Deletes messages `ids` of `chat` with their search rows and change-log entries, unpins the chat when its pin is
/// among them, and writes the entry that tells clients. The files sent with them that no other message has go too,
/// and so do the words their finished turns kept. Gives the events to broadcast once committed, and the content
/// hashes of the files deleted, whose bytes the caller removes once no file has them.
async fn delete_messages_in(tx: &mut SqliteConnection, chat: &str, ids: &[String], running_turn: Option<String>) -> anyhow::Result<(Vec<ServerMsg>, Vec<String>)> {
    let list = serde_json::to_string(ids)?;
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM messages WHERE chat = ? AND id IN (SELECT value FROM json_each(?))")
        .bind(chat)
        .bind(&list)
        .fetch_all(&mut *tx)
        .await?;
    if ids.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    let list = serde_json::to_string(&ids)?;
    let files_of = |which: &str| {
        format!(
            "SELECT DISTINCT json_extract(p.value, '$.id') FROM messages m, json_each(m.parts) p
             WHERE m.id {which} (SELECT value FROM json_each(?)) AND json_extract(p.value, '$.kind') = 'file'"
        )
    };
    let sent: Vec<String> = sqlx::query_scalar(&files_of("IN")).bind(&list).fetch_all(&mut *tx).await?;
    let gone: Vec<String> = if sent.is_empty() {
        Vec::new()
    } else {
        let elsewhere: Vec<String> = sqlx::query_scalar(&files_of("NOT IN")).bind(&list).fetch_all(&mut *tx).await?;
        sent.into_iter().filter(|f| !elsewhere.contains(f)).collect()
    };
    sqlx::query("UPDATE turns SET parts = '[]' WHERE status != 'running' AND id IN (SELECT turn FROM messages WHERE turn IS NOT NULL AND id IN (SELECT value FROM json_each(?)))")
        .bind(&list)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM messages_fts WHERE message IN (SELECT value FROM json_each(?))").bind(&list).execute(&mut *tx).await?;
    sqlx::query(
        "DELETE FROM events WHERE chat = ? AND json_extract(payload, '$.type') = 'message'
           AND json_extract(payload, '$.message.id') IN (SELECT value FROM json_each(?))",
    )
    .bind(chat)
    .bind(&list)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM messages WHERE id IN (SELECT value FROM json_each(?))").bind(&list).execute(&mut *tx).await?;
    let owner: String = sqlx::query_scalar("SELECT owner FROM chats WHERE id = ?").bind(chat).fetch_one(&mut *tx).await?;
    let mut events = vec![write_event(tx, Some(chat), Some(&owner), |rev| ServerMsg::MessagesDeleted { rev, chat: chat.into(), ids: ids.clone() }).await?];
    let pinned: Option<String> = sqlx::query_scalar("SELECT pinned FROM chats WHERE id = ?").bind(chat).fetch_one(&mut *tx).await?;
    if pinned_of(pinned).is_some_and(|p| ids.contains(&p.id)) {
        sqlx::query("UPDATE chats SET pinned = NULL WHERE id = ?").bind(chat).execute(&mut *tx).await?;
        events.push(chat_changed(tx, chat, running_turn).await?.1);
    }
    let hashes: Vec<String> = if gone.is_empty() {
        Vec::new()
    } else {
        sqlx::query_scalar("DELETE FROM files WHERE id IN (SELECT value FROM json_each(?)) RETURNING sha256").bind(serde_json::to_string(&gone)?).fetch_all(&mut *tx).await?
    };
    Ok((events, hashes))
}

fn pinned_of(json: Option<String>) -> Option<protocol::Quoted> {
    json.and_then(|j| serde_json::from_str(&j).ok())
}

/// The first `max` characters of `text` on one line, with an ellipsis when cut.
/// Who wrote a line of a chat told to a new session: the person, the chat's own bot, or another bot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Who {
    Person,
    Me,
    Bot(String),
}

pub(crate) fn excerpt(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let mut out: String = line.chars().take(max).collect();
    out.push('…');
    out
}

async fn current_rev(conn: &mut SqliteConnection) -> anyhow::Result<u64> {
    let rev: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(rev), 0) FROM events").fetch_one(conn).await?;
    Ok(rev as u64)
}

/// Closes the waiting cards of `chat`, or of every chat, as expired; gives their events to broadcast.
async fn expire_cards(conn: &mut SqliteConnection, chat: Option<&str>) -> anyhow::Result<Vec<ServerMsg>> {
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    let ids: Vec<String> = sqlx::query_scalar("SELECT id FROM cards WHERE state = 'pending' AND (? IS NULL OR chat = ?)")
        .bind(chat)
        .bind(chat)
        .fetch_all(&mut *tx)
        .await?;
    let mut events = vec![];
    for id in ids {
        sqlx::query("UPDATE cards SET state = 'expired' WHERE id = ?").bind(&id).execute(&mut *tx).await?;
        let card = load_card(&mut tx, &id).await?.ok_or_else(|| anyhow::anyhow!("the card that was just changed is gone"))?;
        events.push(write_event(&mut tx, Some(&card.chat), None, |rev| ServerMsg::Card { rev, card: Box::new(card.clone()) }).await?);
    }
    tx.commit().await?;
    Ok(events)
}

async fn load_card(conn: &mut SqliteConnection, id: &str) -> anyhow::Result<Option<protocol::Card>> {
    let row = sqlx::query("SELECT id, chat, turn, bot, spec, state, answer, created_at, answered_at, review, shown_in FROM cards WHERE id = ?")
        .bind(id)
        .fetch_optional(conn)
        .await?;
    let Some(r) = row else { return Ok(None) };
    Ok(Some(protocol::Card {
        id: r.get(0),
        chat: r.get(1),
        turn: r.get(2),
        bot: r.get(3),
        spec: serde_json::from_str(r.get::<&str, _>(4))?,
        state: serde_json::from_value(serde_json::Value::String(r.get(5)))?,
        answer: r.get::<Option<&str>, _>(6).map(serde_json::from_str).transpose()?,
        created_at: r.get(7),
        answered_at: r.get(8),
        review: r.get(9),
        shown_in: r.get(10),
    }))
}

fn card_state_str(s: protocol::CardState) -> &'static str {
    use protocol::CardState::*;
    match s {
        Pending => "pending",
        Answered => "answered",
        Skipped => "skipped",
        Expired => "expired",
        Shown => "shown",
        Unknown => "unknown",
    }
}

async fn save_parts(conn: &mut SqliteConnection, live: &mut Live) -> anyhow::Result<()> {
    sqlx::query("UPDATE turns SET parts = ? WHERE id = ?")
        .bind(serde_json::to_string(&live.parts)?)
        .bind(&live.turn)
        .execute(conn)
        .await?;
    live.saved_at = Instant::now();
    Ok(())
}

async fn load_message(conn: &mut SqliteConnection, id: &str) -> anyhow::Result<ChatMessage> {
    let payload: String = sqlx::query_scalar(
        "SELECT e.payload FROM messages m JOIN events e ON e.rev = m.rev WHERE m.id = ?",
    )
    .bind(id)
    .fetch_one(conn)
    .await?;
    match serde_json::from_str(&payload)? {
        ServerMsg::Message { message, .. } => Ok(message),
        _ => anyhow::bail!("event of message {id} is not a message"),
    }
}

/// Ends the thought the turn is writing, if any: the bot went on to answer or act. Every open one, since a
/// card can land after a thought without ending it.
fn close_thought(parts: &mut [Part], at: i64) {
    for p in parts {
        if let Part::Thought { ended_at: e @ None, .. } = p {
            *e = Some(at);
        }
    }
}

fn bot_message(chat: &str, turn: &str, bot: &protocol::Bot, mut parts: Vec<Part>, status: MessageStatus, error: Option<String>) -> ChatMessage {
    // A thought without words only said the bot was thinking, which is over now.
    parts.retain(|p| !matches!(p, Part::Thought { text, .. } if text.trim().is_empty()));
    for p in &mut parts {
        if let Part::Thought { started_at, ended_at: e @ None, .. } = p {
            // Cut by a restart: when the thinking stopped is not known, and the restart may be hours later.
            *e = Some(if status == MessageStatus::Interrupted { *started_at } else { now_ms() });
        }
    }
    // A tool call still open when the turn ends never got its result.
    for p in &mut parts {
        if let Part::Tool { status: s @ ToolStatus::Running, .. } = p {
            *s = if status == MessageStatus::Done { ToolStatus::Completed } else { ToolStatus::Failed };
        }
    }
    ChatMessage {
        id: new_id(),
        chat: chat.into(),
        author: Author::Bot { id: bot.id.clone(), name: bot.name.clone() },
        parts,
        created_at: now_ms(),
        turn: Some(turn.into()),
        client_nonce: None,
        status,
        error,
        reaction: None,
        reply_to: None,
        event: None,
    }
}

fn plain_text(parts: &[Part]) -> String {
    parts
        .iter()
        .filter_map(|p| match p {
            Part::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn status_str(s: MessageStatus) -> &'static str {
    match s {
        MessageStatus::Done => "done",
        MessageStatus::Stopped => "stopped",
        MessageStatus::Interrupted => "interrupted",
        MessageStatus::Failed => "failed",
        MessageStatus::Unknown => "unknown",
    }
}

