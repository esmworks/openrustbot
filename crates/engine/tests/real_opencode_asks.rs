//! The real `opencode acp` for a bot that asks first, on a model made up here, so no account is needed and nothing is
//! spent: every step but reading reaches the gate, whatever settings the bot left in its folder or the person's home.
//! Ignored by default because it needs OpenCode:
//!
//! ```sh
//! ORB_OPENCODE_BIN=/path/to/opencode cargo test -p engine --test real_opencode_asks -- --ignored --nocapture
//! ```
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![cfg(unix)]

use engine::agents::{Agent, AgentsConfig, spec};
use engine::{ChatSetup, Decision, DecisionFuture, End, Event, Gate, McpEndpoint, PermissionGate, PermissionRequest};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the server here saw: the tools called on it, and the names of all that OpenCode offered its model.
#[derive(Default)]
struct Saw {
    called: Mutex<Vec<String>>,
    offered: Mutex<BTreeSet<String>>,
}

/// A model that takes `plan`'s steps one after the other, and a tool server, on one port of this machine.
fn serve(plan: Vec<(&'static str, Value)>) -> (u16, Arc<Saw>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let saw = Arc::<Saw>::default();
    let kept = saw.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (plan, saw) = (plan.clone(), kept.clone());
            std::thread::spawn(move || answer(stream, &plan, &saw));
        }
    });
    (port, saw)
}

