//! How the server does: what went wrong on it, for its owner, and its check of its own data, for a manager. Anyone else
//! is refused.

use protocol::{AppCrashes, ProblemReport, ProblemSwitch, Problems, TurnReport};

/// A moment as a report writes it, the same wherever it is read.
pub fn utc(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map(|t| t.strftime("%Y-%m-%d %H:%M:%S UTC").to_string()).unwrap_or_default()
}

impl crate::Api {
    pub async fn doctor(&self) -> anyhow::Result<protocol::DoctorReport> {
        self.call(self.http.get(self.url("/api/doctor"))).await
    }

    pub async fn doctor_repair(&self, checks: Vec<String>) -> anyhow::Result<protocol::DoctorReport> {
        self.call(self.http.post(self.url("/api/doctor/repair")).json(&protocol::DoctorRepair { checks })).await
    }

    pub async fn problems(&self) -> anyhow::Result<Problems> {
        self.call(self.http.get(self.url("/api/problems"))).await
    }

    /// Takes one as dealt with, or (`id` none) all but the silenced: one that comes again is new.
    pub async fn clear_problems(&self, id: Option<i64>) -> anyhow::Result<Problems> {
        let path = id.map_or_else(|| "/api/problems".to_owned(), |id| format!("/api/problems/{id}"));
        self.call(self.http.delete(self.url(&path))).await
    }

    pub async fn mute_problem(&self, id: i64, on: bool) -> anyhow::Result<Problems> {
        self.call(self.http.put(self.url(&format!("/api/problems/{id}/muted"))).json(&ProblemSwitch { on })).await
    }

    /// Whether the owner's phones are told of new ones.
    pub async fn tell_problems(&self, on: bool) -> anyhow::Result<Problems> {
        self.call(self.http.put(self.url("/api/problems/tells")).json(&ProblemSwitch { on })).await
    }

    /// This app's crashes, for the server's owner. The server counts one that is sent twice once.
    pub async fn send_crashes(&self, crashes: &AppCrashes) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url("/api/problems/crashes")).json(crashes)).await
    }

    /// A failed answer as a report of it would read.
    pub async fn turn_report(&self, message: &str) -> anyhow::Result<TurnReport> {
        self.call(self.http.get(self.url(&format!("/api/messages/{message}/report")))).await
    }

    /// Passes a problem on to those who make OpenRustBot, in the words the owner read.
    pub async fn send_problem_report(&self, text: String) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url("/api/problems/report")).json(&ProblemReport { text })).await
    }
}
