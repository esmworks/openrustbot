//! OpenAPI documents in a person's vault: a bot lists an API's operations (`api_operations`) and calls one by its id
//! (`api_call`). The server builds the request from the document, to the API's own address, and sends it the way
//! `api_request` does: with the vault key the person chose, the key taken out of the answer, no redirect followed, and
//! anything but a read only once the person allowed it on a card.

use crate::App;
use crate::api::Failure;
use crate::mcp::{Caller, Tool};
use crate::vault::{self, Outgoing};
use anyhow::{Context, bail};
use axum::http::StatusCode;
use i18n::{Key, Text};
use protocol::{ApiDocument, ErrorCode, NewApiDocument, Person};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::Row;

const NAME_MAX: usize = 40;
const MAX_OPERATIONS: usize = 400;
const SPEC_MAX: usize = 4 * 1024 * 1024;
/// A request body's schema as the bot is shown it, cut to this.
const BODY_CHARS: usize = 1500;
/// How many operations one list shows the bot.
const LISTED_MAX: usize = 60;
const METHODS: &[&str] = &["get", "post", "put", "patch", "delete", "head"];

/// An operation as a bot calls it: what goes where, read once from the document.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Operation {
    pub id: String,
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub params: Vec<Param>,
    /// The request body's JSON schema, shortened; empty when it takes none.
    #[serde(default)]
    pub body: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Param {
    pub name: String,
    /// path, query or header.
    #[serde(rename = "in")]
    pub at: String,
    pub required: bool,
    #[serde(rename = "type")]
    pub kind: String,
}

