//! A person's connections to remote MCP servers, Gmail among them.
//!
//! The server is the MCP client. An agent sees each connection as one more MCP server of its own, at
//! `/mcp/c/<slug>` on this server, opened with its process key; the server passes the calls on with the
//! connection's token or sign-in, which therefore never reach the agent, its files or its shell. A connection is
//! the person's: on a bot shared with others it serves only the chats of the person who added it.

use crate::api::Failure;
use crate::connection_catalog::{GOOGLE, catalog, entry, family};
use crate::mcp::Caller;
use crate::mcp_client::{self, Remote, Session};
use crate::oauth;
use crate::outbound::Outbound;
use crate::App;
use anyhow::Context;
use axum::http::StatusCode;
use i18n::{Key, Text};
use protocol::{
    Connection, ConnectionAuth, ConnectionStatus, ConnectionTool, EditConnection, ErrorCode, NewConnection, Person,
    ServerMsg,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::Row as _;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

/// Where an OAuth sign-in comes back to, under the server's address.
pub const CALLBACK_PATH: &str = "/api/connections/oauth/callback";
/// How long a sign-in that was started may be finished.
const SIGN_IN_FOR_MS: i64 = 15 * 60 * 1000;
const NAME_MAX: usize = 80;
const URL_MAX: usize = 500;
const HEADERS_MAX: usize = 20;
const SECRET_MAX: usize = 8000;
/// Headers a person may not set: they are the transport's own, or carry the sign-in.
const RESERVED_HEADERS: &[&str] = &[
    "accept", "content-type", "content-length", "host", "connection", "transfer-encoding", "mcp-session-id", "mcp-protocol-version",
    "authorization", "cookie", "proxy-authorization", "te", "upgrade",
];

/// The connections' working state: open sessions, sign-ins under way, the catalog's addresses.
pub struct Connections {
    pub outbound: Outbound,
    sessions: Mutex<HashMap<String, Session>>,
    sign_ins: Mutex<HashMap<String, Pending>>,
    /// One token refresh at a time for each connection, so a refresh token that works once is spent once.
    refreshing: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    gmail: RwLock<GmailAddresses>,
    calendar_api: RwLock<String>,
    /// The clients that trust a connection's own authority, by its certificate and whether private addresses are
    /// reached, so connections are kept open between calls as the usual clients keep them.
    with_authority: Mutex<HashMap<(String, bool), reqwest::Client>>,
}

/// Where Gmail is; tests point it at fakes.
#[derive(Clone, Debug)]
pub struct GmailAddresses {
    pub mcp: String,
    pub authorize: String,
    pub token: String,
    pub revoke: String,
    pub api: String,
}

impl Default for GmailAddresses {
    fn default() -> Self {
        GmailAddresses {
            mcp: "https://gmailmcp.googleapis.com/mcp/v1".into(),
            authorize: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            revoke: "https://oauth2.googleapis.com/revoke".into(),
            api: "https://gmail.googleapis.com/gmail/v1/users/me".into(),
        }
    }
}

struct Pending {
    connection: String,
    person: String,
    verifier: String,
    redirect: String,
    created_at: i64,
}

impl Connections {
    pub fn new() -> anyhow::Result<Self> {
        Ok(Connections {
            outbound: Outbound::new()?,
            sessions: Default::default(),
            sign_ins: Default::default(),
            refreshing: Default::default(),
            gmail: RwLock::new(GmailAddresses::default()),
            calendar_api: RwLock::new("https://www.googleapis.com/calendar/v3".into()),
            with_authority: Default::default(),
        })
    }

    /// For tests: Gmail's addresses.
    pub fn set_gmail(&self, addresses: GmailAddresses) {
        *self.gmail.write().unwrap_or_else(std::sync::PoisonError::into_inner) = addresses;
    }

    pub fn gmail(&self) -> GmailAddresses {
        self.gmail.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// For tests: where Google Calendar's API is.
    pub fn set_calendar_api(&self, api: &str) {
        *self.calendar_api.write().unwrap_or_else(std::sync::PoisonError::into_inner) = api.trim_end_matches('/').to_owned();
    }

    pub fn calendar_api(&self) -> String {
        self.calendar_api.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    fn refresh_lock(&self, id: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.refreshing.lock().unwrap_or_else(std::sync::PoisonError::into_inner).entry(id.to_owned()).or_default().clone()
    }
}

// ---- The catalog ----------------------------------------------------------------------------------------------

pub const GMAIL: &str = "gmail";
/// Reading, sending and labels, and settings for the filters and the vacation reply this server sets
/// ([`crate::gmail_settings`]). A sign-in from before settings were asked for still does the rest.
const GOOGLE_MAIL_SCOPES: &str = "https://www.googleapis.com/auth/gmail.readonly https://www.googleapis.com/auth/gmail.compose \
     https://www.googleapis.com/auth/gmail.modify https://www.googleapis.com/auth/gmail.settings.basic";

/// What a catalog entry's sign-in is, known in advance.
fn known(app: &App, catalog: Option<&str>) -> oauth::Known {
    let Some(e) = catalog.and_then(entry) else { return oauth::Known::default() };
    if family(Some(&e.id)) == Some(GOOGLE) {
        let g = app.connections.gmail();
        return oauth::Known {
            authorization_endpoint: Some(g.authorize),
            token_endpoint: Some(g.token),
            revocation_endpoint: Some(g.revoke),
            scope: Some(if e.id == GMAIL { GOOGLE_MAIL_SCOPES.into() } else { e.scope.clone().unwrap_or_default() }),
            // A refresh token, and asked again so Google gives one also on a second sign-in.
            extra: vec![("access_type".into(), "offline".into()), ("prompt".into(), "consent".into())],
        };
    }
    oauth::Known { scope: e.scope.clone(), ..oauth::Known::default() }
}

// ---- Storage --------------------------------------------------------------------------------------------------

/// What is sealed for a connection.
#[derive(Serialize, Deserialize, Default, Clone)]
struct Secrets {
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    headers: Vec<(String, String)>,
    /// The person's own OAuth app.
    #[serde(default)]
    own_client: Option<(String, Option<String>)>,
    #[serde(default)]
    oauth: Option<oauth::State>,
    /// The redirect address the OAuth client was registered with; a new one needs a new registration.
    #[serde(default)]
    redirect: Option<String>,
    /// The authority certificate (PEM) the connection's server is trusted by, besides the public ones.
    #[serde(default)]
    ca: Option<String>,
}

/// A tool as kept: the server's listing, with whether it is on.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StoredTool {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub input_schema: Value,
    #[serde(default)]
    pub annotations: Option<Value>,
    pub enabled: bool,
    /// Run by this server, not passed on.
    #[serde(default)]
    pub here: bool,
}

pub struct Row {
    pub id: String,
    pub owner: String,
    pub slug: String,
    pub name: String,
    pub catalog: Option<String>,
    pub url: String,
    pub auth: ConnectionAuth,
    secrets: Secrets,
    pub status: ConnectionStatus,
    pub error: Option<String>,
    pub tools: Vec<StoredTool>,
    pub all_bots: bool,
    pub bots: Vec<String>,
    pub created_at: i64,
}

fn bound(id: &str, owner: &str) -> Vec<u8> {
    format!("connection:{id}:{owner}").into_bytes()
}

fn auth_str(a: ConnectionAuth) -> &'static str {
    match a {
        ConnectionAuth::Token => "token",
        ConnectionAuth::Oauth => "oauth",
        _ => "none",
    }
}

fn status_str(s: ConnectionStatus) -> &'static str {
    match s {
        ConnectionStatus::Connected => "connected",
        ConnectionStatus::Error => "error",
        _ => "signed_out",
    }
}

