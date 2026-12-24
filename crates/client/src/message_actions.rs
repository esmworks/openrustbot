//! What the person does to one saved message beyond reading it: delete it, have the bot read it now, or keep the
//! answer as a skill.

impl crate::Api {
    pub async fn delete_message(&self, message: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/messages/{message}")))).await
    }

    /// Has the bot read a waiting message now: the turn it waits behind stops, and the next one answers it.
    pub async fn send_now(&self, message: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/messages/{message}/now")))).await
    }

    /// Asks the bot to propose the steps its answer `message` took as a skill.
    pub async fn save_as_skill(&self, message: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/messages/{message}/skill")))).await
    }
}
