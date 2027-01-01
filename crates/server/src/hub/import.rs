//! Records brought from a backup of the earlier Leaf Bot app, written with the ids they had, so a second import adds
//! only what is new.

use super::*;

/// Records brought from another system (a backup of the earlier Leaf Bot app), keeping their ids so a second import
/// adds only what is new.
#[derive(Debug, Default)]
pub struct Imported {
    pub owner_name: Option<String>,
    /// What the person told the earlier app about themselves; taken only while their profile here is empty.
    pub profile: Option<protocol::Profile>,
    /// Their picture as a data URL; taken only while they have none here.
    pub photo: Option<String>,
    /// Id, name, position.
    pub groups: Vec<(String, String, i64)>,
    /// By the bot's id; a bot without one comes in as a new bot is.
    pub holds: std::collections::HashMap<String, ImportHold>,
    pub bots: Vec<ImportBot>,
    pub chats: Vec<ImportChat>,
    /// Sorted by time.
    pub messages: Vec<ChatMessage>,
    pub notes: Vec<ImportNote>,
    pub routines: Vec<ImportRoutine>,
    /// Bots shared with someone else: the bot, the person, how far.
    pub shares: Vec<(String, String, ShareLevel)>,
}

#[derive(Debug)]
pub struct ImportNote {
    pub id: String,
    /// None for a note about the person.
    pub bot: Option<String>,
    pub text: String,
    pub essential: bool,
    /// `person` or `bot`.
    pub origin: &'static str,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A routine comes in off: it runs unattended, so the person turns it on after reading it here.
#[derive(Debug)]
pub struct ImportRoutine {
    pub id: String,
    pub bot: String,
    /// The chat its runs write to; made with it.
    pub chat: String,
    pub name: String,
    pub prompt: String,
    pub schedule: protocol::Schedule,
    pub timezone: String,
    pub last_run_at: Option<i64>,
    pub created_at: i64,
    pub steps: Vec<protocol::RoutineStep>,
    pub settings: protocol::RoutineSettings,
    pub layout: std::collections::BTreeMap<String, protocol::FlowPoint>,
    pub notes: Vec<protocol::FlowNote>,
    /// The instruction as an import before inputs came over wrote it: its inputs' values in place of their names.
    pub baked_prompt: String,
}

/// What holds a bot that comes over, and where its turns go on. Written with the bot itself: one that is here for a moment
/// without its limits, or for good when the import is cut short, could do more than its owner let it.
#[derive(Debug, Default)]
pub struct ImportHold {
    /// It stays in its folders.
    pub folder_only: bool,
    /// It asks before each step.
    pub asks: bool,
    pub fallbacks: Vec<protocol::FallbackTarget>,
}

#[derive(Debug)]
pub struct ImportBot {
    pub id: String,
    pub name: String,
    pub group: Option<String>,
    pub avatar: Option<String>,
    pub color: Option<String>,
    pub description: Option<String>,
    pub instructions: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub engine: String,
    pub archived_at: Option<i64>,
    pub created_at: i64,
}

#[derive(Debug)]
pub struct ImportChat {
    pub id: String,
    pub bot: String,
    pub title: String,
    pub created_at: i64,
    /// The chat is a group chat with these bots and people.
    pub room: Option<ImportRoom>,
}

/// Who is in a group chat brought over: its bots, in order, and the people besides its owner.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ImportRoom {
    pub bots: Vec<String>,
    pub people: Vec<String>,
}

/// How many records an import added.
#[derive(Debug, Default)]
pub struct Written {
    pub groups: usize,
    pub bots: usize,
    pub chats: usize,
    pub messages: usize,
    pub notes: usize,
    /// Notes left out because their bot or person had as many as a scope holds.
    pub notes_full: usize,
    /// Notes that were always given in the earlier Leaf Bot app but did not fit the budget here; they come in found by search.
    pub notes_unpinned: usize,
    pub routines: usize,
    /// Routines an earlier import brought without their steps and settings, given them now.
    pub routines_filled: usize,
    /// Routines already here, left as they are.
    pub routines_kept: usize,
    /// Group chats made, or chats an earlier import brought in plain that became the group chats they were.
    pub group_chats: usize,
    pub shares: usize,
}