const COLUMNS: &str = "id, owner, slug, name, catalog, url, auth, secrets, status, error, tools, all_bots, created_at";

async fn from_row(app: &App, r: sqlx::sqlite::SqliteRow) -> anyhow::Result<Row> {
    let id: String = r.get("id");
    let owner: String = r.get("owner");
    let sealed: Option<Vec<u8>> = r.get("secrets");
    let secrets = match sealed {
        Some(s) => {
            let text = app.secrets.open(&s, &bound(&id, &owner)).context("a connection's secrets cannot be opened with this server's secret key")?;
            serde_json::from_str(&text)?
        }
        None => Secrets::default(),
    };
    let bots: Vec<String> = sqlx::query_scalar("SELECT bot FROM connection_bots WHERE connection = ? ORDER BY bot").bind(&id).fetch_all(&app.hub.read).await?;
    let tools: String = r.get("tools");
    let catalog: Option<String> = r.get("catalog");
    let mut tools: Vec<StoredTool> = serde_json::from_str(&tools).unwrap_or_default();
    if catalog.as_deref() == Some(GMAIL) && !tools.is_empty() {
        tools = with_current_gmail(tools);
    }
    if catalog.as_deref() == Some(crate::x_repost::CATALOG) && !tools.is_empty() {
        tools = with_current_here(tools, crate::x_repost::tools(), crate::x_repost::left_out);
    }
    Ok(Row {
        id,
        owner,
        slug: r.get("slug"),
        name: r.get("name"),
        catalog,
        url: r.get("url"),
        auth: serde_json::from_value(json!(r.get::<String, _>("auth"))).unwrap_or_default(),
        secrets,
        status: serde_json::from_value(json!(r.get::<String, _>("status"))).unwrap_or_default(),
        error: r.get("error"),
        tools,
        all_bots: r.get::<i64, _>("all_bots") != 0,
        bots,
        created_at: r.get("created_at"),
    })
}

/// A Gmail connection's tools with the ones this server runs as this version has them, each kept on or off as the
/// person left it: those are written into the row when its tools are read, and a server updated since would otherwise
/// offer the old ones until the person signs in again.
fn with_current_gmail(tools: Vec<StoredTool>) -> Vec<StoredTool> {
    with_current_here(tools, crate::gmail::tools(), crate::gmail::left_out)
}

/// A connection's tools with `current`, the ones this server runs for its service, as [`with_current_gmail`] does.
fn with_current_here(tools: Vec<StoredTool>, current: Vec<StoredTool>, left_out: fn(&str) -> bool) -> Vec<StoredTool> {
    let (own, mut out): (Vec<StoredTool>, Vec<StoredTool>) = tools.into_iter().partition(|t| t.here);
    // The service's own tools kept before one of this server's took their name.
    out.retain(|t| !left_out(&t.name));
    for t in current {
        let enabled = own.iter().find(|o| o.name == t.name).is_none_or(|o| o.enabled);
        out.push(StoredTool { enabled, ..t });
    }
    out
}

pub async fn load(app: &App, id: &str) -> anyhow::Result<Option<Row>> {
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM connections WHERE id = ?")).bind(id).fetch_optional(&app.hub.read).await?;
    match row {
        Some(r) => Ok(Some(from_row(app, r).await?)),
        None => Ok(None),
    }
}

async fn by_slug(app: &App, owner: &str, slug: &str) -> anyhow::Result<Option<Row>> {
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM connections WHERE owner = ? AND slug = ?"))
        .bind(owner)
        .bind(slug)
        .fetch_optional(&app.hub.read)
        .await?;
    match row {
        Some(r) => Ok(Some(from_row(app, r).await?)),
        None => Ok(None),
    }
}

pub(crate) async fn of_person(app: &App, owner: &str) -> anyhow::Result<Vec<Row>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM connections WHERE owner = ? ORDER BY created_at")).bind(owner).fetch_all(&app.hub.read).await?;
    let mut out = Vec::new();
    for r in rows {
        out.push(from_row(app, r).await?);
    }
    Ok(out)
}

async fn save_secrets(app: &App, row: &Row, secrets: &Secrets) -> anyhow::Result<()> {
    let sealed = app.secrets.seal(&serde_json::to_string(secrets)?, &bound(&row.id, &row.owner));
    let mut w = app.hub.writer().await;
    sqlx::query("UPDATE connections SET secrets = ?, updated_at = ? WHERE id = ?").bind(sealed).bind(crate::now_ms()).bind(&row.id).execute(&mut *w).await?;
    Ok(())
}

async fn set_status(app: &App, id: &str, status: ConnectionStatus, error: Option<&str>) -> anyhow::Result<()> {
    let mut w = app.hub.writer().await;
    sqlx::query("UPDATE connections SET status = ?, error = ?, updated_at = ? WHERE id = ?")
        .bind(status_str(status))
        .bind(error)
        .bind(crate::now_ms())
        .bind(id)
        .execute(&mut *w)
        .await?;
    Ok(())
}

