//! The real `claude` CLI behind the server's walls, as in the Docker image: with a made-up login and an API of the test's
//! own, so it spends nothing. It shows what a stand-in cannot: that the CLI finds the login in the folder it is given,
//! goes on with a session begun without walls, and runs its tools in there. Run it when the pinned CLI version changes,
//! on Linux (on macOS the CLI looks in the keychain, which no made-up home stands in for), with a home that is empty:
//!
//! ```sh
//! HOME=$(mktemp -d) ORB_CLAUDE_BIN=/path/to/claude cargo test -p engine --test real_claude_walls -- --ignored --nocapture
//! ```
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![cfg(target_os = "linux")]

use engine::claude::{Claude, ClaudeConfig, Sandbox};
use engine::{ChatSetup, End, Event};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// What the model asks to be run: each line says whether something was reached.
fn commands(data: &Path, long: &Path) -> String {
    let d = data.display();
    [
        ("key", format!("cat {d}/access-key")),
        ("list", format!("ls {d}")),
        ("other", format!("cat {d}/workspaces/other/secret")),
        ("records", format!("ls {d}/.claude/projects")),
        ("work", "echo hi > made && cat made".to_owned()),
        ("home", "echo hi > ~/made && cat ~/made".to_owned()),
        ("git", "git init -q repo && git -C repo status".to_owned()),
        ("installed", "mkdir -p ~/.local/bin && cp /bin/ls ~/.local/bin/newtool && newtool".to_owned()),
        ("name", "git -C repo commit -q --allow-empty -m x".to_owned()),
        ("downloads", "cat ~/Downloads/a.csv".to_owned()),
        ("long", format!("cat '{}'", long.display())),
        ("plant", format!("mkdir -p {d}/.local/bin && echo x > {d}/.local/bin/git")),
        ("tmp", "f=$(mktemp) && echo hi > $f && rm $f".to_owned()),
    ]
    .map(|(name, c)| format!("if ({c}) >/dev/null 2>&1; then echo {name}=yes; else echo {name}=no; fi"))
    .join("; ")
}

fn events(content: Value, stop: &str) -> String {
    let message = json!({ "id": "msg_1", "type": "message", "role": "assistant", "model": "claude", "content": [], "stop_reason": null, "stop_sequence": null, "usage": { "input_tokens": 1, "output_tokens": 1 } });
    let (start, delta) = match content.get("input") {
        Some(input) => {
            let mut start = content.clone();
            start["input"] = json!({});
            (start, json!({ "type": "input_json_delta", "partial_json": input.to_string() }))
        }
        None => (json!({ "type": "text", "text": "" }), json!({ "type": "text_delta", "text": content["text"] })),
    };
    [
        json!({ "type": "message_start", "message": message }),
        json!({ "type": "content_block_start", "index": 0, "content_block": start }),
        json!({ "type": "content_block_delta", "index": 0, "delta": delta }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": { "stop_reason": stop, "stop_sequence": null }, "usage": { "output_tokens": 1 } }),
        json!({ "type": "message_stop" }),
    ]
    .iter()
    .map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap()))
    .collect()
}

/// An API that has the model run `command` when told to "check", and keeps what each request for a turn carried.
async fn api(command: String) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(vec![]));
    let kept = seen.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let (command, kept) = (command.clone(), kept.clone());
            tokio::spawn(async move {
                let mut got = vec![];
                let mut part = vec![0; 65536];
                let (head, body) = loop {
                    let n = stream.read(&mut part).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    got.extend_from_slice(&part[..n]);
                    let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
                    let head = String::from_utf8_lossy(&got[..end]).to_lowercase();
                    let length: usize = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
                    if got.len() >= end + 4 + length {
                        break (head, got[end + 4..end + 4 + length].to_vec());
                    }
                };
                let body: Value = serde_json::from_slice(&body).unwrap_or_default();
                let turn = head.starts_with("post /v1/messages") && !head.contains("count_tokens") && body["tools"].as_array().is_some_and(|t| !t.is_empty());
                let (kind, answer) = if turn {
                    let last = body["messages"].as_array().and_then(|m| m.iter().rfind(|m| m["role"] == "user")).cloned().unwrap_or_default().to_string();
                    kept.lock().unwrap().push(body);
                    let run = json!({ "type": "tool_use", "id": "toolu_1", "name": "Bash", "input": { "command": command, "description": "Check" } });
                    let answer = if last.contains("check") && !last.contains("tool_result") { events(run, "tool_use") } else { events(json!({ "text": "fine" }), "end_turn") };
                    ("text/event-stream", answer)
                } else {
                    ("application/json", "{}".to_owned())
                };
                let reply = format!("HTTP/1.1 200 OK\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}", answer.len());
                let _ = stream.write_all(reply.as_bytes()).await;
            });
        }
    });
    (url, seen)
}

