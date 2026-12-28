//! How far each person has read each chat, so that what they read on one device is not new on another.

use super::*;

impl Hub {
    /// How far `person` has read the chats they opened.
    pub async fn reads(&self, person: &str) -> anyhow::Result<Vec<protocol::ChatRead>> {
        let rows = sqlx::query("SELECT chat, at FROM chat_reads WHERE person = ?").bind(person).fetch_all(&self.read).await?;
        Ok(rows.iter().map(|r| protocol::ChatRead { chat: r.get(0), at: r.get(1) }).collect())
    }

    /// `person` has read `chat` up to `at`. What was read stays read, so an earlier time, as from a device that was away,
    /// changes nothing and is told to no one; a time ahead of the server's would hide what is written until then.
    pub async fn set_read(&self, person: &str, chat: &str, at: i64) -> anyhow::Result<()> {
        let at = at.min(now_ms());
        let moved = sqlx::query(
            "INSERT INTO chat_reads (person, chat, at) VALUES (?, ?, ?)
             ON CONFLICT (person, chat) DO UPDATE SET at = excluded.at WHERE excluded.at > chat_reads.at",
        )
        .bind(person)
        .bind(chat)
        .bind(at)
        .execute(&mut *self.writer().await)
        .await?
        .rows_affected();
        if moved > 0 {
            self.announce(ServerMsg::ChatsRead { person: person.into(), reads: vec![protocol::ChatRead { chat: chat.into(), at }] });
        }
        Ok(())
    }
}
