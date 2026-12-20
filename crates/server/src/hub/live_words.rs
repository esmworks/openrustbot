//! Changing what a turn under way has written so far, before it is saved: a reply that sent out the bot's private
//! line keeps it in no form (`canary`), in what the apps show now as in what is saved at the turn's end.

use super::*;

impl Hub {
    /// Rewrites the words of `chat`'s turn under way: its text, its thoughts and its steps' titles.
    pub async fn rewrite_live(&self, chat: &str, change: impl Fn(&str) -> String) {
        if let Some(live) = self.inner.lock().await.live.get_mut(chat) {
            for part in &mut live.parts {
                if let Part::Text { text } | Part::Thought { text, .. } | Part::Tool { title: Some(text), .. } = part {
                    *text = change(text);
                }
            }
        }
    }
}
