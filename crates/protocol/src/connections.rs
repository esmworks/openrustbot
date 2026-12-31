//! Connections: the services a person's bots reach on their behalf, and the catalog they come from.

use crate::secrets::debug_without_secrets;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How a connection signs in to its server.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionAuth {
    /// Nothing, or only the headers given.
    #[default]
    None,
    /// A token sent as `Authorization: Bearer`.
    Token,
    /// An OAuth sign-in in the browser.
    Oauth,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionStatus {
    Connected,
    /// Waits for a sign-in, or the sign-in ended.
    #[default]
    SignedOut,
    /// The server cannot be used; `error` says why.
    Error,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// A tool of a connection, as its server lists it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionTool {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Bots see only the tools that are on.
    pub enabled: bool,
    /// Run by this server rather than by the connection's (Gmail's sending, files and settings); one that sends or
    /// changes a setting asks the person first on a card.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub here: bool,
    /// It only reads, as the service says or its name does, and spends no credits: a routine may call it on its own to
    /// watch for a change.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reads: bool,
}

/// `GET /api/connections`: a person's connection to a remote MCP server. Its secrets are never sent back.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    pub id: String,
    /// The bots' name for it: its tools are `mcp__<slug>__<tool>`.
    pub slug: String,
    pub name: String,
    /// The catalog entry it was made from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<String>,
    pub url: String,
    pub auth: ConnectionAuth,
    pub status: ConnectionStatus,
    /// Why it is not connected, in English.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub tools: Vec<ConnectionTool>,
    /// Every bot of the person sees it; otherwise only `bots`.
    pub all_bots: bool,
    #[serde(default)]
    pub bots: Vec<String>,
    /// Whether a token, headers or an own OAuth app are kept (never their values).
    #[serde(default)]
    pub has_token: bool,
    #[serde(default)]
    pub header_names: Vec<String>,
    #[serde(default)]
    pub own_client: bool,
    /// The client id of that own OAuth app (never its secret), so accounts that sign in through the same app are
    /// known as such and a further account can pick one of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// Whether it can be signed in with a code entered at the service instead of a page that comes back here.
    #[serde(default, skip_serializing_if = "ByCode::is_no")]
    pub by_code: ByCode,
    /// The connection trusts an authority certificate of its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_ca: bool,
    /// Unix milliseconds.
    pub created_at: i64,
}

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Connections {
    pub connections: Vec<Connection>,
    /// Where an OAuth sign-in comes back to, for registering an own app.
    pub redirect_url: String,
    pub catalog: Vec<CatalogConnection>,
}

/// A service a connection can be made to by name.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CatalogConnection {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// The person gives their own OAuth app's client id and secret (the service registers none).
    pub needs_client: bool,
    /// Where to make that app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_help: Option<String>,
    /// Where this service's sign-in comes back to, when it takes another address than `Connections::redirect_url`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redirect_url: Option<String>,
    /// The MCP server's address.
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub auth: ConnectionAuth,
    /// The kind of work it is for (`projects`, `docs`, `messaging`…), which the app groups it under.
    #[serde(default)]
    pub category: String,
    /// Shown first, among the suggested.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub featured: bool,
    /// Where to make the token, for a service signed in to with one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_help: Option<String>,
    /// A header the service wants with its token, for the person to fill in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<CatalogHeader>,
    /// What else the sign-in takes, for the person to fill in; each is given in `NewConnection::headers` by its name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<CatalogField>,
    /// Services of one provider that sign in through the same registered app (`google`): an app already given for
    /// one is used for the others, so it is entered once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    /// The person's own app may have no secret.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret_optional: bool,
    /// It can be signed in with a code (`ByCode`), for which the person's own app needs no secret.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_code: bool,
    /// A few things to ask a bot once it is connected, in the app's language.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asks: Vec<String>,
    /// A routine offered once it is connected, to switch on with one press, in the app's language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starter: Option<CatalogStarter>,
}

/// A header a service wants beside the token: its name, and what the service calls it, in the app's language.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
pub struct CatalogHeader {
    pub name: String,
    pub label: String,
}

/// The most fields a service of the catalog has (`CatalogConnection::fields`).
pub const CATALOG_FIELDS_MAX: usize = 3;

/// A value a service's sign-in takes beside the token: its name, and what to call it, in the app's language.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
pub struct CatalogField {
    pub name: String,
    pub label: String,
    /// Hidden as it is typed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret: bool,
}

/// A ready routine of a catalog service: what it is called, what its runs ask, and when it runs each day.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CatalogStarter {
    pub name: String,
    pub prompt: String,
    /// `HH:MM`, in the person's time zone.
    pub time: String,
}

/// A request header sent to a connection's server.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RequestHeader {
    pub name: String,
    pub value: String,
}

debug_without_secrets!(RequestHeader { name; value });

/// `POST /api/connections`: a connection to a server's address, or to a catalog entry.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct NewConnection {
    /// The catalog entry; `url` and `auth` then come from it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub auth: ConnectionAuth,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<RequestHeader>,
    /// An own OAuth app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    /// Without a client id: sign in through the own OAuth app of this other connection of the person's, of the same
    /// service or of the same provider. Without either, such a service takes the first app the person gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same_app_as: Option<String>,
    /// The certificate (PEM) of the authority that signed the server's own, for a server inside a company whose
    /// certificate no public authority signed. Trusted for this connection only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ca_certificate: Option<String>,
}

debug_without_secrets!(NewConnection {
    catalog, name, url, auth, headers, client_id, same_app_as, ca_certificate;
    token, client_secret
});

/// `PATCH /api/connections/{id}`: only what is given changes.
#[derive(Serialize, Deserialize, JsonSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct EditConnection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_bots: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bots: Option<Vec<String>>,
    /// Tools turned on or off, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<ToolSwitch>,
    /// A new token (for `token` auth).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// A new authority certificate (PEM) for this connection; empty takes it away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ca_certificate: Option<String>,
    /// Another own OAuth app to sign in through. The connection is signed out, since a sign-in through one app does
    /// not carry over to another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// That app's secret; none keeps the one kept when the client id stays the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
}

debug_without_secrets!(EditConnection { name, all_bots, bots, tools, ca_certificate, client_id; token, client_secret });

#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ToolSwitch {
    pub name: String,
    pub enabled: bool,
}

/// Whether a connection can be signed in with a code: the person enters it at the service, on any device, and nothing
/// has to come back to the server's address.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ByCode {
    #[default]
    No,
    /// Beside the sign-in in the browser.
    Offered,
    /// The only way: the person's app was given without the secret the other one needs.
    Only,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

impl ByCode {
    fn is_no(&self) -> bool {
        *self == ByCode::No
    }
}

/// How a sign-in with a code stands.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CodeState {
    /// None was started, or it was given up.
    #[default]
    None,
    /// The person has not entered the code yet.
    Waiting,
    Done,
    Failed,
    #[serde(other)]
    #[schemars(skip)]
    Unknown,
}

/// `POST`, `GET` and `DELETE /api/connections/{id}/signin/code`: a sign-in with a code, begun, as it stands, or given
/// up. Only the connection's person gets it.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct CodeSignIn {
    pub state: CodeState,
    /// What the person enters at `url`, while it waits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// When the code stops working (Unix milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    /// Why it failed, in the person's language.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `POST /api/connections/{id}/signin`: the address to open in the browser.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SignInUrl {
    pub url: String,
}
