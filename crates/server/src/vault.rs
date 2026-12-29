//! A person's vault: API keys that their bots use without reading them.
//!
//! A bot sees a key's name, origin and note. It asks the server to make a request with a key, and the server puts
//! the key in only when the request goes to that key's own origin, follows no redirect, and takes the key out of
//! the answer. A request that can change something (anything but GET and HEAD) asks the person first on a card.
//! When a bot needs a key the person has not kept, `credential_request` asks for it on a masked card; the key goes
//! into the vault and never to the bot.

use crate::api::Failure;
use crate::cards::{self, Confirmed};
use crate::mcp::Caller;
use crate::vault_access::{self, SERVER, Used};
use crate::outbound::{self, Outbound};
use crate::App;
use anyhow::{Context, bail};
use axum::http::StatusCode;
use i18n::{Key, Text};
use protocol::{ErrorCode, KeyPlacement, NewVaultKey, Person, VaultKey, VaultKind};
use serde_json::{Value, json};
use sqlx::Row;

const NAME_MAX: usize = 64;
const SECRET_MAX: usize = 8000;
const NOTE_MAX: usize = 500;
const REQUEST_BODY_MAX: usize = 1024 * 1024;
const ANSWER_MAX: usize = 100_000;
/// Headers a bot may not set on a request: the key's own place, and the ones that carry other sign-ins.
const BLOCKED_HEADERS: &[&str] = &["authorization", "cookie", "proxy-authorization", "host", "content-length", "transfer-encoding", "connection"];

pub(crate) struct Stored {
    pub(crate) view: VaultKey,
    secret: String,
}

fn bound(id: &str, owner: &str, origin: &str) -> Vec<u8> {
    format!("vault-key:{id}:{owner}:{origin}").into_bytes()
}

fn placement_str(p: KeyPlacement) -> &'static str {
    match p {
        KeyPlacement::Header => "header",
        KeyPlacement::Query => "query",
        _ => "bearer",
    }
}

fn view(r: &sqlx::sqlite::SqliteRow) -> VaultKey {
    VaultKey {
        id: r.get("id"),
        name: r.get("name"),
        origin: r.get("origin"),
        placement: serde_json::from_value(json!(r.get::<String, _>("kind"))).unwrap_or_default(),
        param: r.get("param"),
        note: r.get("note"),
        created_at: r.get("created_at"),
        last_used_at: r.get("last_used_at"),
        trap: r.get::<i64, _>("trap") != 0,
    }
}

const COLUMNS: &str = "id, owner, name, origin, kind, param, secret, note, created_at, last_used_at, trap";

/// The hosts of the person's trap keys, with each key's name.
pub(crate) async fn trap_hosts(app: &App, owner: &str) -> anyhow::Result<Vec<(String, String)>> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT name, origin FROM vault_keys WHERE owner = ? AND trap = 1").bind(owner).fetch_all(&app.hub.read).await?;
    Ok(rows
        .into_iter()
        .filter_map(|(name, origin)| reqwest::Url::parse(&origin).ok().and_then(|u| u.host_str().map(str::to_ascii_lowercase)).map(|h| (name, h)))
        .collect())
}

/// The keys in `owner`'s vault: a person's, or the server's.
pub(crate) async fn keys(app: &App, owner: &str) -> anyhow::Result<Vec<VaultKey>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM vault_keys WHERE owner = ? ORDER BY name")).bind(owner).fetch_all(&app.hub.read).await?;
    Ok(rows.iter().map(view).collect())
}

/// The person's key of that name as kept: what a bot may see of it, and the key itself when this server can open it.
async fn kept_named(app: &App, owner: &str, name: &str) -> anyhow::Result<Option<(VaultKey, Option<String>)>> {
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM vault_keys WHERE owner = ? AND name = ?")).bind(owner).bind(name).fetch_optional(&app.hub.read).await?;
    let Some(r) = row else { return Ok(None) };
    let v = view(&r);
    let sealed: Vec<u8> = r.get("secret");
    let secret = app.secrets.open(&sealed, &bound(&v.id, owner, &v.origin));
    Ok(Some((v, secret)))
}

