//! Taking a bot out of the database for good, once its chats and routines are gone.

use super::{Hub, chat_changed, inner_live_turn, write_event};
use protocol::ServerMsg;
use std::sync::Arc;

impl Hub {
    /// The chats that go with `bot`, each with its owner: everyone's own with it, those bots wrote to each other in
    /// where it is one of the two, and the group chats no other bot is in.
    pub async fn chats_going_with(&self, bot: &str) -> anyhow::Result<Vec<(String, String)>> {
        Ok(sqlx::query_as(
            "SELECT owner, id FROM chats c WHERE c.group_chat = 0 AND (c.bot = ?1 OR c.from_bot = ?1)
                OR c.group_chat = 1 AND (c.bot = ?1 OR EXISTS (SELECT 1 FROM group_chat_bots g WHERE g.chat = c.id AND g.bot = ?1))
                   AND NOT EXISTS (SELECT 1 FROM group_chat_bots g WHERE g.chat = c.id AND g.bot != ?1)
             ORDER BY owner, id",
        )
        .bind(bot)
        .fetch_all(&self.read)
        .await?)
    }

    /// The group chats `bot` is in.
    pub async fn rooms_of(&self, bot: &str) -> anyhow::Result<Vec<String>> {
        Ok(sqlx::query_scalar("SELECT chat FROM group_chat_bots WHERE bot = ? UNION SELECT id FROM chats WHERE bot = ? AND group_chat = 1").bind(bot).bind(bot).fetch_all(&self.read).await?)
    }

    /// Deletes `bot` with what is kept only for it. Its chats ([`Hub::chats_going_with`]), routines and tasks are dealt
    /// with before: one still there refuses the whole change. The group chats it was in go on with their other bots and
    /// keep what it said. What was spent through it stays in the usage, as do the pages it made for a person.
    pub async fn delete_bot(&self, bot: &str) -> anyhow::Result<()> {
        let rooms = self.rooms_of(bot).await?;
        let mut inner = self.inner.lock().await;
        let rooms: Vec<(String, Option<String>)> = rooms.into_iter().map(|room| (inner_live_turn(&inner.live, &room), room)).map(|(turn, room)| (room, turn)).collect();
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        sqlx::query("DELETE FROM group_chat_bots WHERE bot = ?").bind(bot).execute(&mut *tx).await?;
        // The row of a group chat names one of its bots; another of them takes the place.
        sqlx::query(
            "UPDATE chats SET bot = (SELECT g.bot FROM group_chat_bots g WHERE g.chat = chats.id ORDER BY g.added_at, g.rowid LIMIT 1)
             WHERE bot = ? AND group_chat = 1 AND EXISTS (SELECT 1 FROM group_chat_bots g WHERE g.chat = chats.id)",
        )
        .bind(bot)
        .execute(&mut *tx)
        .await?;
        // What it said in them is in their messages; the turns only served while it could go on.
        sqlx::query("DELETE FROM turns WHERE bot = ?").bind(bot).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM notes_fts WHERE note IN (SELECT id FROM notes WHERE bot = ?)").bind(bot).execute(&mut *tx).await?;
        // Tables that name a bot without a foreign key, so nothing else takes these rows out.
        for table in ["bot_places", "bot_waits", "whatsapp_talk", "note_history", "memory_tidies", "routine_ideas_declined", "library_placements"] {
            sqlx::query(&format!("DELETE FROM {table} WHERE bot = ?")).bind(bot).execute(&mut *tx).await?;
        }
        // The change log holds the bot as it was at each change, its instructions included.
        sqlx::query(
            "DELETE FROM events WHERE chat IS NULL
                AND (payload LIKE '{\"type\":\"bot\",%' AND json_extract(payload, '$.bot.id') = ?1
                     OR payload LIKE '{\"type\":\"routine\",%' AND json_extract(payload, '$.routine.bot') = ?1)",
        )
        .bind(bot)
        .execute(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM bots WHERE id = ?").bind(bot).execute(&mut *tx).await?;
        let mut events = vec![];
        for (room, turn) in rooms {
            events.push(chat_changed(&mut tx, &room, turn).await?.1);
        }
        // Every client takes a bot it may no longer use out of its list on this, those from before bots could be
        // deleted too.
        events.push(write_event(&mut tx, None, None, |rev| ServerMsg::BotUnshared { rev, id: bot.to_owned() }).await?);
        tx.commit().await?;
        {
            let mut owners = self.owners.write().unwrap_or_else(std::sync::PoisonError::into_inner);
            owners.bots.remove(bot);
            owners.shares.remove(bot);
            owners.space_bots.remove(bot);
        }
        for event in events {
            let _ = self.tx.send(Arc::new(event));
        }
        Ok(())
    }
}