impl Row {
    pub fn view(&self) -> Connection {
        Connection {
            id: self.id.clone(),
            slug: self.slug.clone(),
            name: self.name.clone(),
            catalog: self.catalog.clone(),
            url: self.url.clone(),
            auth: self.auth,
            status: self.status,
            error: self.error.clone(),
            tools: self
                .tools
                .iter()
                .map(|t| ConnectionTool {
                    name: t.name.clone(),
                    title: t.title.clone(),
                    description: t.description.clone(),
                    enabled: t.enabled,
                    here: t.here,
                    reads: t.only_reads(),
                })
                .collect(),
            all_bots: self.all_bots,
            bots: self.bots.clone(),
            has_token: self.secrets.token.is_some(),
            header_names: self.secrets.headers.iter().map(|(k, _)| k.clone()).collect(),
            own_client: self.secrets.own_client.is_some(),
            has_ca: self.secrets.ca.is_some(),
            created_at: self.created_at,
        }
    }

    pub(crate) fn sees(&self, bot: &str) -> bool {
        self.all_bots || self.bots.iter().any(|b| b == bot)
    }

    /// Words in a tool's answer or an error that would give a secret away.
    fn secrets_in_text(&self) -> Vec<String> {
        let s = &self.secrets;
        let mut out: Vec<String> = s.token.iter().cloned().collect();
        out.extend(s.headers.iter().map(|(_, v)| v.clone()));
        if let Some(o) = &s.oauth {
            out.extend(o.access_token.iter().cloned());
            out.extend(o.refresh_token.iter().cloned());
            out.extend(o.client_secret.iter().cloned());
        }
        out.retain(|v| v.len() >= 8);
        out
    }

    fn mask(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for s in self.secrets_in_text() {
            text = text.replace(&s, "[secret]");
        }
        text
    }
}

/// Whether a person may reach private addresses: only the server's owner.
pub fn private_allowed(app: &App, person: &str) -> bool {
    person == app.owner.id
}

/// The client for the connection's requests: the usual one, or one that also trusts the connection's own authority.
fn client_of(app: &App, row: &Row) -> reqwest::Client {
    let private = private_allowed(app, &row.owner);
    let Some(pem) = &row.secrets.ca else { return app.connections.outbound.client(private).clone() };
    use sha2::Digest;
    let key = (format!("{:x}", sha2::Sha256::digest(pem.as_bytes())), private);
    let mut kept = app.connections.with_authority.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(c) = kept.get(&key) {
        return c.clone();
    }
    match Outbound::with_authority(pem, private) {
        Ok(c) => {
            kept.insert(key, c.clone());
            c
        }
        // Checked when it was given; one that no longer builds is told by the server's refusal.
        Err(e) => {
            tracing::warn!(connection = row.id, "the connection's authority certificate is not used: {e:#}");
            app.connections.outbound.client(private).clone()
        }
    }
}

/// An authority certificate as it is kept, or the refusal: a PEM bundle of a reasonable size.
fn checked_ca(given: Option<&str>) -> Result<Option<String>, Failure> {
    let Some(pem) = given.map(str::trim).filter(|p| !p.is_empty()) else { return Ok(None) };
    if pem.len() > 64 * 1024 || crate::outbound::authorities(pem).is_err() {
        return Err(refuse(Key::ConnectionCa));
    }
    Ok(Some(pem.to_owned()))
}

/// The address an OAuth sign-in comes back to.
pub fn redirect_url(app: &App) -> String {
    match &app.config.public_url {
        Some(u) => format!("{}{CALLBACK_PATH}", u.trim_end_matches('/')),
        None => format!("http://127.0.0.1:{}{CALLBACK_PATH}", app.port.get().copied().unwrap_or(app.config.listen.port())),
    }
}

// ---- The API --------------------------------------------------------------------------------------------------

fn refuse(key: Key) -> Failure {
    crate::api::bad(key)
}

fn refuse_why(key: Key, why: &str) -> Failure {
    crate::api::bad(Text::with(key, [("why", why.to_owned())]))
}

fn not_found() -> Failure {
    Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::ConnectionNotFound.into())
}

pub async fn list(app: &App, me: &Person, locale: i18n::Locale) -> Result<protocol::Connections, Failure> {
    let rows = of_person(app, &me.id).await?;
    Ok(protocol::Connections { connections: rows.iter().map(Row::view).collect(), redirect_url: redirect_url(app), catalog: catalog(locale) })
}

async fn mine(app: &App, me: &Person, id: &str) -> Result<Row, Failure> {
    match load(app, id).await? {
        Some(r) if r.owner == me.id => Ok(r),
        _ => Err(not_found()),
    }
}

/// The agents' name for a connection: lower-case letters, digits and `_`, unique among the person's.
/// The part of a tool's name an agent sees for a connection: lowercase ASCII letters, digits and single
/// underscores, at most 32. Turkish letters keep their base letter, so "Yerel araçlar" reads `yerel_araclar` and
/// not `yerel_ara_lar`.
fn slug_base(name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| match c {
            'ç' | 'Ç' => 'c',
            'ğ' | 'Ğ' => 'g',
            'ı' | 'I' | 'İ' => 'i',
            'ö' | 'Ö' => 'o',
            'ş' | 'Ş' => 's',
            'ü' | 'Ü' => 'u',
            c if c.is_ascii_alphanumeric() => c.to_ascii_lowercase(),
            _ => '_',
        })
        .collect();
    let mut base = ascii.split('_').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("_");
    base.truncate(32);
    base.trim_end_matches('_').to_owned()
}

async fn new_slug(app: &App, owner: &str, name: &str) -> anyhow::Result<String> {
    let mut base = slug_base(name);
    if base.is_empty() || base == engine::MCP_SERVER_NAME || base.starts_with(|c: char| c.is_ascii_digit()) {
        base = format!("c_{base}").trim_end_matches('_').to_owned();
    }
    let taken: Vec<String> = sqlx::query_scalar("SELECT slug FROM connections WHERE owner = ?").bind(owner).fetch_all(&app.hub.read).await?;
    let mut slug = base.clone();
    let mut n = 2;
    while taken.contains(&slug) {
        slug = format!("{base}_{n}");
        n += 1;
    }
    Ok(slug)
}

