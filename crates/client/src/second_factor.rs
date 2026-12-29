//! The codes of the person's authenticator app, and the change of the server's access key.

use crate::Api;
use protocol::{AccessKey, ConfirmSecondFactor, DeviceToken, KeyDevice, RecoveryCodes, SecondFactor, SecondFactorOn, SecondFactorSetup, WithCode};

impl Api {
    pub async fn second_factor(&self) -> anyhow::Result<SecondFactor> {
        self.call(self.http.get(self.url("/api/second-factor"))).await
    }

    /// A new secret for the authenticator app; nothing asks for its codes before [`Api::confirm_second_factor`].
    pub async fn begin_second_factor(&self) -> anyhow::Result<SecondFactorSetup> {
        self.call(self.http.post(self.url("/api/second-factor"))).await
    }

    /// Turns it on. An app that came with the access key gets a session in the answer and uses that from then on.
    pub async fn confirm_second_factor(&self, code: &str, device: &str) -> anyhow::Result<SecondFactorOn> {
        let body = ConfirmSecondFactor { code: code.to_owned(), device: device.to_owned() };
        self.call(self.http.post(self.url("/api/second-factor/confirm")).json(&body)).await
    }

    pub async fn new_recovery_codes(&self, code: Option<String>) -> anyhow::Result<RecoveryCodes> {
        self.call(self.http.post(self.url("/api/second-factor/recovery")).json(&WithCode { code })).await
    }

    pub async fn end_second_factor(&self, code: Option<String>) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url("/api/second-factor/off")).json(&WithCode { code })).await
    }

    /// Makes another access key in place of the one before.
    pub async fn change_access_key(&self, code: Option<String>) -> anyhow::Result<AccessKey> {
        self.call(self.http.post(self.url("/api/access-key/change")).json(&WithCode { code })).await
    }

    /// Trades the access key and a code for a session on this endpoint's server. Needs no key of its own.
    pub async fn session_with_key(&self, key: &str, code: Option<String>, device: &str) -> anyhow::Result<DeviceToken> {
        let body = KeyDevice { key: key.to_owned(), code, device: device.to_owned() };
        self.call(self.http.post(self.url("/api/sessions/key")).json(&body)).await
    }
}
