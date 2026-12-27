//! Making a bot, changing it, and deleting an archived one for good.

impl crate::Api {
    /// Changes the fields given of a bot the person owns or may edit.
    pub async fn update_bot(&self, bot: &str, change: &protocol::UpdateBot) -> anyhow::Result<protocol::Bot> {
        self.call(self.http.patch(self.url(&format!("/api/bots/{bot}"))).json(change)).await
    }

    /// A new bot of the person's, with its first chat.
    pub async fn create_bot(&self, bot: &protocol::CreateBot) -> anyhow::Result<protocol::Created> {
        self.call(self.http.post(self.url("/api/bots")).json(bot)).await
    }

    /// Deletes an archived bot of the person's with its chats, routines, notes and files. Nothing brings it back.
    pub async fn delete_bot(&self, bot: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/bots/{bot}")))).await
    }
}
