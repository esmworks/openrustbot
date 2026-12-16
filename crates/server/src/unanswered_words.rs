//! The words people wrote in a chat that nothing has answered yet, handed to the bot when the server starts again or
//! when a paused bot goes on.

use crate::hub::Hub;
use protocol::Part;
use sqlx::Row;

impl Hub {
    /// What people wrote in `chat` since `since` that nothing has answered yet, oldest first: who wrote it, its parts
    /// and its nonce. A turn took the saved messages up to the one it names, and words handed without their messages
    /// written before it started; words saved while a turn opened are not its own, though older than it. A turn cut by
    /// a restart is closed when the server starts again, after words that waited behind it, so its message does not
    /// count as their answer. Only a bot's message answers: the server's own lines (a retry, an account resting, a
    /// mark) answer nothing.
    pub async fn unanswered_since(&self, chat: &str, since: i64) -> anyhow::Result<Vec<(String, Vec<Part>, Option<String>)>> {
        let rows = sqlx::query(
            "SELECT p.author_id, p.parts, p.client_nonce FROM messages p WHERE p.chat = ? AND p.author_kind = 'person' AND p.created_at >= ?
               AND p.created_at > COALESCE((SELECT MAX(created_at) FROM messages WHERE chat = ? AND author_kind = 'bot' AND status != 'interrupted'), 0)
               AND p.created_at > COALESCE((SELECT MAX(started_at) FROM turns WHERE chat = ? AND took_through IS NULL), 0)
               AND NOT EXISTS (SELECT 1 FROM turns t JOIN messages m ON m.id = t.took_through
                               WHERE t.chat = p.chat AND (m.created_at, m.rowid) >= (p.created_at, p.rowid))
             ORDER BY p.created_at, p.rowid",
        )
        .bind(chat)
        .bind(since)
        .bind(chat)
        .bind(chat)
        .fetch_all(&self.read)
        .await?;
        Ok(rows.iter().map(|r| (r.get(0), serde_json::from_str(r.get::<&str, _>(1)).unwrap_or_default(), r.get(2))).collect())
    }
}
