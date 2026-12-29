//! What a person's bots learned, and taking a change of a note or a skill back.

use crate::Api;

impl Api {
    pub async fn learned(&self) -> anyhow::Result<protocol::Learned> {
        self.call(self.http.get(self.url("/api/learned"))).await
    }

    pub async fn restore_skill_change(&self, bot: &str, name: &str, change: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/bots/{bot}/skills/{name}/restore"))).json(&protocol::RestoreSkill { change: change.into() })).await
    }

    pub async fn restore_note_change(&self, change: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/notes/history/{change}/restore")))).await
    }
}
