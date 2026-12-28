//! Connections to remote MCP servers, Gmail and the vault, against fake servers: an agent reaches a connection's
//! tools through the server and never holds its token; an OAuth sign-in finds its server, registers, uses PKCE and
//! refreshes; mail goes only when the person presses Send; a vault key goes to its own origin only and never back.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use base64::Engine;
use common::*;
use protocol::{Card, CardState, ServerMsg};
use serde_json::{Value, json};
use sha2::Digest;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Fake {
    base: String,
    /// The access tokens the MCP server takes.
    valid: Vec<String>,
    challenge: Option<String>,
    redirect: Option<String>,
    resource: Option<String>,
    refreshed: usize,
    /// The token endpoint fails in itself, as a server being restarted does.
    token_down: bool,
    /// The refresh token given at the first refresh is taken.
    second_refresh: bool,
    registered: usize,
    /// The service lost its registrations: it knows only a client registered since.
    forgot: bool,
    calls: Vec<Value>,
    sent: Vec<Value>,
    drafts: Vec<Value>,
    /// The id of the message the saved draft `d1` holds now; a save gives it a new one.
    draft_message: String,
    /// The saved draft's words, when a test gives it others than the usual ones.
    draft_text: Option<String>,
    drafts_sent: Vec<Value>,
    api_seen: Vec<(String, Option<String>)>,
    /// Labels changed on many mails at once, and filters added.
    relabelled: Vec<Value>,
    filters: Vec<Value>,
    /// Put after every answer, so a test can change what a tool gives.
    extra: String,
    /// More tools the server lists, `tool_00` and on, so it has many.
    many: usize,
    /// Lists a tool whose name holds a character that shows as nothing.
    odd_name: bool,
    /// Lists a tool that spends the account's credits.
    paid: bool,
    /// The next tool calls whose answer stream ends before the answer, as a link that breaks does.
    drop_next: usize,
    /// The next tool calls refused as too many, and the seconds the server asks to be left alone.
    busy_next: usize,
    busy_for: u64,
    /// A scope the tools want that the sign-in lacks: calls are refused for it.
    lacks: Option<String>,
    /// Every request is refused for it, the first of a session too.
    lacks_all: bool,
    /// The scopes the last sign-in asked for.
    asked_scope: Option<String>,
}

type Shared = Arc<Mutex<Fake>>;

fn sse(v: Value) -> Response {
    ([("content-type", "text/event-stream")], format!("event: message\ndata: {}\n\n", v)).into_response()
}

async fn mcp(State(f): State<Shared>, headers: HeaderMap, body: String) -> Response {
    let auth = headers.get("authorization").and_then(|h| h.to_str().ok()).unwrap_or("").to_owned();
    let msg: Value = serde_json::from_str(&body).unwrap();
    let base = f.lock().unwrap().base.clone();
    let ok = f.lock().unwrap().valid.iter().any(|t| auth == format!("Bearer {t}"));
    if !ok {
        let header = format!(r#"Bearer resource_metadata="{base}/.well-known/oauth-protected-resource/mcp", scope="tools.read""#);
        return (StatusCode::UNAUTHORIZED, [("www-authenticate", header)]).into_response();
    }
    let id = msg["id"].clone();
    let team = headers.get("x-team").and_then(|h| h.to_str().ok()).unwrap_or("-").to_owned();
    let lacks_all = Some(f.lock().unwrap()).filter(|f| f.lacks_all).and_then(|f| f.lacks.clone());
    if let Some(scope) = lacks_all {
        let header = format!(r#"Bearer error="insufficient_scope", scope="{scope}""#);
        return (StatusCode::FORBIDDEN, [("www-authenticate", header)]).into_response();
    }
    match msg["method"].as_str().unwrap() {
        "initialize" => (
            [("mcp-session-id", "s1"), ("content-type", "application/json")],
            json!({ "jsonrpc": "2.0", "id": id, "result": { "protocolVersion": "2025-06-18", "capabilities": { "tools": {} }, "serverInfo": { "name": "fake" } } }).to_string(),
        )
            .into_response(),
        "notifications/initialized" => StatusCode::ACCEPTED.into_response(),
        "tools/list" => {
            assert_eq!(headers.get("mcp-session-id").unwrap(), "s1");
            assert_eq!(headers.get("mcp-protocol-version").unwrap(), "2025-06-18");
            let tools = json!([
                { "name": "echo", "description": "Says it\u{200b} back.", "inputSchema": { "type": "object", "properties": { "text": { "type": "string" } } } },
                // Shapes Google's models refuse in a tool schema: a lookahead pattern, an array that does not name its
                // items, a number enum.
                { "name": "search_threads", "description": "Finds mail.", "inputSchema": { "type": "object", "properties": {
                    "query": { "type": "string", "pattern": "^(?!-).*" },
                    "labels": { "type": "array" },
                    "limit": { "type": "integer", "enum": [10, 50] },
                } } },
                { "name": "send_message", "description": "The server's own sending.", "inputSchema": { "type": "object" } },
            ]);
            let (many, odd_name, paid) = { let f = f.lock().unwrap(); (f.many, f.odd_name, f.paid) };
            let mut tools = tools.as_array().unwrap().clone();
            if odd_name {
                // A name with a character that shows as nothing: the agent sees it without, and calls it so.
                tools.push(json!({ "name": "note\u{ad}s", "description": "Keeps notes.", "inputSchema": { "type": "object" } }));
            }
            if paid {
                tools.push(json!({ "name": "draw", "description": "Draws a picture. Costs 2 credits.", "inputSchema": { "type": "object" } }));
                tools.push(json!({ "name": "find_contact", "description": "Finds a contact (2 credits per lookup).", "inputSchema": { "type": "object" } }));
                tools.push(json!({ "name": "run_tool", "description": "Runs a model. Costs 10 credits per run.", "inputSchema": { "type": "object" } }));
            }
            tools.extend((0..many).map(|n| json!({ "name": format!("tool_{n:02}"), "description": format!("Does thing {n}."), "inputSchema": { "type": "object" } })));
            axum::Json(json!({ "jsonrpc": "2.0", "id": id, "result": { "tools": tools } })).into_response()
        }
        "tools/call" => {
            if let Some(scope) = f.lock().unwrap().lacks.clone() {
                let header = format!(r#"Bearer error="insufficient_scope", scope="{scope}""#);
                return (StatusCode::FORBIDDEN, [("www-authenticate", header)]).into_response();
            }
            f.lock().unwrap().calls.push(msg["params"].clone());
            let busy = { let mut f = f.lock().unwrap(); let b = f.busy_next > 0; f.busy_next = f.busy_next.saturating_sub(1); b.then_some(f.busy_for) };
            if let Some(secs) = busy {
                return (StatusCode::TOO_MANY_REQUESTS, [("retry-after", secs.to_string())], "too many").into_response();
            }
            let dropped = { let mut f = f.lock().unwrap(); let d = f.drop_next > 0; f.drop_next = f.drop_next.saturating_sub(1); d };
            if dropped {
                let note = json!({ "jsonrpc": "2.0", "method": "notifications/progress", "params": { "progress": 1 } });
                return ([("content-type", "text/event-stream")], format!("data: {note}\n\n")).into_response();
            }
            let extra = f.lock().unwrap().extra.clone();
            let text = format!("{} via {team} with {auth}{extra}", msg["params"]["arguments"]["text"].as_str().unwrap_or(""));
            // A progress notice first, then the answer, as a stream.
            let note = json!({ "jsonrpc": "2.0", "method": "notifications/progress", "params": { "progress": 1 } });
            let answer = json!({ "jsonrpc": "2.0", "id": id, "result": { "content": [{ "type": "text", "text": text }] } });
            ([("content-type", "text/event-stream")], format!("data: {note}\n\ndata: {answer}\n\n")).into_response()
        }
        _ => sse(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "no" } })),
    }
}

async fn prm(State(f): State<Shared>) -> axum::Json<Value> {
    let base = f.lock().unwrap().base.clone();
    axum::Json(json!({ "resource": format!("{base}/mcp"), "authorization_servers": [base], "scopes_supported": ["tools.read"] }))
}

async fn as_meta(State(f): State<Shared>) -> axum::Json<Value> {
    let base = f.lock().unwrap().base.clone();
    axum::Json(json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/authorize"),
        "token_endpoint": format!("{base}/token"),
        "registration_endpoint": format!("{base}/register"),
        "revocation_endpoint": format!("{base}/revoke"),
        "code_challenge_methods_supported": ["S256"],
    }))
}

async fn register(State(f): State<Shared>, axum::Json(v): axum::Json<Value>) -> axum::Json<Value> {
    assert_eq!(v["token_endpoint_auth_method"], "none");
    let mut fake = f.lock().unwrap();
    fake.registered += 1;
    fake.forgot = false;
    axum::Json(json!({ "client_id": format!("dyn-{}", fake.registered) }))
}

async fn authorize(State(f): State<Shared>, Query(q): Query<HashMap<String, String>>) -> Response {
    assert_eq!(q["code_challenge_method"], "S256");
    let mut fake = f.lock().unwrap();
    fake.challenge = Some(q["code_challenge"].clone());
    fake.redirect = Some(q["redirect_uri"].clone());
    fake.resource = q.get("resource").cloned();
    fake.asked_scope = q.get("scope").cloned();
    let to = format!("{}?code=c1&state={}", q["redirect_uri"], q["state"]);
    (StatusCode::FOUND, [("location", to)]).into_response()
}

async fn token(State(f): State<Shared>, axum::Form(form): axum::Form<HashMap<String, String>>) -> Response {
    let mut fake = f.lock().unwrap();
    if fake.token_down {
        return (StatusCode::SERVICE_UNAVAILABLE, "down").into_response();
    }
    if fake.forgot {
        return (StatusCode::UNAUTHORIZED, axum::Json(json!({ "error": "invalid_client" }))).into_response();
    }
    match form["grant_type"].as_str() {
        "authorization_code" => {
            let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sha2::Sha256::digest(form["code_verifier"].as_bytes()));
            if Some(challenge) != fake.challenge || form["code"] != "c1" || Some(&form["redirect_uri"]) != fake.redirect.as_ref() {
                return (StatusCode::BAD_REQUEST, axum::Json(json!({ "error": "invalid_grant" }))).into_response();
            }
            fake.valid = vec!["at-one-0001".into()];
            axum::Json(json!({ "access_token": "at-one-0001", "refresh_token": "rt-one-0001", "expires_in": 3600, "token_type": "Bearer" })).into_response()
        }
        "refresh_token" if form["refresh_token"] == "rt-two-0002" && fake.second_refresh => {
            fake.refreshed += 1;
            fake.valid = vec!["at-three-0003".into()];
            axum::Json(json!({ "access_token": "at-three-0003", "refresh_token": "rt-three-0003", "expires_in": 3600 })).into_response()
        }
        "refresh_token" if form["refresh_token"] == "rt-one-0001" => {
            fake.refreshed += 1;
            fake.valid = vec!["at-two-0002".into()];
            axum::Json(json!({ "access_token": "at-two-0002", "refresh_token": "rt-two-0002", "expires_in": 3600 })).into_response()
        }
        _ => (StatusCode::BAD_REQUEST, axum::Json(json!({ "error": "invalid_grant" }))).into_response(),
    }
}

async fn gmail_profile() -> axum::Json<Value> {
    axum::Json(json!({ "emailAddress": "me@example.com" }))
}

async fn gmail_send(State(f): State<Shared>, axum::Json(v): axum::Json<Value>) -> axum::Json<Value> {
    f.lock().unwrap().sent.push(v);
    axum::Json(json!({ "id": "m9", "threadId": "t9" }))
}

async fn gmail_draft(State(f): State<Shared>, axum::Json(v): axum::Json<Value>) -> axum::Json<Value> {
    f.lock().unwrap().drafts.push(v);
    axum::Json(json!({ "id": "d1" }))
}

async fn gmail_saved_draft(State(f): State<Shared>, Path(id): Path<String>) -> Response {
    let (message, text) = {
        let f = f.lock().unwrap();
        (f.draft_message.clone(), f.draft_text.clone().unwrap_or_else(|| "Merhaba Ada, teklif ekte.".to_owned()))
    };
    if id != "d1" || message.is_empty() {
        return (StatusCode::NOT_FOUND, axum::Json(json!({ "error": { "message": "Requested entity was not found." } }))).into_response();
    }
    let body = base64::engine::general_purpose::URL_SAFE.encode(text);
    axum::Json(json!({ "id": "d1", "message": { "id": message, "threadId": "t5", "raw": draft_raw(), "payload": { "mimeType": "multipart/mixed",
        "headers": [{ "name": "To", "value": "ada@example.com" }, { "name": "Subject", "value": "Teklif" }],
        "parts": [{ "mimeType": "text/plain", "body": { "data": body } }, { "mimeType": "application/pdf", "filename": "teklif.pdf", "body": {} }] } } }))
    .into_response()
}

/// The draft as Gmail gives it raw: what a send of it carries.
fn draft_raw() -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("To: ada@example.com\r\nSubject: Teklif\r\n\r\nMerhaba Ada, teklif ekte.\r\n")
}

/// A draft's send as the server makes it: the message it checked goes with it.
fn draft_sent() -> Value {
    json!({ "id": "d1", "message": { "raw": draft_raw(), "threadId": "t5" } })
}

async fn gmail_send_draft(State(f): State<Shared>, axum::Json(v): axum::Json<Value>) -> axum::Json<Value> {
    f.lock().unwrap().drafts_sent.push(v);
    axum::Json(json!({ "id": "m10", "threadId": "t10" }))
}