impl Hub {
    /// Adds someone brought over from another app, with no way to sign in yet: an invite naming their id binds an
    /// account to them. Someone already here is left as they are. Returns whether they were added.
    pub async fn add_imported_person(&self, id: &str, name: &str, created_at: i64, removed_at: Option<i64>) -> anyhow::Result<bool> {
        let mut inner = self.inner.lock().await;
        let done = sqlx::query("INSERT OR IGNORE INTO people (id, name, role, created_at, removed_at) VALUES (?, ?, 'member', ?, ?)")
            .bind(id)
            .bind(name)
            .bind(created_at)
            .bind(removed_at)
            .execute(&mut inner.conn)
            .await?;
        Ok(done.rows_affected() == 1)
    }

    /// Writes imported records in one transaction; records whose id exists already are left as they are.
    pub async fn import(&self, owner: &str, data: &Imported) -> anyhow::Result<Written> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let mut written = Written::default();
        let mut events = vec![];
        if let Some(name) = &data.owner_name {
            sqlx::query("UPDATE people SET name = ? WHERE id = ? AND name = ?")
                .bind(name)
                .bind(owner)
                .bind(DEFAULT_OWNER_NAME)
                .execute(&mut *tx)
                .await?;
        }
        if let Some(profile) = &data.profile {
            sqlx::query("UPDATE people SET profile = ? WHERE id = ? AND profile IN ('', '{}')")
                .bind(serde_json::to_string(profile)?)
                .bind(owner)
                .execute(&mut *tx)
                .await?;
        }
        if let Some(photo) = &data.photo {
            sqlx::query("UPDATE people SET photo = ? WHERE id = ? AND photo IS NULL").bind(photo).bind(owner).execute(&mut *tx).await?;
        }
        for (id, name, position) in &data.groups {
            let done = sqlx::query("INSERT OR IGNORE INTO groups (id, owner, name, position, created_at) VALUES (?, ?, ?, ?, ?)")
                .bind(id)
                .bind(owner)
                .bind(name)
                .bind(position)
                .bind(now_ms())
                .execute(&mut *tx)
                .await?;
            if done.rows_affected() == 1 {
                written.groups += 1;
                let group = protocol::Group { id: id.clone(), name: name.clone(), position: *position, ..Default::default() };
                events.push(write_event(&mut tx, None, Some(owner), |rev| ServerMsg::Group { rev, group }).await?);
            }
        }
        for b in &data.bots {
            let done = sqlx::query(
                "INSERT OR IGNORE INTO bots
                 (id, owner, name, engine, group_id, avatar, color, description, instructions, model, effort, archived_at, created_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&b.id)
            .bind(owner)
            .bind(&b.name)
            .bind(&b.engine)
            .bind(&b.group)
            .bind(&b.avatar)
            .bind(&b.color)
            .bind(&b.description)
            .bind(&b.instructions)
            .bind(&b.model)
            .bind(&b.effort)
            .bind(b.archived_at)
            .bind(b.created_at)
            .execute(&mut *tx)
            .await?;
            if done.rows_affected() == 1 {
                written.bots += 1;
                let hold = data.holds.get(&b.id);
                if let Some(hold) = hold {
                    write_hold(&mut tx, &b.id, hold).await?;
                }
                let bot = protocol::Bot {
                    id: b.id.clone(),
                    name: b.name.clone(),
                    group: b.group.clone(),
                    avatar: b.avatar.clone(),
                    color: b.color.clone(),
                    description: b.description.clone(),
                    instructions: b.instructions.clone(),
                    model: b.model.clone(),
                    effort: b.effort.clone(),
                    engine: Some(b.engine.clone()),
                    archived: b.archived_at.map(|_| true),
                    folder_only: hold.is_some_and(|h| h.folder_only),
                    approval: hold.filter(|h| h.asks).map(|_| "ask".into()),
                    owner: Some(owner.into()),
                    ..Default::default()
                };
                events.push(write_event(&mut tx, None, Some(owner), |rev| ServerMsg::Bot { rev, bot }).await?);
            }
        }
        let mut grouped: Vec<(String, Vec<String>)> = vec![];
        for c in &data.chats {
            let was: Option<(String, i64)> = sqlx::query_as("SELECT owner, group_chat FROM chats WHERE id = ?").bind(&c.id).fetch_optional(&mut *tx).await?;
            if let Some((whose, group)) = was {
                // An earlier import brought a room in as a plain chat: it becomes the group chat it was.
                if let Some(room) = c.room.as_ref().filter(|_| whose == owner && group == 0) {
                    make_group(&mut tx, &c.id, room).await?;
                    events.push(chat_changed(&mut tx, &c.id, None).await?.1);
                    grouped.push((c.id.clone(), room.people.clone()));
                    written.group_chats += 1;
                }
                continue;
            }
            let chat = protocol::Chat { id: c.id.clone(), title: c.title.clone(), bot: c.bot.clone(), ..Default::default() };
            insert_chat(&mut tx, owner, &chat, c.created_at).await?;
            written.chats += 1;
            if let Some(room) = &c.room {
                make_group(&mut tx, &c.id, room).await?;
                events.push(chat_changed(&mut tx, &c.id, None).await?.1);
                grouped.push((c.id.clone(), room.people.clone()));
                written.group_chats += 1;
            } else {
                events.push(write_event(&mut tx, Some(&chat.id), Some(owner), |rev| ServerMsg::Chat { rev, chat: chat.clone() }).await?);
            }
        }
        let mut shared: Vec<(String, String, ShareLevel)> = vec![];
        for (bot, person, level) in &data.shares {
            let done = sqlx::query("INSERT OR IGNORE INTO bot_shares (bot, person, level, created_at) VALUES (?, ?, ?, ?)")
                .bind(bot)
                .bind(person)
                .bind(level.as_str())
                .bind(now_ms())
                .execute(&mut *tx)
                .await?;
            if done.rows_affected() == 1 {
                shared.push((bot.clone(), person.clone(), *level));
                written.shares += 1;
            }
        }
        let mut told: Vec<&str> = shared.iter().map(|(bot, ..)| bot.as_str()).collect();
        told.dedup();
        for bot in told {
            let row = sqlx::query(&format!("SELECT {BOT_COLUMNS} FROM bots b WHERE b.id = ?")).bind(bot).fetch_one(&mut *tx).await?;
            let bot = bot_from(&row, 0, self.every_computer());
            events.push(write_event(&mut tx, None, Some(owner), |rev| ServerMsg::Bot { rev, bot }).await?);
        }
        for m in &data.messages {
            let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM messages WHERE id = ?").bind(&m.id).fetch_optional(&mut *tx).await?;
            if exists.is_some() {
                continue;
            }
            let (_, event) = write_message(&mut tx, m, false).await?;
            written.messages += 1;
            events.push(event);
        }
        for n in &data.notes {
            let exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM notes WHERE id = ?").bind(&n.id).fetch_optional(&mut *tx).await?;
            if exists.is_some() {
                continue;
            }
            // The limits a note written here meets; an import does not get around them.
            let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notes WHERE owner = ? AND bot IS ?")
                .bind(owner)
                .bind(&n.bot)
                .fetch_one(&mut *tx)
                .await?;
            if count >= crate::notes::PER_SCOPE {
                written.notes_full += 1;
                continue;
            }
            let mut essential = n.essential;
            if essential {
                let used: i64 = sqlx::query_scalar(
                    "SELECT COALESCE(SUM(LENGTH(CAST(text AS BLOB))), 0) FROM notes WHERE owner = ? AND bot IS ? AND essential = 1",
                )
                .bind(owner)
                .bind(&n.bot)
                .fetch_one(&mut *tx)
                .await?;
                let budget = if n.bot.is_some() { crate::notes::BOT_BUDGET } else { crate::notes::PERSON_BUDGET };
                if used as u64 + n.text.len() as u64 > budget {
                    essential = false;
                    written.notes_unpinned += 1;
                }
            }
            sqlx::query("INSERT INTO notes (id, owner, bot, text, essential, origin, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
                .bind(&n.id)
                .bind(owner)
                .bind(&n.bot)
                .bind(&n.text)
                .bind(essential)
                .bind(n.origin)
                .bind(n.created_at)
                .bind(n.updated_at)
                .execute(&mut *tx)
                .await?;
            sqlx::query("INSERT INTO notes_fts (folded, note) VALUES (?, ?)").bind(search::indexed(&n.text)).bind(&n.id).execute(&mut *tx).await?;
            written.notes += 1;
        }
        let mut routine_chats = vec![];
        for r in &data.routines {
            let kept = sqlx::query(&format!("SELECT {} FROM routines WHERE id = ?", crate::routines::COLUMNS)).bind(&r.id).fetch_optional(&mut *tx).await?;
            if let Some(row) = kept {
                // An earlier import brought it without its steps and settings; it gets them while nobody changed it.
                let (whose, mut routine) = crate::routines::from_row(&row)?;
                let plain = protocol::RoutineSettings { missed: protocol::Missed::Skip, ..Default::default() };
                let untouched = whose == owner && !routine.enabled && routine.steps.is_empty() && routine.settings == plain && routine.layout.is_empty() && routine.notes.is_empty();
                let adds = !r.steps.is_empty() || r.settings != plain || !r.layout.is_empty() || !r.notes.is_empty() || r.prompt != r.baked_prompt;
                if !(untouched && adds) {
                    written.routines_kept += 1;
                    continue;
                }
                if routine.prompt == r.baked_prompt {
                    routine.prompt = r.prompt.clone();
                }
                routine.steps = r.steps.clone();
                routine.settings = r.settings.clone();
                routine.layout = r.layout.clone();
                routine.notes = r.notes.clone();
                sqlx::query("UPDATE routines SET prompt = ?, steps = ?, settings = ?, layout = ?, notes = ?, updated_at = ? WHERE id = ?")
                    .bind(&routine.prompt)
                    .bind(serde_json::to_string(&routine.steps)?)
                    .bind(serde_json::to_string(&routine.settings)?)
                    .bind(serde_json::to_string(&routine.layout)?)
                    .bind(serde_json::to_string(&routine.notes)?)
                    .bind(now_ms())
                    .bind(&routine.id)
                    .execute(&mut *tx)
                    .await?;
                crate::routines::keep_version(&mut tx, &routine).await?;
                events.push(write_event(&mut tx, None, Some(owner), |rev| ServerMsg::Routine { rev, routine: Box::new(routine) }).await?);
                written.routines_filled += 1;
                continue;
            }
            let chat = protocol::Chat { id: r.chat.clone(), title: r.name.clone(), bot: r.bot.clone(), routine: Some(r.id.clone()), ..Default::default() };
            let chat_exists: Option<i64> = sqlx::query_scalar("SELECT 1 FROM chats WHERE id = ?").bind(&chat.id).fetch_optional(&mut *tx).await?;
            if chat_exists.is_none() {
                insert_chat(&mut tx, owner, &chat, r.created_at).await?;
                events.push(write_event(&mut tx, Some(&chat.id), Some(owner), |rev| ServerMsg::Chat { rev, chat: chat.clone() }).await?);
                routine_chats.push(chat.id.clone());
            }
            sqlx::query(
                "INSERT INTO routines (id, owner, bot, chat, name, prompt, schedule, timezone, enabled, next_run_at, last_run_at, created_at, updated_at,
                                       steps, settings, layout, notes)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, 0, NULL, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&r.id)
            .bind(owner)
            .bind(&r.bot)
            .bind(&r.chat)
            .bind(&r.name)
            .bind(&r.prompt)
            .bind(serde_json::to_string(&r.schedule)?)
            .bind(&r.timezone)
            .bind(r.last_run_at)
            .bind(r.created_at)
            .bind(now_ms())
            .bind(serde_json::to_string(&r.steps)?)
            .bind(serde_json::to_string(&r.settings)?)
            .bind(serde_json::to_string(&r.layout)?)
            .bind(serde_json::to_string(&r.notes)?)
            .execute(&mut *tx)
            .await?;
            let routine = protocol::Routine {
                id: r.id.clone(),
                bot: r.bot.clone(),
                chat: r.chat.clone(),
                name: r.name.clone(),
                prompt: r.prompt.clone(),
                schedule: r.schedule.clone(),
                timezone: r.timezone.clone(),
                enabled: false,
                next_run_at: None,
                last_run_at: r.last_run_at,
                steps: r.steps.clone(),
                settings: r.settings.clone(),
                webhook: None,
                layout: r.layout.clone(),
                notes: r.notes.clone(),
                follows_work: false,
                looked_at: None,
            };
            crate::routines::keep_version(&mut tx, &routine).await?;
            events.push(write_event(&mut tx, None, Some(owner), |rev| ServerMsg::Routine { rev, routine: Box::new(routine) }).await?);
            written.routines += 1;
        }
        tx.commit().await?;
        {
            let mut owners = self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            for (id, ..) in &data.groups {
                owners.groups.insert(id.clone(), owner.into());
            }
            for b in &data.bots {
                owners.bots.insert(b.id.clone(), owner.into());
            }
            for c in data.chats.iter().map(|c| &c.id).chain(&routine_chats) {
                owners.chats.insert(c.clone(), owner.into());
            }
            for (chat, people) in grouped {
                owners.members.insert(chat, people);
            }
            for (bot, person, level) in shared {
                owners.shares.entry(bot).or_default().push((person, level));
            }
        }
        for e in events {
            let _ = self.tx.send(Arc::new(e));
        }
        Ok(written)
    }
}