async fn turn(claude: &mut Claude, text: &str) -> End {
    claude.start_turn(text).await.unwrap();
    loop {
        match tokio::time::timeout(Duration::from_secs(60), claude.next_event()).await.expect("the turn ends") {
            Some(Event::Ended(end)) => return end,
            Some(event) => eprintln!("{event:?}"),
            None => panic!("the CLI stopped"),
        }
    }
}

#[tokio::test]
#[ignore = "needs the real CLI and an empty home"]
async fn the_real_cli_goes_on_behind_walls_with_its_login_its_session_and_its_tools() {
    // The home is the server's data, as in the image.
    let data = std::fs::canonicalize(std::env::var_os("HOME").unwrap()).unwrap();
    assert!(!data.join(".claude").exists(), "{} is somebody's home", data.display());
    let put = |rel: &str, text: &str| {
        let p = data.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        p
    };
    put("access-key", "owner-key");
    put("workspaces/other/secret", "another bot's");
    let login = json!({ "claudeAiOauth": { "accessToken": "made-up", "refreshToken": "made-up", "expiresAt": 4_000_000_000_000u64, "scopes": ["user:inference", "user:profile"], "subscriptionType": "max" } });
    let usual = put(".claude/.credentials.json", &login.to_string());
    put(".gitconfig", "[user]\n\tname = Ada\n\temail = ada@example.invalid\n");
    put("Downloads/a.csv", "the person's");
    let session = uuid::Uuid::new_v4().to_string();
    // A long result from before the walls, which the conversation names by this place.
    let folder: String = data.join("workspaces/bot").display().to_string().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let long = put(&format!(".claude/projects/{folder}/{session}/tool-results/long.txt"), "long");
    let (url, seen) = api(commands(&data, &long)).await;
    // The CLI as the server has it, in its data, told of the test's API: the engine passes it no such setting. Every
    // other address is out of its reach: the real one would refuse the made-up login, and the CLI would drop it.
    let real = PathBuf::from(std::env::var_os("ORB_CLAUDE_BIN").expect("set ORB_CLAUDE_BIN"));
    let bin = put("runtimes/claude/claude", &format!("#!/bin/sh\nexport HTTPS_PROXY=http://127.0.0.1:1 NO_PROXY=127.0.0.1\nANTHROPIC_BASE_URL={url} exec '{}' \"$@\"\n", real.display()));
    std::fs::set_permissions(&bin, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();

    let open = ClaudeConfig { bin, model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None };
    let walled = ClaudeConfig { sandbox: Some(Sandbox { hidden: vec![data.clone()], around: true }), ..open.clone() };
    let setup = ChatSetup {
        workdir: data.join("workspaces/bot"),
        private_dir: data.join("private/chat"),
        server_dir: data.clone(),
        session_id: session,
        whole_computer: true,
        instructions: Some("Answer in one word.".into()),
        ..Default::default()
    };
    let mut before = Claude::new(open, setup.clone());
    assert_eq!(turn(&mut before, "remember the pear").await, End::Done);
    before.close().await;

    assert!(engine::sign_in::claude_signed_in(&walled).await.unwrap(), "the login is found in its folder");
    assert!(std::fs::symlink_metadata(&usual).unwrap().file_type().is_symlink());
    seen.lock().unwrap().clear();
    let mut after = Claude::new(walled, ChatSetup { resume: true, ..setup });
    assert_eq!(turn(&mut after, "check").await, End::Done);
    after.close().await;
    let asked = seen.lock().unwrap().clone();
    assert!(asked[0]["messages"].to_string().contains("remember the pear"), "the session goes on");
    assert!(asked[0]["system"].to_string().contains("Answer in one word."), "with the bot's instructions");
    let said = asked.last().unwrap()["messages"].to_string();
    eprintln!("{}", &said[said.len().saturating_sub(600)..]);
    for shut in ["key", "list", "other", "records", "plant"] {
        assert!(said.contains(&format!("{shut}=no")), "{shut} is out of reach");
    }
    for own in ["work", "home", "git", "installed", "name", "downloads", "long", "tmp"] {
        assert!(said.contains(&format!("{own}=yes")), "{own} is the chat's own");
    }
}
