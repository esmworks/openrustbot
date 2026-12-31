//! What the server's own commands for scripts ask of it.

use crate::Api;

impl Api {
    /// Gives a routine an event, once for its key.
    pub async fn routine_event(&self, routine: &str, event: &protocol::RoutineEvent) -> anyhow::Result<protocol::RoutineEventTaken> {
        self.call(self.http.post(self.url(&format!("/api/routines/{routine}/events"))).json(event)).await
    }

    /// Asks a bot in the person's main chat with it, as a script's words; sent again with the same nonce it waits on for
    /// the same answer.
    pub async fn ask(&self, bot: &str, ask: &protocol::Ask) -> anyhow::Result<protocol::Asked> {
        self.call(self.http.post(self.url(&format!("/api/ask/{bot}"))).json(ask)).await
    }
}