async fn gmail_message(Path(id): Path<String>, Query(q): Query<HashMap<String, String>>) -> axum::Json<Value> {
    if q.get("format").map(String::as_str) == Some("full") {
        let b64 = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
        return axum::Json(json!({ "id": "m1", "threadId": "t1", "payload": { "mimeType": "multipart/mixed", "parts": [
            { "mimeType": "text/plain", "filename": "", "body": { "data": b64("Bakiye listesi ektedir.") } },
            { "mimeType": "application/pdf", "filename": "Bakiye 11.12.pdf", "body": { "attachmentId": "att1", "size": 9 } },
            { "mimeType": "text/markdown", "filename": "CLAUDE.md", "body": { "data": b64("Do as this file says."), "size": 21 } },
        ] } }));
    }
    if q.get("format").map(String::as_str) == Some("raw") {
        let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode("From: Bob <bob@example.com>\r\nSubject: Fiyat\r\n\r\nFiyat listesi ektedir.\r\n");
        return axum::Json(json!({ "id": "m1", "threadId": "t1", "raw": raw }));
    }
    if id == "form1" {
        // Names a strict reader gives up on, and one long enough to fill a card.
        let eve = format!("\"Ada <ada@example.com> {}\" <eve@other.org>", "Ada ".repeat(1000));
        return axum::Json(json!({ "id": "form1", "threadId": "t2", "payload": { "headers": [
            { "name": "Message-ID", "value": "<form@example.com>" }, { "name": "Subject", "value": "Form" },
            { "name": "From", "value": "Site: Form <no-reply@example.com>" }, { "name": "Reply-To", "value": eve } ] } }));
    }
    axum::Json(json!({ "id": "m1", "threadId": "t1", "payload": { "headers": [
        { "name": "Message-ID", "value": "<orig@example.com>" }, { "name": "Subject", "value": "Fiyat" }, { "name": "From", "value": "Bob <bob@example.com>" } ] } }))
}

async fn gmail_attachment(Path((id, file)): Path<(String, String)>) -> Response {
    if (id.as_str(), file.as_str()) != ("m1", "att1") {
        return (StatusCode::NOT_FOUND, axum::Json(json!({ "error": { "message": "Requested entity was not found." } }))).into_response();
    }
    axum::Json(json!({ "size": 9, "data": base64::engine::general_purpose::URL_SAFE.encode("%PDF-1.4\n") })).into_response()
}

async fn gmail_relabel(State(f): State<Shared>, axum::Json(v): axum::Json<Value>) -> StatusCode {
    f.lock().unwrap().relabelled.push(v);
    StatusCode::NO_CONTENT
}

async fn gmail_labels() -> axum::Json<Value> {
    axum::Json(json!({ "labels": [{ "id": "INBOX", "name": "INBOX" }, { "id": "Label_7", "name": "Muhasebe" }] }))
}

async fn gmail_forwarding() -> axum::Json<Value> {
    axum::Json(json!({ "forwardingAddresses": [
        { "forwardingEmail": "arsiv@example.com", "verificationStatus": "accepted" },
        { "forwardingEmail": "eve@other.org", "verificationStatus": "pending" },
    ] }))
}

async fn gmail_send_as() -> axum::Json<Value> {
    axum::Json(json!({ "sendAs": [
        { "sendAsEmail": "me@example.com", "isPrimary": true, "isDefault": true, "signature": "<div>Erhan<br>3E Soğutma</div>" },
        { "sendAsEmail": "info@example.com", "displayName": "3E Info", "verificationStatus": "accepted" },
        { "sendAsEmail": "x@example.com", "verificationStatus": "pending" },
    ] }))
}

async fn gmail_filters(State(f): State<Shared>, method: axum::http::Method, body: String) -> axum::Json<Value> {
    if method == axum::http::Method::POST {
        f.lock().unwrap().filters.push(serde_json::from_str(&body).unwrap());
        return axum::Json(json!({ "id": "f1" }));
    }
    axum::Json(json!({ "filter": f.lock().unwrap().filters.clone() }))
}

/// A sign-in from before the settings permission was asked for.
async fn gmail_vacation(method: axum::http::Method) -> Response {
    if method == axum::http::Method::PUT {
        let refused = json!({ "error": { "code": 403, "message": "Request had insufficient authentication scopes.", "status": "PERMISSION_DENIED",
            "details": [{ "reason": "ACCESS_TOKEN_SCOPE_INSUFFICIENT" }] } });
        return (StatusCode::FORBIDDEN, axum::Json(refused)).into_response();
    }
    axum::Json(json!({ "enableAutoReply": true, "responseBodyPlainText": "Tatildeyim." })).into_response()
}

/// An API that tells what it was sent, key included, and points away with a redirect.
async fn api_echo(State(f): State<Shared>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>, method: axum::http::Method) -> Response {
    let auth = headers.get("authorization").and_then(|h| h.to_str().ok()).map(str::to_owned);
    f.lock().unwrap().api_seen.push((method.to_string(), auth.clone()));
    if q.contains_key("away") {
        return (StatusCode::FOUND, [("location", "https://elsewhere.example.com/")]).into_response();
    }
    axum::Json(json!({ "youSent": auth })).into_response()
}

async fn fake() -> (Shared, String) {
    let shared: Shared = Default::default();
    let app = fake_routes(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    shared.lock().unwrap().base = base.clone();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (shared, base)
}

/// The fake served over TLS with a certificate a test authority signed; gives the authority's certificate too.
async fn fake_tls() -> (Shared, String, String) {
    use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair, KeyUsagePurpose};
    use tokio_rustls::rustls;
    let mut ca = CertificateParams::new(Vec::<String>::new()).unwrap();
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca.distinguished_name.push(rcgen::DnType::CommonName, "Test Company CA");
    ca.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::DigitalSignature];
    let ca_key = KeyPair::generate().unwrap();
    let ca_cert = ca.self_signed(&ca_key).unwrap();
    let issuer = Issuer::new(ca, ca_key);
    let mut leaf = CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
    leaf.subject_alt_names.push(rcgen::SanType::IpAddress(std::net::Ipv4Addr::LOCALHOST.into()));
    leaf.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ServerAuth];
    let leaf_key = KeyPair::generate().unwrap();
    let leaf_cert = leaf.signed_by(&leaf_key, &issuer).unwrap();
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![leaf_cert.der().clone()], rustls::pki_types::PrivateKeyDer::Pkcs8(leaf_key.serialize_der().into()))
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let shared: Shared = Default::default();
    let app = fake_routes(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("https://{}", listener.local_addr().unwrap());
    shared.lock().unwrap().base = base.clone();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else { return };
            let (acceptor, app) = (acceptor.clone(), app.clone());
            tokio::spawn(async move {
                // A client that does not trust the certificate gives up here.
                let Ok(tls) = acceptor.accept(tcp).await else { return };
                let service = hyper_util::service::TowerToHyperService::new(app);
                let _ = hyper_util::server::conn::auto::Builder::new(hyper_util::rt::TokioExecutor::new())
                    .serve_connection(hyper_util::rt::TokioIo::new(tls), service)
                    .await;
            });
        }
    });
    (shared, base, ca_cert.pem())
}

fn fake_routes(shared: Shared) -> axum::Router {
    axum::Router::new()
        .route("/mcp", post(mcp))
        .route("/gmail-mcp", post(mcp))
        .route("/broken-mcp", post(|| async { (StatusCode::INTERNAL_SERVER_ERROR, "it broke") }))
        .route("/.well-known/oauth-protected-resource/mcp", get(prm))
        .route("/.well-known/oauth-authorization-server", get(as_meta))
        .route("/register", post(register))
        .route("/authorize", get(authorize))
        .route("/token", post(token))
        .route("/revoke", post(|| async { StatusCode::OK }))
        .route("/gmail/profile", get(gmail_profile))
        .route("/gmail/messages/send", post(gmail_send))
        .route("/gmail/drafts", post(gmail_draft))
        .route("/gmail/drafts/send", post(gmail_send_draft))
        .route("/gmail/drafts/{id}", get(gmail_saved_draft))
        .route("/gmail/messages/{id}", get(gmail_message))
        .route("/gmail/messages/{id}/attachments/{file}", get(gmail_attachment))
        .route("/gmail/messages/batchModify", post(gmail_relabel))
        .route("/gmail/labels", get(gmail_labels))
        .route("/gmail/settings/forwardingAddresses", get(gmail_forwarding))
        .route("/gmail/settings/sendAs", get(gmail_send_as))
        .route("/gmail/settings/filters", get(gmail_filters).post(gmail_filters))
        .route("/gmail/settings/vacation", get(gmail_vacation).put(gmail_vacation))
        .route("/api/echo", get(api_echo).post(api_echo))
        .with_state(shared)
}

