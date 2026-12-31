//! A chat's messages: writing, reacting to, deleting and rewinding them, and what a new session is told of them.

use super::*;

impl Hub {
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

    /// The words of `person`'s last `n` messages of their own in `chat`, oldest first: none sent with an ask key, whose
    /// words are someone else's (`asked_words`).
    pub async fn person_words(&self, chat: &str, person: &str, n: i64) -> anyhow::Result<Vec<String>> {
        let kept = crate::asked_words::not_sent_by_key_sql();
        let rows: Vec<String> = sqlx::query_scalar(&format!(
            "SELECT parts FROM messages WHERE chat = ? AND author_kind = 'person' AND author_id = ? AND {kept}
             ORDER BY created_at DESC, rowid DESC LIMIT ?",
        ))
        .bind(chat)
        .bind(person)
        .bind(n)
        .fetch_all(&self.read)
        .await?;
        Ok(rows.iter().rev().map(|p| plain_text(&serde_json::from_str::<Vec<Part>>(p).unwrap_or_default())).filter(|t| !t.trim().is_empty()).collect())
    }

    /// Whether a file still has these bytes.
    pub async fn file_bytes_used(&self, sha256: &str) -> anyhow::Result<bool> {
        // EXISTS stops at the first row; a count reads every file with these bytes.
        Ok(sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM files WHERE sha256 = ?)").bind(sha256).fetch_one(&self.read).await?)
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
        let event = write_event(&mut tx, Some(&message.chat), None, |rev| ServerMsg::Message { rev, message: message.clone(), about: None, hushed: false }).await?;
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
            "SELECT m.author_kind, COALESCE(m.author_id = CASE m.author_kind WHEN 'person' THEN c.owner ELSE c.bot END, 0), COALESCE(b.name, p.name), m.text, m.parts FROM (
                SELECT author_kind, author_id, text, parts, created_at, id FROM messages WHERE chat = ? AND author_kind <> 'system'
                  AND (text <> '' OR (author_kind = 'bot' AND author_id = (SELECT bot FROM chats WHERE id = ?) AND parts LIKE '%\"kind\":\"tool\"%'))
                  AND rowid > COALESCE((SELECT m.rowid FROM chats c JOIN messages m ON m.id = c.fresh_from WHERE c.id = ?), 0)
                ORDER BY created_at DESC, id DESC LIMIT ?
             ) m JOIN chats c ON c.id = ?
             LEFT JOIN bots b ON m.author_kind = 'bot' AND b.id = m.author_id
             LEFT JOIN people p ON m.author_kind = 'person' AND c.together = 1 AND p.id = m.author_id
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
                    _ if own == 0 && name.is_some() => Who::Other(name.unwrap_or_default()),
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
        let by = Author::Bot { id: author.id.clone(), name: author.name.clone() };
        let mut message = crate::posted::done(chat, by, vec![Part::Text { text: text.into() }]);
        self.commit_message(&mut inner, &mut message).await?;
        Ok(message)
    }

    /// A message of the bot's with one file in it, such as a picture it took.
    pub async fn add_bot_file(&self, chat: &str, author: &protocol::Bot, file: &protocol::FileInfo) -> anyhow::Result<ChatMessage> {
        let mut inner = self.inner.lock().await;
        let by = Author::Bot { id: author.id.clone(), name: author.name.clone() };
        let file = Part::File { id: file.id.clone(), name: file.name.clone(), mime: file.mime.clone(), size: file.size };
        let mut message = crate::posted::done(chat, by, vec![file]);
        self.commit_message(&mut inner, &mut message).await?;
        Ok(message)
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

    /// Saves a message with its change-log entry in one transaction, then broadcasts it. It is dated after the chat's
    /// last message (see [`after_last`]).
    pub(super) async fn commit_message(&self, inner: &mut Inner, message: &mut ChatMessage) -> anyhow::Result<u64> {
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        after_last(&mut tx, message).await?;
        let (rev, event) = write_message(&mut tx, message, false).await?;
        // The turn's own message is saved when it ends, after all that came meanwhile: only its parts can say what it
        // had written by now. In the same transaction, so a restart does not lose the place.
        let mut placed = None;
        if let Some(l) = inner.live.get_mut(&message.chat) {
            let mut parts = l.parts.clone();
            if protocol::turn_parts::place(&mut parts, &message.id) {
                sqlx::query("UPDATE turns SET parts = ? WHERE id = ?").bind(serde_json::to_string(&parts)?).bind(&l.turn).execute(&mut *tx).await?;
                placed = Some((l, parts));
            }
        }
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        if let Some((l, parts)) = placed {
            l.parts = parts;
            l.saved_at = Instant::now();
            let _ = self.tx.send(Arc::new(ServerMsg::TurnPlaced { chat: message.chat.clone(), turn: l.turn.clone(), message: message.id.clone() }));
        }
        Ok(rev)
    }
}

