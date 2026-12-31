//! Bots, their groups and the places a person gives them, and who may use a bot.

use super::*;

impl Hub {
    /// What `person` may do with `bot`; none when it is neither theirs nor shared with them.
    pub fn use_of(&self, person: &str, bot: &str) -> Option<Use> {
        self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner).use_of(person, bot)
    }

    /// Replaces who a bot is shared with. Those who lose it learn so; their own chats with it stay.
    pub async fn set_shares(&self, bot: &str, shares: &[(String, ShareLevel)]) -> anyhow::Result<protocol::Bot> {
        let mut inner = self.inner.lock().await;
        let now = now_ms();
        let theirs = [bot.to_owned()];
        let readers = self.readers(&mut inner.conn, &theirs).await?;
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
        self.tell_readers(&mut inner, &theirs, readers).await?;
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

    /// When `bot` was paused; none while it works.
    pub async fn paused_at(&self, bot: &str) -> anyhow::Result<Option<i64>> {
        Ok(sqlx::query_scalar("SELECT paused_at FROM bots WHERE id = ?").bind(bot).fetch_optional(&self.read).await?.flatten())
    }

    /// Makes a bot and its first chat.
    pub async fn create_bot(&self, owner: &str, new: &protocol::CreateBot, engine: &str) -> anyhow::Result<protocol::Created> {
        self.create_bot_as(owner, new, engine, None, false).await
    }

    /// As [`Self::create_bot`], on the added account `account` when it names one; `assistant` for the one the person
    /// always has.
    pub async fn create_bot_as(&self, owner: &str, new: &protocol::CreateBot, engine: &str, account: Option<String>, assistant: bool) -> anyhow::Result<protocol::Created> {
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
            account,
            assistant,
            ..Default::default()
        };
        let chat = protocol::Chat { id: new_id(), title: bot.name.clone(), bot: bot.id.clone(), ..Default::default() };
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        sqlx::query(
            "INSERT INTO bots (id, owner, name, engine, group_id, avatar, color, description, instructions, model, account, assistant, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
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
        .bind(&bot.account)
        .bind(assistant)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        crate::bot_versions::keep(&mut tx, &bot.id).await?;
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

    /// Makes a bot its owner's assistant, named and described in their language, and its first chat, which carries the
    /// name it was made with, too.
    pub async fn make_assistant(&self, id: &str, name: &str, description: &str) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        sqlx::query("UPDATE bots SET assistant = 1, name = ?, description = ? WHERE id = ?").bind(name).bind(description).bind(id).execute(&mut *tx).await?;
        crate::bot_versions::keep(&mut tx, id).await?;
        sqlx::query("UPDATE chats SET title = ? WHERE bot = ? AND title = ?").bind(name).bind(id).bind(crate::assistant::FIRST_NAME).execute(&mut *tx).await?;
        let row = sqlx::query(&format!("SELECT b.owner, {BOT_COLUMNS} FROM bots b WHERE b.id = ?")).bind(id).fetch_one(&mut *tx).await?;
        let owner: String = row.get(0);
        let bot = bot_from(&row, 1, self.every_computer());
        let event = write_event(&mut tx, None, Some(&owner), |rev| ServerMsg::Bot { rev, bot }).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(())
    }

    /// Whether anything was ever said in one of the bot's own chats.
    pub async fn talked_with(&self, id: &str) -> anyhow::Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM messages m JOIN chats c ON c.id = m.chat WHERE c.bot = ?)").bind(id).fetch_one(&self.read).await?)
    }

    /// Changes the fields given; an empty string clears an optional field.
    pub async fn update_bot(&self, id: &str, change: &protocol::UpdateBot) -> anyhow::Result<protocol::Bot> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        crate::bot_versions::check(&mut tx, id).await?;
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
                crate::routine_model::fit_to_engine(&mut tx, id, engine).await?;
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
        if let Some(reviewer) = &change.reviewer {
            sqlx::query("UPDATE bots SET reviewer = ? WHERE id = ?").bind(Some(reviewer.as_str()).filter(|r| !r.is_empty())).bind(id).execute(&mut *tx).await?;
        }
        if let Some(account) = &change.account {
            sqlx::query("UPDATE bots SET account = ? WHERE id = ?").bind(Some(account.as_str()).filter(|a| !a.is_empty())).bind(id).execute(&mut *tx).await?;
        }
        if let Some(backups) = &change.backup_accounts {
            sqlx::query("UPDATE bots SET backup_accounts = ? WHERE id = ?").bind(serde_json::to_string(backups)?).bind(id).execute(&mut *tx).await?;
        }
        if let Some(left) = change.backup_at_left {
            sqlx::query("UPDATE bots SET backup_at_left = ? WHERE id = ?").bind(Some(i64::from(left)).filter(|l| *l > 0)).bind(id).execute(&mut *tx).await?;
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
        crate::bot_versions::keep(&mut tx, id).await?;
        let row = sqlx::query(&format!("SELECT b.owner, {BOT_COLUMNS} FROM bots b WHERE b.id = ?")).bind(id).fetch_one(&mut *tx).await?;
        let owner: String = row.get(0);
        let bot = bot_from(&row, 1, self.every_computer());
        let mut events = vec![write_event(&mut tx, None, Some(&owner), |rev| ServerMsg::Bot { rev, bot: bot.clone() }).await?];
        let theirs = [id.to_owned()];
        let readers = self.readers(&mut tx, &theirs).await?;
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
        self.tell_readers(&mut inner, &theirs, readers).await?;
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

    /// Keeps `places` for `person`, in one change; bots not named keep theirs. Their assistant stays among the pinned,
    /// whatever an app asks.
    pub async fn set_places(&self, person: &str, places: &[protocol::BotPlace]) -> anyhow::Result<Vec<protocol::BotPlace>> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let assistant: Option<String> = sqlx::query_scalar("SELECT id FROM bots WHERE owner = ? AND assistant = 1").bind(person).fetch_optional(&mut *tx).await?;
        let places: Vec<protocol::BotPlace> =
            places.iter().map(|p| protocol::BotPlace { pinned: p.pinned || assistant.as_ref() == Some(&p.bot), ..p.clone() }).collect();
        for place in &places {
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
            write_event(&mut tx, None, Some(person), |rev| ServerMsg::Places { rev, person: person.into(), places: places.clone() }).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(places)
    }

    /// Removes a group; its bots become ungrouped, each with a `bot` event.
    pub async fn delete_group(&self, id: &str) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let owner: String = sqlx::query_scalar("SELECT owner FROM groups WHERE id = ?").bind(id).fetch_one(&mut *tx).await?;
        let rows = sqlx::query(&format!("SELECT {BOT_COLUMNS} FROM bots b WHERE b.group_id = ?")).bind(id).fetch_all(&mut *tx).await?;
        let theirs: Vec<String> = rows.iter().map(|r| r.get(0)).collect();
        let readers = self.readers(&mut tx, &theirs).await?;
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
        self.tell_readers(&mut inner, &theirs, readers).await?;
        Ok(())
    }
}

