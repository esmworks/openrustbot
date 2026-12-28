//! What the agents keep of a chat in their own folders goes when the person deletes the chat, and what they keep of the
//! person's other chats and own sessions stays.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// An agent that says it can delete sessions, and writes down what it is sent.
const AGENT: &str = r#"#!/bin/sh
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$0.log"
  id=$(printf '%s' "$line" | sed -n 's/^{"jsonrpc":"2.0","id":\([0-9]*\),.*/\1/p')
  case "$line" in
    *'"method":"initialize"'*) printf '%s\n' '{"jsonrpc":"2.0","id":'$id',"result":{"protocolVersion":1,"agentCapabilities":{"sessionCapabilities":{"delete":{}}}}}' ;;
    *) printf '%s\n' '{"jsonrpc":"2.0","id":'$id',"result":{}}' ;;
  esac
done
"#;

fn write(path: PathBuf, text: &str) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}

async fn database(data: &std::path::Path) -> sqlx::SqliteConnection {
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap()
}

fn log(bin: &Path) -> String {
    std::fs::read_to_string(bin.with_file_name("opencode.log")).unwrap_or_default()
}

#[tokio::test]
async fn a_deleted_chats_sessions_go_from_the_agents_own_folders() {
    let (dir, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let bin = write(home.path().join("opencode"), AGENT);
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let claude = home.path().join("claude");
    let (config_dir, agent) = (claude.clone(), bin.clone());
    let s = Server::start_with(dir.path(), |c| {
        c.engine = server::EngineChoice::Claude(engine::claude::ClaudeConfig { bin: "/nonexistent/claude".into(), model: None, config_dir: Some(config_dir), scrub_env: false, transcript: None, sandbox: None });
        c.agents.bins.insert("opencode".into(), agent);
    })
    .await;
    let main = s.app.hub.chat(&s.chat().await).await.unwrap().unwrap();
    let (status, body) = s.http("POST", &format!("/api/bots/{}/chats", main.bot.id), Some("{}"), &[]).await;
    assert_eq!(status, 200, "{body}");
    let gone = s.app.hub.chat(&serde_json::from_str::<protocol::Chat>(&body).unwrap().id).await.unwrap().unwrap();
    assert_ne!(main.session_id, gone.session_id);

    let records = claude.join("projects/-a-folder");
    let deleted = write(records.join(format!("{}.jsonl", gone.session_id)), "every word");
    let kept = [write(records.join(format!("{}.jsonl", main.session_id)), "another chat"), write(records.join("memory/MEMORY.md"), "notes")];
    write(dir.path().join("private").join(&gone.id).join("acp-opencode-session"), &format!("{} ses_gone \n", gone.session_id));
    write(dir.path().join("private").join(&main.id).join("acp-opencode-session"), &format!("{} ses_kept \n", main.session_id));

    let (status, body) = s.http("DELETE", &format!("/api/bots/{}/chats", main.bot.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(!deleted.exists() && kept.iter().all(|k| k.exists()));
    // The agent is started for it after the answer, in a folder that goes again.
    let left = || std::fs::read_dir(dir.path().join("private")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("forget-"));
    for _ in 0..500 {
        if log(&bin).contains("session/delete") && !left() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let log = log(&bin);
    assert!(log.contains(&json!({ "sessionId": "ses_gone" }).to_string()) && !log.contains("ses_kept"), "{log}");
    assert!(!left());
    s.shutdown().await;
}

#[tokio::test]
async fn sessions_kept_apart_from_a_chat_go_with_what_they_were_of() {
    let (dir, home) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let bin = write(home.path().join("opencode"), AGENT);
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let claude = home.path().join("claude");
    let (config_dir, agent) = (claude.clone(), bin.clone());
    let s = Server::start_with(dir.path(), |c| {
        c.engine = server::EngineChoice::Claude(engine::claude::ClaudeConfig { bin: "/nonexistent/claude".into(), model: None, config_dir: Some(config_dir), scrub_env: false, transcript: None, sandbox: None });
        c.agents.bins.insert("opencode".into(), agent);
    })
    .await;
    let send = async |method: &str, path: String, body: Value| {
        let (status, text) = s.http(method, &path, (!body.is_null()).then(|| body.to_string()).as_deref(), &[]).await;
        assert!((200..300).contains(&status), "{method} {path}: {status} {text}");
        serde_json::from_str::<Value>(&text).unwrap_or(Value::Null)
    };
    let mut bots = vec![];
    for name in ["Giden", "Kalan", "Ayrılan"] {
        bots.push(send("POST", "/api/bots".into(), json!({ "name": name })).await["bot"]["id"].as_str().unwrap().to_owned());
    }
    let room = send("POST", "/api/group-chats".into(), json!({ "title": "Ekip", "bots": bots, "people": [] })).await["id"].as_str().unwrap().to_owned();
    let seat = async |bot: &str| sqlx::query_scalar::<_, String>("SELECT session_id FROM group_chat_bots WHERE chat = ? AND bot = ?").bind(&room).bind(bot).fetch_one(&s.app.hub.read).await.unwrap();
    let record = |session: &str| write(claude.join(format!("projects/-a-folder/{session}.jsonl")), "every word");
    let seats = [record(&seat(&bots[0]).await), record(&seat(&bots[1]).await), record(&seat(&bots[2]).await)];
    write(dir.path().join("private").join(&room).join(&bots[0]).join("acp-opencode-session"), "ours ses_seat \n");
    // What a walled bot writes in its home names no session, and an account that is not one is not taken.
    write(dir.path().join("private").join(&room).join("home/acp-opencode-session"), "ours ses_forged \n");
    write(dir.path().join("private").join(&room).join("acp-opencode-session"), "ours ses_astray ../../elsewhere\n");

    // A run's session is kept with the run alone.
    let run_of = async |bot: &str| {
        let routine = json!({ "name": "Nöbet", "prompt": "check", "schedule": { "type": "interval", "minutes": 30 }, "timezone": "UTC" });
        let made = send("POST", format!("/api/bots/{bot}/routines"), routine).await["id"].as_str().unwrap().to_owned();
        let session = server::new_id();
        sqlx::query("INSERT INTO routine_runs (id, routine, started_at, ended_at, status, session) VALUES (?, ?, 1, 2, 'done', ?)")
            .bind(server::new_id())
            .bind(&made)
            .bind(&session)
            .execute(&mut database(dir.path()).await)
            .await
            .unwrap();
        (made, record(&session))
    };
    let (routine, run) = run_of(&bots[1]).await;
    let (_, bots_run) = run_of(&bots[0]).await;
    send("DELETE", format!("/api/routines/{routine}"), Value::Null).await;
    assert!(!run.exists() && bots_run.exists());

    send("PUT", format!("/api/chats/{room}/members"), json!({ "bots": [bots[0], bots[1]], "people": [] })).await;
    assert_eq!(seats.each_ref().map(|r| r.exists()), [true, true, false], "a bot taken out of the group chat");

    send("PATCH", format!("/api/bots/{}", bots[0]), json!({ "archived": true })).await;
    send("DELETE", format!("/api/bots/{}", bots[0]), Value::Null).await;
    assert_eq!((bots_run.exists(), seats.each_ref().map(|r| r.exists())), (false, [false, true, false]), "a deleted bot");

    // The group chat's own folder goes with it, and so do the notes on it.
    let work = dir.path().join("group-workspaces").join(&room);
    std::fs::create_dir_all(&work).unwrap();
    let name: String = std::fs::canonicalize(&work).unwrap().display().to_string().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let notes = write(claude.join("projects").join(name).join("memory/MEMORY.md"), "what was said");
    send("DELETE", format!("/api/chats/{room}"), Value::Null).await;
    assert!(!notes.exists() && !seats[1].exists() && !work.exists());

    for _ in 0..500 {
        if log(&bin).contains("ses_seat") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    s.shutdown().await;
    let log = log(&bin);
    assert!(log.contains("ses_seat") && !log.contains("ses_forged") && !log.contains("ses_astray"), "{log}");
}