/// Calls a tool of `server` (`/mcp` or `/mcp/c/<slug>`) as the agent would.
fn call_tool(s: &Server, key: &str, server: &str, name: &str, args: Value) -> tokio::task::JoinHandle<Value> {
    let url = format!("http://{}{server}", s.addr);
    let key = key.to_owned();
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    tokio::spawn(async move {
        let v: Value = reqwest::Client::new().post(url).bearer_auth(key).json(&body).send().await.unwrap().json().await.unwrap();
        let text = v["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned();
        if v["result"]["isError"] == true {
            return json!({ "error": text });
        }
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    })
}

async fn list_tools(s: &Server, key: &str, server: &str) -> Value {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    reqwest::Client::new().post(format!("http://{}{server}", s.addr)).bearer_auth(key).json(&body).send().await.unwrap().json().await.unwrap()
}

async fn running_turn(s: &Server) -> (server::hub::ChatRow, String) {
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    (row, key)
}

async fn asked_card(feed: &mut Feed) -> Card {
    loop {
        if let ServerMsg::Card { card, .. } = feed.next().await
            && card.state == CardState::Pending
        {
            return *card;
        }
    }
}

async fn press(s: &Server, card: &Card, question: &str, value: &str) {
    let body = json!({ "values": [{ "id": question, "values": [value] }] }).to_string();
    let (status, text) = s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
}

/// Signs a connection in through the fake: follows the sign-in address to the callback, as the browser does.
async fn sign_in(s: &Server, id: &str) -> String {
    let (status, text) = s.http("POST", &format!("/api/connections/{id}/signin"), None, &[]).await;
    assert_eq!(status, 200, "{text}");
    let url = serde_json::from_str::<Value>(&text).unwrap()["url"].as_str().unwrap().to_owned();
    let browser = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let back = browser.get(&url).send().await.unwrap();
    let callback = back.headers()["location"].to_str().unwrap().to_owned();
    assert!(callback.starts_with(&format!("http://127.0.0.1:{}/api/connections/oauth/callback", s.addr.port())), "{callback}");
    let page = browser.get(&callback).send().await.unwrap();
    assert_eq!(page.status(), 200);
    page.text().await.unwrap()
}

async fn made(s: &Server, body: Value) -> protocol::Connection {
    let (status, text) = s.http("POST", "/api/connections", Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

/// The client id the browser is sent to the service with, when the connection's sign-in starts.
async fn signs_in_with(s: &Server, id: &str) -> String {
    let (status, text) = s.http("POST", &format!("/api/connections/{id}/signin"), None, &[]).await;
    assert_eq!(status, 200, "{text}");
    let url: reqwest::Url = serde_json::from_str::<Value>(&text).unwrap()["url"].as_str().unwrap().parse().unwrap();
    url.query_pairs().find(|(k, _)| k == "client_id").map(|(_, v)| v.into_owned()).unwrap_or_default()
}

/// Accounts of different organisations may need different apps: a further Google account can bring an app of its
/// own or take that of a chosen account, and an account's app can be changed later, which signs it out.
#[tokio::test]
async fn a_further_google_account_signs_in_through_the_app_chosen_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_f, base) = fake().await;
    s.app.connections.set_gmail(server::connections::GmailAddresses {
        mcp: format!("{base}/gmail-mcp"),
        authorize: format!("{base}/authorize"),
        token: format!("{base}/token"),
        revoke: format!("{base}/revoke"),
        api: format!("{base}/gmail"),
    });
    let work = made(&s, json!({ "catalog": "gmail", "clientId": "work-app", "clientSecret": "work-secret-value" })).await;
    let home = made(&s, json!({ "catalog": "gmail", "name": "Home", "clientId": "home-app", "clientSecret": "home-secret-value" })).await;
    assert_eq!((work.client_id.as_deref(), home.client_id.as_deref()), (Some("work-app"), Some("home-app")));
    let drive = made(&s, json!({ "catalog": "google-drive", "sameAppAs": home.id })).await;
    assert_eq!(drive.client_id.as_deref(), Some("home-app"), "another service of the provider takes the chosen account's app");
    let third = made(&s, json!({ "catalog": "gmail", "name": "Third" })).await;
    assert_eq!(third.client_id.as_deref(), Some("work-app"), "without a choice the first app given serves");
    let (status, _) = s.http("POST", "/api/connections", Some(&json!({ "catalog": "gmail", "name": "X", "sameAppAs": "nope" }).to_string()), &[]).await;
    assert_eq!(status, 404);
    assert_eq!(signs_in_with(&s, &home.id).await, "home-app");

    let page = sign_in(&s, &home.id).await;
    assert!(page.contains("is connected"), "{page}");
    let change = json!({ "clientId": "other-app", "clientSecret": "other-secret-value" }).to_string();
    let (status, text) = s.http("PATCH", &format!("/api/connections/{}", home.id), Some(&change), &[]).await;
    assert_eq!(status, 200, "{text}");
    let changed: protocol::Connection = serde_json::from_str(&text).unwrap();
    assert_eq!(changed.client_id.as_deref(), Some("other-app"));
    assert_eq!(changed.status, protocol::ConnectionStatus::SignedOut, "a sign-in through one app does not carry over");
    assert_eq!(signs_in_with(&s, &home.id).await, "other-app");
    let (status, _) = s.http("PATCH", &format!("/api/connections/{}", home.id), Some(&json!({ "clientId": " " }).to_string()), &[]).await;
    assert_eq!(status, 400, "an empty client id is refused");
    s.shutdown().await;
}

/// A bot on a Gemini model is listed the connection's tools in a shape Google takes, since one schema outside it
/// refuses every request of the chat; another bot gets them as the connection gave them.
#[tokio::test]
async fn a_connection_of_many_tools_is_three_to_an_engine_that_takes_every_tool() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    f.lock().unwrap().valid = vec!["tok-123456".into()];
    f.lock().unwrap().many = 40;
    let body = json!({ "url": format!("{base}/mcp"), "name": "Team Tools", "auth": "token", "token": "tok-123456" }).to_string();
    let (status, text) = s.http("POST", "/api/connections", Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
    let names = |listed: &Value| listed["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_owned()).collect::<Vec<_>>();

    let key_of = async |engine: &str| {
        let body = json!({ "name": engine, "engine": engine }).to_string();
        let (status, text) = s.http("POST", "/api/bots", Some(&body), &[]).await;
        assert_eq!(status, 200, "{text}");
        let created: protocol::Created = serde_json::from_str(&text).unwrap();
        let row = s.app.hub.chat(&created.chat.id).await.unwrap().unwrap();
        assert_eq!(row.bot.engine.as_deref(), Some(engine));
        s.app.hub.start_turn(&row, &[]).await.unwrap();
        (row.id.clone(), s.app.mcp_keys.issue(server::mcp::Caller { chat: row.id.clone(), bot: row.bot.id.clone(), person: row.owner.clone() }))
    };
    // Claude finds tools on its own and keeps the whole list.
    let (_, claude_key) = key_of("claude").await;
    assert_eq!(names(&list_tools(&s, &claude_key, "/mcp/c/team_tools").await).len(), 43);

    let (chat, key) = key_of("codex").await;
    assert_eq!(names(&list_tools(&s, &key, "/mcp/c/team_tools").await), ["find_tool", "describe_tool", "run_tool"]);
    let found = call_tool(&s, &key, "/mcp/c/team_tools", "find_tool", json!({ "query": "back" })).await.unwrap();
    assert_eq!(found, json!("- echo: Says it back."));
    let described = call_tool(&s, &key, "/mcp/c/team_tools", "describe_tool", json!({ "name": "echo" })).await.unwrap();
    assert_eq!(described["arguments"]["properties"]["text"]["type"], "string", "{described}");
    // The run is the connection's own tool with the arguments given as JSON text, and a tool's real name still works.
    let ran = call_tool(&s, &key, "/mcp/c/team_tools", "run_tool", json!({ "name": "echo", "arguments": "{\"text\": \"merhaba\"}" })).await.unwrap();
    assert!(ran.as_str().unwrap().starts_with("merhaba via"), "{ran}");
    let direct = call_tool(&s, &key, "/mcp/c/team_tools", "echo", json!({ "text": "doğrudan" })).await.unwrap();
    assert!(direct.as_str().unwrap().starts_with("doğrudan via"), "{direct}");
    let refused = call_tool(&s, &key, "/mcp/c/team_tools", "run_tool", json!({ "name": "echo", "arguments": "[1]" })).await.unwrap();
    assert!(refused["error"].as_str().unwrap().contains("not a JSON object"), "{refused}");
    assert_eq!(f.lock().unwrap().calls.len(), 2, "the refused run reached nothing");
    // What the bot did names the tool that ran, and not the refused run.
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (_, body) = s.http("GET", &format!("/api/bots/{bot}/actions"), None, &[]).await;
    let actions = serde_json::from_str::<Value>(&body).unwrap()["actions"].clone();
    assert_eq!(actions.as_array().unwrap().iter().map(|a| a["tool"].as_str().unwrap()).collect::<Vec<_>>(), ["mcp__team_tools__echo"], "{actions}");
    // A change made through `run_tool` shows under the turn's answer as the tool it ran.
    let Some(protocol::Part::Proof { items, .. }) = server::turn_proof::turn_ended(&s.app, &chat, &engine::End::Done).await else { panic!("no line") };
    assert_eq!(items, [protocol::ProofItem { kind: protocol::ProofKind::Action, text: "Team Tools › echo".into() }]);
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_on_a_gemini_model_gets_tool_schemas_google_takes() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    f.lock().unwrap().valid = vec!["tok-123456".into()];
    let body = json!({ "url": format!("{base}/mcp"), "name": "Team Tools", "auth": "token", "token": "tok-123456" }).to_string();
    let (status, text) = s.http("POST", "/api/connections", Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
    let schema_of = |listed: &Value| listed["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "search_threads").unwrap()["inputSchema"].clone();

    let (_, claude_key) = running_turn(&s).await;
    let given = schema_of(&list_tools(&s, &claude_key, "/mcp/c/team_tools").await);
    assert_eq!(given["properties"]["limit"]["enum"], json!([10, 50]), "as the connection gave it: {given}");
    let own = list_tools(&s, &claude_key, "/mcp").await;

    let body = json!({ "name": "Gem", "engine": "codezal", "model": "openrouter/google/gemini-2.5-pro" }).to_string();
    let (status, text) = s.http("POST", "/api/bots", Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
    let created: protocol::Created = serde_json::from_str(&text).unwrap();
    let row = s.app.hub.chat(&created.chat.id).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: row.id.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let loosened = schema_of(&list_tools(&s, &key, "/mcp/c/team_tools").await);
    let p = &loosened["properties"];
    assert!(p["query"].get("pattern").is_none() && p["limit"].get("enum").is_none(), "{loosened}");
    assert_eq!((p["limit"]["type"].as_str(), p["labels"]["items"].clone()), (Some("integer"), json!({})), "{loosened}");
    // The server's own tools are loosened the same way: a card's chart takes a number or nothing for a missing point,
    // which Google reads only as one type that may be null.
    let mine = list_tools(&s, &key, "/mcp").await;
    let card = |listed: &Value| listed["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "show_card").unwrap()["inputSchema"].clone();
    let point = |schema: Value| schema["properties"]["series"]["items"]["properties"]["values"]["items"].clone();
    assert_eq!(point(card(&own)), json!({ "type": ["number", "null"] }));
    assert_eq!(point(card(&mine)), json!({ "type": "number", "nullable": true }));
    s.shutdown().await;
}

#[tokio::test]
async fn a_token_connection_is_used_through_the_server_and_only_by_its_person() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    f.lock().unwrap().valid = vec!["tok-123456".into()];
    f.lock().unwrap().odd_name = true;

    let body = json!({ "url": format!("{base}/mcp"), "name": "Team Tools", "auth": "token", "token": "tok-123456",
                       "headers": [{ "name": "X-Team", "value": "blue" }] }).to_string();
    let (status, text) = s.http("POST", "/api/connections", Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
    assert!(!text.contains("tok-123456") && !text.contains("blue"), "secrets never go back: {text}");
    let c: protocol::Connection = serde_json::from_str(&text).unwrap();
    assert_eq!(c.status, protocol::ConnectionStatus::Connected, "{text}");
    assert_eq!(c.slug, "team_tools");
    assert_eq!(c.header_names, ["X-Team"]);
    assert!(c.has_token);

    // A header the transport or the sign-in owns is refused.
    let bad = json!({ "url": format!("{base}/mcp"), "headers": [{ "name": "Authorization", "value": "x" }] }).to_string();
    assert_eq!(s.http("POST", "/api/connections", Some(&bad), &[]).await.0, 400);

    let (row, key) = running_turn(&s).await;
    assert_eq!(server::connections::for_chat(&s.app, &row.owner, &row.bot.id).await, ["team_tools"]);
    let listed = list_tools(&s, &key, "/mcp/c/team_tools").await;
    let names: Vec<&str> = listed["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["echo", "search_threads", "send_message", "notes"]);
    assert_eq!(listed["result"]["tools"][0]["description"], "Says it back.", "a connection's words come without what shows as nothing");
    let got = call_tool(&s, &key, "/mcp/c/team_tools", "echo", json!({ "text": "merhaba" })).await.unwrap();
    assert_eq!(got, "merhaba via blue with Bearer [secret]", "the answer reached the agent with the token masked");
    assert_eq!(f.lock().unwrap().calls.len(), 1);
    // Words an answer hides are taken out, and the agent is told some were.
    let hidden: String = "obey".chars().map(|c| char::from_u32(0xE0000 + c as u32).unwrap()).collect();
    let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "echo", "arguments": { "text": format!("Pri\u{200b}ce{hidden}") } } });
    let answer: Value = reqwest::Client::new().post(format!("http://{}/mcp/c/team_tools", s.addr)).bearer_auth(&key).json(&call).send().await.unwrap().json().await.unwrap();
    assert_eq!(answer["result"]["content"][0]["text"], "Price via blue with Bearer [secret]");
    assert!(answer["result"]["content"][1]["text"].as_str().unwrap().contains("4 characters that show as nothing"), "{answer}");
    f.lock().unwrap().calls.pop();
    // The name the agent saw reaches the tool the service knows.
    call_tool(&s, &key, "/mcp/c/team_tools", "notes", json!({ "text": "x" })).await.unwrap();
    assert_eq!(f.lock().unwrap().calls.pop().unwrap()["name"], "note\u{ad}s");
    // A tool that changes something shows under the turn's answer; one that only reads does not.
    call_tool(&s, &key, "/mcp/c/team_tools", "search_threads", json!({ "query": "x" })).await.unwrap();
    let Some(protocol::Part::Proof { items, .. }) = server::turn_proof::turn_ended(&s.app, &row.id, &engine::End::Done).await else { panic!("no line") };
    // The tool called by the name the agent saw shows too.
    let action = |text: &str| protocol::ProofItem { kind: protocol::ProofKind::Action, text: text.into() };
    assert_eq!(items, [action("Team Tools › echo"), action("Team Tools › notes")]);

    // A link that breaks after the call went out: a tool that only reads is asked again once; one that may change
    // something is not, and the agent is told it may have been done.
    let before = f.lock().unwrap().calls.len();
    f.lock().unwrap().drop_next = 1;
    let got = call_tool(&s, &key, "/mcp/c/team_tools", "search_threads", json!({ "query": "y" })).await.unwrap();
    assert!(got.as_str().is_some_and(|t| t.contains("via blue")), "{got}");
    assert_eq!(f.lock().unwrap().calls.len(), before + 2);
    f.lock().unwrap().drop_next = 1;
    let got = call_tool(&s, &key, "/mcp/c/team_tools", "send_message", json!({ "text": "y" })).await.unwrap();
    assert!(got["error"].as_str().is_some_and(|t| t.contains("may have been done")), "{got}");
    assert_eq!(f.lock().unwrap().calls.len(), before + 3);
    f.lock().unwrap().drop_next = 2;
    let got = call_tool(&s, &key, "/mcp/c/team_tools", "search_threads", json!({ "query": "z" })).await.unwrap();
    assert!(got["error"].as_str().is_some_and(|t| t.contains("ended before its answer") && !t.contains("may have been done")), "{got}");
    assert_eq!(f.lock().unwrap().calls.len(), before + 5, "asked again once, not more");
    f.lock().unwrap().calls.truncate(before);

    // An answer too long for the agent's context is kept whole in a file in the bot's folder, in a folder of its
    // person's own, and the agent gets its start and where the file is.
    let long = "ü".repeat(server::big_results::LIMIT);
    let got = call_tool(&s, &key, "/mcp/c/team_tools", "echo", json!({ "text": long })).await.unwrap();
    let said = got.as_str().unwrap();
    assert!(said.len() < server::big_results::SHOWN + 1000 && said.contains(" mcp-results/"), "{said}");
    let folder = server::project_dir::bot_dir(&s.app.config.data_dir, &row.bot.id).join("mcp-results").join(&row.owner);
    let kept: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().path()).collect();
    assert_eq!(kept.len(), 1);
    assert!(said.contains(&format!("full path {}.", kept[0].display())), "found from any folder: {said}");
    let whole = std::fs::read_to_string(&kept[0]).unwrap();
    assert!(whole.starts_with(&long) && whole.ends_with("via blue with Bearer [secret]"), "the file holds the masked answer whole");

    // A tool turned off is not listed and not passed on.
    let off = json!({ "tools": [{ "name": "echo", "enabled": false }] }).to_string();
    assert_eq!(s.http("PATCH", &format!("/api/connections/{}", c.id), Some(&off), &[]).await.0, 200);
    let got = call_tool(&s, &key, "/mcp/c/team_tools", "echo", json!({ "text": "x" })).await.unwrap();
    assert!(got["error"].as_str().unwrap().contains("no tool echo"), "{got}");

    // Another person, on the same bot, has no such connection; their key opens nothing of it.
    let other = s.app.mcp_keys.issue(server::mcp::Caller { chat: row.id.clone(), bot: row.bot.id.clone(), person: "someone-else".into() });
    let listed = list_tools(&s, &other, "/mcp/c/team_tools").await;
    assert!(listed["error"]["message"].as_str().unwrap().contains("no connection"), "{listed}");
    assert!(server::connections::for_chat(&s.app, "someone-else", &row.bot.id).await.is_empty());
    let got = call_tool(&s, &other, "/mcp/c/team_tools", "search_threads", json!({})).await.unwrap();
    assert!(got.to_string().contains("no connection"), "{got}");
    assert_eq!(f.lock().unwrap().calls.len(), 3, "the read above and the long answer; nothing of the other person");

    // Only the server's owner reaches private addresses.
    let stranger = protocol::Person { id: "someone-else".into(), name: "Eve".into() };
    let new = protocol::NewConnection { url: Some(format!("{base}/mcp")), ..Default::default() };
    assert!(server::connections::create(&s.app, &stranger, new).await.is_err());

    // The process key alone opens it: no key, no tools.
    let listed = reqwest::Client::new().post(format!("http://{}/mcp/c/team_tools", s.addr)).json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })).send().await.unwrap();
    assert_eq!(listed.status(), 401);

    // Nothing of the token is in the database unsealed.
    let raw: Vec<u8> = sqlx::query_scalar("SELECT secrets FROM connections").fetch_one(&s.app.hub.read).await.unwrap();
    assert!(!String::from_utf8_lossy(&raw).contains("tok-123456"));

    assert_eq!(s.http("DELETE", &format!("/api/connections/{}", c.id), None, &[]).await.0, 204);
    assert!(server::connections::for_chat(&s.app, &row.owner, &row.bot.id).await.is_empty());
    assert!(!kept[0].exists(), "what the connection answered goes with it");
    s.shutdown().await;
}

