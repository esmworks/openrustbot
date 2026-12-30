//! The work that goes on beside a chat: what its bot left running in the background, as the server tells it, and ending
//! that or a thread. The goal it goes on toward has a file of its own.

mod goal;

use crate::{Api, ChatStore};
use protocol::BackgroundWork;

impl Api {
    /// Ends work a chat's bot left running; the server then says what is left.
    pub async fn stop_background(&self, chat: &str, work: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/chats/{chat}/background/{work}/stop")))).await
    }

    /// Stops the turn of a thread, which then ends as stopped.
    pub async fn stop_thread(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/threads/{id}/stop")))).await
    }
}

impl ChatStore {
    /// What runs in the background of `chat`, the oldest first.
    pub fn background(&self, chat: &str) -> &[BackgroundWork] {
        self.background.get(chat).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn set_background(&mut self, chat: String, work: Vec<BackgroundWork>) {
        if work.is_empty() {
            self.background.remove(&chat);
        } else {
            self.background.insert(chat, work);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::ServerMsg;

    #[test]
    fn what_runs_is_replaced_whole_and_forgotten_when_the_feed_connects_again() {
        let mut s = ChatStore::default();
        let work = |id: &str| BackgroundWork { id: id.into(), what: "Build it".into(), since: None };
        s.apply(ServerMsg::Background { chat: "c".into(), work: vec![work("a"), work("b")] });
        s.apply(ServerMsg::Background { chat: "c".into(), work: vec![work("b")] });
        assert_eq!(s.background("c"), [work("b")]);
        assert!(s.background("another").is_empty());
        // A server that started again has nothing running, and says so by not telling of it.
        s.apply(ServerMsg::Hello { rev: 0, min_app: String::new(), server_version: Default::default() });
        assert!(s.background("c").is_empty());
    }
}
