//! The openrustbot.com account as a device uses it: signing in by an emailed code, the servers the person may open, and
//! tickets for one of them bound to the device's key, which the tunnel then proves it holds.

use crate::client::{Issued, Tickets};
use crate::proof;
use ed25519_dalek::SigningKey;
use serde::Deserialize;
use serde_json::json;

/// The account service of openrustbot.com.
pub const DEFAULT_ACCOUNT: &str = "https://api.openrustbot.com";

/// Why the account did not do what was asked.
#[derive(Debug, thiserror::Error)]
pub enum Failed {
    /// The account no longer takes the sign-in: the device signs in again.
    #[error("signed out of the account")]
    SignedOut,
    /// The account answered with a refusal, `{"error": code}`.
    #[error("the account refused ({status} {code})")]
    Refused { status: u16, code: String },
    #[error("the account could not be reached: {0}")]
    Unreachable(String),
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct User {
    pub id: String,
    pub email: String,
    /// Empty until the person gives one.
    #[serde(default)]
    pub name: String,
}

/// A device signed in: who, and the bearer token its later calls carry.
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SignedIn {
    pub user: User,
    pub session_id: String,
    pub token: String,
}

/// A server the person is a member of.
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    pub id: String,
    pub name: String,
    pub role: String,
    /// The server's key as it registered it; the tunnel refuses an end that cannot sign with it.
    pub public_key: String,
    /// Another computer's desktop app's own server.
    #[serde(default)]
    pub desktop: bool,
}

#[derive(Deserialize)]
struct Servers {
    servers: Vec<Server>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Ticket {
    ticket: String,
    public_key: String,
}

#[derive(Deserialize)]
struct InstallCode {
    code: String,
}

#[derive(Deserialize)]
struct Refusal {
    error: String,
}

/// Calls to the account at `base`, signed in with `token` when there is one.
#[derive(Clone)]
pub struct Account {
    http: reqwest::Client,
    base: String,
    token: Option<String>,
}

impl Account {
    pub fn new(base: &str, token: Option<String>) -> anyhow::Result<Account> {
        let tls = (*crate::signal::tls()?).clone();
        let http = system_proxy::through(reqwest::Client::builder()).tls_backend_preconfigured(tls).timeout(std::time::Duration::from_secs(20)).build()?;
        Ok(Account { http, base: base.trim_end_matches('/').to_owned(), token })
    }

    /// The account service's address, without a trailing slash.
    pub fn base(&self) -> &str {
        &self.base
    }

    async fn call(&self, method: reqwest::Method, path: &str, body: Option<serde_json::Value>) -> Result<reqwest::Response, Failed> {
        let mut request = self.http.request(method, format!("{}{path}", self.base));
        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.map_err(|e| Failed::Unreachable(e.to_string()))?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let code = response.json::<Refusal>().await.map(|r| r.error).unwrap_or_default();
        if status == reqwest::StatusCode::UNAUTHORIZED && code == "unauthorized" {
            return Err(Failed::SignedOut);
        }
        Err(Failed::Refused { status: status.as_u16(), code })
    }

    async fn read<T: serde::de::DeserializeOwned>(response: reqwest::Response) -> Result<T, Failed> {
        response.json().await.map_err(|e| Failed::Unreachable(format!("an answer this app cannot read: {e}")))
    }

    /// Ends this sign-in at the account, so a token used once, as a server's `login` uses one, is not left valid.
    pub async fn sign_out(&self) -> Result<(), Failed> {
        self.call(reqwest::Method::POST, "/v1/auth/signout", None).await?;
        Ok(())
    }

    /// Has the account email a six-digit code to `email`.
    pub async fn start_sign_in(&self, email: &str) -> Result<(), Failed> {
        self.call(reqwest::Method::POST, "/v1/auth/email/start", Some(json!({ "email": email.trim() }))).await?;
        Ok(())
    }

    /// Trades the emailed code for a sign-in of this device.
    pub async fn finish_sign_in(&self, email: &str, code: &str) -> Result<SignedIn, Failed> {
        let code: String = code.chars().filter(char::is_ascii_digit).collect();
        let body = json!({ "email": email.trim(), "code": code, "client": "desktop" });
        Self::read(self.call(reqwest::Method::POST, "/v1/auth/email/verify", Some(body)).await?).await
    }

    pub async fn servers(&self) -> Result<Vec<Server>, Failed> {
        Ok(Self::read::<Servers>(self.call(reqwest::Method::GET, "/v1/servers", None).await?).await?.servers)
    }

    /// A one-time code that links a server to the account, under `name`: the account takes the code's name for the
    /// server it links.
    pub async fn install_code(&self, name: &str) -> Result<String, Failed> {
        let made: InstallCode = Self::read(self.call(reqwest::Method::POST, "/v1/servers/install-codes", Some(json!({ "name": name }))).await?).await?;
        Ok(made.code)
    }

    /// A ticket for `server`, for the device key whose thumbprint is `jkt`.
    pub async fn ticket(&self, server: &str, jkt: &str) -> Result<Issued, Failed> {
        let path = format!("/v1/servers/{server}/ticket");
        let t: Ticket = Self::read(self.call(reqwest::Method::POST, &path, Some(json!({ "jkt": jkt }))).await?).await?;
        Ok(Issued { ticket: t.ticket, host_key: t.public_key })
    }
}

/// Tickets for one server, from the account, for the device key the tunnel proves.
pub struct ServerTickets {
    pub account: Account,
    pub server: String,
    pub jkt: String,
}

impl ServerTickets {
    pub fn new(account: Account, server: &str, key: &SigningKey) -> ServerTickets {
        ServerTickets { account, server: server.to_owned(), jkt: proof::thumbprint(&proof::public_key(key)) }
    }
}

#[async_trait::async_trait]
impl Tickets for ServerTickets {
    async fn ticket(&self) -> anyhow::Result<Issued> {
        Ok(self.account.ticket(&self.server, &self.jkt).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_accounts_answers_are_read_as_it_writes_them() {
        let signed: SignedIn = serde_json::from_value(json!({
            "user": { "id": "u1", "email": "ada@example.com", "name": "" }, "sessionId": "s1", "token": "t1"
        }))
        .unwrap();
        assert_eq!(signed.token, "t1");
        assert_eq!(signed.user.email, "ada@example.com");
        let servers: Servers = serde_json::from_value(json!({ "servers": [{
            "id": "h1", "name": "Home", "role": "owner", "membershipId": "m1", "publicKey": "k", "seenAt": 1, "desktop": false
        }] }))
        .unwrap();
        assert_eq!(servers.servers[0], Server { id: "h1".into(), name: "Home".into(), role: "owner".into(), public_key: "k".into(), desktop: false });
        let ticket: Ticket = serde_json::from_value(json!({ "ticket": "x.y.z", "expiresAt": 2, "epoch": 3, "publicKey": "k" })).unwrap();
        assert_eq!((ticket.ticket.as_str(), ticket.public_key.as_str()), ("x.y.z", "k"));
    }
}
