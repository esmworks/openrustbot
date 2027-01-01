//! A person's chats: listing, finding, making, forking, pinning and deleting them, and how clients read one.

use super::*;

impl Hub {
    /// The chats a person may see: their own, and the group chats they are in.
    pub async fn chats(&self, person: &str) -> anyhow::Result<Vec<protocol::Chat>> {
        let rows = sqlx::query(&format!("SELECT {CHAT_COLUMNS} FROM chats WHERE owner = ? OR id IN (SELECT chat FROM group_chat_members WHERE person = ?) OR id IN (SELECT value FROM json_each(?)) ORDER BY created_at, rowid"))
            .bind(person)
            .bind(person)
            .bind(serde_json::to_string(&self.together_with(person))?)
            .fetch_all(&self.read)
            .await?;
        let mut out = Vec::with_capacity(rows.len());
        let mut conn = self.read.acquire().await?;
        for r in &rows {
            let mut chat = chat_from(r, None);
            if r.get::<i64, _>(10) != 0 {
                chat.group = group_info(&mut conn, &chat.id).await?;
            }
            out.push(if chat.owner.as_deref().is_some_and(|o| o != person) { super::together::for_reader(&chat) } else { chat });
        }
        let inner = self.inner.lock().await;
        for chat in &mut out {
            chat.running_turn = inner.live.get(&chat.id).map(|l| l.turn.clone());
        }
        Ok(out)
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
                 (SELECT g.name FROM guest_chats g WHERE g.chat IN (c.id, c.thread_of) LIMIT 1),
                 w.path, w.sub, w.state, w.common, w.root, w.branch, w.base_branch, {BOT_COLUMNS}
             FROM chats c JOIN bots b ON b.id = c.bot LEFT JOIN task_worktrees w ON w.task = c.task AND w.state <> 'making' WHERE c.id = ?"
        ))
        .bind(id)
        .fetch_optional(&self.read)
        .await?;
        Ok(row.map(|r| {
            let bot = bot_from(&r, 14, self.every_computer());
            let worktree = crate::task_worktrees::Folder::of(&r, 7);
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
                worktree,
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
    /// or another bot, a meeting or a thread opened, and never a chat app guest's, which is made under the person's
    /// name but where the bot talks with someone else. One they put in the archive is taken only when all are there.
    /// None when they have no chat of their own with it.
    pub async fn main_chat(&self, person: &str, bot: &str) -> anyhow::Result<Option<String>> {
        Ok(sqlx::query_scalar(&format!("SELECT c.id FROM chats c WHERE c.owner = ? AND c.bot = ? AND {MAIN} LIMIT 1"))
        .bind(person)
        .bind(bot)
        .fetch_optional(&self.read)
        .await?)
    }

    /// Whether the person put chat `id` in the archive, where they would not see what is written to it. False for a
    /// chat that is gone.
    pub async fn chat_in_archive(&self, id: &str) -> anyhow::Result<bool> {
        let at: Option<Option<i64>> = sqlx::query_scalar("SELECT archived_at FROM chats WHERE id = ?").bind(id).fetch_optional(&self.read).await?;
        Ok(at.flatten().is_some())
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
        // Whoever sent them: a group chat's members' files go with the chat, as no message has them any longer.
        let hashes: Vec<String> = sqlx::query_scalar(&format!("DELETE FROM files WHERE id IN {in_list} RETURNING sha256"))
            .bind(serde_json::to_string(&gone)?)
            .fetch_all(&mut *tx)
            .await?;
        // The members of a group chat that goes lose it too.
        let mut members: Vec<(String, String)> = sqlx::query_as(&format!("SELECT person, chat FROM group_chat_members WHERE chat IN {in_list}")).bind(&list).fetch_all(&mut *tx).await?;
        // So do those a shared chat was open to.
        members.extend(self.readers_of(&mut tx, &ids).await?);
        for table in ["messages_fts", "steps_fts"] {
            sqlx::query(&format!("DELETE FROM {table} WHERE message IN (SELECT id FROM messages WHERE chat IN {in_list})")).bind(&list).execute(&mut *tx).await?;
        }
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
                owners.together.remove(id);
            }
        }
        for event in events {
            let _ = self.tx.send(Arc::new(event));
        }
        Ok(hashes)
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
        let new_ids: HashMap<&String, String> = ids.iter().map(|old| (old, new_id())).collect();
        for old in &ids {
            let mut m = load_message(&mut inner.conn, old).await?;
            m.id = new_ids.get(old).cloned().unwrap_or_else(new_id);
            // What came during a turn keeps its place in the copy of the turn's message.
            for part in &mut m.parts {
                if let Part::Message { id } = part
                    && let Some(new) = new_ids.get(&*id)
                {
                    id.clone_from(new);
                }
            }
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
            events.push(write_message(&mut tx, &m, false).await?.1);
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
}

pub(super) async fn insert_chat(tx: &mut SqliteConnection, owner: &str, chat: &protocol::Chat, now: i64) -> anyhow::Result<()> {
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
pub(super) async fn chat_changed(tx: &mut SqliteConnection, id: &str, running_turn: Option<String>) -> anyhow::Result<(protocol::Chat, ServerMsg)> {
    let r = sqlx::query(&format!("SELECT {CHAT_COLUMNS} FROM chats WHERE id = ?")).bind(id).fetch_one(&mut *tx).await?;
    let mut chat = chat_from(&r, running_turn);
    if r.get::<i64, _>(10) != 0 {
        chat.group = group_info(&mut *tx, id).await?;
    }
    let owner: String = r.get(CHAT_OWNER);
    let event = write_event(tx, Some(id), Some(&owner), |rev| ServerMsg::Chat { rev, chat: chat.clone() }).await?;
    Ok((chat, event))
}

/// What the clients read of a chat, from [`CHAT_COLUMNS`]; the group is added by the caller.
const CHAT_COLUMNS: &str = "id, title, bot, from_bot, routine, task, pinned, meeting, thread_of, (SELECT status FROM threads t WHERE t.chat = chats.id), group_chat, icon, on_top, snoozed_until, archived_at, owner, together, \
    CASE WHEN COALESCE(together, 1) = 1 AND group_chat = 0 AND owner = (SELECT b.owner FROM bots b WHERE b.id = chats.bot) THEN (SELECT json_group_array(person) FROM ( \
        SELECT s.person FROM bot_shares s WHERE s.bot = chats.bot AND EXISTS (SELECT 1 FROM people p WHERE p.removed_at IS NULL AND p.id <> chats.owner AND s.person IN (p.id, '*')) \
        UNION SELECT m.person FROM space_members m JOIN bots b ON b.group_id = m.space JOIN people p ON p.id = m.person AND p.removed_at IS NULL WHERE b.id = chats.bot AND m.person <> chats.owner)) END";

/// Of the chats `c` of a person with a bot, the main one: the first plain one, one not in the archive while there is one.
pub(super) const MAIN: &str = "c.routine IS NULL AND c.task IS NULL AND c.meeting IS NULL AND c.thread_of IS NULL AND c.from_bot IS NULL AND c.group_chat = 0
    AND c.id NOT IN (SELECT chat FROM routines) AND c.id NOT IN (SELECT chat FROM guest_chats)
    ORDER BY c.archived_at IS NOT NULL, c.created_at, c.rowid";

/// Where the owner is in [`CHAT_COLUMNS`].
const CHAT_OWNER: usize = 15;

fn chat_from(r: &sqlx::sqlite::SqliteRow, running_turn: Option<String>) -> protocol::Chat {
    let together = r.get::<Option<i64>, _>(16).map(|t| t != 0);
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
        together,
        owner: (together == Some(true)).then(|| r.get(CHAT_OWNER)),
        readers: r.get::<Option<String>, _>(17).and_then(|list| serde_json::from_str(&list).ok()).unwrap_or_default(),
    }
}

/// Who is in a group chat, as its members see it; none for a chat that is not one.
pub(crate) async fn group_info(conn: &mut SqliteConnection, chat: &str) -> anyhow::Result<Option<protocol::GroupInfo>> {
    let Some(owner) = sqlx::query("SELECT p.id, p.name, c.brief, c.group_routing FROM chats c JOIN people p ON p.id = c.owner WHERE c.id = ? AND c.group_chat = 1")
        .bind(chat)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };
    let brief = owner.get(2);
    let route = super::group_routing::read(owner.get(3));
    let owner = protocol::Person { id: owner.get(0), name: owner.get(1) };
    let bots: Vec<protocol::GroupBot> = sqlx::query("SELECT b.id, b.name, b.avatar, b.color FROM group_chat_bots g JOIN bots b ON b.id = g.bot WHERE g.chat = ? ORDER BY g.added_at, g.rowid")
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
    let connections = sqlx::query("SELECT c.id, c.name, c.catalog FROM group_chat_connections g JOIN connections c ON c.id = g.connection WHERE g.chat = ? ORDER BY c.created_at, c.id")
        .bind(chat)
        .fetch_all(&mut *conn)
        .await?
        .iter()
        .map(|r| protocol::GroupConnection { id: r.get(0), name: r.get(1), catalog: r.get(2) })
        .collect();
    // A lead taken out of the chat leads it no more.
    let route = route.map(|r| protocol::GroupRoute { lead: r.lead.filter(|l| bots.iter().any(|b| b.id == *l)), ..r });
    Ok(Some(protocol::GroupInfo { owner, bots, people, connections, brief, route }))
}

pub(super) fn pinned_of(json: Option<String>) -> Option<protocol::Quoted> {
    json.and_then(|j| serde_json::from_str(&j).ok())
}
