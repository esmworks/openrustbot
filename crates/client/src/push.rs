//! The person's phones: what they are told of, and when.

use crate::Api;

impl Api {
    /// The person's phones that get notices, their muted bots, and whether the server can send.
    pub async fn push(&self) -> anyhow::Result<protocol::PushDevices> {
        self.call(self.http.get(self.url("/api/push"))).await
    }

    pub async fn set_push_level(&self, device: &str, level: protocol::PushLevel) -> anyhow::Result<()> {
        self.call_empty(self.http.patch(self.url(&format!("/api/push/devices/{device}"))).json(&protocol::EditPushDevice { level })).await
    }

    pub async fn remove_push_device(&self, device: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/push/devices/{device}")))).await
    }

    /// Mutes a bot's answers until `until` (unix milliseconds), or for good.
    pub async fn mute_bot(&self, bot: &str, until: Option<i64>) -> anyhow::Result<()> {
        let body = protocol::PushMute { bot: bot.to_owned(), until };
        self.call_empty(self.http.put(self.url(&format!("/api/push/mutes/{bot}"))).json(&body)).await
    }

    pub async fn unmute_bot(&self, bot: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/push/mutes/{bot}")))).await
    }

    /// When the person's phones are told while they are at a computer.
    pub async fn set_push_away(&self, away: protocol::PushAway) -> anyhow::Result<()> {
        self.call_empty(self.http.put(self.url("/api/push/away")).json(&away)).await
    }

    /// Sets which news the person hears of; every choice they have then.
    pub async fn set_notice_choice(&self, edit: &protocol::EditNoticeChoice) -> anyhow::Result<Vec<protocol::NoticeChoice>> {
        self.call(self.http.put(self.url("/api/push/choices")).json(edit)).await
    }

    /// Says this computer was used `at.idle_seconds` ago; whether that keeps any of the person's phones quiet. None from
    /// a server too old to be told.
    pub async fn at_computer(&self, at: &protocol::AtComputer) -> anyhow::Result<Option<bool>> {
        let res = self.sent(self.http.post(self.url("/api/push/computer")).json(at)).await?;
        match res.status() {
            reqwest::StatusCode::NOT_FOUND => Ok(None),
            s if s.is_success() => Ok(Some(res.json::<protocol::AtComputerKept>().await?.phones)),
            _ => Err(crate::refused::refusal(res).await),
        }
    }

    /// Sends a test notice to the person's phones; how many took it.
    pub async fn push_test(&self) -> anyhow::Result<u32> {
        let v: serde_json::Value = self.call(self.http.post(self.url("/api/push/test"))).await?;
        Ok(v.get("sent").and_then(serde_json::Value::as_u64).unwrap_or(0) as u32)
    }
}