fn check_headers(headers: &[protocol::RequestHeader]) -> Result<Vec<(String, String)>, Failure> {
    if headers.len() > HEADERS_MAX {
        return Err(refuse(Key::ConnectionHeaders));
    }
    let mut out = Vec::new();
    for h in headers {
        let name = h.name.trim();
        let ok_name = !name.is_empty() && name.len() <= 100 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
        let ok_value = h.value.len() <= SECRET_MAX && axum::http::HeaderValue::from_str(&h.value).is_ok();
        if !ok_name || !ok_value || RESERVED_HEADERS.contains(&name.to_ascii_lowercase().as_str()) {
            return Err(refuse(Key::ConnectionHeaders));
        }
        out.push((name.to_owned(), h.value.clone()));
    }
    Ok(out)
}

pub async fn create(app: &Arc<App>, me: &Person, new: NewConnection) -> Result<Connection, Failure> {
    let (name, url, auth, catalog) = match new.catalog.as_deref() {
        // Gmail's address can be moved for tests, with the rest of Google's.
        Some(GMAIL) => ("Gmail".to_owned(), app.connections.gmail().mcp, ConnectionAuth::Oauth, Some(GMAIL.to_owned())),
        Some(id) => match entry(id) {
            Some(e) => (e.name.clone(), e.url.clone(), e.auth, Some(e.id.clone())),
            None => return Err(refuse(Key::ConnectionNoSuchCatalog)),
        },
        None => {
            let url = new.url.clone().unwrap_or_default().trim().to_owned();
            let name = new.name.clone().map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).unwrap_or_else(|| {
                url.parse::<reqwest::Url>().ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default()
            });
            (name, url, new.auth, None)
        }
    };
    let name = new.name.clone().map(|n| n.trim().to_owned()).filter(|n| !n.is_empty()).unwrap_or(name);
    if name.is_empty() || name.chars().count() > NAME_MAX {
        return Err(refuse(Key::ConnectionName));
    }
    let parsed: reqwest::Url = url.parse().map_err(|_| refuse(Key::ConnectionUrl))?;
    if url.len() > URL_MAX {
        return Err(refuse(Key::ConnectionUrl));
    }
    if let Err(why) = Outbound::check(&parsed, private_allowed(app, &me.id)) {
        return Err(refuse_why(Key::ConnectionUnreachable, why));
    }
    if matches!(auth, ConnectionAuth::Unknown) {
        return Err(refuse(Key::ConnectionUrl));
    }
    let headers = check_headers(&new.headers)?;
    let token = new.token.clone().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
    if auth == ConnectionAuth::Token && token.as_ref().is_none_or(|t| t.len() > SECRET_MAX) {
        return Err(refuse(Key::ConnectionNeedsToken));
    }
    let given = new.client_id.clone().map(|c| c.trim().to_owned()).filter(|c| !c.is_empty());
    let mut own_client = given.map(|id| (id, new.client_secret.clone().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())));
    let needs_client = catalog.as_deref().and_then(entry).is_some_and(|e| e.client.is_some());
    if needs_client && own_client.is_none() {
        // Another account of the service, or another service of its provider, lends the app it signs in through.
        own_client = lent_client(app, &me.id, catalog.as_deref()).await?;
    }
    if needs_client && own_client.is_none() {
        return Err(refuse(Key::ConnectionNeedsClient));
    }
    let ca = checked_ca(new.ca_certificate.as_deref())?;
    let secrets = Secrets {
        token: token.filter(|_| auth == ConnectionAuth::Token),
        headers,
        own_client,
        oauth: None,
        redirect: None,
        ca,
    };
    let id = uuid::Uuid::now_v7().to_string();
    let slug = new_slug(app, &me.id, catalog.as_deref().unwrap_or(&name)).await?;
    let now = crate::now_ms();
    {
        let sealed = app.secrets.seal(&serde_json::to_string(&secrets).map_err(anyhow::Error::from)?, &bound(&id, &me.id));
        let mut w = app.hub.writer().await;
        sqlx::query(
            "INSERT INTO connections (id, owner, slug, name, catalog, url, auth, secrets, status, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'signed_out', ?, ?)",
        )
        .bind(&id)
        .bind(&me.id)
        .bind(&slug)
        .bind(&name)
        .bind(&catalog)
        .bind(&url)
        .bind(auth_str(auth))
        .bind(sealed)
        .bind(now)
        .bind(now)
        .execute(&mut *w)
        .await
        .map_err(anyhow::Error::from)?;
    }
    // A token or no sign-in at all is tried at once; OAuth waits for the person to sign in.
    if auth != ConnectionAuth::Oauth {
        read_tools(app, &id).await?;
        crate::connection_requests::changed(app, &me.id).await;
    }
    Ok(load(app, &id).await?.context("the connection just made is gone")?.view())
}

/// The own app a person already gave for the same catalog service, or for a service of the same provider.
async fn lent_client(app: &App, owner: &str, catalog: Option<&str>) -> Result<Option<(String, Option<String>)>, Failure> {
    let Some(catalog) = catalog else { return Ok(None) };
    let fam = family(Some(catalog));
    let rows = of_person(app, owner).await?;
    Ok(rows
        .into_iter()
        .filter(|r| r.catalog.as_deref() == Some(catalog) || (fam.is_some() && family(r.catalog.as_deref()) == fam))
        .find_map(|r| r.secrets.own_client))
}

pub async fn edit(app: &Arc<App>, me: &Person, id: &str, change: EditConnection) -> Result<Connection, Failure> {
    let mut row = mine(app, me, id).await?;
    if let Some(name) = &change.name {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > NAME_MAX {
            return Err(refuse(Key::ConnectionName));
        }
        row.name = name.to_owned();
    }
    if let Some(all) = change.all_bots {
        row.all_bots = all;
    }
    let bots = match &change.bots {
        Some(bots) => {
            let usable: Vec<String> = app.hub.bots(&me.id).await?.into_iter().map(|b| b.id).collect();
            if bots.iter().any(|b| !usable.contains(b)) {
                return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchBot.into()));
            }
            Some(bots.clone())
        }
        None => None,
    };
    for switch in &change.tools {
        match row.tools.iter_mut().find(|t| t.name == switch.name) {
            Some(t) => t.enabled = switch.enabled,
            None => return Err(refuse(Key::ConnectionNoSuchTool)),
        }
    }
    let new_token = change.token.as_ref().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
    if new_token.as_ref().is_some_and(|t| t.len() > SECRET_MAX) || (new_token.is_some() && row.auth != ConnectionAuth::Token) {
        return Err(refuse(Key::ConnectionNeedsToken));
    }
    // A certificate that is not one is refused before anything changes, not after the rest is saved.
    let new_ca = match &change.ca_certificate {
        Some(given) => Some(checked_ca(Some(given))?),
        None => None,
    };
    crate::connection_edit::save(app, &row, bots).await?;
    if new_token.is_some() || new_ca.is_some() {
        let mut secrets = row.secrets.clone();
        if let Some(token) = new_token {
            secrets.token = Some(token);
        }
        if let Some(ca) = new_ca {
            secrets.ca = ca;
        }
        save_secrets(app, &row, &secrets).await?;
        app.connections.sessions.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&row.id);
        read_tools(app, &row.id).await?;
    }
    crate::connection_requests::changed(app, &me.id).await;
    Ok(load(app, id).await?.context("the connection is gone")?.view())
}

