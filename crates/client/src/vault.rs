//! The vault's password managers and imports, what a bot may use of it, the server's own vault and what bots used of
//! either.

use crate::Api;
use protocol::{GrantVaultItem, LimitVault, NewVaultKey, NewVaultLogin, ServerVault, VaultAccess, VaultKind, VaultUses};

/// The kind as it stands in an address.
fn word(kind: VaultKind) -> String {
    serde_json::to_value(kind).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

impl Api {
    pub async fn vault_managers(&self) -> anyhow::Result<protocol::PasswordManagerList> {
        self.call(self.http.get(self.url("/api/vault/managers"))).await
    }

    /// Connects a password manager; the server reads it once first and keeps nothing when that fails.
    pub async fn save_vault_manager(&self, new: &protocol::NewPasswordManager) -> anyhow::Result<protocol::PasswordManager> {
        self.call(self.http.post(self.url("/api/vault/managers")).json(new)).await
    }

    pub async fn refresh_vault_manager(&self, id: &str) -> anyhow::Result<protocol::PasswordManager> {
        self.call(self.http.post(self.url(&format!("/api/vault/managers/{id}/refresh")))).await
    }

    pub async fn delete_vault_manager(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/vault/managers/{id}")))).await
    }

    /// Reads a passwords file (CSV) for the vault: what would come in and what not, kept only with `apply`.
    pub async fn import_vault_logins(&self, input: &protocol::VaultImport) -> anyhow::Result<protocol::VaultImportResult> {
        self.call(self.http.post(self.url("/api/vault/logins/import")).json(input)).await
    }

    pub async fn vault_access(&self, bot: &str) -> anyhow::Result<VaultAccess> {
        self.call(self.http.get(self.url(&format!("/api/vault/access/{bot}")))).await
    }

    pub async fn limit_vault(&self, bot: &str, limited: bool) -> anyhow::Result<VaultAccess> {
        self.call(self.http.put(self.url(&format!("/api/vault/access/{bot}"))).json(&LimitVault { limited })).await
    }

    /// Gives something of the person's vault to a bot, or takes it back.
    pub async fn give_vault_item(&self, bot: &str, kind: VaultKind, item: &str, give: bool) -> anyhow::Result<VaultAccess> {
        self.call(self.grant(&format!("/api/vault/access/{bot}/{}/{item}", word(kind)), give)).await
    }

    fn grant(&self, path: &str, give: bool) -> reqwest::RequestBuilder {
        if give { self.http.put(self.url(path)).json(&GrantVaultItem::default()) } else { self.http.delete(self.url(path)) }
    }

    pub async fn vault_uses(&self) -> anyhow::Result<VaultUses> {
        self.call(self.http.get(self.url("/api/vault/uses"))).await
    }

    /// The keys and logins kept for the server, for those who look after it.
    pub async fn server_vault(&self) -> anyhow::Result<ServerVault> {
        self.call(self.http.get(self.url("/api/server-vault"))).await
    }

    pub async fn server_vault_uses(&self) -> anyhow::Result<VaultUses> {
        self.call(self.http.get(self.url("/api/server-vault/uses"))).await
    }

    pub async fn new_server_key(&self, new: &NewVaultKey) -> anyhow::Result<protocol::VaultKey> {
        self.call(self.http.post(self.url("/api/server-vault/keys")).json(new)).await
    }

    pub async fn new_server_login(&self, new: &NewVaultLogin) -> anyhow::Result<protocol::VaultLogin> {
        self.call(self.http.post(self.url("/api/server-vault/logins")).json(new)).await
    }

    pub async fn delete_server_vault_item(&self, kind: VaultKind, item: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/server-vault/{}/{item}", word(kind))))).await
    }

    pub async fn give_server_vault_item(&self, bot: &str, kind: VaultKind, item: &str, give: bool) -> anyhow::Result<ServerVault> {
        self.call(self.grant(&format!("/api/server-vault/access/{bot}/{}/{item}", word(kind)), give)).await
    }
}
