//! The server's link to an account service: whether it has one, and making one with a token or install code.

use crate::Api;

impl Api {
    /// Whether the server is linked to an account, and its id there.
    pub async fn link_status(&self) -> anyhow::Result<protocol::LinkStatus> {
        self.call(self.http.get(self.url("/api/link"))).await
    }

    /// Links the server to the account service `service` with `token` (the owner only). An install code with no
    /// service goes to openrustbot.com's.
    pub async fn link(&self, service: &str, token: &str) -> anyhow::Result<protocol::LinkStatus> {
        let body = protocol::LinkAccount { service: service.to_owned(), token: token.to_owned() };
        self.call(self.http.post(self.url("/api/link")).json(&body)).await
    }
}