pub async fn delete(app: &Arc<App>, me: &Person, id: &str) -> Result<(), Failure> {
    let row = mine(app, me, id).await?;
    if let Some(state) = &row.secrets.oauth {
        oauth::revoke(&client_of(app, &row), state).await;
    }
    {
        let mut w = app.hub.writer().await;
        sqlx::query("DELETE FROM connections WHERE id = ?").bind(id).execute(&mut *w).await.map_err(anyhow::Error::from)?;
    }
    app.connections.sessions.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(id);
    crate::connection_requests::changed(app, &me.id).await;
    Ok(())
}

/// Reads the tools again; the person asked, after a change on the server's side.
pub async fn refresh(app: &Arc<App>, me: &Person, id: &str) -> Result<Connection, Failure> {
    mine(app, me, id).await?;
    app.connections.sessions.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(id);
    read_tools(app, id).await?;
    crate::connection_requests::changed(app, &me.id).await;
    Ok(load(app, id).await?.context("the connection is gone")?.view())
}

pub async fn sign_out(app: &Arc<App>, me: &Person, id: &str) -> Result<Connection, Failure> {
    let row = mine(app, me, id).await?;
    let mut secrets = row.secrets.clone();
    if let Some(state) = secrets.oauth.as_mut() {
        oauth::revoke(&client_of(app, &row), state).await;
        state.access_token = None;
        state.refresh_token = None;
        state.expires_at = None;
    }
    save_secrets(app, &row, &secrets).await?;
    set_status(app, id, ConnectionStatus::SignedOut, None).await?;
    app.connections.sessions.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(id);
    crate::connection_requests::changed(app, &me.id).await;
    Ok(load(app, id).await?.context("the connection is gone")?.view())
}

/// Starts a sign-in: the address the person opens in the browser.
pub async fn sign_in(app: &Arc<App>, me: &Person, id: &str) -> Result<protocol::SignInUrl, Failure> {
    let row = mine(app, me, id).await?;
    if row.auth != ConnectionAuth::Oauth {
        return Err(refuse(Key::ConnectionNotOauth));
    }
    let redirect = redirect_url(app);
    let private = private_allowed(app, &row.owner);
    let client = &client_of(app, &row);
    let mut secrets = row.secrets.clone();
    // A client registered for this redirect address is used again; anything else is found anew.
    let reuse = secrets.oauth.as_ref().filter(|_| secrets.redirect.as_deref() == Some(redirect.as_str()));
    let state = match reuse {
        Some(s) => s.clone(),
        None => {
            let url: reqwest::Url = row.url.parse().map_err(|_| refuse(Key::ConnectionUrl))?;
            // The server's 401 names its metadata and the scopes it wants.
            let (metadata, scope) = match mcp_client::initialize(client, &Remote { url: url.clone(), authorization: None, headers: secrets.headers.clone(), private_allowed: private }).await {
                Err(mcp_client::Failure::Unauthorized { resource_metadata, scope, .. }) => (resource_metadata, scope),
                _ => (None, None),
            };
            let own = secrets.own_client.as_ref().map(|(id, secret)| oauth::OwnClient { id: id.clone(), secret: secret.clone() });
            let known = known(app, row.catalog.as_deref());
            oauth::prepare(client, &url, private, oauth::Asked { resource_metadata: metadata.as_deref(), scope: scope.as_deref() }, &known, own.as_ref(), &redirect)
                .await
                .map_err(|e| refuse_why(Key::ConnectionSignInFailed, &row.mask(&format!("{e:#}"))))?
        }
    };
    let (verifier, challenge) = oauth::pkce();
    let nonce = oauth::random_token();
    let url = oauth::sign_in_url(&state, &redirect, &nonce, &challenge)?;
    secrets.oauth = Some(state);
    secrets.redirect = Some(redirect.clone());
    save_secrets(app, &row, &secrets).await?;
    let mut pending = app.connections.sign_ins.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = crate::now_ms();
    // Only the newest sign-in of a connection may finish; old and expired ones go.
    pending.retain(|_, p| p.connection != row.id && now - p.created_at < SIGN_IN_FOR_MS);
    pending.insert(nonce, Pending { connection: row.id.clone(), person: me.id.clone(), verifier, redirect, created_at: now });
    Ok(protocol::SignInUrl { url })
}

/// The browser comes back from a sign-in. Returns the connection's name, or what went wrong.
pub async fn finish_sign_in(app: &Arc<App>, query: &HashMap<String, String>) -> Result<String, String> {
    let nonce = query.get("state").cloned().unwrap_or_default();
    let pending = app.connections.sign_ins.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&nonce);
    let Some(p) = pending.filter(|p| crate::now_ms() - p.created_at < SIGN_IN_FOR_MS) else {
        return Err("This sign-in is not valid any more. Start it again from the app.".into());
    };
    if let Some(e) = query.get("error") {
        let why = query.get("error_description").unwrap_or(e);
        return Err(format!("The service did not sign you in: {why}"));
    }
    let code = query.get("code").cloned().unwrap_or_default();
    let row = match load(app, &p.connection).await {
        Ok(Some(r)) if r.owner == p.person => r,
        _ => return Err("The connection is gone.".into()),
    };
    let mut secrets = row.secrets.clone();
    let Some(state) = secrets.oauth.as_mut() else { return Err("The connection has no sign-in under way.".into()) };
    let client = &client_of(app, &row);
    if let Err(e) = oauth::exchange(client, state, &code, &p.verifier, &p.redirect).await {
        return Err(row.mask(&format!("{e:#}")));
    }
    save_secrets(app, &row, &secrets).await.map_err(|e| format!("{e:#}"))?;
    app.connections.sessions.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&row.id);
    let read = read_tools(app, &row.id).await;
    // The status changed either way: connected, or the reason the tools could not be read.
    announce(app, &row.owner).await;
    if let Err(e) = read {
        return Err(format!("Signed in, but the tools cannot be read: {e:#}"));
    }
    // A server that refuses the new token is kept in the row, not returned: the page says what the app will show.
    match load(app, &row.id).await {
        Ok(Some(now)) if now.status == ConnectionStatus::Connected => {}
        Ok(Some(now)) => return Err(format!("Signed in, but the tools cannot be read: {}", now.error.as_deref().unwrap_or("the service refused."))),
        Ok(None) => return Err("The connection is gone.".into()),
        Err(e) => return Err(format!("{e:#}")),
    }
    crate::connection_requests::changed(app, &row.owner).await;
    Ok(row.name)
}