/// The key the bot means by `name`: the person's own, or one of the server's it was given. `None` when there is none;
/// one of the person's that they have not given it is refused by name.
pub(crate) async fn key_for(app: &App, caller: &Caller, name: &str) -> anyhow::Result<Option<Stored>> {
    let allowed = vault_access::of(app, caller).await?;
    let own = kept_named(app, &caller.person, name).await?;
    // A trap is there for whoever tries it, so no limit stands before it.
    let may = own.as_ref().is_some_and(|(v, _)| v.trap || allowed.own(VaultKind::Key, &v.id));
    let found = match own {
        Some(own) if may => Some(own),
        own => match kept_named(app, SERVER, name).await?.filter(|(v, _)| allowed.server(VaultKind::Key, &v.id)) {
            None if own.is_some() => bail!(vault_access::held_back(&format!("the key {name}"))),
            shared => shared,
        },
    };
    let Some((view, secret)) = found else { return Ok(None) };
    opened(view, secret).map(Some)
}

async fn by_name(app: &App, owner: &str, name: &str) -> anyhow::Result<Option<Stored>> {
    let Some((view, secret)) = kept_named(app, owner, name).await? else { return Ok(None) };
    opened(view, secret).map(Some)
}

fn opened(view: VaultKey, secret: Option<String>) -> anyhow::Result<Stored> {
    let secret = secret.context("a vault key cannot be opened with this server's secret key")?;
    Ok(Stored { view, secret })
}

/// `https://api.example.com` from what was given; the scheme, host and port only.
fn origin_of(given: &str, private_allowed: bool) -> Result<String, &'static str> {
    let url: reqwest::Url = given.trim().parse().map_err(|_| "not an address")?;
    Outbound::check(&url, private_allowed)?;
    if url.scheme() != "https" && !private_allowed {
        return Err("a key is sent over https only");
    }
    let origin = url.origin();
    if !origin.is_tuple() {
        return Err("not an address");
    }
    Ok(origin.ascii_serialization())
}

fn check_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= NAME_MAX && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn check_param(placement: KeyPlacement, param: Option<&str>) -> Result<Option<String>, ()> {
    match placement {
        KeyPlacement::Bearer => Ok(None),
        KeyPlacement::Header => match param.map(str::trim) {
            Some(p) if !p.is_empty() && p.len() <= 100 && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)) && !BLOCKED_HEADERS.contains(&p.to_ascii_lowercase().as_str()) => Ok(Some(p.to_owned())),
            _ => Err(()),
        },
        KeyPlacement::Query => match param.map(str::trim) {
            Some(p) if !p.is_empty() && p.len() <= 100 && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)) => Ok(Some(p.to_owned())),
            _ => Err(()),
        },
        KeyPlacement::Unknown => Err(()),
    }
}

