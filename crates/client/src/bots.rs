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

    /// The skills each new bot of the person's is given.
    pub async fn new_bot_skills(&self) -> anyhow::Result<Vec<protocol::NewBotSkill>> {
        self.call(self.http.get(self.url("/api/new-bot-skills"))).await
    }

    /// Gives the skill `name` of the person's bot `from` to each new bot of theirs; with none, no longer.
    pub async fn give_new_bots(&self, name: &str, from: Option<&str>) -> anyhow::Result<()> {
        let url = self.url(&format!("/api/new-bot-skills/{name}"));
        self.call_empty(match from {
            Some(bot) => self.http.put(url).json(&protocol::GiveNewBots { bot: bot.to_owned() }),
            None => self.http.delete(url),
        })
        .await
    }

    /// Deletes an archived bot of the person's with its chats, routines, notes and files. Nothing brings it back.
    pub async fn delete_bot(&self, bot: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/bots/{bot}")))).await
    }
}