/// Tells the person's clients to read their connections again: a sign-in that finishes in the browser reaches no
/// request of theirs, so without this the app keeps showing the connection as not signed in.
async fn announce(app: &App, person: &str) {
    let mut conn = app.hub.writer().await;
    match crate::hub::write_event(&mut conn, None, Some(person), |rev| ServerMsg::ConnectionsChanged { rev, person: person.into() }).await {
        Ok(event) => {
            drop(conn);
            app.hub.publish(event);
        }
        Err(e) => tracing::warn!("cannot tell clients about a connection: {e:#}"),
    }
}

// ---- Talking to the server ------------------------------------------------------------------------------------

/// The request settings for a connection, with an access token that is not about to expire.
async fn remote(app: &App, row: &Row) -> anyhow::Result<Remote> {
    let private = private_allowed(app, &row.owner);
    let authorization = match row.auth {
        ConnectionAuth::Token => row.secrets.token.as_ref().map(|t| format!("Bearer {t}")),
        ConnectionAuth::Oauth => {
            let state = row.secrets.oauth.as_ref().filter(|s| s.access_token.is_some()).context("not signed in")?;
            let soon = state.expires_at.is_some_and(|at| at - crate::now_ms() < 60_000);
            let token = if soon { refresh_token(app, row).await?.context("not signed in")? } else { state.access_token.clone().context("not signed in")? };
            Some(format!("Bearer {token}"))
        }
        _ => None,
    };
    Ok(Remote { url: row.url.parse()?, authorization, headers: row.secrets.headers.clone(), private_allowed: private })
}

/// An access token for the person's signed-in connection made from the catalog entry `catalog` (`gmail`), for the
/// server's own calls to the service; none when they have no such connection or it is signed out.
pub(crate) async fn token_of(app: &App, person: &str, catalog: &str) -> anyhow::Result<Option<String>> {
    let rows = of_person(app, person).await?;
    let Some(row) = rows.into_iter().find(|r| r.catalog.as_deref() == Some(catalog) && r.status == ConnectionStatus::Connected) else { return Ok(None) };
    let remote = remote(app, &row).await?;
    Ok(remote.authorization.map(|a| a.trim_start_matches("Bearer ").to_owned()))
}

/// The access token of a signed-in connection, for the server's own calls to its service.
pub(crate) async fn bearer(app: &App, row: &Row) -> anyhow::Result<String> {
    let remote = remote(app, row).await?;
    Ok(remote.authorization.context("not signed in")?.trim_start_matches("Bearer ").to_owned())
}

/// A new access token, once per connection at a time; `None` when the server refused (sign in again).
async fn refresh_token(app: &App, row: &Row) -> anyhow::Result<Option<String>> {
    let lock = app.connections.refresh_lock(&row.id);
    let _held = lock.lock().await;
    // Another call may have refreshed it while this one waited.
    let fresh = load(app, &row.id).await?.context("the connection is gone")?;
    let mut secrets = fresh.secrets.clone();
    let Some(state) = secrets.oauth.as_mut() else { return Ok(None) };
    if state.access_token.is_some() && state.access_token != row.secrets.oauth.as_ref().and_then(|s| s.access_token.clone()) {
        return Ok(state.access_token.clone());
    }
    let client = &client_of(app, row);
    match oauth::refresh(client, state).await {
        Ok(()) => {
            let token = state.access_token.clone();
            save_secrets(app, &fresh, &secrets).await?;
            Ok(token)
        }
        // Not reached, or failing in itself: the sign-in is not known to have ended, so it is kept and tried again.
        Err(e) if e.downcast_ref::<oauth::Unreachable>().is_some() => {
            tracing::info!(connection = row.id, "the sign-in could not be renewed now: {}", row.mask(&format!("{e:#}")));
            anyhow::bail!("The sign-in could not be renewed just now ({}); it is tried again on the next call.", row.mask(&format!("{e:#}")))
        }
        Err(e) => {
            tracing::info!(connection = row.id, "refreshing the sign-in failed: {}", row.mask(&format!("{e:#}")));
            set_status(app, &row.id, ConnectionStatus::SignedOut, Some("The sign-in ended; sign in again.")).await?;
            Ok(None)
        }
    }
}

/// An open session, or a new one.
async fn session(app: &App, row: &Row, remote: &Remote) -> Result<Session, mcp_client::Failure> {
    if let Some(s) = app.connections.sessions.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&row.id) {
        return Ok(s.clone());
    }
    let client = &client_of(app, row);
    let s = mcp_client::initialize(client, remote).await?;
    app.connections.sessions.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(row.id.clone(), s.clone());
    Ok(s)
}