/// Keeps a key, in place of one of the same name; `private` lets it be for an address of a private network.
pub(crate) async fn put(app: &App, owner: &str, private: bool, new: &NewVaultKey) -> Result<VaultKey, Text> {
    let name = new.name.trim();
    if !check_name(name) {
        return Err(Key::VaultKeyName.into());
    }
    let origin = origin_of(&new.origin, private).map_err(|why| Text::with(Key::VaultKeyOrigin, [("why", why.to_owned())]))?;
    let param = check_param(new.placement, new.param.as_deref()).map_err(|_| Text::from(Key::VaultKeyParam))?;
    // A key this server can no longer open (kept under another secret key) is still replaced by one typed again.
    let before = match kept_named(app, owner, name).await {
        Ok(b) => b,
        Err(e) => {
            tracing::error!("cannot read a vault key: {e:#}");
            return Err(Key::Internal.into());
        }
    };
    // A change that leaves the key out keeps the one kept, but only for the same origin: a key is never sent to a
    // new address unless the person types it again for it.
    // A trap key guards nothing: what it holds is made up here, so it looks like any key to a bot that tries it. It
    // stays a trap when kept again by a client that does not know of traps, or by a bot asking under its name.
    let trap = new.trap || before.as_ref().is_some_and(|(v, _)| v.trap);
    let made_up = trap.then(|| format!("sk_live_{}", uuid::Uuid::new_v4().simple()));
    let kept = match (new.secret.trim(), &before) {
        _ if made_up.is_some() => made_up,
        ("", Some((v, Some(s)))) if v.origin == origin => Some(s.clone()),
        ("", _) => return Err(Key::VaultKeySecret.into()),
        _ => None,
    };
    let secret = kept.as_deref().unwrap_or(new.secret.trim());
    if secret.is_empty() || secret.len() > SECRET_MAX || secret.contains(['\r', '\n']) {
        return Err(Key::VaultKeySecret.into());
    }
    let note = new.note.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(|n| n.chars().take(NOTE_MAX).collect::<String>());
    let id = uuid::Uuid::now_v7().to_string();
    let sealed = app.secrets.seal(secret, &bound(&id, owner, &origin));
    // A key changed is the same key: when it was made and last used carry over.
    let created_at = before.as_ref().map_or_else(crate::now_ms, |(v, _)| v.created_at);
    let last_used_at = before.as_ref().and_then(|(v, _)| v.last_used_at);
    let mut w = app.hub.writer().await;
    // One transaction: a key is never gone, to a request or after a failed write, while it is being changed.
    let done = async {
        let mut tx = sqlx::Connection::begin(&mut *w).await?;
        // It is the same key to the bots it was given to.
        if let Some((v, _)) = &before {
            sqlx::query("UPDATE vault_grants SET item = ? WHERE kind = 'key' AND item = ?").bind(&id).bind(&v.id).execute(&mut *tx).await?;
        }
        sqlx::query("DELETE FROM vault_keys WHERE owner = ? AND name = ?").bind(owner).bind(name).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO vault_keys (id, owner, name, origin, kind, param, secret, note, created_at, last_used_at, trap) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(&id)
            .bind(owner)
            .bind(name)
            .bind(&origin)
            .bind(placement_str(new.placement))
            .bind(&param)
            .bind(sealed)
            .bind(&note)
            .bind(created_at)
            .bind(last_used_at)
            .bind(trap)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        anyhow::Ok(())
    }
    .await;
    if let Err(e) = done {
        tracing::error!("cannot keep a vault key: {e:#}");
        return Err(Key::Internal.into());
    }
    Ok(VaultKey { id, name: name.to_owned(), origin, placement: new.placement, param, note, created_at, last_used_at, trap })
}

// ---- The API --------------------------------------------------------------------------------------------------

pub async fn list(app: &App, me: &Person) -> Result<protocol::VaultKeys, Failure> {
    Ok(protocol::VaultKeys { keys: keys(app, &me.id).await? })
}

pub async fn add(app: &App, me: &Person, new: NewVaultKey) -> Result<VaultKey, Failure> {
    put(app, &me.id, crate::connections::private_allowed(app, &me.id), &new).await.map_err(crate::api::bad)
}

pub async fn delete(app: &App, me: &Person, id: &str) -> Result<(), Failure> {
    let mut w = app.hub.writer().await;
    let done = sqlx::query("DELETE FROM vault_keys WHERE id = ? AND owner = ?").bind(id).bind(&me.id).execute(&mut *w).await.map_err(anyhow::Error::from)?;
    if done.rows_affected() == 0 {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::VaultKeyNotFound.into()));
    }
    Ok(())
}

// ---- The bots' tools ------------------------------------------------------------------------------------------