pub(super) const BOT_COLUMNS: &str = "b.id, b.name, b.group_id, b.avatar, b.instructions, b.model, b.engine, b.archived_at, b.owner,
    (SELECT json_group_array(json_object('person', NULLIF(s.person, '*'), 'level', s.level)) FROM bot_shares s WHERE s.bot = b.id),
    b.color, b.description, b.paused_at, b.effort, b.browser, b.computer, b.computer_image, b.approval,
    (SELECT json_group_array(pattern) FROM (SELECT pattern FROM approval_rules WHERE bot = b.id AND kind = 'allow' ORDER BY position)),
    (SELECT json_group_array(pattern) FROM (SELECT pattern FROM approval_rules WHERE bot = b.id AND kind = 'ask' ORDER BY position)),
    b.project_dir, b.voice,
    b.instructions_url, b.instructions_checked_at, b.instructions_error, b.instructions_pending, b.reviewer,
    b.account, b.backup_accounts, b.browser_profile, b.locked_dirs,
    (SELECT json_group_array(pattern) FROM (SELECT pattern FROM approval_rules WHERE bot = b.id AND kind = 'block' ORDER BY position)),
    b.folder_only, b.assistant, b.backup_at_left";

/// A bot from the thirty-five columns of [`BOT_COLUMNS`], starting at `at`.
pub(super) fn bot_from(r: &sqlx::sqlite::SqliteRow, at: usize, every_computer: bool) -> protocol::Bot {
    protocol::Bot {
        id: r.get(at),
        name: r.get(at + 1),
        group: r.get(at + 2),
        avatar: r.get(at + 3),
        instructions: r.get(at + 4),
        model: r.get(at + 5),
        engine: Some(r.get(at + 6)),
        archived: r.get::<Option<i64>, _>(at + 7).map(|_| true),
        owner: Some(r.get(at + 8)),
        shares: serde_json::from_str(r.get::<&str, _>(at + 9)).unwrap_or_default(),
        color: r.get(at + 10),
        description: r.get(at + 11),
        paused: r.get::<Option<i64>, _>(at + 12).map(|_| true),
        effort: r.get(at + 13),
        browser: (r.get::<i64, _>(at + 14) != 0).then_some(true),
        computer: (every_computer || r.get::<i64, _>(at + 15) != 0).then_some(true),
        computer_image: r.get::<Option<String>, _>(at + 16).filter(|i| !i.is_empty()),
        approval: Some(r.get::<String, _>(at + 17)).filter(|a| a == "ask" || a == "plan" || a == crate::approval_judge::MODE),
        allow_rules: serde_json::from_str(r.get::<&str, _>(at + 18)).unwrap_or_default(),
        ask_rules: serde_json::from_str(r.get::<&str, _>(at + 19)).unwrap_or_default(),
        project_dir: r.get::<Option<String>, _>(at + 20).filter(|d| !d.is_empty()),
        voice: r.get::<Option<String>, _>(at + 21).filter(|v| !v.is_empty()),
        instructions_doc: r.get::<Option<String>, _>(at + 22).filter(|u| !u.is_empty()).map(|url| protocol::InstructionsDoc {
            url,
            checked_at: r.get(at + 23),
            error: r.get(at + 24),
            pending: r.get(at + 25),
        }),
        reviewer: r.get::<Option<String>, _>(at + 26).filter(|m| !m.is_empty()),
        account: r.get::<Option<String>, _>(at + 27).filter(|a| !a.is_empty()),
        backup_accounts: serde_json::from_str(r.get::<&str, _>(at + 28)).unwrap_or_default(),
        browser_profile: r.get::<Option<String>, _>(at + 29).filter(|p| !p.is_empty()),
        locked_dirs: serde_json::from_str(r.get::<&str, _>(at + 30)).unwrap_or_default(),
        block_rules: serde_json::from_str(r.get::<&str, _>(at + 31)).unwrap_or_default(),
        folder_only: r.get::<i64, _>(at + 32) != 0,
        assistant: r.get::<i64, _>(at + 33) != 0,
        backup_at_left: r.get::<Option<i64>, _>(at + 34).and_then(|l| u8::try_from(l).ok()),
    }
}

impl Hub {
    pub(super) fn every_computer(&self) -> bool {
        self.every_bot_has_a_computer.load(std::sync::atomic::Ordering::Relaxed)
    }
}
