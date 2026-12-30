//! Turns against the real `codezal` binary, with a model and an MCP server faked in this test (no provider, no
//! cost). Ignored by default because they need the binary:
//!
//! ```sh
//! ORB_CODEZAL_BIN=/path/to/codezal ORB_RECORD=/tmp/codezal.jsonl cargo test -p engine --test real_codezal -- --ignored --nocapture
//! ```
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use engine::codezal::{Codezal, CodezalConfig, Provider};
use engine::{ChatSetup, Decision, DecisionFuture, Driver, End, Event, Gate, McpEndpoint, PermissionGate, PermissionRequest};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

/// What the fake servers saw: the `Authorization` header of every model request, and every MCP call.
#[derive(Default)]
struct Seen {
    model_auth: Vec<String>,
    mcp: Vec<String>,
    /// Every model request's messages, as text.
    history: Vec<String>,
    /// Every model request's path and headers (names in lower case).
    requests: Vec<(String, std::collections::HashMap<String, String>)>,
    /// Every model request's `reasoning_effort`, null when not sent.
    efforts: Vec<Value>,
    /// Every model request's `model`.
    models: Vec<Value>,
}

const MCP_KEY: &str = "mcp-key-for-this-process";

async fn serve() -> (u16, Arc<Mutex<Seen>>) {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let s = seen.clone();
    tokio::spawn(async move {
        while let Ok((conn, _)) = listener.accept().await {
            tokio::spawn(answer(conn, s.clone()));
        }
    });
    (port, seen)
}