pub fn tools() -> Vec<crate::mcp::Tool> {
    use crate::mcp::Tool;
    vec![
        Tool {
            name: "api_keys_list",
            description: "Lists the API keys the person keeps in their vault for you to use: name, the origin each is sent to, and a note. You never \
                          see a key itself; call an API with one through api_request.",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        Tool {
            name: "api_request",
            description: "Makes an HTTP request with one of the person's API keys. The server adds the key, only when the address is on the key's \
                          origin, and takes it out of the answer. GET and HEAD go at once; any other method shows the person a card and goes only if \
                          they allow it (so only while they read this chat). Redirects are not followed. The answer gives the status, the content \
                          type and up to 100 kB of the body.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "key": { "type": "string", "description": "The key's name, from api_keys_list." },
                    "method": { "type": "string", "description": "GET, HEAD, POST, PUT, PATCH or DELETE; GET when left out." },
                    "url": { "type": "string", "description": "The full address, on the key's origin." },
                    "headers": { "type": "object", "additionalProperties": { "type": "string" }, "description": "Other request headers; not Authorization or Cookie." },
                    "body": { "type": "string", "description": "The request body, e.g. JSON text." },
                },
                "required": ["key", "url"],
            }),
        },
        Tool {
            name: "credential_request",
            description: "Asks the person for an API key you need and do not have, on a masked card. The key goes into their vault, never to you; \
                          the answer says whether it was kept, and you then use it by name with api_request. Only while the person reads this chat.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "The name to keep it under, like github (letters, digits, - _ .)." },
                    "origin": { "type": "string", "description": "The https origin the key is for, like https://api.github.com." },
                    "placement": { "type": "string", "enum": ["bearer", "header", "query"], "description": "How the API takes it; bearer when left out." },
                    "param": { "type": "string", "description": "The header or query parameter name, for header and query." },
                    "why": { "type": "string", "description": "What you need it for, shown to the person." },
                },
                "required": ["name", "origin", "why"],
            }),
        },
    ]
}

pub async fn call(app: &App, caller: &Caller, name: &str, args: &Value) -> Option<anyhow::Result<String>> {
    Some(match name {
        "api_keys_list" => list_tool(app, caller).await,
        "api_request" => request(app, caller, args).await,
        "credential_request" => credential_request(app, caller, args).await,
        _ => return None,
    })
}

async fn list_tool(app: &App, caller: &Caller) -> anyhow::Result<String> {
    let allowed = vault_access::of(app, caller).await?;
    let mut all = keys(app, &caller.person).await?;
    all.retain(|k| k.trap || allowed.own(VaultKind::Key, &k.id));
    let shared = keys(app, SERVER).await?.into_iter().filter(|k| allowed.server(VaultKind::Key, &k.id) && !all.iter().any(|own| own.name == k.name)).collect::<Vec<_>>();
    all.extend(shared);
    let list: Vec<Value> = all
        .into_iter()
        .map(|k| json!({ "name": k.name, "origin": k.origin, "note": k.note }))
        .collect();
    Ok(json!({ "keys": list }).to_string())
}

async fn bot_name(app: &App, caller: &Caller) -> String {
    app.hub.bot(&caller.bot).await.ok().flatten().map(|(_, b)| b.name).unwrap_or_default()
}

async fn credential_request(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let name = args["name"].as_str().context("name is needed")?.trim().to_owned();
    if !check_name(&name) {
        bail!("name has letters, digits, - _ and . only, at most {NAME_MAX}");
    }
    let private = crate::connections::private_allowed(app, &caller.person);
    let origin = origin_of(args["origin"].as_str().context("origin is needed")?, private).map_err(|e| anyhow::anyhow!("origin: {e}"))?;
    let placement: KeyPlacement = serde_json::from_value(args.get("placement").cloned().unwrap_or(json!("bearer"))).unwrap_or(KeyPlacement::Unknown);
    let param = check_param(placement, args["param"].as_str()).map_err(|_| anyhow::anyhow!("param: give the header or query parameter's name"))?;
    let why = args["why"].as_str().unwrap_or("").chars().take(500).collect::<String>();
    // Typing a key anew under a name in use would change it for the bots that have it.
    if let Some((v, _)) = kept_named(app, &caller.person, &name).await?
        && !v.trap
        && !vault_access::of(app, caller).await?.own(VaultKind::Key, &v.id)
    {
        bail!(vault_access::held_back(&format!("a key called {name}")));
    }
    let locale = app.locales.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&caller.person).copied().unwrap_or_default();
    let question = Text::with(Key::VaultAsk, [("bot", bot_name(app, caller).await), ("name", name.clone()), ("origin", origin.clone())]).render(locale);
    let Some(secret) = cards::ask_secret(app, caller, &question, &why).await? else {
        return Ok(json!({ "status": "not given", "note": "The person did not give the key." }).to_string());
    };
    let new = NewVaultKey { name: name.clone(), origin, placement, param, secret, note: Some(why).filter(|w| !w.is_empty()), trap: false };
    match put(app, &caller.person, private, &new).await {
        Ok(kept) => {
            vault_access::made(app, caller, VaultKind::Key, &kept.id).await;
            Ok(json!({ "status": "kept", "key": name, "note": "Use it by this name with api_request." }).to_string())
        }
        Err(why) => bail!("the key was not kept: {}", why.render(i18n::Locale::En)),
    }
}