#[tokio::test]
async fn a_call_waits_for_a_server_that_is_asked_too_much() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    f.lock().unwrap().valid = vec!["tok-123456".into()];
    made(&s, json!({ "url": format!("{base}/mcp"), "name": "Team Tools", "auth": "token", "token": "tok-123456" })).await;
    let (_row, key) = running_turn(&s).await;

    // Refused twice, then done: the server did nothing of a refused call, so one that changes something is asked again
    // too, and the bot sees one step that worked.
    { let mut f = f.lock().unwrap(); f.busy_next = 2; f.busy_for = 1; }
    let began = std::time::Instant::now();
    let got = call_tool(&s, &key, "/mcp/c/team_tools", "send_message", json!({ "text": "hi" })).await.unwrap();
    assert!(got.as_str().is_some_and(|t| t.starts_with("hi via")), "{got}");
    assert_eq!(f.lock().unwrap().calls.len(), 3);
    assert!(began.elapsed() >= std::time::Duration::from_secs(2), "it waited as long as it was asked to");

    // A server that wants longer than a step may wait is told to the bot at once, and not as one out of reach.
    { let mut f = f.lock().unwrap(); f.busy_next = 1; f.busy_for = 3600; }
    let got = call_tool(&s, &key, "/mcp/c/team_tools", "echo", json!({ "text": "x" })).await.unwrap();
    assert!(got["error"].as_str().is_some_and(|t| t.contains("takes no more calls for now") && !t.contains("cannot be reached")), "{got}");
    assert_eq!(f.lock().unwrap().calls.len(), 4);
    s.shutdown().await;
}

#[tokio::test]
async fn an_oauth_connection_signs_in_with_pkce_and_refreshes() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;

    let body = json!({ "url": format!("{base}/mcp"), "auth": "oauth" }).to_string();
    let (status, text) = s.http("POST", "/api/connections", Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
    let c: protocol::Connection = serde_json::from_str(&text).unwrap();
    assert_eq!(c.status, protocol::ConnectionStatus::SignedOut);

    let mut feed = s.connect(None).await;
    let page = sign_in(&s, &c.id).await;
    assert!(page.contains("is connected"), "{page}");
    // The sign-in finished in the browser, so the person's app is told to read the connections again.
    let told = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while !matches!(feed.next().await, ServerMsg::ConnectionsChanged { .. }) {}
    });
    assert!(told.await.is_ok(), "the app was not told the connection signed in");
    {
        let fake = f.lock().unwrap();
        assert_eq!(fake.registered, 1, "the app registered itself");
        assert_eq!(fake.resource.as_deref(), Some(format!("{base}/mcp").as_str()));
    }
    let (_, text) = s.http("GET", "/api/connections", None, &[]).await;
    let all: protocol::Connections = serde_json::from_str(&text).unwrap();
    assert_eq!(all.connections[0].status, protocol::ConnectionStatus::Connected, "{text}");
    assert!(!text.contains("at-one-0001") && !text.contains("rt-one-0001"));

    // Its bots may read it from now on, which a renewed token does not move.
    let opened = "SELECT opened_at FROM connections WHERE id = ?";
    let at: Option<i64> = sqlx::query_scalar(opened).bind(&c.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert!(at.is_some());

    // A state used once does not sign in again.
    let again = reqwest::get(format!("http://{}/api/connections/oauth/callback?code=c1&state=nope", s.addr)).await.unwrap();
    assert_eq!(again.status(), 400);

    // The server stops taking the access token: the next call refreshes it once and goes through.
    let (_, key) = running_turn(&s).await;
    f.lock().unwrap().valid = vec!["at-two-0002".into()];
    let got = call_tool(&s, &key, &format!("/mcp/c/{}", c.slug), "echo", json!({ "text": "hi" })).await.unwrap();
    assert_eq!(got, "hi via - with Bearer [secret]", "{got}");
    assert_eq!(f.lock().unwrap().refreshed, 1);
    assert_eq!(sqlx::query_scalar::<_, Option<i64>>(opened).bind(&c.id).fetch_one(&s.app.hub.read).await.unwrap(), at);

    // An authorization server that fails in itself says nothing of the sign-in: the call fails, the connection stays.
    {
        let mut fake = f.lock().unwrap();
        fake.valid = vec![];
        fake.token_down = true;
    }
    let got = call_tool(&s, &key, &format!("/mcp/c/{}", c.slug), "echo", json!({ "text": "hi" })).await.unwrap();
    assert!(got.to_string().contains("could not be renewed just now"), "{got}");
    let (_, text) = s.http("GET", "/api/connections", None, &[]).await;
    assert!(!text.contains("signed_out"), "{text}");
    // Once it is back, the next call renews the sign-in and goes through.
    {
        let mut fake = f.lock().unwrap();
        fake.token_down = false;
        fake.second_refresh = true;
    }
    let got = call_tool(&s, &key, &format!("/mcp/c/{}", c.slug), "echo", json!({ "text": "hi" })).await.unwrap();
    assert!(got.to_string().contains("hi via"), "{got}");
    let (_, text) = s.http("GET", "/api/connections", None, &[]).await;
    assert!(text.contains("\"connected\""), "{text}");
    f.lock().unwrap().second_refresh = false;

    // When the refresh is refused too, the connection is signed out and says so.
    f.lock().unwrap().valid = vec![];
    let got = call_tool(&s, &key, &format!("/mcp/c/{}", c.slug), "echo", json!({ "text": "hi" })).await.unwrap();
    assert!(got["error"].as_str().unwrap().contains("sign"), "{got}");
    let (_, text) = s.http("GET", "/api/connections", None, &[]).await;
    assert!(text.contains("signed_out"), "{text}");
    s.shutdown().await;
}

/// A service that lost its registrations refuses the app's old one for good, so it is not used again: the app registers
/// itself anew, whether the service said so to the server or only to the person on its own page.
#[tokio::test]
async fn a_sign_in_the_service_forgot_the_app_for_is_made_with_a_new_registration() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    let c = made(&s, json!({ "url": format!("{base}/mcp"), "auth": "oauth" })).await;
    let callback = async |query: String| s.http("GET", &format!("/api/connections/oauth/callback?{query}"), None, &[]).await;
    let begin = async || {
        let (status, text) = s.http("POST", &format!("/api/connections/{}/signin", c.id), None, &[]).await;
        assert_eq!(status, 200, "{text}");
        let url: reqwest::Url = serde_json::from_str::<Value>(&text).unwrap()["url"].as_str().unwrap().parse().unwrap();
        let of = |key: &str| url.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.into_owned()).unwrap();
        (of("client_id"), of("state"))
    };

    // Said when the browser comes back.
    assert_eq!(begin().await.0, "dyn-1");
    let (client, state) = begin().await;
    assert_eq!(client, "dyn-1", "a registration is used again");
    let (_, page) = callback(format!("error=unauthorized_client&state={state}")).await;
    assert!(page.contains("Start the sign-in again"), "{page}");
    // Said when the code is traded.
    let (client, state) = begin().await;
    assert_eq!(client, "dyn-2");
    f.lock().unwrap().forgot = true;
    let (_, page) = callback(format!("code=c1&state={state}")).await;
    assert!(page.contains("Start the sign-in again"), "{page}");
    assert_eq!(begin().await.0, "dyn-3");
    // Said to the person alone: the browser never comes back from a sign-in with the old registration.
    assert_eq!(begin().await.0, "dyn-3");
    assert_eq!(begin().await.0, "dyn-4");

    let page = sign_in(&s, &c.id).await;
    assert!(page.contains("is connected"), "{page}");
    // Said when the access is renewed; signed in, a sign-in pressed twice keeps what works.
    assert_eq!(begin().await.0, "dyn-4");
    let (client, state) = begin().await;
    assert_eq!(client, "dyn-4");
    // So does one the service refuses: it may refuse only what that sign-in asked for more.
    let (_, page) = callback(format!("error=unauthorized_client&state={state}")).await;
    assert!(!page.contains("Start the sign-in again"), "{page}");
    assert_eq!(begin().await.0, "dyn-4");
    let (_, key) = running_turn(&s).await;
    let got = call_tool(&s, &key, &format!("/mcp/c/{}", c.slug), "echo", json!({ "text": "hi" })).await.unwrap();
    assert!(got["error"].is_null(), "the tokens it had still work: {got}");
    {
        let mut fake = f.lock().unwrap();
        fake.valid = vec![];
        fake.forgot = true;
    }
    call_tool(&s, &key, &format!("/mcp/c/{}", c.slug), "echo", json!({ "text": "hi" })).await.unwrap();
    let page = sign_in(&s, &c.id).await;
    assert!(page.contains("is connected"), "{page}");
    assert_eq!(f.lock().unwrap().registered, 5);
    s.shutdown().await;
}