async fn answer(conn: TcpStream, seen: Arc<Mutex<Seen>>) {
    let mut conn = BufReader::new(conn);
    let mut head = String::new();
    let (mut path, mut auth, mut len) = (String::new(), String::new(), 0usize);
    let mut headers = std::collections::HashMap::new();
    loop {
        head.clear();
        if conn.read_line(&mut head).await.unwrap_or(0) == 0 {
            return;
        }
        let line = head.trim_end();
        if line.is_empty() {
            break;
        }
        if path.is_empty() {
            path = line.split(' ').nth(1).unwrap_or("").to_owned();
        } else if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
            match k.trim().to_ascii_lowercase().as_str() {
                "authorization" => auth = v.trim().to_owned(),
                "content-length" => len = v.trim().parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    let mut body = vec![0; len];
    if conn.read_exact(&mut body).await.is_err() {
        return;
    }
    let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let mut conn = conn.into_inner();
    if path.ends_with("/mcp") {
        return mcp(&mut conn, &auth, &body, &seen).await;
    }
    seen.lock().unwrap().model_auth.push(auth);
    seen.lock().unwrap().history.push(body["messages"].to_string());
    seen.lock().unwrap().requests.push((path.clone(), headers));
    seen.lock().unwrap().efforts.push(body["reasoning_effort"].clone());
    seen.lock().unwrap().models.push(body["model"].clone());
    // Only Chat Completions is answered; another API is refused, after what reached it was seen.
    if !path.ends_with("/chat/completions") {
        let body = r#"{"error":{"message":"not served here","type":"authentication_error"}}"#;
        let _ = conn
            .write_all(format!("HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes())
            .await;
        return;
    }
    let messages = body["messages"].as_array().cloned().unwrap_or_default();
    let last = messages.last().cloned().unwrap_or(Value::Null);
    let text = match &last["content"] {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect(),
        _ => String::new(),
    };
    if last["role"] == "user" && text == "REJECT" {
        let body = r#"{"error":{"message":"Incorrect API key provided","type":"invalid_request_error","code":"invalid_api_key"}}"#;
        let _ = conn
            .write_all(format!("HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes())
            .await;
        return;
    }
    let _ = conn.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n").await;
    let chunk = |delta: Value, finish: Value| {
        json!({ "id": "c1", "object": "chat.completion.chunk", "created": 0, "model": "mock",
                "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }] })
    };
    let (chunks, pause): (Vec<Value>, u64) = if last["role"] == "tool" {
        let said: String = match &last["content"] {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        (say(&format!("tool said: {said}"), chunk), 5)
    } else if let Some(t) = text.strip_prefix("MCP: ") {
        let call = json!({ "index": 0, "id": "call_1", "type": "function", "function": { "name": "mcp__openrustbot__echo", "arguments": "" } });
        (
            vec![
                chunk(json!({ "role": "assistant", "tool_calls": [call] }), Value::Null),
                chunk(json!({ "tool_calls": [{ "index": 0, "function": { "arguments": json!({ "text": t }).to_string() } }] }), Value::Null),
                chunk(json!({}), json!("tool_calls")),
            ],
            5,
        )
    } else if let Some(command) = text.strip_prefix("BASH: ") {
        let call = json!({ "index": 0, "id": "call_1", "type": "function", "function": { "name": "bash", "arguments": "" } });
        (
            vec![
                chunk(json!({ "role": "assistant", "tool_calls": [call] }), Value::Null),
                chunk(json!({ "tool_calls": [{ "index": 0, "function": { "arguments": json!({ "command": command }).to_string() } }] }), Value::Null),
                chunk(json!({}), json!("tool_calls")),
            ],
            5,
        )
    } else if text == "SLOW" {
        ((1..=400).map(|i| chunk(json!({ "content": format!("{i}\n") }), Value::Null)).collect(), 30)
    } else {
        (say(&format!("ok: {text}"), chunk), 5)
    };
    for c in chunks {
        tokio::time::sleep(Duration::from_millis(pause)).await;
        if conn.write_all(format!("data: {c}\n\n").as_bytes()).await.is_err() {
            return;
        }
    }
    let _ = conn.write_all(b"data: [DONE]\n\n").await;
}

fn say(text: &str, chunk: impl Fn(Value, Value) -> Value) -> Vec<Value> {
    let mut out = vec![chunk(json!({ "role": "assistant", "content": "" }), Value::Null)];
    let chars: Vec<char> = text.chars().collect();
    for piece in chars.chunks(chars.len().div_ceil(3).max(1)) {
        out.push(chunk(json!({ "content": piece.iter().collect::<String>() }), Value::Null));
    }
    out.push(chunk(json!({}), json!("stop")));
    out
}

async fn mcp(conn: &mut TcpStream, auth: &str, msg: &Value, seen: &Mutex<Seen>) {
    seen.lock().unwrap().mcp.push(format!("{} {}", auth == format!("Bearer {MCP_KEY}"), msg["method"]));
    let reply = |status: &str, body: String| format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    if auth != format!("Bearer {MCP_KEY}") {
        let _ = conn.write_all(reply("401 Unauthorized", "{}".into()).as_bytes()).await;
        return;
    }
    let Some(id) = msg.get("id").cloned() else {
        let _ = conn.write_all(b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
        return;
    };
    let result = match msg["method"].as_str().unwrap_or("") {
        "initialize" => json!({ "protocolVersion": msg["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                                "capabilities": { "tools": {} }, "serverInfo": { "name": "fake", "version": "0" } }),
        "tools/list" => json!({ "tools": [{ "name": "echo", "description": "Echo text.",
                                "inputSchema": { "type": "object", "properties": { "text": { "type": "string" } }, "required": ["text"] } }] }),
        "tools/call" => json!({ "content": [{ "type": "text", "text": format!("echo:{}", msg["params"]["arguments"]["text"].as_str().unwrap_or("")) }] }),
        "ping" => json!({}),
        other => {
            let body = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("method not found: {other}") } });
            let _ = conn.write_all(reply("200 OK", body.to_string()).as_bytes()).await;
            return;
        }
    };
    let body = json!({ "jsonrpc": "2.0", "id": id, "result": result });
    let _ = conn.write_all(reply("200 OK", body.to_string()).as_bytes()).await;
}

/// Codezal as the server runs it: behind walls around the test's folder, where this system has them.
fn config(dir: &std::path::Path) -> CodezalConfig {
    CodezalConfig {
        bin: std::env::var_os("ORB_CODEZAL_BIN").map(Into::into).unwrap_or_else(|| "codezal".into()),
        transcript: std::env::var_os("ORB_RECORD").map(Into::into),
        hidden: if engine::walls::SUPPORTED { vec![dir.to_path_buf()] } else { vec![] },
    }
}

fn setup(dir: &std::path::Path, model: &str, port: u16) -> ChatSetup {
    ChatSetup {
        permissions: None,
        workdir: dir.join("work"),
        private_dir: dir.join("private"),
        session_id: uuid::Uuid::new_v4().to_string(),
        resume: false,
        model: Some(model.into()),
        effort: None,
        instructions: Some("Answer briefly.".into()),
        mcp: Some(McpEndpoint { url: format!("http://127.0.0.1:{port}/mcp"), key: MCP_KEY.into(), connections: vec![] }),
        ..Default::default()
    }
}

/// Runs a turn to its end, stopping it after `stop_after` text events when given.
async fn turn(driver: &mut Driver, text: &str, stop_after: Option<usize>) -> (String, Vec<String>, End) {
    driver.start_turn(text).await.unwrap();
    let (mut said, mut tools, mut texts) = (String::new(), vec![], 0);
    loop {
        let event = tokio::time::timeout(Duration::from_secs(120), driver.next_event()).await.expect("turn ends").unwrap();
        match event {
            Event::Text(t) => {
                said.push_str(&t);
                texts += 1;
                if stop_after == Some(texts) {
                    driver.stop().await.unwrap();
                }
            }
            Event::ToolStarted { name, .. } => tools.push(name),
            Event::ToolEnded { failed, .. } => assert!(!failed, "a tool failed"),
            Event::Thought(_) | Event::TakenBack(_) | Event::Usage(_) | Event::Spent(_) | Event::Trouble(_) | Event::ToolTitled { .. } | Event::Writing { .. } | Event::ToolAsked { .. } | Event::CommandUnsure { .. } | Event::ToolError { .. } | Event::Plan(_) | Event::Notice(_) | Event::SummingUp(_) | Event::SkillLoaded { .. } => {}
            Event::Ended(end) => return (said, tools, end),
        }
    }
}

#[tokio::test]
#[ignore = "needs the codezal binary (ORB_CODEZAL_BIN)"]
async fn own_endpoint_answers_uses_tools_fails_on_a_bad_key_and_stops() {
    let dir = tempfile::tempdir().unwrap();
    let (port, seen) = serve().await;
    // A key with characters a shell would read as a variable and a command.
    let key = "!mock-$HOME-key";
    let provider = Provider { id: "custom".into(), api_key: key.into(), base_url: Some(format!("http://127.0.0.1:{port}/v1")) };
    let mut driver = Driver::Codezal(Box::new(Codezal::new(config(dir.path()), setup(dir.path(), "custom/mock", port), provider)));

    let (said, _, end) = turn(&mut driver, "hello one", None).await;
    assert_eq!(end, End::Done);
    assert_eq!(said, "ok: hello one");
    assert_eq!(seen.lock().unwrap().model_auth, [format!("Bearer {key}")], "the key reached the model as written");

    let (said, tools, end) = turn(&mut driver, "MCP: ping", None).await;
    assert_eq!(end, End::Done);
    assert_eq!(tools, ["mcp__openrustbot__echo"]);
    assert!(said.contains("echo:ping"), "{said}");
    assert!(seen.lock().unwrap().mcp.iter().all(|c| c.starts_with("true ")), "{:?}", seen.lock().unwrap().mcp);

    let (said, _, end) = turn(&mut driver, "REJECT", None).await;
    println!("REJECT -> {end:?} {said:?}");
    assert!(matches!(&end, End::Failed(why) if why.contains("401") || why.to_lowercase().contains("key")), "{end:?}");

    let (said, _, end) = turn(&mut driver, "SLOW", Some(5)).await;
    assert_eq!(end, End::Stopped, "{said}");
    assert!(!said.contains("400"), "the answer stopped early");

    let (said, _, end) = turn(&mut driver, "after the stop", None).await;
    assert_eq!((said.as_str(), end), ("ok: after the stop", End::Done));
    driver.close().await;

    // The process is gone and the session is kept: a new process resumes it, with the earlier turns.
    let kept = std::fs::read_to_string(dir.path().join("private/codezal-session")).unwrap();
    let (said, _, end) = turn(&mut driver, "again", None).await;
    assert_eq!((said.as_str(), end), ("ok: again", End::Done));
    assert_eq!(std::fs::read_to_string(dir.path().join("private/codezal-session")).unwrap(), kept, "the same session");
    assert!(seen.lock().unwrap().history.last().unwrap().contains("hello one"), "the resumed session had the earlier turns");
    driver.close().await;

    // A session whose files are gone is started again.
    std::fs::remove_dir_all(dir.path().join("private/codezal-home/sessions")).ok();
    let (said, _, end) = turn(&mut driver, "fresh", None).await;
    assert_eq!((said.as_str(), end), ("ok: fresh", End::Done));
    driver.close().await;
}

/// A session a turn already ran in, whose codezal id is not kept here (another session's was kept in its place), is
/// started again and told the recap, so it does not go on with nothing of what came before.
#[tokio::test]
#[ignore = "needs the codezal binary (ORB_CODEZAL_BIN)"]
async fn a_session_whose_codezal_id_is_not_kept_starts_again_told_the_recap() {
    let dir = tempfile::tempdir().unwrap();
    let (port, seen) = serve().await;
    let provider = Provider { id: "custom".into(), api_key: "k".into(), base_url: Some(format!("http://127.0.0.1:{port}/v1")) };
    let resumed = ChatSetup { resume: true, ..setup(dir.path(), "custom/mock", port) };
    let mut driver = Driver::Codezal(Box::new(Codezal::new(config(dir.path()), resumed, provider)));
    driver.set_recap(Some("Person: the boiler is broken".into()));
    let (_, _, end) = turn(&mut driver, "go on", None).await;
    assert_eq!(end, End::Done);
    let told = seen.lock().unwrap().history.last().unwrap().clone();
    assert!(told.contains("the boiler is broken") && told.contains("go on"), "{told}");
    driver.close().await;
}

/// The bot's effort reaches the model, in a new session and in a resumed one; without one, none is sent.
#[tokio::test]
#[ignore = "needs the codezal binary (ORB_CODEZAL_BIN)"]
async fn the_bots_effort_reaches_the_model() {
    let dir = tempfile::tempdir().unwrap();
    let (port, seen) = serve().await;
    let provider = || Provider { id: "custom".into(), api_key: "k".into(), base_url: Some(format!("http://127.0.0.1:{port}/v1")) };
    let mut plain = Driver::Codezal(Box::new(Codezal::new(config(dir.path()), setup(dir.path(), "custom/mock", port), provider())));
    let (_, _, end) = turn(&mut plain, "plain", None).await;
    assert_eq!(end, End::Done);
    plain.close().await;
    let resumed = ChatSetup { effort: Some("medium".into()), resume: true, ..setup(dir.path(), "custom/mock", port) };
    let resumed = ChatSetup { session_id: std::fs::read_to_string(dir.path().join("private/codezal-session")).unwrap().split(' ').next().unwrap().into(), ..resumed };
    let mut thinking = Driver::Codezal(Box::new(Codezal::new(config(dir.path()), resumed, provider())));
    let (said, _, end) = turn(&mut thinking, "thinking", None).await;
    assert_eq!((said.as_str(), end), ("ok: thinking", End::Done));
    thinking.close().await;
    assert_eq!(seen.lock().unwrap().efforts, [Value::Null, json!("medium")]);
}

/// A known provider, given its key in memory and pointed at the fake model.
#[tokio::test]
#[ignore = "needs the codezal binary (ORB_CODEZAL_BIN)"]
async fn a_known_provider_takes_the_key_from_memory() {
    let dir = tempfile::tempdir().unwrap();
    let (port, seen) = serve().await;
    let provider = Provider { id: "deepseek".into(), api_key: "ds-test-key".into(), base_url: Some(format!("http://127.0.0.1:{port}/v1")) };
    let mut driver = Driver::Codezal(Box::new(Codezal::new(config(dir.path()), setup(dir.path(), "deepseek/deepseek-flash", port), provider)));
    let (said, _, end) = turn(&mut driver, "hello", None).await;
    println!("deepseek -> {end:?} {said:?}");
    assert_eq!(end, End::Done);
    assert_eq!(seen.lock().unwrap().model_auth, ["Bearer ds-test-key"]);
    driver.close().await;
}

/// The providers that speak another API than Chat Completions: codezal takes their setup, and their requests go to
/// the provider's path with the key in the provider's header.
#[tokio::test]
#[ignore = "needs the codezal binary (ORB_CODEZAL_BIN)"]
async fn other_apis_get_the_key_in_their_own_header() {
    for (provider, model, base, path) in [
        ("anthropic", "anthropic/claude-haiku-4-5", "", "/v1/messages"),
        ("openai", "openai/gpt-5-mini", "/v1", "/v1/responses"),
        ("xai", "xai/grok-4", "/v1", "/v1/responses"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (port, seen) = serve().await;
        let key = format!("{provider}-test-key");
        let provider_ = Provider { id: provider.into(), api_key: key.clone(), base_url: Some(format!("http://127.0.0.1:{port}{base}")) };
        let mut driver = Driver::Codezal(Box::new(Codezal::new(config(dir.path()), setup(dir.path(), model, port), provider_)));
        let (_, _, end) = turn(&mut driver, "hello", None).await;
        println!("{provider} -> {end:?}");
        assert!(matches!(&end, End::Failed(why) if why.contains("401")), "{provider}: {end:?}");
        let requests = seen.lock().unwrap().requests.clone();
        let (got, headers) = requests.first().unwrap_or_else(|| panic!("{provider}: no request"));
        println!("{provider} -> {got} {:?}", headers.keys().collect::<Vec<_>>());
        assert_eq!(got, path, "{provider}");
        if provider == "anthropic" {
            assert_eq!(headers.get("x-api-key"), Some(&key));
            assert!(headers.contains_key("anthropic-version"), "{headers:?}");
            assert!(!headers.contains_key("authorization"), "{headers:?}");
        } else {
            assert_eq!(headers.get("authorization"), Some(&format!("Bearer {key}")));
        }
        driver.close().await;
    }
}

/// Codezal sends a model's id on as it is given, so what Venice reads from the name reaches it.
#[tokio::test]
#[ignore = "needs the codezal binary (ORB_CODEZAL_BIN)"]
async fn venice_gets_the_model_with_its_own_system_prompt_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let (port, seen) = serve().await;
    let provider = Provider { id: "venice".into(), api_key: "venice-test-key".into(), base_url: Some(format!("http://127.0.0.1:{port}/api/v1")) };
    let mut driver = Driver::Codezal(Box::new(Codezal::new(config(dir.path()), setup(dir.path(), "venice/zai-org-glm-5-2", port), provider)));
    let (_, _, end) = turn(&mut driver, "hello", None).await;
    assert_eq!(end, End::Done);
    driver.close().await;
    let seen = seen.lock().unwrap();
    assert_eq!(seen.requests[0].0, "/api/v1/chat/completions");
    assert_eq!(seen.model_auth[0], "Bearer venice-test-key");
    assert_eq!(seen.models[0], "zai-org-glm-5-2:include_venice_system_prompt=false");
}

/// Runs a turn to its end, with whether each tool it started failed.
async fn turn_failing(driver: &mut Driver, text: &str) -> (String, Vec<bool>, End) {
    driver.start_turn(text).await.unwrap();
    let (mut said, mut failed) = (String::new(), vec![]);
    loop {
        match tokio::time::timeout(Duration::from_secs(120), driver.next_event()).await.expect("turn ends").unwrap() {
            Event::Text(t) => said.push_str(&t),
            Event::ToolEnded { failed: f, .. } => failed.push(f),
            Event::Ended(end) => return (said, failed, end),
            _ => {}
        }
    }
}

/// Refuses every step and keeps what it was asked.
struct Refuses(Mutex<Vec<PermissionRequest>>);

impl PermissionGate for Refuses {
    fn decide(&self, request: PermissionRequest) -> DecisionFuture {
        self.0.lock().unwrap().push(request);
        Box::pin(async { Decision::Deny("not now".into()) })
    }
}

/// A chat with a gate (a bot that asks first, a run outside words started) has codezal ask before a command, and a
/// command the gate refuses does not run; without a gate the same command runs unasked. Rules an earlier process
/// kept for "always allow" do not let it through.
#[tokio::test]
#[ignore = "needs the codezal binary (ORB_CODEZAL_BIN)"]
async fn a_chat_with_a_gate_asks_before_a_command() {
    let dir = tempfile::tempdir().unwrap();
    let (port, _) = serve().await;
    let provider = || Provider { id: "custom".into(), api_key: "k".into(), base_url: Some(format!("http://127.0.0.1:{port}/v1")) };
    let made = dir.path().join("work/made");

    let free = setup(dir.path(), "custom/mock", port);
    let mut driver = Driver::Codezal(Box::new(Codezal::new(config(dir.path()), free.clone(), provider())));
    let (said, failed, end) = turn_failing(&mut driver, "BASH: touch made").await;
    assert_eq!((failed, end), (vec![false], End::Done), "{said}");
    assert!(made.exists(), "without a gate the command ran");
    driver.close().await;
    std::fs::remove_file(&made).unwrap();

    // What an "always allow" would have kept, written by something else into the chat's codezal home.
    let kept = dir.path().join("private/codezal-home/permissions.json");
    let project = std::fs::canonicalize(dir.path().join("work")).unwrap().display().to_string();
    std::fs::write(&kept, json!({ "projects": { project: { "allow": ["bash(touch *)"] } } }).to_string()).unwrap();
    let gate = Arc::new(Refuses(Mutex::new(vec![])));
    let gated = ChatSetup { permissions: Some(Gate(gate.clone())), ..free };
    let mut driver = Driver::Codezal(Box::new(Codezal::new(config(dir.path()), gated, provider())));
    let (said, failed, end) = turn_failing(&mut driver, "BASH: touch made").await;
    let asked: Vec<(String, Option<String>)> = gate.0.lock().unwrap().iter().map(|r| (r.tool.clone(), r.command.clone())).collect();
    assert_eq!(asked, [("Bash".to_owned(), Some("touch made".to_owned()))], "{said}");
    assert_eq!((failed, end), (vec![true], End::Done), "{said}");
    assert!(!made.exists(), "the refused command did not run");
    assert!(!kept.exists(), "the kept rules were removed before codezal started");
    driver.close().await;
}
