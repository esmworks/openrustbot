//! A small client for remote MCP servers over Streamable HTTP: initialize, list the tools, call one.
//!
//! It speaks the 2025-06-18 handshake, which servers of that version and later answer, and keeps the version and
//! the session id the server gives. An answer may come as one JSON object or as an event stream; either is read
//! until the answer to the request arrives, at most [`ANSWER_MAX`] bytes.

use crate::outbound;
use serde_json::{Value, json};
use std::time::Duration;

/// The version asked for in `initialize`; the server answers with the one it speaks.
pub const VERSION: &str = "2025-06-18";
/// The most read of one answer. A file comes base64-encoded, a third longer than it is, and a server may give it twice
/// in one answer, as text and as structured content: a file of 10 MB, the most some services hand over, is 27 MB so.
const ANSWER_MAX: usize = 32 * 1024 * 1024;

/// Where a remote server is and what goes with every request to it.
#[derive(Clone)]
pub struct Remote {
    pub url: reqwest::Url,
    /// The `Authorization` header's value, if any.
    pub authorization: Option<String>,
    pub headers: Vec<(String, String)>,
    pub private_allowed: bool,
}

/// What an earlier `initialize` gave; kept between calls.
#[derive(Clone, Debug, Default)]
pub struct Session {
    pub id: Option<String>,
    pub version: String,
}

#[derive(Debug)]
pub enum Failure {
    /// The server wants a sign-in or a token, or more scopes: the parts of its `WWW-Authenticate` header.
    Unauthorized { resource_metadata: Option<String>, scope: Option<String>, insufficient_scope: bool },
    /// The session the server gave is over; a new `initialize` starts another.
    SessionGone,
    /// The server answered the request with a JSON-RPC error.
    Rpc(String),
    /// The server takes no more requests for now (429), so it did nothing of this one; `after` is how long it asks to
    /// be left alone, where it says so in seconds.
    Busy { after: Option<Duration>, why: String },
    /// The link broke after the request went out, before its answer came: the server may have done it or not.
    Dropped(String),
    Other(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Unauthorized { insufficient_scope: true, .. } => f.write_str("the server wants more permissions; sign in again"),
            Failure::Unauthorized { .. } => f.write_str("the server refused the sign-in or token"),
            Failure::SessionGone => f.write_str("the server ended the session"),
            Failure::Rpc(m) | Failure::Other(m) | Failure::Dropped(m) | Failure::Busy { why: m, .. } => f.write_str(m),
        }
    }
}

/// Starts a session: `initialize`, then `notifications/initialized`.
pub async fn initialize(client: &reqwest::Client, remote: &Remote) -> Result<Session, Failure> {
    let params = json!({
        "protocolVersion": VERSION,
        "capabilities": {},
        "clientInfo": { "name": "openrustbot", "version": env!("CARGO_PKG_VERSION") },
    });
    let (result, id) = post(client, remote, None, "initialize", Some(params)).await?;
    let result = result.ok_or_else(|| Failure::Other("the server did not answer initialize".into()))?;
    let version = result.get("protocolVersion").and_then(Value::as_str).unwrap_or(VERSION).to_owned();
    let session = Session { id, version };
    post(client, remote, Some(&session), "notifications/initialized", None).await?;
    Ok(session)
}

/// Every tool the server lists, following its pages.
pub async fn list_tools(client: &reqwest::Client, remote: &Remote, session: &Session) -> Result<Vec<Value>, Failure> {
    let mut tools = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..20 {
        let params = cursor.as_ref().map(|c| json!({ "cursor": c }));
        let (result, _) = post(client, remote, Some(session), "tools/list", params).await?;
        let result = result.unwrap_or_default();
        if let Some(list) = result.get("tools").and_then(Value::as_array) {
            tools.extend(list.iter().cloned());
        }
        match result.get("nextCursor").and_then(Value::as_str) {
            Some(c) if !c.is_empty() => cursor = Some(c.to_owned()),
            _ => break,
        }
    }
    Ok(tools)
}

/// Calls a tool; the server's result as it gave it (`content`, `isError`, …).
pub async fn call_tool(client: &reqwest::Client, remote: &Remote, session: &Session, name: &str, args: Value) -> Result<Value, Failure> {
    let (result, _) = post(client, remote, Some(session), "tools/call", Some(json!({ "name": name, "arguments": args }))).await?;
    result.ok_or_else(|| Failure::Other("the server gave no result".into()))
}

