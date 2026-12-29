//! Who is in a group chat: making one, changing its bots and people, and each bot's seat in it.

use super::{Hub, Seat, chat_changed, group_info, inner_live_turn, load_message, write_event};
use crate::{new_id, now_ms};
use protocol::{Author, ChatMessage, Part, ServerMsg};
use sqlx::Row;
use std::sync::Arc;

/// How many of a group chat's messages a person gets when they are added to it.
const HISTORY_FOR_NEW_MEMBER: i64 = 300;

impl Hub {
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
        self.change_group_members(chat, |_, _| (bots.to_vec(), people.to_vec())).await
    }

    /// Sets who is in a group chat as `change` makes it from who is in it now (its bots, then its people), read under
    /// the writer's lock: a change that read them before could undo another made meanwhile.
    async fn change_group_members(&self, chat: &str, change: impl FnOnce(&[String], &[String]) -> (Vec<String>, Vec<String>)) -> anyhow::Result<protocol::Chat> {
        let mut inner = self.inner.lock().await;
        let running_turn = inner_live_turn(&inner.live, chat);
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let now = now_ms();
        let had_bots: Vec<String> = sqlx::query_scalar("SELECT bot FROM group_chat_bots WHERE chat = ?").bind(chat).fetch_all(&mut *tx).await?;
        let had: Vec<String> = sqlx::query_scalar("SELECT person FROM group_chat_members WHERE chat = ?").bind(chat).fetch_all(&mut *tx).await?;
        let (bots, people) = change(&had_bots, &had);
        let (bots, people) = (bots.as_slice(), people.as_slice());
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
                events.push(write_event(&mut tx, Some(chat), None, |rev| ServerMsg::Message { rev, message, about: None, hushed: false }).await?);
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

    /// The group chats `person` is in, as their owner or a member.
    pub fn group_chats_of(&self, person: &str) -> Vec<String> {
        let owners = self.owners.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        owners.members.keys().filter(|c| owners.sees(person, c)).cloned().collect()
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
        let mut message = crate::posted::done(chat, Author::System, vec![Part::Text { text: text.into() }]);
        self.commit_message(&mut inner, &mut message).await?;
        Ok(message)
    }

    /// Saves a message written whole for a chat, such as a bot's answer brought from its desk.
    pub(crate) async fn add_posted(&self, mut message: ChatMessage) -> anyhow::Result<ChatMessage> {
        let mut inner = self.inner.lock().await;
        self.commit_message(&mut inner, &mut message).await?;
        Ok(message)
    }

    /// A member leaves a group chat: it is gone for them, as when the owner removes them.
    pub async fn leave_group_chat(&self, chat: &str, person: &str) -> anyhow::Result<()> {
        self.change_group_members(chat, |bots, people| (bots.to_vec(), people.iter().filter(|p| *p != person).cloned().collect())).await?;
        Ok(())
    }
}