async fn write_hold(tx: &mut SqliteConnection, bot: &str, hold: &ImportHold) -> anyhow::Result<()> {
    let approval = if hold.asks { "ask" } else { "full" };
    sqlx::query("UPDATE bots SET folder_only = ?, approval = ? WHERE id = ?").bind(hold.folder_only).bind(approval).bind(bot).execute(&mut *tx).await?;
    if !hold.fallbacks.is_empty() {
        sqlx::query("INSERT OR REPLACE INTO bot_fallbacks (bot, targets) VALUES (?, ?)").bind(bot).bind(serde_json::to_string(&hold.fallbacks)?).execute(&mut *tx).await?;
    }
    Ok(())
}

/// Makes a chat the group chat of `room`: each bot with a session of its own, and its people. What is there already
/// stays.
async fn make_group(tx: &mut SqliteConnection, chat: &str, room: &ImportRoom) -> anyhow::Result<()> {
    sqlx::query("UPDATE chats SET group_chat = 1 WHERE id = ?").bind(chat).execute(&mut *tx).await?;
    let now = now_ms();
    for bot in &room.bots {
        sqlx::query("INSERT OR IGNORE INTO group_chat_bots (chat, bot, session_id, added_at) VALUES (?, ?, ?, ?)")
            .bind(chat)
            .bind(bot)
            .bind(uuid::Uuid::new_v4().to_string())
            .bind(now)
            .execute(&mut *tx)
            .await?;
    }
    for person in &room.people {
        sqlx::query("INSERT OR IGNORE INTO group_chat_members (chat, person, added_at) VALUES (?, ?, ?)").bind(chat).bind(person).bind(now).execute(&mut *tx).await?;
    }
    Ok(())
}