/// Sends one message. A request returns its result and the session id the server gave; a notification returns
/// nothing.
async fn post(
    client: &reqwest::Client,
    remote: &Remote,
    session: Option<&Session>,
    method: &str,
    params: Option<Value>,
) -> Result<(Option<Value>, Option<String>), Failure> {
    let notification = method.starts_with("notifications/");
    let mut body = json!({ "jsonrpc": "2.0", "method": method });
    let id = rand::random::<u32>() as u64;
    if let Some(obj) = body.as_object_mut() {
        if let Some(p) = params {
            obj.insert("params".into(), p);
        }
        if !notification {
            obj.insert("id".into(), json!(id));
        }
    }
    let mut req = client
        .post(remote.url.clone())
        .header("Accept", "application/json, text/event-stream")
        .header("Content-Type", "application/json");
    for (k, v) in &remote.headers {
        req = req.header(k.as_str(), v.as_str());
    }
    if let Some(a) = &remote.authorization {
        req = req.header("Authorization", a.as_str());
    }
    if let Some(s) = session {
        req = req.header("MCP-Protocol-Version", s.version.as_str());
        if let Some(sid) = &s.id {
            req = req.header("Mcp-Session-Id", sid.as_str());
        }
    }
    let req = req.body(body.to_string());
    let again = req.try_clone();
    // A connection refused or reset before the request went out is tried once more: a server that restarts, or a
    // tunnel that reopens, is often back within a moment, and nothing was sent to it.
    let resp = match req.send().await {
        Ok(resp) => resp,
        Err(e) if e.is_connect() && !e.is_timeout() && again.is_some() => {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            // This one may break after it went out, which `broke` tells from a refusal before it.
            again.map(reqwest::RequestBuilder::send).ok_or_else(|| Failure::Other(outbound::why(e)))?.await.map_err(broke)?
        }
        Err(e) => return Err(broke(e)),
    };
    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        let header = resp.headers().get("www-authenticate").and_then(|h| h.to_str().ok()).unwrap_or("");
        let parts = auth_params(header);
        let insufficient_scope = parts.iter().any(|(k, v)| k == "error" && v == "insufficient_scope");
        // A 403 without a reason to sign in again is the server's own refusal.
        if status == reqwest::StatusCode::UNAUTHORIZED || insufficient_scope {
            let get = |key: &str| parts.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
            return Err(Failure::Unauthorized { resource_metadata: get("resource_metadata"), scope: get("scope"), insufficient_scope });
        }
    }
    if status == reqwest::StatusCode::NOT_FOUND && session.and_then(|s| s.id.as_ref()).is_some() {
        return Err(Failure::SessionGone);
    }
    if notification {
        return if status.is_success() { Ok((None, None)) } else { Err(Failure::Other(format!("the server answered {status}"))) };
    }
    if !status.is_success() {
        let after = resp.headers().get("retry-after").and_then(|h| h.to_str().ok()).and_then(|s| s.trim().parse().ok()).map(Duration::from_secs);
        let text = read_text(resp, 2000).await.unwrap_or_default();
        // Named by its host, as a bot may hold several connections and the person must know which one failed.
        let host = remote.url.host_str().unwrap_or("the server").to_owned();
        let why = format!("{host} answered {status}{}", if text.trim().is_empty() { String::new() } else { format!(": {}", text.trim()) });
        return Err(if status == reqwest::StatusCode::TOO_MANY_REQUESTS { Failure::Busy { after, why } } else { Failure::Other(why) });
    }
    let session_id = resp.headers().get("mcp-session-id").and_then(|h| h.to_str().ok()).map(str::to_owned);
    let stream = resp.headers().get("content-type").and_then(|h| h.to_str().ok()).is_some_and(|c| c.starts_with("text/event-stream"));
    let answer = if stream { read_stream(resp, id).await? } else { read_json(resp).await? };
    if answer.get("id").and_then(Value::as_u64) != Some(id) {
        return Err(Failure::Other("the server answered another request".into()));
    }
    if let Some(e) = answer.get("error") {
        return Err(Failure::Rpc(e["message"].as_str().unwrap_or("the server refused the request").to_owned()));
    }
    Ok((answer.get("result").cloned(), session_id))
}

/// A request that failed once it had gone out. Waiting too long is not a broken link: a server that is slow may still
/// be doing it, so asking again would do it twice. A connection that never opened sent nothing.
fn broke(e: reqwest::Error) -> Failure {
    if e.is_timeout() || e.is_connect() { Failure::Other(outbound::why(e)) } else { Failure::Dropped(outbound::why(e)) }
}

