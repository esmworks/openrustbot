//! What the server's own commands for scripts ask of it.

use crate::Api;

impl Api {
    /// Gives a routine an event, once for its key.
    pub async fn routine_event(&self, routine: &str, event: &protocol::RoutineEvent) -> anyhow::Result<protocol::RoutineEventTaken> {
        self.call(self.http.post(self.url(&format!("/api/routines/{routine}/events"))).json(event)).await
    }
}
