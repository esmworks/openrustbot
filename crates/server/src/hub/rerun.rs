//! A running turn that starts over: its first attempt failed before it did anything, and the same prompt runs again
//! (on another account, or another model) as the same turn, so the chat shows one answer.

use super::*;

impl Hub {
    /// Forgets what the chat's running turn has written so far (a few words of an answer cut off by a limit) and
    /// tells the clients, so the rerun does not leave two beginnings in the chat. Does nothing without a running turn.
    pub async fn reset_turn(&self, chat: &str) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        let Inner { conn, live, .. } = &mut *inner;
        let Some(l) = live.get_mut(chat) else { return Ok(()) };
        // The agent that summed up is gone with its attempt, and never tells that it is done.
        if std::mem::take(&mut l.summing_up) {
            self.announce(passing::told(chat, l));
        }
        if l.parts.is_empty() {
            return Ok(());
        }
        l.parts.clear();
        save_parts(conn, l).await?;
        let _ = self.tx.send(Arc::new(ServerMsg::TurnSnapshot { chat: chat.into(), turn: l.turn.clone(), bot: l.bot.id.clone(), parts: vec![] }));
        Ok(())
    }

    /// Takes `text`, the last the chat's running turn wrote, out of it and tells the clients: the engine writes that
    /// message again from its start. Leaves the turn as it is when it no longer ends in those words.
    pub async fn take_back(&self, chat: &str, text: &str) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().await;
        let Inner { conn, live, .. } = &mut *inner;
        let Some(l) = live.get_mut(chat) else { return Ok(()) };
        let Some(at) = l.parts.iter().rposition(|p| matches!(p, Part::Text { .. })) else { return Ok(()) };
        let Some(Part::Text { text: said }) = l.parts.get_mut(at) else { return Ok(()) };
        let Some(kept) = said.strip_suffix(text).map(str::len) else { return Ok(()) };
        said.truncate(kept);
        if kept == 0 {
            l.parts.remove(at);
        }
        save_parts(conn, l).await?;
        let _ = self.tx.send(Arc::new(ServerMsg::TurnSnapshot { chat: chat.into(), turn: l.turn.clone(), bot: l.bot.id.clone(), parts: l.parts.clone() }));
        Ok(())
    }

    /// What the chat's running turn wrote and did so far, for an agent that goes on with it in a session of its own.
    pub async fn turn_so_far(&self, chat: &str) -> String {
        let inner = self.inner.lock().await;
        let lines: Vec<String> = inner
            .live
            .get(chat)
            .into_iter()
            .flat_map(|l| &l.parts)
            .filter_map(|p| match p {
                Part::Text { text } if !text.trim().is_empty() => Some(excerpt(text.trim(), 4000)),
                Part::Tool { name, status, title, .. } => {
                    let end = match status {
                        ToolStatus::Completed => "done",
                        ToolStatus::Failed => "failed",
                        _ => "not finished",
                    };
                    Some(format!("[step: {}, {end}]", title.as_deref().unwrap_or(name)))
                }
                _ => None,
            })
            .collect();
        if lines.is_empty() { "(nothing)".to_owned() } else { lines.join("\n") }
    }
}
