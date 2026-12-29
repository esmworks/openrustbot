//! Signing a connection in and out: in the browser, or with a code entered at the service.

use crate::Api;
use protocol::CodeSignIn;

impl Api {
    /// The address to open in the browser to sign the connection in.
    pub async fn connection_sign_in(&self, id: &str) -> anyhow::Result<protocol::SignInUrl> {
        self.call(self.http.post(self.url(&format!("/api/connections/{id}/signin")))).await
    }

    pub async fn connection_sign_out(&self, id: &str) -> anyhow::Result<protocol::Connection> {
        self.call(self.http.post(self.url(&format!("/api/connections/{id}/signout")))).await
    }

    /// Starts a sign-in with a code; the answer holds the code and where it is entered.
    pub async fn begin_code_sign_in(&self, id: &str) -> anyhow::Result<CodeSignIn> {
        self.call(self.http.post(self.url(&format!("/api/connections/{id}/signin/code")))).await
    }

    /// How the connection's sign-in with a code stands.
    pub async fn code_sign_in(&self, id: &str) -> anyhow::Result<CodeSignIn> {
        self.call(self.http.get(self.url(&format!("/api/connections/{id}/signin/code")))).await
    }

    pub async fn end_code_sign_in(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/connections/{id}/signin/code")))).await
    }
}
