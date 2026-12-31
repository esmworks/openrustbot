//! The keys the person made for scripts and other programs.

use crate::{Api, query_name};
use protocol::{AskKey, AskKeyCalls, KeyScope, MadeAskKey, NewAskKey};

impl Api {
    pub async fn ask_keys(&self) -> anyhow::Result<Vec<AskKey>> {
        self.call(self.http.get(self.url("/api/ask-keys"))).await
    }

    /// Makes a key that opens `scopes`; its secret is given this once.
    pub async fn make_ask_key(&self, name: &str, scopes: Vec<KeyScope>) -> anyhow::Result<MadeAskKey> {
        self.call(self.http.post(self.url("/api/ask-keys")).json(&NewAskKey { name: name.into(), scopes })).await
    }

    pub async fn delete_ask_key(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/ask-keys/{}", query_name(id))))).await
    }

    /// The latest calls made with a key, newest first.
    pub async fn ask_key_calls(&self, id: &str) -> anyhow::Result<AskKeyCalls> {
        self.call(self.http.get(self.url(&format!("/api/ask-keys/{}/calls", query_name(id))))).await
    }
}
