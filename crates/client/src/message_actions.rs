//! What the person does to one saved message beyond reading it: delete it, or keep the answer as a skill.

impl crate::Api {
    pub async fn delete_message(&self, message: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/messages/{message}")))).await
    }

    /// Asks the bot to propose the steps its answer `message` took as a skill.
    pub async fn save_as_skill(&self, message: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/messages/{message}/skill")))).await
    }
}