/// Dates a new message no earlier than just after the chat's last one: a clock that was set ahead and then put right
/// would otherwise sort what is written now above what was written before. Copies and imports keep their own times.
pub(super) async fn after_last(tx: &mut SqliteConnection, message: &mut ChatMessage) -> anyhow::Result<()> {
    let last: Option<i64> = sqlx::query_scalar("SELECT max(created_at) FROM messages WHERE chat = ?").bind(&message.chat).fetch_one(&mut *tx).await?;
    if let Some(last) = last {
        message.created_at = message.created_at.max(last + 1);
    }
    Ok(())
}

/// Whether a bot's message is no news for the person, whose apps then make no notice of it. What a bot writes to another
/// is not: the person hears of what comes of it. Nor is what is said at a desk, which is told of where the person reads
/// it, in the group chat, or a trial's answer, which is read on the routine's page, or the bot's for its cases. The answer of a turn that was
/// `hushed` is not either, though its failure is: a bot that only sent its message hears nothing of it.
async fn is_hushed(tx: &mut SqliteConnection, message: &ChatMessage, hushed: bool) -> anyhow::Result<bool> {
    let Author::Bot { id: bot, .. } = &message.author else { return Ok(false) };
    if hushed && message.status == MessageStatus::Done {
        return Ok(true);
    }
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM chats WHERE id = ?1 AND from_bot = ?2)
             OR EXISTS (SELECT 1 FROM group_chat_bots WHERE desk = ?1)
             OR EXISTS (SELECT 1 FROM routines WHERE trial_chat = ?1)
             OR EXISTS (SELECT 1 FROM bot_case_chats WHERE chat = ?1)",
    )
    .bind(&message.chat)
    .bind(bot)
    .fetch_one(&mut *tx)
    .await?)
}

/// Writes a message, its change-log entry and its search row; `hushed` when it ends a turn that was ([`Hub::hush`]).
/// The caller commits and broadcasts.
pub(super) async fn write_message(tx: &mut SqliteConnection, message: &ChatMessage, hushed: bool) -> anyhow::Result<(u64, ServerMsg)> {
    let hushed = is_hushed(tx, message, hushed).await?;
    let about = match &message.turn {
        Some(turn) if matches!(message.author, Author::Bot { .. }) => {
            let routine: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM routine_run_turns WHERE turn = ?)").bind(turn).fetch_one(&mut *tx).await?;
            Some(if routine { protocol::NoticeKind::Routine } else { protocol::NoticeKind::Reply })
        }
        _ => None,
    };
    let event = write_event(tx, Some(&message.chat), None, |rev| ServerMsg::Message { rev, message: message.clone(), about, hushed }).await?;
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
    crate::step_search::keep(tx, &message.id, &message.parts).await?;
    Ok((rev as u64, event))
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
    // A fork's copies name the turns of the chat they came from, whose words are that chat's to keep.
    sqlx::query("UPDATE turns SET parts = '[]' WHERE status != 'running' AND chat = ? AND id IN (SELECT turn FROM messages WHERE turn IS NOT NULL AND id IN (SELECT value FROM json_each(?)))")
        .bind(chat)
        .bind(&list)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM messages_fts WHERE message IN (SELECT value FROM json_each(?))").bind(&list).execute(&mut *tx).await?;
    crate::step_search::forget(tx, &list).await?;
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

/// Who wrote a line of a chat told to a new session: the person, the chat's own bot, or another bot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Who {
    Person,
    /// Someone else the chat is shared with, by name.
    Other(String),
    Me,
    Bot(String),
}

impl Who {
    /// How the new session reads them.
    pub fn told(&self) -> String {
        match self {
            Who::Person => "Person".to_owned(),
            Who::Other(name) => format!("{name}, whom the person shares this chat with"),
            Who::Me => "You".to_owned(),
            Who::Bot(name) => format!("The bot {name}"),
        }
    }
}

/// The first `max` characters of `text` on one line, with an ellipsis when cut.
pub(crate) fn excerpt(text: &str, max: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max {
        return line;
    }
    let mut out: String = line.chars().take(max).collect();
    out.push('…');
    out
}

pub(super) async fn load_message(conn: &mut SqliteConnection, id: &str) -> anyhow::Result<ChatMessage> {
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