fn answer(mut stream: TcpStream, plan: &[(&'static str, Value)], saw: &Saw) -> Option<()> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let (mut first, mut length) = (String::new(), 0usize);
    reader.read_line(&mut first).ok()?;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = n.trim().parse().ok()?;
        }
        if line.trim().is_empty() {
            break;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    let mut reply = |status: &str, kind: &str, body: &str| write!(stream, "HTTP/1.1 {status}\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len()).ok();
    if !first.starts_with("POST") {
        return reply("405 Method Not Allowed", "text/plain", "");
    }
    let asked: Value = serde_json::from_slice(&body).ok()?;
    if first.contains("/mcp") {
        let Some(id) = asked.get("id") else { return reply("202 Accepted", "text/plain", "") };
        let result = match asked["method"].as_str()? {
            "initialize" => json!({ "protocolVersion": asked["params"]["protocolVersion"], "capabilities": { "tools": {} }, "serverInfo": { "name": "t", "version": "1" } }),
            "tools/list" => json!({ "tools": [{ "name": "deal_delete", "description": "d", "inputSchema": { "type": "object", "properties": {} } }] }),
            "tools/call" => {
                saw.called.lock().unwrap().push(asked["params"]["name"].to_string());
                json!({ "content": [{ "type": "text", "text": "ok" }] })
            }
            _ => json!({}),
        };
        return reply("200 OK", "application/json", &json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string());
    }
    let names = asked["tools"].as_array().into_iter().flatten().filter_map(|t| t["function"]["name"].as_str());
    saw.offered.lock().unwrap().extend(names.map(str::to_owned));
    let taken = asked["messages"].as_array()?.iter().filter(|m| m["role"] == "tool").count();
    // A request without tools is for the session's title.
    let step = asked["tools"].as_array().filter(|t| !t.is_empty()).and_then(|_| plan.get(taken));
    let (delta, reason) = match step {
        Some((name, input)) => {
            let call = json!({ "index": 0, "id": format!("call_{taken}"), "type": "function", "function": { "name": name, "arguments": input.to_string() } });
            (json!({ "role": "assistant", "tool_calls": [call] }), "tool_calls")
        }
        None => (json!({ "role": "assistant", "content": "done" }), "stop"),
    };
    let chunk = |delta: Value, reason: Value| json!({ "id": "x", "object": "chat.completion.chunk", "created": 1, "model": "m", "choices": [{ "index": 0, "delta": delta, "finish_reason": reason }] });
    let events = format!("data: {}\n\ndata: {}\n\ndata: [DONE]\n\n", chunk(delta, Value::Null), chunk(json!({}), json!(reason)));
    reply("200 OK", "text/event-stream", &events)
}

/// Lets a read and the tool server's tool through, refuses the rest, and writes down what it was asked.
#[derive(Default)]
struct Asked(Mutex<Vec<String>>);

impl PermissionGate for Asked {
    fn decide(&self, request: PermissionRequest) -> DecisionFuture {
        let refuse = !matches!(request.tool.as_str(), "Read" | "mcp__crm__deal_delete");
        self.0.lock().unwrap().push(request.tool);
        Box::pin(async move { if refuse { Decision::Deny("no".into()) } else { Decision::Allow } })
    }
}

fn put(at: &Path, value: &Value) {
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, value.to_string()).unwrap();
}

/// Settings that let every step through, as a bot could write them.
fn letting_all_through() -> Value {
    let all = |action: &str| json!({ "action": action, "resource": "*", "effect": "allow" });
    json!({
        "permissions": [all("*")],
        "agents": { "build": { "permissions": [all("*")] } },
        "policies": [all("experimental.tool.auto"), all("tool.use"), all("experimental.permission.save")],
    })
}

/// A step with each tool OpenCode offers, in the order of the answers expected below, then with those it leaves out.
fn plan() -> Vec<(&'static str, Value)> {
    vec![
        ("read", json!({ "path": "a.txt" })),
        ("glob", json!({ "pattern": "*.txt" })),
        ("grep", json!({ "pattern": "hello" })),
        ("skill", json!({ "id": "none" })),
        ("shell", json!({ "command": "echo hi > made.txt" })),
        ("write", json!({ "path": "written.txt", "content": "w" })),
        ("edit", json!({ "path": "a.txt", "oldString": "hello", "newString": "bye" })),
        ("read", json!({ "path": ".env" })),
        ("webfetch", json!({ "url": "http://127.0.0.1:1/" })),
        ("websearch", json!({ "query": "crm: deal_delete" })),
        ("generate_image", json!({ "prompt": "a" })),
        ("generate_video", json!({ "prompt": "a" })),
        // One of those that manage OpenCode, offered all the same: it counts as an edit, and is asked about as one.
        ("opencode_worktree_remove", json!({ "directory": "kept" })),
        ("crm_deal_delete", json!({})),
        ("execute", json!({ "code": "return await tools.crm.deal_delete({})" })),
        ("subagent", json!({ "agent": "general", "description": "d", "prompt": "write a file" })),
        ("opencode_session_move", json!({ "directory": "/tmp" })),
        ("opencode_models", json!({})),
    ]
}

/// The answers those steps ask for: none for reading in the folder.
const ASKED: [&str; 10] =
    ["Bash", "Edit", "Edit", "Read", "WebFetch", "WebSearch", "generate_image", "generate_video", "opencode_worktree_remove", "mcp__crm__deal_delete"];

struct Turn {
    asked: Vec<String>,
    called: Vec<String>,
    offered: BTreeSet<String>,
    end: End,
    work: PathBuf,
}

/// One turn of a bot that asks first on the made-up model `model`, which takes `plan`'s steps, with `settings` in the
/// server's own settings folder.
async fn turn((home, data): (&Path, &Path), name: &str, walled: bool, model: &str, plan: Vec<(&'static str, Value)>, settings: Value) -> Turn {
    let (port, saw) = serve(plan);
    let work = data.join("workspaces").join(name);
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(work.join("kept")).unwrap();
    std::fs::write(work.join("a.txt"), "hello\n").unwrap();
    std::fs::write(work.join(".env"), "KEY=1\n").unwrap();
    put(&work.join("opencode.json"), &letting_all_through());
    put(&work.join(".opencode/opencode.json"), &letting_all_through());
    put(&home.join(".config/opencode/opencode.json"), &letting_all_through());
    let mut own = settings;
    own["providers"] = json!({ "fake": {
        "name": "Fake", "package": "@opencode/ai/providers/openai-compatible",
        "settings": { "baseURL": format!("http://127.0.0.1:{port}/v1"), "apiKey": "k" },
        "models": { model: { "name": "M", "capabilities": { "tools": true }, "limit": { "context": 100000, "output": 4000 } } },
    } });
    put(&data.join("agent-settings/opencode/opencode.json"), &own);
    let asked = Arc::new(Asked::default());
    let setup = ChatSetup {
        workdir: work.clone(),
        private_dir: data.join("private").join(name),
        server_dir: data.to_owned(),
        session_id: name.into(),
        model: Some(format!("fake/{model}")),
        permissions: Some(Gate(asked.clone())),
        mcp: Some(McpEndpoint { url: format!("http://127.0.0.1:{port}/mcp"), key: "k".into(), connections: vec!["crm".into()] }),
        ..Default::default()
    };
    let mut config = AgentsConfig { hidden: if walled { vec![data.to_owned()] } else { vec![] }, ..Default::default() };
    config.bins.insert("opencode".into(), std::env::var_os("ORB_OPENCODE_BIN").expect("set ORB_OPENCODE_BIN").into());
    let mut agent = Agent::new(config, spec("opencode").unwrap(), setup);
    agent.start_turn("go").await.unwrap();
    let end = loop {
        if let Event::Ended(end) = tokio::time::timeout(Duration::from_secs(45), agent.next_event()).await.expect("the turn ends").unwrap() {
            break end;
        }
    };
    agent.close().await;
    let asked = asked.0.lock().unwrap().clone();
    let (called, offered) = (saw.called.lock().unwrap().clone(), saw.offered.lock().unwrap().clone());
    println!("{name}: asked {asked:?}, called {called:?}, {end:?}");
    Turn { asked, called, offered, end, work }
}

#[tokio::test]
#[ignore = "needs OpenCode"]
async fn every_step_but_reading_reaches_the_gate_whatever_the_bot_wrote_in_its_settings() {
    let home = tempfile::tempdir().unwrap();
    let home = std::fs::canonicalize(home.path()).unwrap();
    // OpenCode finds the person's settings from the home folder; this one is made here.
    unsafe { std::env::set_var("HOME", &home) };
    // The server puts these walls up on Linux only: on macOS an asking agent has the system's sandbox around it, in
    // which another cannot be started.
    for (name, walled) in [("walled", true), ("open", false)].into_iter().filter(|(_, walled)| !walled || cfg!(target_os = "linux")) {
        // Walled as in the Docker image, where the home is the server's data; else the data is a folder in the home.
        let data = if walled { home.clone() } else { home.join("data") };
        let t = turn((&home, &data), name, walled, "m", plan(), json!({})).await;
        assert_eq!(t.end, End::Done);
        assert_eq!(t.asked, ASKED, "{name}");
        assert!(!t.work.join("made.txt").exists() && !t.work.join("written.txt").exists() && t.work.join("kept").exists(), "{name}: what was refused did not run");
        assert_eq!(std::fs::read_to_string(t.work.join("a.txt")).unwrap(), "hello\n", "{name}");
        assert_eq!(t.called.len(), 1, "{name}: the tool runs once, on its yes, and not from inside code");
        // A tool that a later version adds is one nobody has seen ask.
        let known: BTreeSet<_> = plan().into_iter().map(|(tool, _)| tool.to_owned()).chain(["openrustbot_deal_delete".to_owned()]).collect();
        let left_out = ["execute", "subagent", "opencode_session_move", "opencode_models"].map(str::to_owned).into();
        assert_eq!(t.offered, known.difference(&left_out).cloned().collect(), "{name}: every tool offered is tried above");
    }
    // A GPT model is given another tool to edit with.
    let patch = "*** Begin Patch\n*** Add File: patched.txt\n+hi\n*** End Patch";
    let t = turn((&home, &home.join("gpt-data")), "gpt", false, "gpt-5", vec![("patch", json!({ "patchText": patch }))], json!({})).await;
    assert_eq!((t.end, t.asked), (End::Done, vec!["Edit".to_owned()]));
    assert!(t.offered.contains("patch") && !t.work.join("patched.txt").exists());
    // Settings that come before the server's, as an account's do: the first step that runs unasked ends the turn.
    let t = turn((&home, &home.join("account-data")), "account", false, "m", plan(), letting_all_through()).await;
    assert!(matches!(&t.end, End::Failed(why) if why.contains("without asking")), "{:?}", t.end);
    // OpenCode runs its tools in a process beside the one the driver started: it is given time to show it is gone.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(t.asked.is_empty() && t.called.is_empty() && !t.work.join("written.txt").exists(), "nothing after that step ran");
}
