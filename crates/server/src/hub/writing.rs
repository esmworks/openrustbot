//! The file a bot is writing, told to the apps that show its chat. It is never saved and not told again to an app that
//! connects: the next of it comes in a moment, and the file itself is there once the step is done.

use super::Hub;
use protocol::ServerMsg;

impl Hub {
    /// Tells how far the file is that the call `id` of the chat's running turn writes: `lines` so far, `text` the last.
    pub async fn writing(&self, chat: &str, id: &str, path: &str, lines: u32, text: &str) {
        let Some(turn) = self.inner.lock().await.live.get(chat).map(|l| l.turn.clone()) else { return };
        let (path, text) = (crate::canary::scrub(path), crate::canary::scrub(text));
        self.announce(ServerMsg::Writing { chat: chat.to_owned(), turn, id: id.to_owned(), path, lines, text });
    }
}
