//! Telling the server how far the person has read a chat, which it tells their other devices.

impl crate::Api {
    /// The person has read `chat` up to `at`, the time of the last message they saw.
    pub async fn read_chat(&self, chat: &str, at: i64) -> anyhow::Result<()> {
        self.call_empty(self.http.put(self.url(&format!("/api/chats/{chat}/read"))).json(&protocol::ReadChat { at })).await
    }
}