fn obj(v: &Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

fn text(v: Option<&Value>) -> String {
    v.and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// What a local `$ref` (`#/components/schemas/Pet`) points at in the document; the value itself otherwise.
fn deref<'a>(spec: &'a Value, v: &'a Value, depth: u32) -> &'a Value {
    let Some(r) = v.get("$ref").and_then(Value::as_str).and_then(|r| r.strip_prefix('#')) else { return v };
    if depth > 8 {
        return v;
    }
    let pointer = r.to_owned();
    match spec.pointer(&pointer) {
        Some(found) => deref(spec, found, depth + 1),
        None => v,
    }
}

/// A schema with its references filled in, a few levels deep; deeper ones keep their name. Examples are left out.
fn expand(spec: &Value, v: &Value, depth: u32) -> Value {
    match v {
        Value::Array(list) => Value::Array(list.iter().map(|x| expand(spec, x, depth)).collect()),
        Value::Object(o) => {
            if let Some(r) = o.get("$ref").and_then(Value::as_str) {
                if depth >= 3 {
                    return json!({ "$ref": r.rsplit('/').next().unwrap_or(r) });
                }
                return expand(spec, deref(spec, v, 0), depth + 1);
            }
            Value::Object(o.iter().filter(|(k, _)| !matches!(k.as_str(), "example" | "examples" | "xml")).map(|(k, x)| (k.clone(), expand(spec, x, depth))).collect())
        }
        other => other.clone(),
    }
}

/// `GET /pets/{id}` → `get_pets_id`, for an operation without an id.
fn op_id(method: &str, path: &str) -> String {
    let mut out = format!("{method}_");
    let mut gap = false;
    for c in path.chars().filter(|c| !matches!(c, '{' | '}')) {
        if c.is_ascii_alphanumeric() {
            if gap && !out.ends_with('_') {
                out.push('_');
            }
            out.push(c);
            gap = false;
        } else {
            gap = true;
        }
    }
    out.chars().take(120).collect()
}

fn cut(v: &str, max: usize) -> String {
    v.chars().take(max).collect()
}

/// The title, the address the first server names, and the operations of an OpenAPI 3 (or Swagger 2) document.
pub fn read_spec(spec: &Value) -> (String, Option<String>, Vec<Operation>) {
    let title = cut(&text(spec.pointer("/info/title")), 200);
    let server = match spec.get("servers").and_then(Value::as_array).and_then(|s| s.first()) {
        Some(first) => Some(text(first.get("url"))).filter(|u| !u.is_empty()),
        None => spec.get("host").and_then(Value::as_str).map(|host| {
            let schemes: Vec<&str> = spec.get("schemes").and_then(Value::as_array).map(|s| s.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
            let scheme = if schemes.is_empty() || schemes.contains(&"https") { "https" } else { schemes.first().copied().unwrap_or("https") };
            format!("{scheme}://{host}{}", text(spec.get("basePath")))
        }),
    };
    let mut ops = vec![];
    for (path, raw) in obj(spec.get("paths").unwrap_or(&Value::Null)) {
        // A path that does not start at the API's root could name another host or port once joined to its address.
        if !path.starts_with('/') {
            continue;
        }
        let item = deref(spec, &raw, 0).clone();
        let shared: Vec<Value> = item.get("parameters").and_then(Value::as_array).cloned().unwrap_or_default();
        for method in METHODS {
            let Some(op) = item.get(*method) else { continue };
            if ops.len() >= MAX_OPERATIONS {
                break;
            }
            let mut params: Vec<Param> = vec![];
            let mut body = String::new();
            let own: Vec<Value> = op.get("parameters").and_then(Value::as_array).cloned().unwrap_or_default();
            for p in shared.iter().chain(own.iter()) {
                let p = deref(spec, p, 0);
                let at = text(p.get("in"));
                if at == "body" {
                    body = cut(&expand(spec, p.get("schema").unwrap_or(&Value::Null), 0).to_string(), BODY_CHARS);
                    continue;
                }
                if !matches!(at.as_str(), "path" | "query" | "header") {
                    continue;
                }
                let schema = deref(spec, p.get("schema").unwrap_or(&Value::Null), 0);
                let kind = Some(text(schema.get("type"))).filter(|t| !t.is_empty()).or_else(|| Some(text(p.get("type"))).filter(|t| !t.is_empty())).unwrap_or_else(|| "string".into());
                let entry = Param { name: text(p.get("name")), required: at == "path" || p.get("required") == Some(&Value::Bool(true)), at, kind };
                match params.iter_mut().find(|x| x.name == entry.name && x.at == entry.at) {
                    Some(known) => *known = entry,
                    None => params.push(entry),
                }
            }
            let content = obj(deref(spec, op.get("requestBody").unwrap_or(&Value::Null), 0).get("content").unwrap_or(&Value::Null));
            if let Some(media) = content.get("application/json").or_else(|| content.values().next()) {
                body = cut(&expand(spec, media.get("schema").unwrap_or(&Value::Null), 0).to_string(), BODY_CHARS);
            }
            let id = Some(text(op.get("operationId"))).filter(|i| !i.is_empty()).unwrap_or_else(|| op_id(method, &path));
            let summary = Some(text(op.get("summary"))).filter(|s| !s.is_empty()).unwrap_or_else(|| text(op.get("description")));
            ops.push(Operation {
                id: cut(&id, 120),
                method: method.to_ascii_uppercase(),
                path: path.clone(),
                summary: cut(&summary.split_whitespace().collect::<Vec<_>>().join(" "), 300),
                params,
                body,
            });
        }
    }
    (title, server, ops)
}

/// An API's address: https, or plain http on the person's own network when the server allows it; no sign-in in it,
/// no query, no trailing slash.
fn base_of(raw: &str, relative_to: Option<&str>, private: bool) -> Option<String> {
    let mut url = match relative_to.and_then(|r| url::Url::parse(r).ok()) {
        Some(base) => base.join(raw).ok()?,
        None => url::Url::parse(raw).ok()?,
    };
    if !url.username().is_empty() || url.password().is_some() || url.host_str().is_none() {
        return None;
    }
    let ok = url.scheme() == "https" || (url.scheme() == "http" && private);
    url.set_query(None);
    url.set_fragment(None);
    ok.then(|| url.to_string().trim_end_matches('/').to_owned())
}

fn check_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= NAME_MAX && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

const COLUMNS: &str = "id, name, title, spec_url, base_url, key_name, operations, created_at, read_at";

fn view(r: &sqlx::sqlite::SqliteRow) -> (ApiDocument, Vec<Operation>) {
    let ops: Vec<Operation> = serde_json::from_str(&r.get::<String, _>("operations")).unwrap_or_default();
    let doc = ApiDocument {
        id: r.get("id"),
        name: r.get("name"),
        title: r.get("title"),
        spec_url: r.get("spec_url"),
        base_url: r.get("base_url"),
        key: r.get("key_name"),
        operations: u32::try_from(ops.len()).unwrap_or(u32::MAX),
        created_at: r.get("created_at"),
        read_at: r.get("read_at"),
    };
    (doc, ops)
}

async fn all(app: &App, owner: &str) -> anyhow::Result<Vec<(ApiDocument, Vec<Operation>)>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM api_documents WHERE owner = ? ORDER BY name")).bind(owner).fetch_all(&app.hub.read).await?;
    Ok(rows.iter().map(view).collect())
}

async fn by(app: &App, owner: &str, column: &str, value: &str) -> anyhow::Result<Option<(ApiDocument, Vec<Operation>)>> {
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM api_documents WHERE owner = ? AND {column} = ?")).bind(owner).bind(value).fetch_optional(&app.hub.read).await?;
    Ok(row.as_ref().map(view))
}

/// The document's text, from its address (over the server's own outbound checks, at most 4 MiB) or as pasted.
async fn load(app: &App, owner: &str, spec_url: Option<&str>, pasted: Option<&str>) -> Result<(String, Option<String>, Vec<Operation>), Text> {
    let text = match (pasted.filter(|p| !p.trim().is_empty()), spec_url) {
        (Some(p), _) => {
            if p.len() > SPEC_MAX {
                return Err(Key::ApiDocFormat.into());
            }
            p.to_owned()
        }
        (None, Some(u)) => fetch(app, owner, u).await.map_err(|e| {
            tracing::info!("an OpenAPI document could not be read: {e:#}");
            Text::from(Key::ApiDocFetch)
        })?,
        (None, None) => return Err(Key::ApiDocFormat.into()),
    };
    let spec: Value = serde_json::from_str(&text).map_err(|_| Text::from(Key::ApiDocFormat))?;
    let read = read_spec(&spec);
    if read.2.is_empty() {
        return Err(Key::ApiDocEmpty.into());
    }
    Ok(read)
}

async fn fetch(app: &App, owner: &str, raw: &str) -> anyhow::Result<String> {
    let url: reqwest::Url = raw.trim().parse().context("not an address")?;
    let private = crate::connections::private_allowed(app, owner);
    crate::outbound::Outbound::check(&url, private).map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut resp = app.connections.outbound.client(private).get(url).send().await.map_err(|e| anyhow::anyhow!("{}", crate::outbound::why(e)))?;
    if !resp.status().is_success() {
        bail!("the address answered {}", resp.status());
    }
    let mut bytes = vec![];
    while let Some(chunk) = resp.chunk().await? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > SPEC_MAX {
            bail!("the document is over 4 MiB");
        }
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The key named for an API, checked to be the person's and to go to the API's own origin.
async fn check_key(app: &App, owner: &str, key: Option<&str>, base: &str) -> Result<Option<String>, Text> {
    let Some(name) = key.map(str::trim).filter(|k| !k.is_empty()) else { return Ok(None) };
    let stored = vault::key_named(app, owner, name).await.map_err(internal)?.ok_or(Key::ApiDocKey)?;
    let origin = url::Url::parse(base).map(|u| u.origin().ascii_serialization()).unwrap_or_default();
    if stored.view.origin != origin {
        return Err(Key::ApiDocKeyOrigin.into());
    }
    Ok(Some(name.to_owned()))
}

fn internal(e: anyhow::Error) -> Text {
    tracing::error!("cannot keep an API document: {e:#}");
    Key::Internal.into()
}

async fn put(app: &App, owner: &str, new: &NewApiDocument) -> Result<ApiDocument, Text> {
    let name = new.name.trim().to_lowercase();
    if !check_name(&name) {
        return Err(Key::ApiDocName.into());
    }
    if by(app, owner, "name", &name).await.map_err(internal)?.is_some() {
        return Err(Key::ApiDocNameTaken.into());
    }
    let spec_url = new.spec_url.as_deref().map(str::trim).filter(|u| !u.is_empty());
    let (title, server, ops) = load(app, owner, spec_url, new.spec.as_deref()).await?;
    let private = crate::connections::private_allowed(app, owner);
    let given = new.base_url.as_deref().map(str::trim).filter(|b| !b.is_empty()).map(str::to_owned).or(server).ok_or(Key::ApiDocServer)?;
    let base = base_of(&given, spec_url, private).ok_or(Key::ApiDocServer)?;
    let key = check_key(app, owner, new.key.as_deref(), &base).await?;
    let id = uuid::Uuid::now_v7().to_string();
    let now = crate::now_ms();
    let mut w = app.hub.writer().await;
    sqlx::query("INSERT INTO api_documents (id, owner, name, title, spec_url, base_url, key_name, operations, created_at, read_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(&id)
        .bind(owner)
        .bind(&name)
        .bind(&title)
        .bind(spec_url)
        .bind(&base)
        .bind(&key)
        .bind(serde_json::to_string(&ops).unwrap_or_default())
        .bind(now)
        .bind(now)
        .execute(&mut *w)
        .await
        .map_err(|e| internal(e.into()))?;
    drop(w);
    Ok(by(app, owner, "id", &id).await.map_err(internal)?.ok_or_else(|| internal(anyhow::anyhow!("the API is gone")))?.0)
}

// ---- The API --------------------------------------------------------------------------------------------------

pub async fn list(app: &App, me: &Person) -> Result<protocol::ApiDocumentList, Failure> {
    Ok(protocol::ApiDocumentList { apis: all(app, &me.id).await?.into_iter().map(|(d, _)| d).collect() })
}

pub async fn save(app: &App, me: &Person, new: NewApiDocument) -> Result<ApiDocument, Failure> {
    put(app, &me.id, &new).await.map_err(crate::api::bad)
}

fn not_found() -> Failure {
    Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::ApiDocNotFound.into())
}

/// Reads the document again from its address, for an API whose operations changed.
pub async fn refresh(app: &App, me: &Person, id: &str) -> Result<ApiDocument, Failure> {
    let (doc, _) = by(app, &me.id, "id", id).await?.ok_or_else(not_found)?;
    let Some(url) = &doc.spec_url else { return Ok(doc) };
    let (title, _, ops) = load(app, &me.id, Some(url), None).await.map_err(crate::api::bad)?;
    let mut w = app.hub.writer().await;
    sqlx::query("UPDATE api_documents SET title = ?, operations = ?, read_at = ? WHERE id = ? AND owner = ?")
        .bind(&title)
        .bind(serde_json::to_string(&ops).unwrap_or_default())
        .bind(crate::now_ms())
        .bind(id)
        .bind(&me.id)
        .execute(&mut *w)
        .await
        .map_err(anyhow::Error::from)?;
    drop(w);
    Ok(by(app, &me.id, "id", id).await?.ok_or_else(not_found)?.0)
}

pub async fn delete(app: &App, me: &Person, id: &str) -> Result<(), Failure> {
    let mut w = app.hub.writer().await;
    let done = sqlx::query("DELETE FROM api_documents WHERE id = ? AND owner = ?").bind(id).bind(&me.id).execute(&mut *w).await.map_err(anyhow::Error::from)?;
    if done.rows_affected() == 0 {
        return Err(not_found());
    }
    Ok(())
}

// ---- The bots' tools ------------------------------------------------------------------------------------------

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "api_operations",
            description: "Lists the APIs the person added from OpenAPI documents, or with api set, that API's operations (those matching query \
                          when given): each one's id, method, path, parameters and body schema. Call one with api_call.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "api": { "type": "string", "description": "The API's name; left out, the APIs are listed." },
                    "query": { "type": "string", "description": "Words to find operations by, in their id, path or summary." }
                }
            }),
        },
        Tool {
            name: "api_call",
            description: "Calls an operation of an API the person added, by its id from api_operations. The server builds the request from \
                          the document, sends it to the API's own address with the person's key, and takes the key out of the answer. GET \
                          and HEAD go at once; anything else shows the person a card and goes only if they allow it (so only while they \
                          read this chat). The answer gives the status, content type and up to 100 kB of the body.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "api": { "type": "string" },
                    "operation": { "type": "string", "description": "The operation's id." },
                    "params": { "type": "object", "description": "The operation's path, query and header parameters by name." },
                    "body": { "description": "The request body, sent as JSON." }
                },
                "required": ["api", "operation"]
            }),
        },
    ]
}

