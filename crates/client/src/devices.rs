//! Pairing devices with the server, and their sessions.

use crate::Api;

impl Api {
    /// A short-lived code a phone trades for a session of its own; its link goes in a QR code.
    /// `code` is one of the person's authenticator app, where the server asks for it ([`code_needed`]).
    pub async fn pair_code(&self, code: Option<String>) -> anyhow::Result<protocol::account::PairCode> {
        self.call(self.http.post(self.url("/api/pair")).json(&protocol::WithCode { code })).await
    }

    /// Trades a pairing code for a device session on this endpoint's server; the session's token is the key from
    /// then on. Needs no key of its own.
    pub async fn pair_device(&self, code: &str, device: &str) -> anyhow::Result<protocol::DeviceToken> {
        let body = protocol::PairDevice { code: code.to_owned(), device: device.to_owned() };
        self.call(self.http.post(self.url("/api/sessions/pair")).json(&body)).await
    }

    pub async fn sessions(&self) -> anyhow::Result<protocol::ServerSessions> {
        self.call(self.http.get(self.url("/api/sessions"))).await
    }

    pub async fn end_session(&self, session: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/sessions/{session}")))).await
    }
}
