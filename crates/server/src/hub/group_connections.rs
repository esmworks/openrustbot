//! Which of its owner's connections a group chat's bots may use while others are in it (`group_chats::connections`).

use super::{Hub, chat_changed, inner_live_turn};
use std::sync::Arc;

impl Hub {
    /// Opens `connections`, which the caller has checked are the owner's, to a group chat, in place of those before. One that
    /// stays open keeps what was allowed always.
    pub async fn set_group_connections(&self, chat: &str, connections: &[String]) -> anyhow::Result<protocol::Chat> {
        let mut inner = self.inner.lock().await;
        let running_turn = inner_live_turn(&inner.live, chat);
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        sqlx::query("DELETE FROM group_chat_connections WHERE chat = ? AND connection NOT IN (SELECT value FROM json_each(?))")
            .bind(chat)
            .bind(serde_json::to_string(connections)?)
            .execute(&mut *tx)
            .await?;
        for connection in connections {
            sqlx::query("INSERT OR IGNORE INTO group_chat_connections (chat, connection) VALUES (?, ?)").bind(chat).bind(connection).execute(&mut *tx).await?;
        }
        let (made, event) = chat_changed(&mut tx, chat, running_turn).await?;
        tx.commit().await?;
        let _ = self.tx.send(Arc::new(event));
        Ok(made)
    }

    /// Whether the owner opened the connection to the group chat.
    pub async fn group_connection_open(&self, chat: &str, connection: &str) -> anyhow::Result<bool> {
        Ok(sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM group_chat_connections WHERE chat = ? AND connection = ?)").bind(chat).bind(connection).fetch_one(&self.read).await?)
    }

    /// The tools of the connections open to the group chat that its owner allowed always there.
    pub async fn group_allowed(&self, chat: &str) -> anyhow::Result<Vec<String>> {
        Ok(sqlx::query_scalar("SELECT j.value FROM group_chat_connections g, json_each(g.allowed) j WHERE g.chat = ?").bind(chat).fetch_all(&self.read).await?)
    }

    /// Allows `tool` of the owner's connection `slug` always in the group chat, while the connection stays open to it.
    pub async fn allow_in_group(&self, chat: &str, slug: &str, tool: &str) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE group_chat_connections SET allowed = json_insert(allowed, '$[#]', ?1)
             WHERE chat = ?2 AND connection IN (SELECT n.id FROM connections n JOIN chats c ON c.owner = n.owner WHERE c.id = ?2 AND n.slug = ?3)",
        )
        .bind(tool)
        .bind(chat)
        .bind(slug)
        .execute(&mut *self.writer().await)
        .await?;
        Ok(())
    }

    /// The group chats the connection is open to.
    pub async fn group_chats_with(&self, connection: &str) -> anyhow::Result<Vec<String>> {
        Ok(sqlx::query_scalar("SELECT chat FROM group_chat_connections WHERE connection = ?").bind(connection).fetch_all(&self.read).await?)
    }

    /// Tells the people in `chats` of them again, after a connection open there was renamed or removed: its name shows
    /// among those the chat's bots may use.
    pub async fn tell_group_chats(&self, chats: &[String]) -> anyhow::Result<()> {
        for chat in chats {
            let mut inner = self.inner.lock().await;
            let running_turn = inner_live_turn(&inner.live, chat);
            let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
            let (_, event) = chat_changed(&mut tx, chat, running_turn).await?;
            tx.commit().await?;
            let _ = self.tx.send(Arc::new(event));
        }
        Ok(())
    }
}