async fn read_json(mut resp: reqwest::Response) -> Result<Value, Failure> {
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(broke)? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > ANSWER_MAX {
            return Err(Failure::Other("the server's answer is too long".into()));
        }
    }
    serde_json::from_slice(&bytes).map_err(|e| Failure::Other(format!("the server's answer cannot be read: {e}")))
}

/// Reads events until the one answering `id`; the server may send its own requests and notifications first.
async fn read_stream(mut resp: reqwest::Response, id: u64) -> Result<Value, Failure> {
    let mut events = Events::default();
    let mut read = 0usize;
    loop {
        let Some(chunk) = resp.chunk().await.map_err(broke)? else {
            return Err(Failure::Dropped("the server's event stream ended before its answer".into()));
        };
        read += chunk.len();
        if read > ANSWER_MAX {
            return Err(Failure::Other("the server's answer is too long".into()));
        }
        if let Some(v) = events.feed(&chunk, id) {
            return Ok(v);
        }
    }
}

/// An event stream read piece by piece. The bytes are kept until a whole line is in, so a letter whose bytes are
/// split between two pieces is read as that letter.
#[derive(Default)]
struct Events {
    buf: Vec<u8>,
    data: String,
}

impl Events {
    /// Takes one piece; the answer to `id` once its event is complete.
    fn feed(&mut self, chunk: &[u8], id: u64) -> Option<Value> {
        self.buf.extend_from_slice(chunk);
        while let Some(end) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                // The event is complete.
                if !self.data.is_empty() {
                    if let Ok(v) = serde_json::from_str::<Value>(&self.data)
                        && v.get("id").and_then(Value::as_u64) == Some(id)
                        && (v.get("result").is_some() || v.get("error").is_some())
                    {
                        return Some(v);
                    }
                    self.data.clear();
                }
            } else if let Some(d) = line.strip_prefix("data:") {
                if !self.data.is_empty() {
                    self.data.push('\n');
                }
                self.data.push_str(d.strip_prefix(' ').unwrap_or(d));
            }
        }
        None
    }
}

async fn read_text(mut resp: reqwest::Response, max: usize) -> Option<String> {
    let mut bytes = Vec::new();
    while let Ok(Some(chunk)) = resp.chunk().await {
        bytes.extend_from_slice(&chunk);
        if bytes.len() >= max {
            break;
        }
    }
    bytes.truncate(max);
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The `key="value"` parameters of a `WWW-Authenticate: Bearer …` header.
pub fn auth_params(header: &str) -> Vec<(String, String)> {
    let rest = header.trim();
    let rest = rest.strip_prefix("Bearer").or_else(|| rest.strip_prefix("bearer")).unwrap_or(rest);
    let mut out = Vec::new();
    let mut chars = rest.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace() || *c == ',') {
            chars.next();
        }
        let key: String = std::iter::from_fn(|| chars.next_if(|c| *c != '=' && *c != ',' && !c.is_whitespace())).collect();
        if key.is_empty() {
            break;
        }
        if chars.next_if_eq(&'=').is_none() {
            continue;
        }
        let value: String = if chars.next_if_eq(&'"').is_some() {
            let mut v = String::new();
            while let Some(c) = chars.next() {
                match c {
                    '\\' => v.extend(chars.next()),
                    '"' => break,
                    c => v.push(c),
                }
            }
            v
        } else {
            std::iter::from_fn(|| chars.next_if(|c| *c != ',' && !c.is_whitespace())).collect()
        };
        out.push((key.to_ascii_lowercase(), value));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_www_authenticate_parameters_are_read() {
        let p = auth_params(r#"Bearer resource_metadata="https://mcp.example.com/.well-known/oauth-protected-resource", scope="files:read files:write", error=insufficient_scope"#);
        assert_eq!(p[0], ("resource_metadata".into(), "https://mcp.example.com/.well-known/oauth-protected-resource".into()));
        assert_eq!(p[1], ("scope".into(), "files:read files:write".into()));
        assert_eq!(p[2], ("error".into(), "insufficient_scope".into()));
        assert!(auth_params("").is_empty());
    }

    #[test]
    fn a_letter_split_between_two_pieces_of_a_stream_is_kept() {
        let event = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":7,\"result\":{\"text\":\"araçlar\"}}\n\n".as_bytes();
        let cut = event.iter().position(|b| *b == 0xc3).unwrap() + 1;
        let mut events = Events::default();
        assert!(events.feed(&event[..cut], 7).is_none());
        let v = events.feed(&event[cut..], 7).expect("the answer");
        assert_eq!(v["result"]["text"], "araçlar");
    }
}