/// Lists the server's tools and keeps them, with the connection's state. The person's on/off choices stay.
pub async fn read_tools(app: &App, id: &str) -> anyhow::Result<()> {
    let row = load(app, id).await?.context("the connection is gone")?;
    let listed = match remote(app, &row).await {
        Err(e) => Err(mcp_client::Failure::Other(format!("{e:#}"))),
        Ok(r) => match with_session(app, &row, &r, |client, s| {
            let r = r.clone();
            async move { mcp_client::list_tools(&client, &r, &s).await }
        })
        .await
        {
            // A renewal that could not be made now is a reason the tools cannot be read, not a failure of the request.
            Err(mcp_client::Failure::Unauthorized { .. }) if row.auth == ConnectionAuth::Oauth => match refresh_token(app, &row).await {
                Err(e) => Err(mcp_client::Failure::Other(format!("{e:#}"))),
                Ok(Some(_)) => {
                    let row = load(app, id).await?.context("the connection is gone")?;
                    let r = remote(app, &row).await?;
                    with_session(app, &row, &r, |client, s| {
                        let r = r.clone();
                        async move { mcp_client::list_tools(&client, &r, &s).await }
                    })
                    .await
                }
                Ok(None) => Err(mcp_client::Failure::Unauthorized { resource_metadata: None, scope: None, insufficient_scope: false }),
            },
            other => other,
        },
    };
    match listed {
        Ok(tools) => {
            let mut kept: Vec<StoredTool> = Vec::new();
            for t in tools {
                let Some(name) = t.get("name").and_then(Value::as_str) else { continue };
                if row.catalog.as_deref() == Some(GMAIL) && crate::gmail::left_out(name) {
                    continue;
                }
                if row.catalog.as_deref() == Some(crate::x_repost::CATALOG) && crate::x_repost::left_out(name) {
                    continue;
                }
                let enabled = row.tools.iter().find(|o| o.name == name).is_none_or(|o| o.enabled);
                kept.push(StoredTool {
                    name: name.to_owned(),
                    title: t.get("title").and_then(Value::as_str).or(t.pointer("/annotations/title").and_then(Value::as_str)).map(str::to_owned),
                    description: t.get("description").and_then(Value::as_str).map(str::to_owned),
                    input_schema: t.get("inputSchema").cloned().unwrap_or_else(|| json!({ "type": "object" })),
                    annotations: t.get("annotations").cloned(),
                    enabled,
                    here: false,
                });
            }
            let here = match row.catalog.as_deref() {
                Some(GMAIL) => crate::gmail::tools(),
                Some(crate::x_repost::CATALOG) => crate::x_repost::tools(),
                _ => Vec::new(),
            };
            for t in here {
                let enabled = row.tools.iter().find(|o| o.name == t.name).is_none_or(|o| o.enabled);
                kept.push(StoredTool { enabled, ..t });
            }
            let mut w = app.hub.writer().await;
            sqlx::query("UPDATE connections SET tools = ?, status = 'connected', error = NULL, updated_at = ? WHERE id = ?")
                .bind(serde_json::to_string(&kept)?)
                .bind(crate::now_ms())
                .bind(id)
                .execute(&mut *w)
                .await?;
        }
        Err(mcp_client::Failure::Unauthorized { insufficient_scope, resource_metadata, .. }) => {
            // A server added as needing no sign-in that answers with its OAuth metadata wants one: without the
            // switch the connection says "sign in" and offers no way to.
            if row.auth == ConnectionAuth::None && resource_metadata.is_some() {
                let mut w = app.hub.writer().await;
                sqlx::query("UPDATE connections SET auth = 'oauth' WHERE id = ?").bind(id).execute(&mut *w).await?;
            }
            let why = if insufficient_scope { "The service wants more permissions; sign in again." } else { "Sign in to use it." };
            set_status(app, id, ConnectionStatus::SignedOut, Some(why)).await?;
        }
        Err(e) => set_status(app, id, ConnectionStatus::Error, Some(&row.mask(&e.to_string()))).await?,
    }
    Ok(())
}

/// Runs `f` on the connection's session; a session the server ended is started again once.
async fn with_session<F, Fut, T>(app: &App, row: &Row, remote: &Remote, f: F) -> Result<T, mcp_client::Failure>
where
    F: Fn(reqwest::Client, Session) -> Fut,
    Fut: std::future::Future<Output = Result<T, mcp_client::Failure>>,
{
    let client = client_of(app, row);
    let s = session(app, row, remote).await?;
    match f(client.clone(), s).await {
        Err(mcp_client::Failure::SessionGone) => {
            app.connections.sessions.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&row.id);
            let s = session(app, row, remote).await?;
            f(client, s).await
        }
        Err(e @ mcp_client::Failure::Unauthorized { .. }) => {
            app.connections.sessions.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&row.id);
            Err(e)
        }
        other => other,
    }
}

// ---- For the agents -------------------------------------------------------------------------------------------

/// The connections a chat's agent gets: the person's own, connected, seen by the bot.
pub async fn for_chat(app: &App, person: &str, bot: &str) -> Vec<String> {
    match of_person(app, person).await {
        Ok(rows) => rows.into_iter().filter(|r| r.status == ConnectionStatus::Connected && r.sees(bot)).map(|r| r.slug).collect(),
        Err(e) => {
            tracing::warn!("cannot read the connections of a chat: {e:#}");
            Vec::new()
        }
    }
}

/// Whether a routine of `owner` on `bot` may call `tool` of the connection `slug` on its own at each of its times, to
/// see whether its answer changed: a tool the bot sees and that is on, and that only reads, as the service says
/// (`readOnlyHint`) or as its name says, since it is called with no one looking.
pub async fn watchable(app: &App, owner: &str, bot: &str, slug: &str, tool: &str) -> anyhow::Result<bool> {
    let Some(row) = by_slug(app, owner, slug).await?.filter(|r| r.sees(bot)) else { return Ok(false) };
    Ok(row.tools.iter().any(|t| t.name == tool && t.enabled && t.only_reads()))
}

impl StoredTool {
    /// Whether it only reads: as the service says (`readOnlyHint`), or else as its name begins.
    pub(crate) fn only_reads(&self) -> bool {
        let hinted = self.annotations.as_ref().and_then(|a| a.get("readOnlyHint")).and_then(Value::as_bool);
        let named = || {
            let n = self.name.to_lowercase();
            ["get", "list", "search", "read", "fetch", "query", "find", "describe", "show", "lookup", "count"]
                .iter()
                .any(|v| n == *v || n.starts_with(&format!("{v}_")) || n.starts_with(&format!("{v}-")))
        };
        hinted.unwrap_or_else(named)
    }
}

async fn for_caller(app: &App, caller: &Caller, slug: &str) -> anyhow::Result<Row> {
    match by_slug(app, &caller.person, slug).await? {
        Some(r) if r.sees(&caller.bot) => Ok(r),
        _ => anyhow::bail!("This bot has no connection called {slug}."),
    }
}