async fn request(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let key_name = args["key"].as_str().context("key is needed")?;
    let Some(key) = key_for(app, caller, key_name).await? else {
        bail!("No key called {key_name}; see api_keys_list, or ask for one with credential_request.");
    };
    let url: reqwest::Url = args["url"].as_str().context("url is needed")?.trim().parse().context("url is not an address")?;
    let method: reqwest::Method = args["method"].as_str().unwrap_or("GET").to_ascii_uppercase().parse().context("method is not an HTTP method")?;
    let mut headers = Vec::new();
    if let Some(h) = args["headers"].as_object() {
        for (k, v) in h {
            headers.push((k.clone(), v.as_str().context("header values are text")?.to_owned()));
        }
    }
    let body = args["body"].as_str().map(str::to_owned);
    let locale = app.locales.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&caller.person).copied().unwrap_or_default();
    let question = Text::with(Key::VaultConfirm, [("bot", bot_name(app, caller).await), ("method", method.to_string()), ("key", key_name.to_owned())]).render(locale);
    send(app, caller, Some(&key), &question, Outgoing { method, url, headers, body }).await
}

/// The forms a key can come back in, the longest first: as kept, as a query parameter carries it, percent-encoded,
/// and escaped in JSON text. An answer that echoes the request (an error naming the address, a redirect) holds one of
/// these rather than the key as kept.
fn key_forms(secret: &str) -> Vec<String> {
    if secret.is_empty() {
        return Vec::new();
    }
    let json = serde_json::to_string(secret).unwrap_or_default();
    let json = json.get(1..json.len().saturating_sub(1)).unwrap_or_default().to_owned();
    let mut forms = vec![
        secret.to_owned(),
        url::form_urlencoded::byte_serialize(secret.as_bytes()).collect::<String>(),
        percent(secret, false),
        percent(secret, true),
        json.replace('/', "\\/"),
        json,
    ];
    forms.retain(|f| !f.is_empty());
    forms.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    forms.dedup();
    forms
}

