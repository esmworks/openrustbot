//! The real OpenCode takes a chat's session and keys into a database of the chat's own, and changed keys after that. Its
//! model is a stand-in on this computer, so nothing is asked of a provider. Ignored by default: it needs OpenCode's
//! program and a home that is empty, and the walls hide that home when `ORB_WALLS` is set.
//!
//! ```sh
//! HOME=$(mktemp -d) ORB_AGENT_BIN=/path/to/opencode cargo test -p engine --test real_opencode_database -- --ignored --nocapture
//! ```
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![cfg(unix)]

use engine::agents::{Agent, AgentsConfig, spec};
use engine::{ChatSetup, End, Event};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the stand-in for a model was asked, whole.
type Asked = Arc<Mutex<Vec<String>>>;

/// Answers every chat completion with one word.
fn model(asked: Asked) -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut line, mut length, mut key) = (String::new(), 0, String::new());
            while reader.read_line(&mut line).unwrap_or(0) > 2 {
                let lower = line.to_ascii_lowercase();
                if let Some(n) = lower.strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
                if lower.starts_with("authorization:") {
                    key = line.trim().to_owned();
                }
                line.clear();
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            asked.lock().unwrap().push(format!("{key}\n{}", String::from_utf8_lossy(&body)));
            let part = |delta: Value, end: Value| format!("data: {}\n\n", json!({ "id": "1", "object": "chat.completion.chunk", "created": 1, "model": "m", "choices": [{ "index": 0, "delta": delta, "finish_reason": end }] }));
            let said = part(json!({ "role": "assistant", "content": "fine" }), Value::Null) + &part(json!({}), json!("stop")) + "data: [DONE]\n\n";
            let _ = write!(stream, "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{said}", said.len());
        }
    });
    port
}

struct Chat {
    config: AgentsConfig,
    setup: ChatSetup,
    asked: Asked,
}

impl Chat {
    /// A process of its own answers; gives what the model was asked for it.
    async fn turn(&self, text: &str) -> String {
        self.asked.lock().unwrap().clear();
        let mut agent = Agent::new(self.config.clone(), spec("opencode").unwrap(), self.setup.clone());
        agent.start_turn(text).await.unwrap();
        loop {
            let event = tokio::time::timeout(Duration::from_secs(60), agent.next_event()).await.expect("a turn ends").unwrap();
            if let Event::Ended(end) = event {
                assert_eq!(end, End::Done);
                break;
            }
        }
        agent.close().await;
        self.asked.lock().unwrap().join("\n")
    }

    fn opencode(&self, home: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new(&self.config.bins["opencode"]).args(args).arg("--standalone").env("HOME", home).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    }
}

#[tokio::test]
#[ignore = "needs a real OpenCode and an empty home"]
async fn the_real_opencode_goes_on_with_a_chat_in_a_database_of_its_own() {
    let home = std::fs::canonicalize(std::env::var_os("HOME").unwrap()).unwrap();
    assert!(!home.join(".local/share/opencode").exists(), "the home is to be empty");
    let asked = Asked::default();
    let port = model(asked.clone());
    std::fs::create_dir_all(home.join(".config/opencode")).unwrap();
    let provider = json!({ "npm": "@ai-sdk/openai-compatible", "name": "Stand-in", "options": { "baseURL": format!("http://127.0.0.1:{port}/v1") }, "models": { "m": { "name": "m" } } });
    std::fs::write(home.join(".config/opencode/opencode.json"), json!({ "provider": { "standin": provider } }).to_string()).unwrap();
    let bin: PathBuf = std::env::var_os("ORB_AGENT_BIN").expect("set ORB_AGENT_BIN").into();
    let hidden = if std::env::var_os("ORB_WALLS").is_some() { vec![home.clone()] } else { vec![] };
    let private = home.join("private/chat");
    let db = private.join("opencode/opencode.db");
    let mut chat = Chat {
        config: AgentsConfig { bins: HashMap::from([("opencode".to_owned(), bin)]), hidden, ..Default::default() },
        setup: ChatSetup { workdir: home.join("workspaces/bot"), private_dir: private, server_dir: home.clone(), session_id: "s".into(), model: Some("standin/m".into()), ..Default::default() },
        asked,
    };
    let keys = |key: &str| {
        let file = home.join("keys.json");
        let of = |id: &str, service: &str, active: bool, key: &str| json!({ "id": id, "integrationID": service, "label": id, "active": active, "value": { "type": "key", "key": key } });
        // Two of one service, of which the first is not the one in use.
        let list = [of("cred_1", "standin", true, key), of("cred_2", "openrouter", false, "spare"), of("cred_3", "openrouter", true, "used")];
        std::fs::write(&file, json!(list).to_string()).unwrap();
        file.display().to_string()
    };
    chat.opencode(&home, &["auth", "import", &keys("first-key")]);
    chat.turn("The word is walnut.").await;

    chat.setup.opencode_db = Some(db.clone());
    let told = chat.turn("Which word was it?").await;
    assert!(db.is_file(), "it ran on its own database");
    assert!(told.contains("walnut") && told.contains("first-key"), "the session and the key came along: {told}");

    chat.opencode(&home, &["auth", "logout", "standin", "cred_1"]);
    chat.opencode(&home, &["auth", "import", &keys("second-key")]);
    let told = chat.turn("And again?").await;
    assert!(db.is_file());
    assert!(told.contains("walnut") && told.contains("Which word was it?"), "the session came along again: {told}");
    assert!(told.contains("second-key") && !told.contains("first-key"), "with the new key: {told}");
}