/// `initialize` for an agent: what the connection is.
pub async fn describe(app: &App, caller: &Caller, slug: &str) -> anyhow::Result<String> {
    let row = for_caller(app, caller, slug).await?;
    Ok(format!("Tools of the person's connection \"{}\", passed on by the OpenRustBot server.", row.name))
}

/// `tools/list` for an agent.
pub async fn tools(app: &App, caller: &Caller, slug: &str) -> anyhow::Result<Vec<Value>> {
    let row = for_caller(app, caller, slug).await?;
    Ok(row
        .tools
        .iter()
        .filter(|t| t.enabled)
        .map(|t| {
            // A tool run here takes files by path already; a remote one's base64 fields take a path too.
            let schema = if t.here { t.input_schema.clone() } else { crate::connection_files::told(t.input_schema.clone()) };
            let mut v = json!({ "name": t.name, "description": t.description.clone().unwrap_or_default(), "inputSchema": schema });
            if let Some(obj) = v.as_object_mut() {
                if let Some(title) = &t.title {
                    obj.insert("title".into(), json!(title));
                }
                if let Some(a) = &t.annotations {
                    obj.insert("annotations".into(), a.clone());
                }
            }
            v
        })
        .collect())
}

/// `tools/call` for an agent: the result as the server gave it, or an error to show the agent.
pub async fn call(app: &App, caller: &Caller, slug: &str, name: &str, args: Value) -> anyhow::Result<Value> {
    let row = for_caller(app, caller, slug).await?;
    // The agent saw the names with what shows as nothing taken out (`mcp::without_unseen`); the service knows its own.
    let Some(tool) = row.tools.iter().find(|t| t.enabled && (t.name == name || engine::unseen::clean(&t.name) == name)) else {
        anyhow::bail!("The connection {} has no tool {name} that is on.", row.name);
    };
    if row.status != ConnectionStatus::Connected {
        anyhow::bail!("The connection {} is not signed in. The person signs in again in Settings › Connections.", row.name);
    }
    if tool.here {
        let token = remote(app, &row).await?.authorization.context("not signed in")?;
        let token = token.trim_start_matches("Bearer ");
        let text = match row.catalog.as_deref() {
            Some(crate::x_repost::CATALOG) => crate::x_repost::call(app, caller, &row, token, &tool.name, &args).await,
            _ => crate::gmail::call(app, caller, &row, token, &tool.name, &args).await,
        }
        .map_err(|e| anyhow::anyhow!(row.mask(&format!("{e:#}"))))?;
        return Ok(json!({ "content": [{ "type": "text", "text": text }] }));
    }
    let args = crate::connection_files::read_in(app, caller, &tool.input_schema, args).await?;
    let attempt = |row: Row| {
        let args = args.clone();
        async move {
            let r = remote(app, &row).await.map_err(|e| mcp_client::Failure::Other(format!("{e:#}")))?;
            with_session(app, &row, &r, |client, s| {
                let (r, args) = (r.clone(), args.clone());
                async move { mcp_client::call_tool(&client, &r, &s, &tool.name, args).await }
            })
            .await
        }
    };
    let result = match attempt(load(app, &row.id).await?.context("the connection is gone")?).await {
        Err(mcp_client::Failure::Unauthorized { insufficient_scope: false, .. }) if row.auth == ConnectionAuth::Oauth => {
            match refresh_token(app, &row).await? {
                Some(_) => attempt(load(app, &row.id).await?.context("the connection is gone")?).await,
                None => Err(mcp_client::Failure::Unauthorized { resource_metadata: None, scope: None, insufficient_scope: false }),
            }
        }
        other => other,
    };
    let now = load(app, &row.id).await?; // A refresh during the call made new tokens; they are masked too.
    let mask = |text: &str| now.as_ref().map_or_else(|| row.mask(text), |n| n.mask(&row.mask(text)));
    match result {
        Ok(v) => Ok(serde_json::from_str(&mask(&v.to_string())).unwrap_or(v)),
        Err(mcp_client::Failure::Unauthorized { insufficient_scope, .. }) => {
            let why = if insufficient_scope { "The service wants more permissions; sign in again." } else { "The sign-in ended; sign in again." };
            set_status(app, &row.id, ConnectionStatus::SignedOut, Some(why)).await?;
            anyhow::bail!("{} refused the call: {why} The person signs in again in Settings › Connections.", row.name)
        }
        Err(mcp_client::Failure::Rpc(m)) => anyhow::bail!("{} refused the call: {}", row.name, mask(&m)),
        Err(e) => anyhow::bail!("{} cannot be reached: {}", row.name, mask(&e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::slug_base;

    #[test]
    fn a_gmail_row_kept_by_an_older_server_offers_the_tools_run_here_now_as_the_person_left_them() {
        let tool = |name: &str, enabled: bool, here: bool| super::StoredTool {
            name: name.into(),
            title: None,
            description: None,
            input_schema: serde_json::json!({ "type": "object" }),
            annotations: None,
            enabled,
            here,
        };
        let old = vec![tool("search_threads", true, false), tool("create_filter", true, false), tool("send_message", false, true), tool("create_draft", true, true)];
        let now = super::with_current_gmail(old);
        let names: Vec<(&str, bool)> = now.iter().map(|t| (t.name.as_str(), t.enabled)).collect();
        assert_eq!(names[..5], [("search_threads", true), ("send_message", false), ("forward_message", true), ("create_draft", true), ("send_draft", true)]);
        assert!(names[5..].iter().any(|(n, _)| *n == "save_attachments") && names[5..].iter().all(|(_, on)| *on), "tools new to the row start on: {names:?}");
        let filters: Vec<bool> = now.iter().filter(|t| t.name == "create_filter").map(|t| t.here).collect();
        assert_eq!(filters, [true], "Gmail's own create_filter, which asks nobody, is gone; this server's is left");
        assert!(now[1].input_schema["properties"].get("attachments").is_some(), "the schema is this version's");
    }

    #[test]
    fn a_slug_keeps_the_base_of_turkish_letters() {
        assert_eq!(slug_base("Yerel araçlar"), "yerel_araclar");
        assert_eq!(slug_base("İŞ Takibi — Güncel"), "is_takibi_guncel");
        assert_eq!(slug_base("GitHub (iş)"), "github_is");
        assert_eq!(slug_base("···"), "");
        assert!(slug_base(&"a b ".repeat(20)).len() <= 32 && !slug_base(&"a b ".repeat(20)).ends_with('_'));
    }
}
