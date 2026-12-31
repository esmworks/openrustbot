//! Whom a group chat's messages that name no bot are offered to (`group_chats::route`).

use super::{Hub, chat_changed, inner_live_turn};
use protocol::GroupRoute;
use std::sync::Arc;

/// The choice as it is kept; one that cannot be read is no choice, so the message goes to every bot.
pub(super) fn read(kept: Option<String>) -> Option<GroupRoute> {
    serde_json::from_str(&kept?).ok()
}

impl Hub {
    pub async fn group_route(&self, chat: &str) -> anyhow::Result<Option<GroupRoute>> {
        Ok(read(sqlx::query_scalar("SELECT group_routing FROM chats WHERE id = ?").bind(chat).fetch_optional(&self.read).await?.flatten()))
    }

    /// Keeps the choice, or none, for a group chat and tells everyone in it. Gives whether it differs from the one before.
    pub async fn set_group_route(&self, chat: &str, route: Option<&GroupRoute>) -> anyhow::Result<(protocol::Chat, bool)> {
        let route = route.map(serde_json::to_string).transpose()?;
        let mut inner = self.inner.lock().await;
        let running_turn = inner_live_turn(&inner.live, chat);
        let mut tx = sqlx::Connection::begin(&mut inner.conn).await?;
        let changed = sqlx::query("UPDATE chats SET group_routing = ?1 WHERE id = ?2 AND group_routing IS NOT ?1").bind(route).bind(chat).execute(&mut *tx).await?.rows_affected() > 0;
        let (made, event) = chat_changed(&mut tx, chat, running_turn).await?;
        tx.commit().await?;
        if changed {
            let _ = self.tx.send(Arc::new(event));
        }
        Ok((made, changed))
    }
}
