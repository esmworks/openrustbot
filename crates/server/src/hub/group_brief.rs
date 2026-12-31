//! What a group chat is about, in its owner's words (`group_chats::brief`).

use super::{Hub, chat_changed, inner_live_turn};
use std::sync::Arc;

impl Hub {
    pub async fn group_brief(&self, chat: &str) -> anyhow::Result<Option<String>> {
        Ok(sqlx::query_scalar("SELECT brief FROM chats WHERE id = ?").bind(chat).fetch_optional(&self.read).await?.flatten())
    }

    /// Keeps `brief`, or none, for a group chat and tells everyone in it. Gives whether it differs from the one before.
    pub async fn set_group_brief(&self, chat: &str, brief: Option<&str>) -> anyhow::Result<(protocol::Chat, bool)> {
        let mut inner = self.inner.lock().await;
        let running_turn = inner_live_turn(&inner.live, chat);
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let changed = sqlx::query("UPDATE chats SET brief = ?1 WHERE id = ?2 AND brief IS NOT ?1").bind(brief).bind(chat).execute(&mut *tx).await?.rows_affected() > 0;
        let (made, event) = chat_changed(&mut tx, chat, running_turn).await?;
        tx.commit().await?;
        if changed {
            let _ = self.tx.send(Arc::new(event));
        }
        Ok((made, changed))
    }
}