pub fn is_tool(name: &str) -> bool {
    matches!(name, "api_operations" | "api_call")
}

pub async fn call(app: &App, caller: &Caller, name: &str, args: &Value) -> anyhow::Result<String> {
    match name {
        "api_operations" => operations(app, caller, args).await,
        _ => call_operation(app, caller, args).await,
    }
}

async fn operations(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let Some(api) = args["api"].as_str().map(|a| a.trim().to_lowercase()).filter(|a| !a.is_empty()) else {
        let list: Vec<Value> = all(app, &caller.person)
            .await?
            .into_iter()
            .map(|(d, _)| json!({ "api": d.name, "title": d.title, "address": d.base_url, "operations": d.operations, "key": d.key.is_some() }))
            .collect();
        if list.is_empty() {
            return Ok("The person has added no API document. They can add one in Settings, under the vault.".into());
        }
        return Ok(json!({ "apis": list }).to_string());
    };
    let (doc, ops) = by(app, &caller.person, "name", &api).await?.with_context(|| format!("No API is called {api}; call api_operations without api for the list."))?;
    let words: Vec<String> = args["query"].as_str().unwrap_or_default().split_whitespace().map(str::to_lowercase).collect();
    let found: Vec<&Operation> = ops
        .iter()
        .filter(|o| {
            let hay = format!("{} {} {} {}", o.id, o.method, o.path, o.summary).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect();
    let shown: Vec<Value> = found
        .iter()
        .take(LISTED_MAX)
        .map(|o| {
            let mut v = json!({ "id": o.id, "method": o.method, "path": o.path, "summary": o.summary, "params": o.params });
            if !o.body.is_empty()
                && let Some(m) = v.as_object_mut()
            {
                m.insert("body".into(), json!(o.body));
            }
            v
        })
        .collect();
    let mut out = json!({ "api": doc.name, "address": doc.base_url, "operations": shown });
    if found.len() > LISTED_MAX
        && let Some(m) = out.as_object_mut()
    {
        m.insert("note".into(), json!(format!("{} more match; give query to narrow them.", found.len() - LISTED_MAX)));
    }
    Ok(out.to_string())
}

/// A parameter's value as text: a string as it is, anything else as JSON.
fn as_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// The request an operation makes with the bot's parameters and body, to the API's own address.
fn build(base: &str, op: &Operation, params: &Map<String, Value>, body: Option<&Value>) -> anyhow::Result<Outgoing> {
    let missing: Vec<&str> = op.params.iter().filter(|p| p.required && !params.contains_key(&p.name)).map(|p| p.name.as_str()).collect();
    if !missing.is_empty() {
        bail!("{} needs: {}.", op.id, missing.join(", "));
    }
    if let Some(stray) = params.keys().find(|k| !op.params.iter().any(|p| &p.name == *k)) {
        bail!("{} takes no parameter {stray}; it takes: {}.", op.id, op.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "));
    }
    let mut path = op.path.clone();
    let mut query = vec![];
    let mut headers = vec![];
    for p in &op.params {
        let Some(v) = params.get(&p.name) else { continue };
        let v = as_text(v);
        match p.at.as_str() {
            "path" => {
                // A value goes into its own segment of the path: a slash or dots in it cannot reach another one.
                let one: String = url::form_urlencoded::byte_serialize(v.as_bytes()).collect::<String>().replace('+', "%20");
                if one.is_empty() || one == "." || one == ".." {
                    bail!("{} is not a value for the path.", p.name);
                }
                path = path.replace(&format!("{{{}}}", p.name), &one);
            }
            "query" => query.push((p.name.clone(), v)),
            _ => headers.push((p.name.clone(), v)),
        }
    }
    let mut url: reqwest::Url = format!("{base}{path}").parse().context("the operation's address is not one")?;
    let home: reqwest::Url = base.parse().context("the API's address is not one")?;
    if !path.starts_with('/') || url.origin() != home.origin() || !url.as_str().starts_with(&format!("{base}/")) {
        bail!("the operation's address leaves the API's");
    }
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    let body = match body.filter(|b| !b.is_null()) {
        Some(b) => {
            headers.push(("Content-Type".into(), "application/json".into()));
            Some(b.to_string())
        }
        None => None,
    };
    Ok(Outgoing { method: op.method.parse().context("the operation's method is not one")?, url, headers, body })
}

async fn call_operation(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let api = args["api"].as_str().context("api is needed")?.trim().to_lowercase();
    let wanted = args["operation"].as_str().context("operation is needed")?;
    let (doc, ops) = by(app, &caller.person, "name", &api).await?.with_context(|| format!("No API is called {api}; call api_operations without api for the list."))?;
    let op = ops.iter().find(|o| o.id == wanted).with_context(|| format!("{api} has no operation {wanted}; see api_operations."))?;
    let params = args.get("params").and_then(Value::as_object).cloned().unwrap_or_default();
    let out = build(&doc.base_url, op, &params, args.get("body"))?;
    let key = match &doc.key {
        Some(k) => Some(vault::key_for(app, caller, k).await?.with_context(|| format!("The key {k} this API uses is no longer in the vault; ask the person."))?),
        None => None,
    };
    let locale = app.locales.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&caller.person).copied().unwrap_or_default();
    let bot = app.hub.bot(&caller.bot).await.ok().flatten().map(|(_, b)| b.name).unwrap_or_default();
    let question = Text::with(Key::ApiDocConfirm, [("bot", bot), ("method", op.method.clone()), ("api", doc.name.clone()), ("operation", op.id.clone())]).render(locale);
    vault::send(app, caller, key.as_ref(), &question, out).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const PETS: &str = r##"{
        "openapi": "3.0.0", "info": { "title": "Pets" }, "servers": [{ "url": "https://api.pets.test/v1/" }],
        "paths": {
            "/pets/{id}": {
                "parameters": [{ "name": "id", "in": "path", "schema": { "type": "integer" } }],
                "get": { "operationId": "getPet", "summary": "One   pet", "parameters": [{ "name": "fields", "in": "query" }] },
                "delete": {}
            },
            "/pets": { "post": { "requestBody": { "content": { "application/json": { "schema": { "$ref": "#/components/schemas/Pet" } } } } } }
        },
        "components": { "schemas": { "Pet": { "type": "object", "properties": { "name": { "type": "string", "example": "Rex" } } } } }
    }"##;

    #[test]
    fn a_document_gives_its_operations_with_their_parameters_and_bodies() {
        let (title, server, ops) = read_spec(&serde_json::from_str(PETS).unwrap());
        assert_eq!((title.as_str(), server.as_deref()), ("Pets", Some("https://api.pets.test/v1/")));
        let get = ops.iter().find(|o| o.id == "getPet").unwrap();
        assert_eq!((get.method.as_str(), get.summary.as_str()), ("GET", "One pet"));
        assert_eq!(get.params.iter().map(|p| (p.name.as_str(), p.at.as_str(), p.required, p.kind.as_str())).collect::<Vec<_>>(), [("id", "path", true, "integer"), ("fields", "query", false, "string")]);
        assert!(ops.iter().any(|o| o.id == "delete_pets_id" && o.method == "DELETE"));
        let post = ops.iter().find(|o| o.id == "post_pets").unwrap();
        assert_eq!(post.body, r#"{"type":"object","properties":{"name":{"type":"string"}}}"#);
    }

    #[test]
    fn a_swagger_document_names_its_address_by_host() {
        let doc = json!({ "swagger": "2.0", "host": "api.x.test", "basePath": "/v2", "paths": { "/a": { "get": {} } } });
        assert_eq!(read_spec(&doc).1.as_deref(), Some("https://api.x.test/v2"));
    }

    #[test]
    fn a_request_stays_on_the_apis_address() {
        let (_, _, ops) = read_spec(&serde_json::from_str(PETS).unwrap());
        let get = ops.iter().find(|o| o.id == "getPet").unwrap();
        let base = "https://api.pets.test/v1";
        let p = |v: Value| v.as_object().cloned().unwrap();
        let out = build(base, get, &p(json!({ "id": 7, "fields": "name age" })), None).unwrap();
        assert_eq!(out.url.as_str(), "https://api.pets.test/v1/pets/7?fields=name+age");
        assert_eq!(build(base, get, &p(json!({ "id": "../../admin" })), None).unwrap().url.as_str(), "https://api.pets.test/v1/pets/..%2F..%2Fadmin");
        assert!(build(base, get, &p(json!({ "id": ".." })), None).is_err());
        for (home, path) in [("https://api.pets.test", "@evil.test/x"), ("https://api.pets.test", ".evil.test/x"), ("https://api.pets.test", ":8443/x"), (base, "/../x")] {
            let away = Operation { path: path.into(), method: "GET".into(), ..Default::default() };
            assert!(build(home, &away, &Map::new(), None).is_err(), "{path}");
        }
        let doc = json!({ "paths": { "@evil.test/x": { "get": {} }, "/ok": { "get": {} } } });
        assert_eq!(read_spec(&doc).2.iter().map(|o| o.path.as_str()).collect::<Vec<_>>(), ["/ok"]);
        assert!(build(base, get, &p(json!({})), None).err().unwrap().to_string().contains("needs: id"));
        assert!(build(base, get, &p(json!({ "id": 1, "x": 2 })), None).err().unwrap().to_string().contains("no parameter x"));
        assert_eq!(base_of("https://api.pets.test/v1/?a=1", None, false).as_deref(), Some("https://api.pets.test/v1"));
        assert_eq!(base_of("/v1", Some("https://docs.pets.test/openapi.json"), false).as_deref(), Some("https://docs.pets.test/v1"));
        assert!(base_of("http://api.pets.test", None, false).is_none());
        assert!(base_of("https://u:p@api.pets.test", None, false).is_none());
    }
}