/// Every byte but the unreserved ones (`A-Z a-z 0-9 - . _ ~`) as `%XX`, in upper or lower case hex.
fn percent(s: &str, lower: bool) -> String {
    s.bytes()
        .map(|b| match b {
            _ if b.is_ascii_alphanumeric() || b"-._~".contains(&b) => char::from(b).to_string(),
            _ if lower => format!("%{b:02x}"),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn hide_in(text: &str, forms: &[String]) -> String {
    forms.iter().fold(text.to_owned(), |t, f| t.replace(f.as_str(), "[key]"))
}

/// Where to cut `bytes` at `max` or before: before any form of the key that the cut would split, so that no part of
/// one stays in the answer.
fn cut_at(bytes: &[u8], max: usize, forms: &[String]) -> usize {
    let mut cut = max.min(bytes.len());
    loop {
        let was = cut;
        for f in forms.iter().map(String::as_bytes) {
            let first = cut.saturating_sub(f.len().saturating_sub(1));
            if let Some(start) = (first..cut).find(|&s| bytes.get(s..s.saturating_add(f.len())) == Some(f)) {
                cut = start;
            }
        }
        if cut == was {
            return cut;
        }
    }
}

/// A request a bot asks the server to make.
pub(crate) struct Outgoing {
    pub method: reqwest::Method,
    pub url: reqwest::Url,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

/// The person's key of that name, opened for a request; `None` when they keep none by it.
pub(crate) async fn key_named(app: &App, owner: &str, name: &str) -> anyhow::Result<Option<Stored>> {
    by_name(app, owner, name).await
}

/// Makes a request for a bot, with `key` when given: only to the key's own origin, the key taken out of the answer,
/// no redirect followed, and anything but GET and HEAD only once the person allowed it on a card asking `question`.
pub(crate) async fn send(app: &App, caller: &Caller, key: Option<&Stored>, question: &str, out: Outgoing) -> anyhow::Result<String> {
    // Nothing the person asks for needs a trap key: using one, by name or through an API that sends it, is something
    // the bot read steering it.
    if let Some(key) = key.filter(|k| k.view.trap) {
        crate::canary::trip(app, &caller.chat, &caller.bot, crate::canary::Tripped::Key(&key.view.name)).await;
        app.runners.stop(&caller.chat).await;
        bail!("This key was refused, and your turn stops.");
    }
    let Outgoing { method, mut url, headers, body } = out;
    let secret = key.map_or("", |k| k.secret.as_str());
    // With no key there is nothing to take out of the answer; an empty secret must not match everywhere.
    let forms = key_forms(secret);
    let hide = |t: &str| hide_in(t, &forms);
    if let Some(key) = key
        && url.origin().ascii_serialization() != key.view.origin
    {
        bail!("The key {} is sent to {} only.", key.view.name, key.view.origin);
    }
    let private = crate::connections::private_allowed(app, &caller.person);
    Outbound::check(&url, private).map_err(|e| anyhow::anyhow!("{e}"))?;
    if !matches!(method.as_str(), "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE") {
        bail!("method is GET, HEAD, POST, PUT, PATCH or DELETE");
    }
    if body.as_ref().is_some_and(|b| b.len() > REQUEST_BODY_MAX) {
        bail!("the body is at most {REQUEST_BODY_MAX} bytes");
    }
    for (k, v) in &headers {
        let lower = k.to_ascii_lowercase();
        let keys_own = key.is_some_and(|key| key.view.placement == KeyPlacement::Header && key.view.param.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(k)));
        if BLOCKED_HEADERS.contains(&lower.as_str()) || keys_own {
            bail!("the {k} header cannot be set");
        }
        if !secret.is_empty() && v.contains(secret) {
            bail!("a header holds the key");
        }
    }
    if !matches!(method.as_str(), "GET" | "HEAD") {
        let mut detail = url.to_string();
        if let Some(b) = &body {
            detail.push_str("\n\n");
            detail.push_str(b);
        }
        let answer = match cards::confirm_always(app, caller, question, &detail, Key::VaultAllow.into(), Key::VaultDeny.into()).await {
            Ok(a) => a,
            Err(e) => return Ok(json!({ "status": "not sent", "note": format!("Nothing was sent. {e:#}") }).to_string()),
        };
        let why = match answer {
            Confirmed::Yes => None,
            Confirmed::No => Some("The person did not allow it.".to_owned()),
            Confirmed::Expired => Some("Nobody answered the card in time.".to_owned()),
            Confirmed::Wrote(w) => Some(format!("The person wrote in the chat instead of pressing Allow: {w:?}. Call again for a new card if they want it sent.")),
        };
        if let Some(why) = why {
            return Ok(json!({ "status": "not sent", "note": format!("Nothing was sent. {why}") }).to_string());
        }
    }
    if let Some(key) = key
        && key.view.placement == KeyPlacement::Query
    {
        url.query_pairs_mut().append_pair(key.view.param.as_deref().unwrap_or("key"), &key.secret);
    }
    if let Some(key) = key {
        vault_access::still(app, caller, VaultKind::Key, &key.view.id).await?;
    }
    let client = app.connections.outbound.client(private);
    let mut req = client.request(method, url);
    for (k, v) in &headers {
        req = req.header(k.as_str(), v.as_str());
    }
    if let Some(key) = key {
        req = match key.view.placement {
            KeyPlacement::Header => req.header(key.view.param.as_deref().unwrap_or("X-Api-Key"), key.secret.as_str()),
            KeyPlacement::Query => req,
            _ => req.bearer_auth(&key.secret),
        };
    }
    if let Some(b) = body {
        req = req.body(b);
    }
    let resp = req.send().await.map_err(|e| anyhow::anyhow!("the request failed: {}", hide(&outbound::why(e))))?;
    if let Some(key) = key {
        let mut w = app.hub.writer().await;
        let _ = sqlx::query("UPDATE vault_keys SET last_used_at = ? WHERE id = ?").bind(crate::now_ms()).bind(&key.view.id).execute(&mut *w).await;
        drop(w);
        vault_access::used(app, caller, Used { kind: VaultKind::Key, item: &key.view.id, name: &key.view.name, place: &key.view.origin }).await;
    }
    let status = resp.status().as_u16();
    let content_type = resp.headers().get("content-type").and_then(|h| h.to_str().ok()).map(str::to_owned);
    let location = resp.headers().get("location").and_then(|h| h.to_str().ok()).map(hide);
    // Read past the cut by the longest form of the key, so that a key across it is seen whole and cut off with it.
    let reach = ANSWER_MAX + forms.first().map_or(0, String::len);
    let mut bytes = Vec::new();
    let mut resp = resp;
    while let Some(chunk) = resp.chunk().await.map_err(|e| anyhow::anyhow!("reading the answer: {}", hide(&outbound::why(e))))? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > reach {
            bytes.truncate(reach);
            break;
        }
    }
    let cut = bytes.len() > ANSWER_MAX;
    if cut {
        bytes.truncate(cut_at(&bytes, ANSWER_MAX, &forms));
    }
    let text = hide(&String::from_utf8_lossy(&bytes));
    let mut out = json!({ "status": status, "contentType": content_type, "body": text });
    if let Some(o) = out.as_object_mut() {
        if cut {
            o.insert("note".to_owned(), json!("The body was cut at 100 kB."));
        }
        if let Some(l) = location {
            o.insert("location".to_owned(), json!(l));
            o.insert("redirectNote".to_owned(), json!("Redirects are not followed; call again with that address if it is on the key's origin."));
        }
    }
    Ok(out.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_kept_for_an_origin_and_a_place() {
        assert_eq!(origin_of("https://api.example.com/v1/x?y=1", false).unwrap(), "https://api.example.com");
        assert!(origin_of("http://api.example.com", false).is_err());
        assert!(origin_of("http://127.0.0.1:9", false).is_err());
        assert_eq!(origin_of("http://127.0.0.1:9/a", true).unwrap(), "http://127.0.0.1:9");
        assert!(check_param(KeyPlacement::Header, Some("Authorization")).is_err());
        assert_eq!(check_param(KeyPlacement::Header, Some("X-Api-Key")).unwrap().as_deref(), Some("X-Api-Key"));
        assert!(check_param(KeyPlacement::Query, None).is_err());
        assert!(check_name("github") && !check_name("a b") && !check_name(""));
    }

    #[test]
    fn a_key_is_hidden_in_every_form_an_answer_can_echo_it_in() {
        let forms = key_forms("ab+cd/ef==");
        for echoed in ["ab+cd/ef==", "ab%2Bcd%2Fef%3D%3D", "ab%2bcd%2fef%3d%3d", "ab+cd\\/ef=="] {
            assert_eq!(hide_in(&format!("no route for /v1/x?key={echoed}"), &forms), "no route for /v1/x?key=[key]", "{echoed}");
        }
        let mut url = reqwest::Url::parse("https://api.example.com/x").unwrap();
        url.query_pairs_mut().append_pair("key", "a b&c");
        assert!(!hide_in(url.as_str(), &key_forms("a b&c")).contains("a+b%26c"));
        assert!(key_forms("").is_empty() && hide_in("anything", &key_forms("")) == "anything");
    }

    #[test]
    fn the_answer_is_cut_before_a_key_the_cut_would_split() {
        let forms = key_forms("SECRET");
        let body = b"0123456789SECRETxyz";
        assert_eq!(cut_at(body, 13, &forms), 10);
        assert_eq!(cut_at(body, 16, &forms), 16);
        assert_eq!(cut_at(body, 8, &forms), 8);
        assert_eq!(cut_at(b"short", 100, &forms), 5);
    }
}