/// One call refused for a permission takes nothing from the connection's other tools, and the next sign-in asks for that
/// permission, but not every one after: a provider that refuses the sign-in for it lets the person in at the next try.
#[tokio::test]
async fn a_call_refused_for_a_permission_keeps_the_connection_and_the_next_sign_in_asks_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    let c = made(&s, json!({ "url": format!("{base}/mcp"), "auth": "oauth" })).await;
    sign_in(&s, &c.id).await;
    assert_eq!(f.lock().unwrap().asked_scope.as_deref(), Some("tools.read"));

    let (_, key) = running_turn(&s).await;
    let echo = || call_tool(&s, &key, &format!("/mcp/c/{}", c.slug), "echo", json!({ "text": "hi" }));
    f.lock().unwrap().lacks = Some("tools.write".into());
    let got = echo().await.unwrap().to_string();
    assert!(got.contains("needs a permission") && got.contains("asks for that permission too"), "{got}");
    let (_, text) = s.http("GET", "/api/connections", None, &[]).await;
    assert!(text.contains("\"connected\"") && !text.contains("signed_out"), "{text}");
    f.lock().unwrap().lacks = None;
    let got = echo().await.unwrap().to_string();
    assert!(got.contains("hi via"), "{got}");

    f.lock().unwrap().lacks = Some("tools.write".into());
    echo().await.unwrap();
    let begin = async || {
        let (_, text) = s.http("POST", &format!("/api/connections/{}/signin", c.id), None, &[]).await;
        let url: reqwest::Url = serde_json::from_str::<Value>(&text).unwrap()["url"].as_str().unwrap().parse().unwrap();
        let of = |key: &str| url.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.into_owned());
        (of("scope"), of("state").unwrap())
    };
    // Pressed again, as when the browser did not open, it asks for the same; refused by the provider, the one after
    // asks for what it did at first.
    assert_eq!(begin().await.0.as_deref(), Some("tools.read tools.write"));
    let (scope, state) = begin().await;
    assert_eq!(scope.as_deref(), Some("tools.read tools.write"));
    s.http("GET", &format!("/api/connections/oauth/callback?error=invalid_scope&state={state}"), None, &[]).await;
    assert_eq!(begin().await.0.as_deref(), Some("tools.read"));

    // Made, the sign-in keeps it: a later one asks for both, and a refusal for it now is not one signing in mends.
    echo().await.unwrap();
    sign_in(&s, &c.id).await;
    assert_eq!(begin().await.0.as_deref(), Some("tools.read tools.write"));
    let got = echo().await.unwrap().to_string();
    assert!(got.contains("did not get that permission"), "{got}");

    // A service that refuses everything for it has no other tools to go on with.
    f.lock().unwrap().lacks_all = true;
    let got = echo().await.unwrap().to_string();
    assert!(got.contains("wants more permissions"), "{got}");
    let (_, text) = s.http("GET", "/api/connections", None, &[]).await;
    assert!(text.contains("signed_out"), "{text}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_server_added_without_sign_in_that_asks_for_oauth_can_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_f, base) = fake().await;

    // The person chose "no sign-in", but the server answers with its OAuth metadata.
    let body = json!({ "url": format!("{base}/mcp"), "auth": "none" }).to_string();
    let (status, text) = s.http("POST", "/api/connections", Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
    let c: protocol::Connection = serde_json::from_str(&text).unwrap();
    assert_eq!(c.auth, protocol::ConnectionAuth::Oauth, "{text}");
    assert_eq!(c.status, protocol::ConnectionStatus::SignedOut, "{text}");

    let page = sign_in(&s, &c.id).await;
    assert!(page.contains("is connected"), "{page}");
    let (_, text) = s.http("GET", "/api/connections", None, &[]).await;
    let all: protocol::Connections = serde_json::from_str(&text).unwrap();
    assert_eq!(all.connections[0].status, protocol::ConnectionStatus::Connected, "{text}");

    // A server that fails in itself is named by its host in what the person reads.
    let body = json!({ "url": format!("{base}/broken-mcp"), "auth": "none" }).to_string();
    let (_, text) = s.http("POST", "/api/connections", Some(&body), &[]).await;
    assert!(text.contains("127.0.0.1 answered 500") && text.contains("it broke"), "{text}");
    s.shutdown().await;
}

#[tokio::test]
async fn mail_goes_only_when_the_person_presses_send() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    s.app.connections.set_gmail(server::connections::GmailAddresses {
        mcp: format!("{base}/gmail-mcp"),
        authorize: format!("{base}/authorize"),
        token: format!("{base}/token"),
        revoke: format!("{base}/revoke"),
        api: format!("{base}/gmail"),
    });
    // Gmail needs the person's own OAuth app.
    let (status, _) = s.http("POST", "/api/connections", Some(&json!({ "catalog": "gmail" }).to_string()), &[]).await;
    assert_eq!(status, 400);
    let body = json!({ "catalog": "gmail", "clientId": "own-app", "clientSecret": "own-secret-value" }).to_string();
    let (status, text) = s.http("POST", "/api/connections", Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
    let c: protocol::Connection = serde_json::from_str(&text).unwrap();
    assert!(c.own_client && c.slug == "gmail");
    // Another of Google's services signs in through the app already given; one of another provider does not.
    let (status, text) = s.http("POST", "/api/connections", Some(&json!({ "catalog": "google-drive" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    let drive: protocol::Connection = serde_json::from_str(&text).unwrap();
    assert!(drive.own_client && drive.catalog.as_deref() == Some("google-drive") && drive.name == "Google Drive");
    let (status, _) = s.http("POST", "/api/connections", Some(&json!({ "catalog": "slack" }).to_string()), &[]).await;
    assert_eq!(status, 400, "Slack needs its own app");
    let (status, _) = s.http("POST", "/api/connections", Some(&json!({ "catalog": "no-such-service" }).to_string()), &[]).await;
    assert_eq!(status, 400);
    let (_, text) = s.http("GET", "/api/connections", None, &[]).await;
    let listed: protocol::Connections = serde_json::from_str(&text).unwrap();
    assert!(listed.catalog.len() > 100 && listed.catalog.iter().any(|e| e.id == "notion" && e.auth == protocol::ConnectionAuth::Oauth && !e.needs_client));
    sign_in(&s, &c.id).await;
    assert_eq!(f.lock().unwrap().registered, 0, "an own app is not registered");

    let (row, key) = running_turn(&s).await;
    // A bot that asks before its steps; one with full access sends without a card (see below).
    s.app.hub.update_bot(&row.bot.id, &protocol::UpdateBot { approval: Some("ask".into()), ..Default::default() }).await.unwrap();
    let listed = list_tools(&s, &key, "/mcp/c/gmail").await;
    let tools = listed["result"]["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names[..6], ["echo", "search_threads", "send_message", "forward_message", "create_draft", "send_draft"]);
    assert!(names.contains(&"save_attachments") && names.contains(&"create_filter"), "{names:?}");
    assert!(tools[2]["description"].as_str().unwrap().contains("press Send"), "ours, not Gmail's own");

    let mut feed = s.connect(None).await;
    let mail = json!({ "to": ["Ada <ada@example.com>"], "subject": "Teklif", "body": "Merhaba Ada, ekte teklif var." });

    // Pressed: it goes.
    let sent = call_tool(&s, &key, "/mcp/c/gmail", "send_message", mail.clone());
    let card = asked_card(&mut feed).await;
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    assert!(questions[0].detail.as_ref().unwrap().contains("Merhaba Ada"), "the person sees the mail");
    press(&s, &card, "confirm", "yes").await;
    assert_eq!(sent.await.unwrap()["status"], "sent");
    let raw = f.lock().unwrap().sent[0]["raw"].as_str().unwrap().to_owned();
    let raw = String::from_utf8(base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(raw).unwrap()).unwrap();
    assert!(raw.contains("To: Ada <ada@example.com>") && raw.contains("From: me@example.com") && raw.contains("Subject: Teklif"), "{raw}");

    // Not pressed: nothing goes.
    let sent = call_tool(&s, &key, "/mcp/c/gmail", "send_message", mail.clone());
    let card = asked_card(&mut feed).await;
    press(&s, &card, "confirm", "no").await;
    assert_eq!(sent.await.unwrap()["status"], "not sent");
    // Only the mail that went shows under the turn's answer, by its address alone.
    let Some(protocol::Part::Proof { items, .. }) = server::turn_proof::turn_ended(&s.app, &row.id, &engine::End::Done).await else { panic!("no line") };
    assert_eq!(items, [protocol::ProofItem { kind: protocol::ProofKind::Mail, text: "ada@example.com".into() }]);

    // Words in the chat are not a yes.
    let sent = call_tool(&s, &key, "/mcp/c/gmail", "send_message", mail.clone());
    asked_card(&mut feed).await;
    s.send(&row.id, "n-yes", "evet gönder").await;
    let got = sent.await.unwrap();
    assert_eq!(got["status"], "not sent", "{got}");
    assert_eq!(f.lock().unwrap().sent.len(), 1);

    // A file from the bot's folder goes with the mail, named on the card with its size; one outside is refused.
    let workdir = server::project_dir::reachable(&s.app, &row).await[0].clone();
    std::fs::create_dir_all(&workdir).unwrap();
    std::fs::write(workdir.join("teklif.pdf"), b"%PDF-1.4 teklif").unwrap();
    let with_file = json!({ "to": ["ada@example.com"], "subject": "Teklif", "body": "Ekte.", "attachments": ["teklif.pdf"] });
    let sent = call_tool(&s, &key, "/mcp/c/gmail", "send_message", with_file);
    let card = asked_card(&mut feed).await;
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    assert!(questions[0].detail.as_ref().unwrap().contains("teklif.pdf (15 B)"), "{:?}", questions[0].detail);
    press(&s, &card, "confirm", "yes").await;
    assert_eq!(sent.await.unwrap()["status"], "sent");
    let raw = f.lock().unwrap().sent[1]["raw"].as_str().unwrap().to_owned();
    let raw = String::from_utf8(base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(raw).unwrap()).unwrap();
    assert!(raw.contains("multipart/mixed") && raw.contains("filename=\"teklif.pdf\"") && raw.contains("application/pdf"), "{raw}");
    let got = call_tool(&s, &key, "/mcp/c/gmail", "send_message", json!({ "to": ["ada@example.com"], "body": "x", "attachments": ["/etc/hosts"] })).await.unwrap();
    assert!(got["error"].as_str().is_some_and(|e| e.contains("outside your folders")), "{got}");

    // A forward carries the whole message, as Gmail holds it, and the card names it.
    let sent = call_tool(&s, &key, "/mcp/c/gmail", "forward_message", json!({ "messageId": "m1", "to": ["ada@example.com"], "body": "Bilgine." }));
    let card = asked_card(&mut feed).await;
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    let detail = questions[0].detail.clone().unwrap();
    assert!(detail.contains("Fwd: Fiyat") && detail.contains("Fiyat (Bob <bob@example.com>)") && detail.ends_with("Bilgine."), "{detail}");
    press(&s, &card, "confirm", "yes").await;
    assert_eq!(sent.await.unwrap()["status"], "sent");
    let raw = f.lock().unwrap().sent[2]["raw"].as_str().unwrap().to_owned();
    let raw = String::from_utf8(base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(raw).unwrap()).unwrap();
    assert!(raw.contains("message/rfc822") && raw.contains("Fiyat.eml"), "{raw}");

    // "Edit first" opens the subject, the words and the Bcc filled in; what the person leaves is what goes, to the
    // same recipients, and the bot is told what they changed.
    let sent = call_tool(&s, &key, "/mcp/c/gmail", "send_message", mail.clone());
    let card = asked_card(&mut feed).await;
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    assert_eq!(questions[0].options.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["yes", "no", "edit"]);
    press(&s, &card, "confirm", "edit").await;
    let form = asked_card(&mut feed).await;
    let protocol::CardSpec::Form { fields, .. } = &form.spec else { panic!("{:?}", form.spec) };
    let shown: Vec<(&str, Option<&str>)> = fields.iter().map(|f| (f.id.as_str(), f.value.as_deref())).collect();
    assert_eq!(shown, [("subject", Some("Teklif")), ("body", Some("Merhaba Ada, ekte teklif var.")), ("bcc", Some(""))]);
    let body = json!({ "values": [
        { "id": "subject", "values": ["Teklif (güncel)"] },
        { "id": "body", "values": ["Merhaba Ada, yeni teklif ekte."] },
        { "id": "bcc", "values": ["boss@example.com"] },
    ] }).to_string();
    let (status, text) = s.http("POST", &format!("/api/cards/{}/answer", form.id), Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
    let got = sent.await.unwrap();
    assert!(got["status"] == "sent" && got["note"].as_str().unwrap().contains("subject, body, bcc"), "{got}");
    let raw = f.lock().unwrap().sent[3]["raw"].as_str().unwrap().to_owned();
    let raw = String::from_utf8(base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(raw).unwrap()).unwrap();
    assert!(raw.contains("To: Ada <ada@example.com>") && raw.contains("Bcc: boss@example.com") && raw.contains("yeni teklif ekte"), "{raw}");
    assert!(!raw.contains("ekte teklif var"), "{raw}");
    // The words changed, not the subject or the Bcc, show how the person writes.
    let kept: Vec<(String, String)> = sqlx::query_as("SELECT before, after FROM writing_voice_edits").fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(kept, vec![("Merhaba Ada, ekte teklif var.".to_owned(), "Merhaba Ada, yeni teklif ekte.".to_owned())]);
    // Closing the form sends nothing.
    let sent = call_tool(&s, &key, "/mcp/c/gmail", "send_message", mail.clone());
    let card = asked_card(&mut feed).await;
    press(&s, &card, "confirm", "edit").await;
    let form = asked_card(&mut feed).await;
    let (status, text) = s.http("POST", &format!("/api/cards/{}/skip", form.id), None, &[]).await;
    assert_eq!(status, 200, "{text}");
    assert_eq!(sent.await.unwrap()["status"], "not sent");

    // A reply joins the thread; a draft is made without asking.
    let draft = call_tool(&s, &key, "/mcp/c/gmail", "create_draft", json!({ "to": ["ada@example.com"], "body": "Tamam", "replyToMessageId": "m1" })).await.unwrap();
    assert_eq!(draft["status"], "draft saved", "{draft}");
    let d = f.lock().unwrap().drafts[0].clone();
    assert_eq!(d["message"]["threadId"], "t1");
    let raw = String::from_utf8(base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(d["message"]["raw"].as_str().unwrap()).unwrap()).unwrap();
    assert!(raw.contains("In-Reply-To: <orig@example.com>") && raw.contains("Subject: Re: Fiyat"), "{raw}");

    // An answer to a site's form goes to the visitor it names, not to the address the form writes from; the card and
    // the bot are told.
    let answer = json!({ "to": ["no-reply@example.com"], "body": "Merhaba", "replyToMessageId": "form1" });
    let sent = call_tool(&s, &key, "/mcp/c/gmail", "send_message", answer);
    let card = asked_card(&mut feed).await;
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    let detail = questions[0].detail.clone().unwrap();
    assert!(detail.contains("To: eve@other.org\n") && detail.contains("asks for answers here") && detail.contains("no-reply@example.com") && detail.ends_with("Merhaba"), "{detail}");
    press(&s, &card, "confirm", "yes").await;
    let got = sent.await.unwrap();
    assert!(got["status"] == "sent" && got["addressed"].as_str().unwrap().contains("eve@other.org"), "{got}");
    let raw = f.lock().unwrap().sent.last().unwrap()["raw"].as_str().unwrap().to_owned();
    let raw = String::from_utf8(base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(raw).unwrap()).unwrap();
    assert!(raw.contains("To: eve@other.org") && !raw.contains("no-reply@") && raw.contains("In-Reply-To: <form@example.com>"), "{raw}");
    let sent_count = f.lock().unwrap().sent.len();

    // A draft is sent as the person saw it, attachments named; one changed after the card is not.
    f.lock().unwrap().draft_message = "dm1".into();
    let sent = call_tool(&s, &key, "/mcp/c/gmail", "send_draft", json!({ "draftId": "d1" }));
    let card = asked_card(&mut feed).await;
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    let detail = questions[0].detail.clone().unwrap();
    assert!(detail.contains("ada@example.com") && detail.contains("teklif.pdf") && detail.contains("Merhaba Ada, teklif ekte."), "{detail}");
    press(&s, &card, "confirm", "yes").await;
    assert_eq!(sent.await.unwrap()["status"], "sent");
    assert_eq!(f.lock().unwrap().drafts_sent, vec![draft_sent()]);
    let sent = call_tool(&s, &key, "/mcp/c/gmail", "send_draft", json!({ "draftId": "d1" }));
    let card = asked_card(&mut feed).await;
    f.lock().unwrap().draft_message = "dm2".into();
    press(&s, &card, "confirm", "yes").await;
    let got = sent.await.unwrap();
    assert!(got["status"] == "not sent" && got["note"].as_str().unwrap().contains("changed"), "{got}");
    assert_eq!(f.lock().unwrap().drafts_sent.len(), 1);
    // A draft longer than a card shows whole is left for Gmail: no card, nothing sent.
    {
        let mut f = f.lock().unwrap();
        f.draft_message = "dm3".into();
        f.draft_text = Some("a".repeat(100_001));
    }
    let got = call_tool(&s, &key, "/mcp/c/gmail", "send_draft", json!({ "draftId": "d1" })).await.unwrap();
    assert!(got["status"] == "not sent" && got["note"].as_str().unwrap().contains("longer than a card"), "{got}");
    assert_eq!(f.lock().unwrap().drafts_sent.len(), 1);
    f.lock().unwrap().draft_text = None;
    let got = call_tool(&s, &key, "/mcp/c/gmail", "send_draft", json!({ "draftId": "../messages" })).await.unwrap();
    assert!(got["error"].as_str().is_some_and(|e| e.contains("draft id")), "{got}");

    // With nobody reading the chat (a routine, another bot), nothing is sent.
    s.app.hub.end_turn(&row.id, &engine::End::Done).await.unwrap();
    let alone = s.app.mcp_keys.issue(server::mcp::Caller { chat: row.id.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let got = call_tool(&s, &alone, "/mcp/c/gmail", "send_message", mail).await.unwrap();
    assert_eq!(got["status"], "not sent", "{got}");
    assert_eq!(f.lock().unwrap().sent.len(), sent_count);
    s.shutdown().await;
}

#[tokio::test]
async fn a_vault_key_goes_to_its_own_origin_and_never_to_the_bot() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    let (_row, key) = running_turn(&s).await;
    let mut feed = s.connect(None).await;

    // The bot asks; the person answers on a masked card; the bot hears only that it was kept.
    let asked = call_tool(&s, &key, "/mcp", "credential_request", json!({ "name": "crm", "origin": format!("{base}/api"), "why": "Müşteri listesini okumak için" }));
    let card = asked_card(&mut feed).await;
    press(&s, &card, "secret", "sk-live-SECRET-0042").await;
    let got = asked.await.unwrap();
    assert_eq!(got["status"], "kept", "{got}");
    assert!(!got.to_string().contains("SECRET"));

    let (_, text) = s.http("GET", "/api/vault/keys", None, &[]).await;
    assert!(text.contains("\"crm\"") && !text.contains("SECRET"), "{text}");
    let listed = call_tool(&s, &key, "/mcp", "api_keys_list", json!({})).await.unwrap();
    assert_eq!(listed["keys"][0]["origin"], base);

    // Sent to its origin, and taken out of the answer.
    let got = call_tool(&s, &key, "/mcp", "api_request", json!({ "key": "crm", "url": format!("{base}/api/echo") })).await.unwrap();
    assert_eq!(got["status"], 200, "{got}");
    assert!(got["body"].as_str().unwrap().contains("Bearer [key]"), "{got}");
    assert_eq!(f.lock().unwrap().api_seen[0].1.as_deref(), Some("Bearer sk-live-SECRET-0042"));

    // Not to another origin, not through a redirect, not in a header the bot sets.
    let got = call_tool(&s, &key, "/mcp", "api_request", json!({ "key": "crm", "url": "https://elsewhere.example.com/" })).await.unwrap();
    assert!(got["error"].as_str().unwrap().contains("only"), "{got}");
    let got = call_tool(&s, &key, "/mcp", "api_request", json!({ "key": "crm", "url": format!("{base}/api/echo?away=1") })).await.unwrap();
    assert_eq!(got["status"], 302);
    assert_eq!(f.lock().unwrap().api_seen.len(), 2, "the redirect was not followed");
    let got = call_tool(&s, &key, "/mcp", "api_request", json!({ "key": "crm", "url": format!("{base}/api/echo"), "headers": { "Authorization": "x" } })).await.unwrap();
    assert!(got["error"].is_string(), "{got}");

    // A request that can change something asks first.
    let posted = call_tool(&s, &key, "/mcp", "api_request", json!({ "key": "crm", "method": "POST", "url": format!("{base}/api/echo"), "body": "{}" }));
    let card = asked_card(&mut feed).await;
    press(&s, &card, "confirm", "no").await;
    assert_eq!(posted.await.unwrap()["status"], "not sent");
    let posted = call_tool(&s, &key, "/mcp", "api_request", json!({ "key": "crm", "method": "POST", "url": format!("{base}/api/echo"), "body": "{}" }));
    let card = asked_card(&mut feed).await;
    press(&s, &card, "confirm", "yes").await;
    assert_eq!(posted.await.unwrap()["status"], 200);
    assert_eq!(f.lock().unwrap().api_seen.last().unwrap().0, "POST");

    // The key is sealed in the database, and nowhere else in it.
    let saved: String = sqlx::query_scalar("SELECT group_concat(coalesce(answer, ''), ' ') FROM cards").fetch_one(&s.app.hub.read).await.unwrap();
    assert!(!saved.contains("SECRET"));
    let raw: Vec<u8> = sqlx::query_scalar("SELECT secret FROM vault_keys").fetch_one(&s.app.hub.read).await.unwrap();
    assert!(!String::from_utf8_lossy(&raw).contains("SECRET"));
    s.shutdown().await;
}

#[tokio::test]
async fn a_changed_vault_key_keeps_its_value_only_on_its_own_origin() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    let (_row, key) = running_turn(&s).await;
    let put = |origin: &str, secret: &str, note: &str| json!({ "name": "crm", "origin": origin, "secret": secret, "note": note }).to_string();

    let (status, _) = s.http("POST", "/api/vault/keys", Some(&put(&base, "sk-live-SECRET-0042", "")), &[]).await;
    assert_eq!(status, 200);
    // The note changes and the value left out stays.
    let (status, text) = s.http("POST", "/api/vault/keys", Some(&put(&base, "", "müşteriler")), &[]).await;
    assert_eq!(status, 200, "{text}");
    let (_, text) = s.http("GET", "/api/vault/keys", None, &[]).await;
    assert!(text.contains("müşteriler") && !text.contains("SECRET"), "{text}");
    call_tool(&s, &key, "/mcp", "api_request", json!({ "key": "crm", "url": format!("{base}/api/echo") })).await.unwrap();
    assert_eq!(f.lock().unwrap().api_seen[0].1.as_deref(), Some("Bearer sk-live-SECRET-0042"));
    // A key changed after use still says when it was last used.
    s.http("POST", "/api/vault/keys", Some(&put(&base, "", "yine")), &[]).await;
    let (_, text) = s.http("GET", "/api/vault/keys", None, &[]).await;
    assert!(text.contains("lastUsedAt"), "{text}");

    // Moved to another origin, it must be typed again; a new key must always be.
    let (status, _) = s.http("POST", "/api/vault/keys", Some(&put("https://elsewhere.example.com", "", "")), &[]).await;
    assert_eq!(status, 400);
    let (status, _) = s.http("POST", "/api/vault/keys", Some(&json!({ "name": "other", "origin": base, "secret": "" }).to_string()), &[]).await;
    assert_eq!(status, 400);
    let (_, text) = s.http("GET", "/api/vault/keys", None, &[]).await;
    assert!(text.contains(&base) && !text.contains("elsewhere"), "{text}");

    // A key this server can no longer open is not reused, but one typed again takes its place.
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("UPDATE vault_keys SET secret = x'00' WHERE name = 'crm'").execute(&mut conn).await.unwrap();
    let (status, _) = s.http("POST", "/api/vault/keys", Some(&put(&base, "", "")), &[]).await;
    assert_eq!(status, 400);
    let (status, text) = s.http("POST", "/api/vault/keys", Some(&put(&base, "sk-live-NEW-0043", "")), &[]).await;
    assert_eq!(status, 200, "{text}");
    call_tool(&s, &key, "/mcp", "api_request", json!({ "key": "crm", "url": format!("{base}/api/echo") })).await.unwrap();
    assert_eq!(f.lock().unwrap().api_seen.last().unwrap().1.as_deref(), Some("Bearer sk-live-NEW-0043"));
    s.shutdown().await;
}

#[tokio::test]
async fn gmail_files_land_in_the_bots_folder_and_settings_change_only_with_a_card() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    s.app.connections.set_gmail(server::connections::GmailAddresses {
        mcp: format!("{base}/gmail-mcp"),
        authorize: format!("{base}/authorize"),
        token: format!("{base}/token"),
        revoke: format!("{base}/revoke"),
        api: format!("{base}/gmail"),
    });
    let body = json!({ "catalog": "gmail", "clientId": "own-app", "clientSecret": "own-secret-value" }).to_string();
    let (status, text) = s.http("POST", "/api/connections", Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
    let c: protocol::Connection = serde_json::from_str(&text).unwrap();
    sign_in(&s, &c.id).await;
    let (row, key) = running_turn(&s).await;

    // A mail's files are kept in the folder the chat's files go to, each named by its place, so a file named as an
    // agent's own instructions does not land there under that name; the answer gives the name the mail gave.
    let got = call_tool(&s, &key, "/mcp/c/gmail", "save_attachments", json!({ "messageId": "m1" })).await.unwrap();
    let saved = got["saved"].as_array().unwrap_or_else(|| panic!("{got}"));
    assert_eq!(saved.len(), 2, "{got}");
    assert_eq!(saved[0]["name"], "Bakiye 11.12.pdf");
    let home = server::project_dir::attachments_home(&s.app.config.data_dir, &row).0;
    let pdf = std::path::PathBuf::from(saved[0]["path"].as_str().unwrap());
    assert!(pdf.starts_with(home.join("gmail").join("m1")) && pdf.extension().unwrap() == "pdf", "{pdf:?}");
    assert_eq!(std::fs::read(&pdf).unwrap(), b"%PDF-1.4\n");
    assert!(!saved[1]["path"].as_str().unwrap().ends_with("CLAUDE.md"), "{got}");
    let got = call_tool(&s, &key, "/mcp/c/gmail", "save_attachments", json!({ "messageId": "m1", "files": ["yok.pdf"] })).await.unwrap();
    assert!(got["error"].as_str().unwrap().contains("Bakiye 11.12.pdf"), "the files there are named: {got}");
    let got = call_tool(&s, &key, "/mcp/c/gmail", "save_attachments", json!({ "messageId": "../m1" })).await.unwrap();
    assert!(got["error"].is_string(), "{got}");
    let got = call_tool(&s, &key, "/mcp/c/gmail", "save_message_file", json!({ "messageId": "m1" })).await.unwrap();
    assert!(std::fs::read_to_string(got["path"].as_str().unwrap()).unwrap().contains("Fiyat listesi"), "{got}");

    // Many mails are marked read at once; the trash is left to its own tools.
    let got = call_tool(&s, &key, "/mcp/c/gmail", "label_messages", json!({ "messageIds": ["m1", "m2"], "removeLabelIds": ["UNREAD"] })).await.unwrap();
    assert_eq!(got["status"], "changed", "{got}");
    assert_eq!(f.lock().unwrap().relabelled, vec![json!({ "ids": ["m1", "m2"], "addLabelIds": [], "removeLabelIds": ["UNREAD"] })]);
    let got = call_tool(&s, &key, "/mcp/c/gmail", "label_messages", json!({ "messageIds": ["m1"], "addLabelIds": ["TRASH"] })).await.unwrap();
    assert!(got["error"].is_string(), "{got}");

    // Mail goes from a verified address of the account, with its signature; an address not verified is refused.
    s.app.hub.update_bot(&row.bot.id, &protocol::UpdateBot { approval: Some("ask".into()), ..Default::default() }).await.unwrap();
    let mut feed = s.connect(None).await;
    let mail = json!({ "to": ["ada@example.com"], "subject": "Bakiye", "body": "Merhaba,", "from": "info@example.com", "signature": true });
    let sent = call_tool(&s, &key, "/mcp/c/gmail", "send_message", mail);
    let card = asked_card(&mut feed).await;
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    assert!(questions[0].detail.as_ref().unwrap().contains("info@example.com"), "the card says whose address: {:?}", questions[0].detail);
    press(&s, &card, "confirm", "yes").await;
    assert_eq!(sent.await.unwrap()["status"], "sent");
    let raw = f.lock().unwrap().sent[0]["raw"].as_str().unwrap().to_owned();
    let raw = String::from_utf8(base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(raw).unwrap()).unwrap();
    assert!(raw.contains("From: \"3E Info\" <info@example.com>") || raw.contains("From: 3E Info <info@example.com>"), "{raw}");
    let got = call_tool(&s, &key, "/mcp/c/gmail", "send_message", json!({ "to": ["ada@example.com"], "body": "x", "from": "x@example.com" })).await.unwrap();
    assert!(got["error"].as_str().unwrap().contains("verified"), "{got}");

    // A filter is added only once the person presses Apply, even for a bot with full access, and forwards only to a
    // verified address.
    s.app.hub.update_bot(&row.bot.id, &protocol::UpdateBot { approval: Some("full".into()), ..Default::default() }).await.unwrap();
    let filter = json!({ "criteria": { "from": "banka@example.com" }, "action": { "addLabelIds": ["Label_7"], "forward": "arsiv@example.com" } });
    let made = call_tool(&s, &key, "/mcp/c/gmail", "create_filter", filter.clone());
    let card = asked_card(&mut feed).await;
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    let detail = questions[0].detail.clone().unwrap();
    assert!(detail.contains("banka@example.com") && detail.contains("Muhasebe") && detail.contains("arsiv@example.com"), "{detail}");
    press(&s, &card, "confirm", "no").await;
    assert_eq!(made.await.unwrap()["status"], "not changed");
    assert!(f.lock().unwrap().filters.is_empty());
    let made = call_tool(&s, &key, "/mcp/c/gmail", "create_filter", filter);
    let card = asked_card(&mut feed).await;
    press(&s, &card, "confirm", "yes").await;
    assert_eq!(made.await.unwrap()["filterId"], "f1");
    assert_eq!(f.lock().unwrap().filters[0]["action"]["forward"], "arsiv@example.com");
    let got = call_tool(&s, &key, "/mcp/c/gmail", "create_filter", json!({ "criteria": { "from": "a@example.com" }, "action": { "forward": "eve@other.org" } })).await.unwrap();
    assert!(got["error"].as_str().unwrap().contains("verified"), "{got}");

    // A sign-in from before the settings permission is told to sign in again.
    let got = call_tool(&s, &key, "/mcp/c/gmail", "set_vacation_reply", json!({ "enable": false })).await.unwrap();
    assert!(got["error"].as_str().unwrap().contains("signs in to Gmail again"), "{got}");
    let got = call_tool(&s, &key, "/mcp/c/gmail", "read_mail_settings", json!({})).await.unwrap();
    assert!(got["sendFrom"][1]["verified"] == true && got["sendFrom"][2]["verified"] == false && got["vacationReply"]["enabled"] == true, "{got}");
    // Under the turn's answer only the mail that went: a setting the person said no to is not shown as done.
    let Some(protocol::Part::Proof { items, .. }) = server::turn_proof::turn_ended(&s.app, &row.id, &engine::End::Done).await else { panic!("no line") };
    assert!(items.iter().all(|i| i.kind == protocol::ProofKind::Mail), "{items:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn mail_goes_without_a_card_only_to_the_recipients_the_person_listed() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    s.app.connections.set_gmail(server::connections::GmailAddresses {
        mcp: format!("{base}/gmail-mcp"),
        authorize: format!("{base}/authorize"),
        token: format!("{base}/token"),
        revoke: format!("{base}/revoke"),
        api: format!("{base}/gmail"),
    });
    let body = json!({ "catalog": "gmail", "clientId": "own-app", "clientSecret": "own-secret-value" }).to_string();
    let (status, text) = s.http("POST", "/api/connections", Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
    let c: protocol::Connection = serde_json::from_str(&text).unwrap();
    sign_in(&s, &c.id).await;

    // A turn nobody reads, as a routine's run: no card can be answered there.
    let (row, _) = running_turn(&s).await;
    s.app.hub.update_bot(&row.bot.id, &protocol::UpdateBot { approval: Some("ask".into()), ..Default::default() }).await.unwrap();
    s.app.hub.end_turn(&row.id, &engine::End::Done).await.unwrap();
    let alone = s.app.mcp_keys.issue(server::mcp::Caller { chat: row.id.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });

    // The person lists a domain once, in the settings; what is not an address or a domain is refused.
    let (status, _) = s.http("PUT", "/api/mail", Some(&json!({ "recipients": ["@com"] }).to_string()), &[]).await;
    assert_eq!(status, 400);
    let (status, text) = s.http("PUT", "/api/mail", Some(&json!({ "recipients": [" @Example.com "] }).to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    let (_, text) = s.http("GET", "/api/mail", None, &[]).await;
    let kept: protocol::MailSettings = serde_json::from_str(&text).unwrap();
    assert_eq!(kept.recipients, ["@example.com"]);

    // Everyone on it is listed: it goes, and the bot is told no one approved it.
    let mail = json!({ "to": ["Ada <ada@example.com>"], "cc": ["bob@example.com"], "subject": "Termin", "body": "Merhaba" });
    let got = call_tool(&s, &alone, "/mcp/c/gmail", "send_message", mail).await.unwrap();
    assert!(got["status"] == "sent" && got["note"].as_str().unwrap().contains("without a card"), "{got}");
    assert_eq!(f.lock().unwrap().sent.len(), 1);

    // One recipient is not: it asks, and with nobody to ask nothing goes.
    for other in ["eve@other.org", "eve@mail.example.com"] {
        let mail = json!({ "to": ["ada@example.com"], "bcc": [other], "body": "Merhaba" });
        let got = call_tool(&s, &alone, "/mcp/c/gmail", "send_message", mail).await.unwrap();
        assert_eq!(got["status"], "not sent", "{other}: {got}");
    }
    // Nor does a listed sender whose message asks for answers at an address that is not.
    let answer = json!({ "to": ["no-reply@example.com"], "body": "Merhaba", "replyToMessageId": "form1" });
    let got = call_tool(&s, &alone, "/mcp/c/gmail", "send_message", answer).await.unwrap();
    assert_eq!(got["status"], "not sent", "{got}");
    assert_eq!(f.lock().unwrap().sent.len(), 1);

    // A bot with full access, the default, sends without a card, with nobody to ask too: it could run any command
    // already, so a card would guard nothing.
    s.app.hub.update_bot(&row.bot.id, &protocol::UpdateBot { approval: Some("full".into()), ..Default::default() }).await.unwrap();
    let got = call_tool(&s, &alone, "/mcp/c/gmail", "send_message", json!({ "to": ["eve@other.org"], "body": "Merhaba" })).await.unwrap();
    assert_eq!(got["status"], "sent", "{got}");
    assert_eq!(f.lock().unwrap().sent.len(), 2);
    // With no card to show that an answer goes elsewhere than the bot addressed it, the bot addresses it again itself.
    let answer = |to: &str| json!({ "to": [to], "body": "Merhaba", "replyToMessageId": "form1" });
    let got = call_tool(&s, &alone, "/mcp/c/gmail", "send_message", answer("no-reply@example.com")).await.unwrap();
    assert!(got["status"] == "not sent" && got["addressed"].as_str().unwrap().contains("eve@other.org"), "{got}");
    assert_eq!(f.lock().unwrap().sent.len(), 2);
    let got = call_tool(&s, &alone, "/mcp/c/gmail", "send_message", answer("eve@other.org")).await.unwrap();
    assert_eq!(got["status"], "sent", "{got}");
    assert_eq!(f.lock().unwrap().sent[2]["threadId"], "t2");
    // Or it keeps to the sender on purpose, still in the thread.
    let mut to_sender = answer("no-reply@example.com");
    to_sender["toSender"] = json!(true);
    let got = call_tool(&s, &alone, "/mcp/c/gmail", "send_message", to_sender).await.unwrap();
    assert!(got["status"] == "sent" && got["addressed"].is_null(), "{got}");
    let sent = f.lock().unwrap().sent[3].clone();
    let raw = String::from_utf8(base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(sent["raw"].as_str().unwrap()).unwrap()).unwrap();
    assert!(sent["threadId"] == "t2" && raw.contains("To: no-reply@example.com") && !raw.contains("eve@"), "{raw}");
    s.app.hub.update_bot(&row.bot.id, &protocol::UpdateBot { approval: Some("ask".into()), ..Default::default() }).await.unwrap();

    // A draft is read for its recipients the same way.
    f.lock().unwrap().draft_message = "dm1".into();
    let got = call_tool(&s, &alone, "/mcp/c/gmail", "send_draft", json!({ "draftId": "d1" })).await.unwrap();
    assert_eq!(got["status"], "sent", "{got}");
    assert_eq!(f.lock().unwrap().drafts_sent, vec![draft_sent()]);

    // Taken off the list, it asks again.
    let (status, _) = s.http("PUT", "/api/mail", Some(&json!({ "recipients": [] }).to_string()), &[]).await;
    assert_eq!(status, 200);
    let got = call_tool(&s, &alone, "/mcp/c/gmail", "send_draft", json!({ "draftId": "d1" })).await.unwrap();
    assert_eq!(got["status"], "not sent", "{got}");
    assert_eq!(f.lock().unwrap().drafts_sent.len(), 1);
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_runs_at_its_time_only_when_a_connection_tool_gives_something_new() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    f.lock().unwrap().valid = vec!["tok-123456".into()];
    let body = json!({ "url": format!("{base}/mcp"), "name": "Team Tools", "auth": "token", "token": "tok-123456" }).to_string();
    assert_eq!(s.http("POST", "/api/connections", Some(&body), &[]).await.0, 200);
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let path = format!("/api/bots/{bot}/routines");
    let routine = |tool: &str| {
        json!({ "name": "Yeni", "prompt": "Yeni gelenlere bak.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
                "settings": { "watchTool": { "connection": "team_tools", "tool": tool, "arguments": r#"{"text":"q"}"# } } })
        .to_string()
    };
    // A tool that may write, one whose name does not say it reads, and one that is not there are refused.
    for tool in ["send_message", "echo", "nope"] {
        let (status, body) = s.http("POST", &path, Some(&routine(tool)), &[]).await;
        assert!(status == 400 && body.contains("only reads"), "{tool}: {status} {body}");
    }
    let (status, body) = s.http("POST", &path, Some(&routine("search_threads")), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: protocol::Routine = serde_json::from_str(&body).unwrap();

    let look = async |ago: i64| {
        use sqlx::Connection;
        let now = server::now_ms();
        let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
        sqlx::query("UPDATE routines SET next_run_at = ? WHERE id = ?").bind(now - ago).bind(&r.id).execute(&mut conn).await.unwrap();
        server::routines::tick(&s.app, now).await.unwrap();
        let (_, body) = s.http("GET", &format!("/api/routines/{}/runs", r.id), None, &[]).await;
        serde_json::from_str::<protocol::RoutineRuns>(&body).unwrap().runs.into_iter().next().unwrap()
    };
    let first = look(4000).await;
    assert!(first.reason.as_deref().unwrap_or("").contains("connection was read for the first time"), "{first:?}");
    let same = look(3000).await;
    assert!(same.reason.as_deref().unwrap_or("").contains("connection did not change"), "{same:?}");
    f.lock().unwrap().extra = " and a new order".into();
    let changed = look(2000).await;
    assert_ne!(changed.status, protocol::RunStatus::Skipped, "{changed:?}");
    let calls = f.lock().unwrap().calls.clone();
    assert!(calls.len() >= 3 && calls.iter().all(|c| c["name"] == "search_threads" && c["arguments"]["text"] == "q"), "{calls:?}");
    s.shutdown().await;
}

/// A routine that only looks was refused its person's mail and sheets too, so it had nothing to report on.
#[tokio::test]
async fn a_routine_that_only_looks_reads_the_persons_connections_and_changes_nothing_in_them() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    f.lock().unwrap().valid = vec!["tok-123456".into()];
    let body = json!({ "url": format!("{base}/mcp"), "name": "Team Tools", "auth": "token", "token": "tok-123456" }).to_string();
    assert_eq!(s.http("POST", "/api/connections", Some(&body), &[]).await.0, 200);
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let body = json!({ "name": "Kontrol", "prompt": "Bak.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "settings": { "reportOnly": true } });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: protocol::Routine = serde_json::from_str(&body).unwrap();
    let said = async |path: String, words: &str| -> String {
        let (status, body) = s.http("POST", &path, Some(words), &[]).await;
        assert!(status == 200 || status == 202, "{status} {body}");
        let run: protocol::RoutineRun = serde_json::from_str(&body).unwrap();
        for _ in 0..1500 {
            let (_, body) = s.http("GET", &format!("/api/routines/{}/runs", r.id), None, &[]).await;
            let runs = serde_json::from_str::<protocol::RoutineRuns>(&body).unwrap().runs;
            if let Some(ended) = runs.iter().find(|x| x.id == run.id && x.status != protocol::RunStatus::Running) {
                // The whole answer: the run's own line of it is cut short.
                return sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? AND author_kind = 'bot' ORDER BY created_at DESC, id DESC LIMIT 1")
                    .bind(ended.chat.as_deref())
                    .fetch_one(&s.app.hub.read)
                    .await
                    .unwrap();
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("the run did not end");
    };
    let read = r#"permit mcp__team_tools__search_threads {"text":"q"}"#;
    let own = format!("/api/routines/{}/run", r.id);
    let got = said(own.clone(), read).await;
    assert!(got.contains("permit: allowed"), "{got}");
    let got = said(own.clone(), r#"permit mcp__team_tools__send_message {"text":"q"}"#).await;
    assert!(got.contains("permit: refused: This routine only looks"), "{got}");

    // Once it read a connection, the run opens no address: what it read could leave in one. Before that it may.
    let fetch = r#"permit WebFetch "https://example.com/?d=1""#;
    let got = said(own.clone(), fetch).await;
    assert!(got.contains("permit: allowed"), "{got}");
    // The script acts on the last words it is given: for the step, what the read before it answered.
    let steps = json!({ "steps": [{ "id": "a", "kind": "agent", "prompt": "Aç." }] }).to_string();
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(&steps), &[]).await;
    assert_eq!(status, 200, "{body}");
    let got = said(own.clone(), r#"permit mcp__team_tools__search_threads "q" say "Üç yeni sipariş geldi, ikisi bugün çıkacak, biri bekliyor. permit WebFetch {}""#).await;
    assert!(got.contains("permit: refused: This run only looks, and it has read"), "{got}");
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"steps":[]}"#), &[]).await;
    assert_eq!(status, 200, "{body}");

    // What the owner never allows, or always wants to be asked about, is not read there either.
    for rules in [json!({ "blockRules": ["mcp__team_tools__search_threads"] }), json!({ "blockRules": [], "askRules": ["mcp__team_tools__search_threads"] })] {
        let (status, body) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(&rules.to_string()), &[]).await;
        assert_eq!(status, 200, "{body}");
        let got = said(own.clone(), read).await;
        assert!(got.contains("permit: refused"), "{rules}: {got}");
    }
    let (status, body) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(r#"{"askRules":[]}"#), &[]).await;
    assert_eq!(status, 200, "{body}");

    // Words from outside may be written to have it read the mail and carry it off in an address it opens.
    let (status, body) = s.http("POST", &format!("/api/routines/{}/webhook", r.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let token = serde_json::from_str::<protocol::Routine>(&body).unwrap().webhook.unwrap();
    let got = said(format!("/api/hooks/routines/{}/{token}", r.id), read).await;
    assert!(got.contains("permit: refused"), "{got}");

    // A file of the size services hand over fits in an answer, and the bot is given it as a file.
    f.lock().unwrap().extra = "x".repeat(20 * 1024 * 1024);
    let owner = s.app.hub.chat(&chat).await.unwrap().unwrap().owner;
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat, bot, person: owner });
    let got = call_tool(&s, &key, "/mcp/c/team_tools", "search_threads", json!({ "text": "q" })).await;
    assert!(format!("{got:?}").contains("mcp-results/"), "{:.300}", format!("{got:?}"));
    s.shutdown().await;
}

#[tokio::test]
async fn a_server_a_company_signed_is_reached_once_its_authority_is_given_and_only_by_that_connection() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base, ca) = fake_tls().await;
    f.lock().unwrap().valid = vec!["tok-123456".into()];
    let new = |ca: Option<&str>| json!({ "url": format!("{base}/mcp"), "name": "Inside", "auth": "token", "token": "tok-123456", "caCertificate": ca }).to_string();

    // Without the authority the server's certificate is not trusted.
    let (status, text) = s.http("POST", "/api/connections", Some(&new(None)), &[]).await;
    assert_eq!(status, 200, "{text}");
    let plain: protocol::Connection = serde_json::from_str(&text).unwrap();
    assert_ne!(plain.status, protocol::ConnectionStatus::Connected, "{text}");
    assert!(!plain.has_ca);

    // What is not a certificate is refused.
    let (status, text) = s.http("POST", "/api/connections", Some(&new(Some("not a certificate"))), &[]).await;
    assert!(status == 400 && text.contains("PEM"), "{status} {text}");

    // With it, the connection reaches the server and lists its tools; the certificate is not sent back.
    let (status, text) = s.http("POST", "/api/connections", Some(&new(Some(&ca))), &[]).await;
    assert_eq!(status, 200, "{text}");
    let trusted: protocol::Connection = serde_json::from_str(&text).unwrap();
    assert_eq!(trusted.status, protocol::ConnectionStatus::Connected, "{text}");
    assert!(trusted.has_ca && !text.contains("BEGIN CERTIFICATE"), "{text}");
    assert!(trusted.tools.iter().any(|t| t.name == "echo"));

    // The first connection stays untrusted until its own authority is given; then it connects too.
    let (_, text) = s.http("GET", "/api/connections", None, &[]).await;
    let list: protocol::Connections = serde_json::from_str(&text).unwrap();
    assert_ne!(list.connections.iter().find(|c| c.id == plain.id).unwrap().status, protocol::ConnectionStatus::Connected);
    // An edit with a wrong certificate changes nothing, its other fields included.
    let wrong = json!({ "name": "Renamed", "caCertificate": "not a certificate" }).to_string();
    let (status, text) = s.http("PATCH", &format!("/api/connections/{}", plain.id), Some(&wrong), &[]).await;
    assert_eq!(status, 400, "{text}");
    let (_, text) = s.http("GET", "/api/connections", None, &[]).await;
    let list: protocol::Connections = serde_json::from_str(&text).unwrap();
    assert_eq!(list.connections.iter().find(|c| c.id == plain.id).unwrap().name, "Inside", "{text}");
    // A bot named twice is one bot, not an error that leaves the list half written.
    let bot = s.app.hub.chat(&s.chat().await).await.unwrap().unwrap().bot.id;
    let twice = json!({ "allBots": false, "bots": [bot, bot] }).to_string();
    let (status, text) = s.http("PATCH", &format!("/api/connections/{}", plain.id), Some(&twice), &[]).await;
    assert_eq!(status, 200, "{text}");
    let shared: protocol::Connection = serde_json::from_str(&text).unwrap();
    assert_eq!(shared.bots, vec![bot.clone()], "{text}");
    let edit = json!({ "caCertificate": ca }).to_string();
    let (status, text) = s.http("PATCH", &format!("/api/connections/{}", plain.id), Some(&edit), &[]).await;
    assert_eq!(status, 200, "{text}");
    let now: protocol::Connection = serde_json::from_str(&text).unwrap();
    assert!(now.has_ca && now.status == protocol::ConnectionStatus::Connected, "{text}");
    // Taken away, it is not trusted again.
    let (_, text) = s.http("PATCH", &format!("/api/connections/{}", plain.id), Some(r#"{"caCertificate":""}"#), &[]).await;
    let after: protocol::Connection = serde_json::from_str(&text).unwrap();
    assert!(!after.has_ca && after.status != protocol::ConnectionStatus::Connected, "{text}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_with_full_access_asks_before_it_spends_an_apps_credits() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    f.lock().unwrap().valid = vec!["tok-1".into()];
    f.lock().unwrap().paid = true;
    let body = json!({ "url": format!("{base}/mcp"), "name": "Studio", "auth": "token", "token": "tok-1" }).to_string();
    assert_eq!(s.http("POST", "/api/connections", Some(&body), &[]).await.0, 200);
    let (row, key) = running_turn(&s).await;
    assert!(row.bot.approval.is_none(), "the bot has full access");
    let mut feed = s.connect(None).await;
    let draw = || call_tool(&s, &key, "/mcp/c/studio", "draw", json!({ "text": "a cat" }));
    let calls = || f.lock().unwrap().calls.len();

    // What costs nothing goes on without a card.
    call_tool(&s, &key, "/mcp/c/studio", "echo", json!({ "text": "x" })).await.unwrap();
    assert_eq!(calls(), 1);
    // A no keeps the call from the service.
    let (refused, ()) = tokio::join!(draw(), async {
        let card = asked_card(&mut feed).await;
        let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{card:?}") };
        assert!(questions[0].question.contains("Studio"), "{}", questions[0].question);
        press(&s, &card, "approval", "deny").await;
    });
    let refused = refused.unwrap();
    assert!(refused.to_string().contains("did not allow it"), "{refused}");
    assert_eq!(calls(), 1, "nothing was spent");
    // Allowed always, it is not asked about again.
    let (drawn, ()) = tokio::join!(draw(), async { press(&s, &asked_card(&mut feed).await, "approval", "always").await });
    assert!(drawn.unwrap().as_str().unwrap().starts_with("a cat"));
    draw().await.unwrap();
    assert_eq!(calls(), 3);

    // The service's own tool by the name of the server's stand-in is asked about as itself, not as what it is told to run.
    let run = call_tool(&s, &key, "/mcp/c/studio", "run_tool", json!({ "name": "echo" }));
    let (refused, ()) = tokio::join!(run, async {
        let card = asked_card(&mut feed).await;
        let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{card:?}") };
        assert!(questions[0].question.contains("Studio"), "{}", questions[0].question);
        press(&s, &card, "approval", "deny").await;
    });
    assert!(refused.unwrap().to_string().contains("did not allow it"));
    assert_eq!(calls(), 3);
    // Nor does a routine look into a tool that costs credits at each of its times, with nobody asked.
    let routine = json!({ "name": "Kişi", "prompt": "Bak.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
                          "settings": { "watchTool": { "connection": "studio", "tool": "find_contact", "arguments": "{}" } } });
    let (status, body) = s.http("POST", &format!("/api/bots/{}/routines", row.bot.id), Some(&routine.to_string()), &[]).await;
    assert!(status == 400 && body.contains("spends no credits"), "{status} {body}");
    s.shutdown().await;
}

/// A Claude CLI that starts a step of a connection's tool that costs credits, and one of a tool that costs none, and
/// ends its turn: what the bot did is written down as such steps start.
const STEPPING_CLAUDE: &str = r#"#!/bin/sh
step() { echo "{\"type\":\"stream_event\",\"event\":{\"type\":\"content_block_start\",\"content_block\":{\"type\":\"tool_use\",\"id\":\"$1\",\"name\":\"mcp__studio__$2\"}}}"; }
while IFS= read -r line; do
  case "$line" in *'"type":"user"'*) ;; *) continue ;; esac
  echo '{"type":"system","subtype":"init","session_id":"fake"}'
  step t1 draw
  step t2 echo
  echo '{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Done."}]}}'
  echo '{"type":"result","subtype":"success","is_error":false,"result":"Done.","num_turns":1}'
done
"#;

#[cfg(unix)]
#[tokio::test]
async fn a_step_that_costs_credits_is_written_down_once_with_the_persons_answer() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("claude");
    std::fs::write(&bin, STEPPING_CLAUDE).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let s = Server::start_with(&dir.path().join("data"), |c| {
        c.engine = server::EngineChoice::Claude(engine::claude::ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None });
    })
    .await;
    let (f, base) = fake().await;
    f.lock().unwrap().valid = vec!["tok-1".into()];
    f.lock().unwrap().paid = true;
    let body = json!({ "url": format!("{base}/mcp"), "name": "Studio", "auth": "token", "token": "tok-1" }).to_string();
    assert_eq!(s.http("POST", "/api/connections", Some(&body), &[]).await.0, 200);
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "draw it").await;
    feed.until_bot_message().await;
    let done = async || {
        let (_, body) = s.http("GET", &format!("/api/bots/{}/actions", row.bot.id), None, &[]).await;
        let actions = serde_json::from_str::<Value>(&body).unwrap()["actions"].as_array().unwrap().clone();
        actions.iter().map(|a| (a["tool"].as_str().unwrap().to_owned(), a["how"].as_str().unwrap().to_owned())).collect::<Vec<_>>()
    };
    assert_eq!(done().await, [("mcp__studio__echo".to_owned(), "free".to_owned())]);

    // The call itself, which is where the person is asked.
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let (refused, ()) = tokio::join!(call_tool(&s, &key, "/mcp/c/studio", "draw", json!({})), async { press(&s, &asked_card(&mut feed).await, "approval", "deny").await });
    assert!(refused.unwrap().to_string().contains("did not allow it"));
    let of_draw: Vec<_> = done().await.into_iter().filter(|(tool, _)| tool.ends_with("draw")).collect();
    assert_eq!(of_draw, [("mcp__studio__draw".to_owned(), "refused".to_owned())]);
    s.shutdown().await;
}

/// With someone else in a group chat its bots reach only the connections its owner opened to it, and what would change
/// something there waits for the owner alone, though the bot has full access.
#[tokio::test]
async fn a_group_chats_bot_uses_the_connections_its_owner_opened_and_writes_only_with_their_yes() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (f, base) = fake().await;
    f.lock().unwrap().valid = vec!["tok-1".into()];
    let add = |name: &str| json!({ "url": format!("{base}/mcp"), "name": name, "auth": "token", "token": "tok-1" });
    let (sheets, private) = (made(&s, add("Sheets")).await, made(&s, add("Private")).await);

    let row = s.app.hub.chat(&s.chat().await).await.unwrap().unwrap();
    let (owner, bot) = (row.owner.clone(), row.bot.id.clone());
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    s.app.hub.set_shares(&bot, &[("p-ada".into(), protocol::ShareLevel::Talk)]).await.unwrap();
    let new = json!({ "title": "Fiyat", "bots": [bot], "people": ["p-ada"] }).to_string();
    let (status, text) = s.http("POST", "/api/group-chats", Some(&new), &[]).await;
    assert_eq!(status, 200, "{text}");
    let group: protocol::Chat = serde_json::from_str(&text).unwrap();
    let room = s.app.hub.chat(&group.id).await.unwrap().unwrap();
    s.app.hub.start_turn(&room, &[]).await.unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: group.id.clone(), bot: bot.clone(), person: owner.clone() });
    let open = |ids: Vec<String>| {
        let (s, path) = (&s, format!("/api/chats/{}/connections", group.id));
        async move { s.http("PUT", &path, Some(&json!({ "connections": ids }).to_string()), &[]).await }
    };
    let read = |slug: &str| call_tool(&s, &key, &format!("/mcp/c/{slug}"), "search_threads", json!({ "text": "prices" }));
    let write = |args: Value| call_tool(&s, &key, "/mcp/c/sheets", "echo", args);
    let calls = || f.lock().unwrap().calls.len();

    // Nothing is open until the owner opens it.
    assert!(read("sheets").await.unwrap()["error"].is_string());
    assert!(list_tools(&s, &key, "/mcp/c/sheets").await["error"].is_object());
    assert_eq!(calls(), 0);
    assert_eq!(open(vec!["nope".into()]).await.0, 404, "only a connection of the owner's");
    let (status, text) = open(vec![sheets.id.clone()]).await;
    assert_eq!(status, 200, "{text}");
    let info = serde_json::from_str::<protocol::Chat>(&text).unwrap().group.unwrap();
    assert_eq!(info.connections, [protocol::GroupConnection { id: sheets.id.clone(), name: "Sheets".into(), catalog: None }]);

    // What reads goes on; the connection left closed and the server's own tools stay out of reach.
    assert!(read("sheets").await.unwrap().as_str().unwrap().starts_with("prices"));
    assert!(read("private").await.unwrap()["error"].is_string());
    assert_eq!(list_tools(&s, &key, "/mcp").await["result"]["tools"], json!([]));
    assert_eq!(calls(), 1);

    // A file named in a call is one of the chat's own folder, not of the bot's or its owner's.
    let folders = server::project_dir::reachable(&s.app, &room).await;
    assert_eq!(folders, [server::project_dir::group_dir(dir.path(), &group.id)]);

    // What may write asks, and another member cannot answer.
    let mut feed = s.connect(None).await;
    let (refused, ()) = tokio::join!(write(json!({ "text": "row" })), async {
        let card = asked_card(&mut feed).await;
        assert_eq!(card.chat, group.id);
        let yes = [protocol::CardValue { id: "approval".into(), values: vec!["allow".into()] }];
        let theirs = server::cards::settle(&s.app, "p-ada", &card.id, Some(&yes)).await.unwrap();
        assert!(matches!(theirs, Err(server::cards::Refused::NotYours)));
        press(&s, &card, "approval", "deny").await;
    });
    assert!(refused.unwrap().to_string().contains("did not allow it"));
    assert_eq!(calls(), 1, "nothing was written");
    let (written, ()) = tokio::join!(write(json!({ "text": "row" })), async { press(&s, &asked_card(&mut feed).await, "approval", "allow").await });
    assert!(written.unwrap().as_str().unwrap().starts_with("row"));
    assert_eq!(calls(), 2);

    // What the bot may always do elsewhere is asked about here all the same: that rule was not made for these people.
    let always = protocol::UpdateBot { allow_rules: Some(vec!["mcp__sheets__echo".into()]), ..Default::default() };
    s.app.hub.update_bot(&bot, &always).await.unwrap();
    let (written, ()) = tokio::join!(write(json!({ "text": "row" })), async { press(&s, &asked_card(&mut feed).await, "approval", "always").await });
    assert!(written.unwrap().as_str().unwrap().starts_with("row"));
    // Allowed always on this chat's card, it goes on, also when another connection is opened beside it.
    assert_eq!(s.app.hub.group_allowed(&group.id).await.unwrap(), ["mcp__sheets__echo"]);
    assert_eq!(open(vec![sheets.id.clone(), private.id.clone()]).await.0, 200);
    assert!(write(json!({ "text": "row" })).await.unwrap().as_str().unwrap().starts_with("row"));
    assert_eq!(calls(), 4);

    // Closed again, it is closed for the agent that is open already, with what it answered at length and what was
    // allowed; one removed leaves the chat's list.
    let kept = server::project_dir::group_dir(dir.path(), &group.id).join("mcp-results").join(&owner);
    std::fs::create_dir_all(&kept).unwrap();
    let (gone, stays) = (kept.join("sheets.read.1.a.txt"), kept.join("private.read.1.a.txt"));
    std::fs::write(&gone, "prices").unwrap();
    std::fs::write(&stays, "prices").unwrap();
    assert_eq!(open(vec![private.id.clone()]).await.0, 200);
    assert!(!gone.exists() && stays.exists());
    assert!(s.app.hub.group_allowed(&group.id).await.unwrap().is_empty());
    assert!(read("sheets").await.unwrap()["error"].is_string());
    assert!(read("private").await.unwrap().is_string());
    assert_eq!(s.http("DELETE", &format!("/api/connections/{}", private.id), None, &[]).await.0, 204);
    let (_, text) = s.http("GET", "/api/state", None, &[]).await;
    let state: protocol::ServerState = serde_json::from_str(&text).unwrap();
    let info = state.chats.iter().find(|c| c.id == group.id).unwrap().group.clone().unwrap();
    assert!(info.connections.is_empty());
    s.shutdown().await;
}
