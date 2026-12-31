//! A chat's running turn: starting it, saving what it writes as it streams, and ending it, also when a restart cut it.

use super::*;

impl Hub {
    /// Whether a turn of `chat` is running now.
    pub async fn running(&self, chat: &str) -> bool {
        self.inner.lock().await.live.contains_key(chat)
    }

    /// Opens a turn: saved as running, so a restart finds and closes it. `took` are the saved messages whose words it
    /// takes; the newest of them marks where its words end (`unanswered_since`).
    pub async fn start_turn(&self, chat: &ChatRow, took: &[String]) -> anyhow::Result<String> {
        let mut inner = self.inner.lock().await;
        let turn = new_id();
        sqlx::query(
            "INSERT INTO turns (id, chat, bot, status, started_at, took_through) VALUES (?, ?, ?, 'running', ?,
               (SELECT id FROM messages WHERE id IN (SELECT value FROM json_each(?)) ORDER BY created_at DESC, rowid DESC LIMIT 1))",
        )
        .bind(&turn)
        .bind(&chat.id)
        .bind(&chat.bot.id)
        .bind(now_ms())
        .bind(serde_json::to_string(took)?)
        .execute(&mut inner.conn)
        .await?;
        inner.live.insert(
            chat.id.clone(),
            Live { turn: turn.clone(), bot: chat.bot.clone(), parts: vec![], saved_at: Instant::now(), hushed: false, summing_up: false },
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

    /// The chats a turn of `bot` runs in now.
    pub async fn running_chats(&self, bot: &str) -> Vec<String> {
        self.inner.lock().await.live.iter().filter(|(_, l)| l.bot.id == bot).map(|(chat, _)| chat.clone()).collect()
    }

    /// Whether a turn of a bot on `engine` runs now, in another chat than `besides`.
    pub async fn runs_on(&self, engine: &str, besides: Option<&str>) -> bool {
        self.inner.lock().await.live.iter().any(|(chat, l)| l.bot.engine.as_deref() == Some(engine) && besides != Some(chat.as_str()))
    }

    /// Whether a bot works now in the project folder `dir`, in one inside it or around it, in another chat than `besides`.
    pub async fn works_in(&self, dir: &std::path::Path, besides: &str) -> bool {
        let near = |b: &protocol::Bot| b.project_dir.as_deref().filter(|d| !d.is_empty()).map(std::path::Path::new).is_some_and(|d| d.starts_with(dir) || dir.starts_with(d));
        self.inner.lock().await.live.iter().any(|(chat, l)| besides != chat && near(&l.bot))
    }

    /// The id of the chat's running turn, if one runs.
    pub async fn running_turn(&self, chat: &str) -> Option<String> {
        self.inner.lock().await.live.get(chat).map(|l| l.turn.clone())
    }

    /// Keeps the person's phones and computers from telling of the answer the chat's running turn writes: it is for
    /// another bot, leaves the chat, or is not yet the end of the work.
    pub(crate) async fn hush(&self, chat: &str) {
        if let Some(live) = self.inner.lock().await.live.get_mut(chat) {
            live.hushed = true;
        }
    }

    /// The chats a turn runs in now, each with the turn's bot.
    pub(crate) async fn turns_now(&self) -> Vec<(String, String)> {
        self.inner.lock().await.live.iter().map(|(chat, l)| (chat.clone(), l.bot.id.clone())).collect()
    }

    pub async fn text(&self, chat: &str, text: &str) -> anyhow::Result<()> {
        self.add_text(chat, text, true).await
    }

    /// Adds to the running turn's answer without sending it to the apps: words that the turn's end takes out again.
    pub async fn unshown_text(&self, chat: &str, text: &str) -> anyhow::Result<()> {
        self.add_text(chat, text, false).await
    }

    /// The chat's running turn and what it wrote and did so far, if one runs.
    pub async fn live_parts(&self, chat: &str) -> Option<(String, Vec<Part>)> {
        self.inner.lock().await.live.get(chat).map(|l| (l.turn.clone(), l.parts.clone()))
    }

    async fn add_text(&self, chat: &str, text: &str, shown: bool) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        let Inner { conn, live, .. } = &mut *inner;
        let Some(l) = live.get_mut(chat) else { return Ok(()) };
        close_thought(&mut l.parts, now_ms());
        protocol::turn_parts::add_words(&mut l.parts, text);
        if shown {
            l.summing_up = false;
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
        l.summing_up = false;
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
                // A step begun before may end while the conversation is summed up; a new one says that is over.
                l.summing_up = false;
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
                Part::Thought { .. } | Part::Message { .. } => true,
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
        let message = bot_message(chat, &live.turn, &live.bot, live.parts, status, error);
        self.save_unsaved(&mut inner).await;
        if let Err(e) = self.close_turn(&mut inner, &live.turn, &message, live.hushed).await {
            inner.unsaved.push((live.turn, message, 1, live.hushed));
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
        for (turn, message, tries, hushed) in std::mem::take(&mut inner.unsaved) {
            match self.close_turn(inner, &turn, &message, hushed).await {
                Ok(()) => tracing::info!(turn, "saved the end of a turn that could not be saved before"),
                Err(e) if tries + 1 >= UNSAVED_TRIES => tracing::error!(turn, "giving up saving the end of a turn: {e:#}"),
                Err(e) => {
                    tracing::warn!(turn, "the end of a turn still cannot be saved: {e:#}");
                    left.push((turn, message, tries + 1, hushed));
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
            self.close_turn(&mut inner, &turn, &message, false).await?;
        }
        for event in expire_cards(&mut inner.conn, None).await? {
            let _ = self.tx.send(Arc::new(event));
        }
        Ok(rows.len())
    }

    /// Puts a part that stands once under the reply (the answers the bot offers, what the turn did) in the chat's
    /// running turn, in place of one of its kind put before; false when no turn runs there.
    pub async fn put_part(&self, chat: &str, part: Part) -> anyhow::Result<bool> {
        let mut inner = self.inner.lock().await;
        let Inner { live, conn, .. } = &mut *inner;
        let Some(l) = live.get_mut(chat) else { return Ok(false) };
        let mut parts: Vec<Part> = l.parts.iter().filter(|p| std::mem::discriminant(*p) != std::mem::discriminant(&part)).cloned().collect();
        parts.push(part);
        sqlx::query("UPDATE turns SET parts = ? WHERE id = ?").bind(serde_json::to_string(&parts)?).bind(&l.turn).execute(&mut *conn).await?;
        l.parts = parts;
        l.saved_at = Instant::now();
        Ok(true)
    }

    /// Ends a turn with its bot message in one transaction, so a turn is never closed without its message.
    pub(super) async fn close_turn(&self, inner: &mut Inner, turn: &str, message: &ChatMessage, hushed: bool) -> anyhow::Result<()> {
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
        let (_, event) = write_message(&mut tx, message, hushed).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(())
    }
}

/// A running turn's parts are saved at most this often while text streams; tool events save at once.
const SAVE_EVERY: Duration = Duration::from_secs(1);

/// How many times the end of a turn is tried before it is given up (a restart closes its turn).
const UNSAVED_TRIES: u32 = 150;

pub(super) async fn save_parts(conn: &mut SqliteConnection, live: &mut Live) -> anyhow::Result<()> {
    sqlx::query("UPDATE turns SET parts = ? WHERE id = ?")
        .bind(serde_json::to_string(&live.parts)?)
        .bind(&live.turn)
        .execute(conn)
        .await?;
    live.saved_at = Instant::now();
    Ok(())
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

/// The message a turn ends with, however it ends: as the bot finished it, or cut by a restart or a task that died.
pub(super) fn bot_message(chat: &str, turn: &str, bot: &protocol::Bot, parts: Vec<Part>, status: MessageStatus, error: Option<String>) -> ChatMessage {
    // A bot's private line never stays in what it wrote, whoever reads the chat (`canary`), nor in a turn that was cut
    // before it ended, whose saved parts were never scrubbed.
    let scrub = |t: String| if crate::canary::has_any(&t) { crate::canary::scrub(&t) } else { t };
    let mut parts: Vec<Part> = parts
        .into_iter()
        .map(|p| match p {
            Part::Text { text } => Part::Text { text: scrub(text) },
            Part::Thought { text, started_at, ended_at } => Part::Thought { text: scrub(text), started_at, ended_at },
            Part::Tool { id, name, status, title, error } => Part::Tool { id, name, status, title: title.map(scrub), error },
            other => other,
        })
        .collect();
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

pub(super) fn plain_text(parts: &[Part]) -> String {
    parts
        .iter()
        .filter_map(|p| match p {
            Part::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn status_str(s: MessageStatus) -> &'static str {
    match s {
        MessageStatus::Done => "done",
        MessageStatus::Stopped => "stopped",
        MessageStatus::Interrupted => "interrupted",
        MessageStatus::Failed => "failed",
        MessageStatus::Unknown => "unknown",
    }
}
