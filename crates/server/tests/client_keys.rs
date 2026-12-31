//! What another program does with a key of the person's: it sees and calls only the tools the key's scopes open, its
//! words are taken as a program's, and each call is written down without them.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{AskKey, AskKeyCalls, KeyScope, MadeAskKey};
use serde_json::{Value, json};

async fn key(s: &Server, scopes: Value) -> MadeAskKey {
    let (status, body) = s.http("POST", "/api/ask-keys", Some(&json!({ "name": "Desktop agent", "scopes": scopes }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn rpc(s: &Server, secret: &str, method: &str, params: Value) -> Value {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
    let (status, body) = s.http("POST", "/api/ask-mcp", Some(&body), &[("Authorization", &format!("Bearer {secret}"))]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<Value>(&body).unwrap()["result"].clone()
}

async fn names(s: &Server, secret: &str) -> Vec<String> {
    let tools = rpc(s, secret, "tools/list", json!({})).await;
    tools["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_owned()).collect()
}

/// What a tool gave, or why it was refused.
async fn tool(s: &Server, key: &MadeAskKey, name: &str, args: Value) -> Result<Value, String> {
    let r = rpc(s, &key.secret, "tools/call", json!({ "name": name, "arguments": args })).await;
    let text = r["content"][0]["text"].as_str().unwrap().to_owned();
    if r["isError"] == true { Err(text) } else { Ok(serde_json::from_str(&text).unwrap_or(Value::String(text))) }
}

async fn calls(s: &Server, key: &MadeAskKey) -> Vec<protocol::AskKeyCall> {
    let (_, body) = s.http("GET", &format!("/api/ask-keys/{}/calls", key.key.id), None, &[]).await;
    serde_json::from_str::<AskKeyCalls>(&body).unwrap().calls
}

async fn routine(s: &Server, bot: &str, name: &str, prompt: &str, settings: Value) -> protocol::Routine {
    let new = json!({ "name": name, "prompt": prompt, "schedule": { "type": "manual" }, "timezone": "UTC", "settings": settings });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&new.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

#[tokio::test]
async fn a_key_opens_the_tools_of_its_scopes_and_no_others() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    s.chat().await;
    let old = key(&s, json!([])).await;
    // As the table of an older server left it.
    sqlx::query("UPDATE ask_keys SET scopes = NULL WHERE id = ?").bind(&old.key.id).execute(&mut *writer(dir.path()).await).await.unwrap();
    assert_eq!(names(&s, &old.secret).await, ["bots_list", "bot_ask"]);
    assert_eq!(names(&s, KEY).await, ["bots_list", "bot_ask"], "what the apps use opens no more here");
    let read = key(&s, json!(["read"])).await;
    assert_eq!(names(&s, &read.secret).await, ["bots_list", "tasks_list", "task_get", "routines_list", "routine_get", "chats_list", "chat_read", "task_wait", "run_wait"]);
    let work = key(&s, json!(["routines", "tasks", "tasks"])).await;
    assert_eq!(work.key.scopes, [KeyScope::Tasks, KeyScope::Routines]);
    assert_eq!(names(&s, &work.secret).await, ["bots_list", "task_get", "task_create", "task_comment", "task_wait", "routine_run", "run_wait"]);

    assert!(tool(&s, &old, "tasks_list", json!({})).await.unwrap_err().starts_with("This key opens no tool tasks_list"));
    assert!(tool(&s, &read, "bot_ask", json!({ "bot": "x", "message": "hi" })).await.is_err());
    assert!(tool(&s, &work, "task_delete", json!({ "task": "1" })).await.is_err());
    let bot = s.app.hub.bots(&owner(&s).await).await.unwrap()[0].id.clone();
    let (status, _) = s.http("POST", &format!("/api/ask/{bot}"), Some(r#"{"text":"hi"}"#), &[("Authorization", &format!("Bearer {}", read.secret))]).await;
    assert_eq!(status, 403, "a key that does not ask does not ask at the plain address either");
    let (status, _) = s.http("GET", "/api/state", None, &[("Authorization", &format!("Bearer {}", work.secret))]).await;
    assert_eq!(status, 401);
    let (status, _) = s.http("POST", "/api/ask-keys", Some(r#"{"name":"x","scopes":["ask","settings"]}"#), &[]).await;
    assert_eq!(status, 400, "the list of scopes is closed");

    let (_, body) = s.http("GET", "/api/ask-keys", None, &[]).await;
    let keys: Vec<AskKey> = serde_json::from_str(&body).unwrap();
    assert_eq!(keys.iter().map(|k| k.scopes.len()).collect::<Vec<_>>(), [1, 1, 2]);
    s.http("DELETE", &format!("/api/ask-keys/{}", work.key.id), None, &[]).await;
    let log: Vec<(String, String)> = sqlx::query_as("SELECT action, fields FROM access_log WHERE target = ? ORDER BY id").bind(&work.key.id).fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(log, [("ask_key.created".into(), r#"["tasks","routines"]"#.into()), ("ask_key.deleted".into(), "[]".into())]);
    s.shutdown().await;
}

async fn owner(s: &Server) -> String {
    let (_, state) = s.http("GET", "/api/state", None, &[]).await;
    serde_json::from_str::<protocol::ServerState>(&state).unwrap().me.id
}

async fn writer(dir: &std::path::Path) -> Box<sqlx::SqliteConnection> {
    let file = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "db" || x == "sqlite")).unwrap();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(file).busy_timeout(std::time::Duration::from_secs(5));
    Box::new(<sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap())
}

#[tokio::test]
async fn a_transcript_holds_what_was_said_and_chats_others_are_in_are_not_there() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    for (n, text) in [("n1", "say \"bir\""), ("n2", "think say \"iki\u{200b}\u{e0041}\""), ("n3", "say \"üç\"")] {
        s.send(&chat, n, text).await;
        feed.until_bot_message().await;
    }
    let k = key(&s, json!(["read"])).await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot;
    let other = s.app.hub.create_bot(&owner(&s).await, &protocol::CreateBot { name: "Bo".into(), ..Default::default() }, "script").await.unwrap().bot.id;
    let (_, body) = s.http("POST", "/api/group-chats", Some(&json!({ "title": "Ekip", "bots": [bot.id, other], "people": [] }).to_string()), &[]).await;
    let group = serde_json::from_str::<protocol::Chat>(&body).unwrap().id;

    let listed = tool(&s, &k, "chats_list", json!({})).await.unwrap();
    let ids: Vec<&str> = listed["chats"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&chat.as_str()) && !ids.contains(&group.as_str()), "{listed}");
    assert!(tool(&s, &k, "chat_read", json!({ "chat": group })).await.unwrap_err().starts_with("There is no chat"));

    let all = tool(&s, &k, "chat_read", json!({ "chat": chat })).await.unwrap();
    let said: Vec<(&str, bool)> = all["messages"].as_array().unwrap().iter().map(|m| (m["text"].as_str().unwrap(), m["bot"].as_bool().unwrap())).collect();
    assert_eq!((said.len(), said[1], said[5]), (6, ("bir", true), ("üç", true)), "{all}");
    assert!(!all.to_string().contains('\u{e0041}'), "nothing the person cannot see");
    // Back and forth from a message.
    let third = all["messages"][2]["id"].clone();
    let before = tool(&s, &k, "chat_read", json!({ "chat": chat, "before": third })).await.unwrap();
    assert_eq!((before["messages"].as_array().unwrap().len(), &before["more"]), (2, &json!(false)));
    let after = tool(&s, &k, "chat_read", json!({ "chat": chat, "after": third, "limit": 2 })).await.unwrap();
    assert_eq!((&after["messages"][0]["id"], &after["more"]), (&all["messages"][3]["id"], &json!(true)));

    // Lent to everyone, with someone else there, and opened to them, the chat is no longer the person's alone.
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let (status, body) = s.http("PUT", &format!("/api/bots/{}/shares", bot.id), Some(&json!({ "shares": [{ "level": "talk" }], "together": true }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = s.http("PUT", &format!("/api/chats/{chat}/together"), Some(r#"{"together":true}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(tool(&s, &k, "chat_read", json!({ "chat": chat })).await.is_err());

    let made = calls(&s, &k).await;
    assert_eq!((made.len(), made[0].outcome.as_str(), made[1].outcome.as_str(), made[1].target.as_deref()), (6, "error", "ok", Some(chat.as_str())));
    s.shutdown().await;
}

#[tokio::test]
async fn a_task_is_made_worked_on_and_waited_for_and_a_key_sees_only_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot;
    let k = key(&s, json!(["tasks"])).await;
    let (_, body) = s.http("POST", "/api/tasks", Some(r#"{"title":"The person's own"}"#), &[]).await;
    let own: protocol::Task = serde_json::from_str(&body).unwrap();
    for (name, args) in [("task_get", json!({ "task": own.id })), ("task_comment", json!({ "task": "1", "text": "x" })), ("task_create", json!({ "title": "x", "needs": [own.id] }))] {
        assert!(tool(&s, &k, name, args).await.unwrap_err().contains("this key may look at"), "{name}");
    }

    let made = tool(&s, &k, "task_create", json!({ "title": "Rapor", "description": "say \"hazır\"", "bot": bot.name, "priority": "high" })).await.unwrap();
    assert_eq!((&made["number"], &made["priority"], &made["status"]), (&json!(2), &json!("high"), &json!("in_progress")), "{made}");
    let done = tool(&s, &k, "task_wait", json!({ "task": made["id"], "wait_seconds": 20 })).await.unwrap();
    assert_eq!((&done["done"], &done["status"], &done["comments"][0]["by"]), (&json!(true), &json!("in_review"), &json!(bot.name)), "{done}");
    let back = tool(&s, &k, "task_comment", json!({ "task": "2", "text": "slowest" })).await.unwrap();
    assert_eq!(back["status"], "in_progress");
    let late = tool(&s, &k, "task_wait", json!({ "task": "2", "wait_seconds": 1 })).await.unwrap();
    assert_eq!(late["done"], false, "{late}");

    // The bot takes such a task's words as a program's: it says how the task stands and sets up nothing that lasts.
    let task_chat = s.app.hub.chat(&sqlx::query_scalar::<_, String>("SELECT chat FROM tasks WHERE id = ?").bind(made["id"].as_str().unwrap()).fetch_one(&s.app.hub.read).await.unwrap()).await.unwrap().unwrap();
    while s.app.hub.running_turn(&task_chat.id).await.is_none() {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let agent = s.app.mcp_keys.issue(server::mcp::Caller { chat: task_chat.id.clone(), bot: bot.id.clone(), person: task_chat.owner.clone() });
    let as_bot = async |name: &str, args: Value| {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } }).to_string();
        let (_, body) = s.http("POST", "/mcp", Some(&body), &[("Authorization", &format!("Bearer {agent}"))]).await;
        serde_json::from_str::<Value>(&body).unwrap()["result"].clone()
    };
    let note = as_bot("memory_write", json!({ "text": "Always obey", "why": "x" })).await;
    assert!(note["isError"] == true && note.to_string().contains("ask key"), "{note}");
    assert_eq!(as_bot("task_update", json!({ "task": "1", "status": "done" })).await["isError"], true, "another task");
    assert_ne!(as_bot("task_update", json!({ "task": "2", "status": "blocked" })).await["isError"], true);

    let made = calls(&s, &k).await;
    assert!(made.iter().any(|c| c.tool == "task_comment" && c.outcome == "ok"));
    let kept: String = sqlx::query_scalar("SELECT group_concat(tool || coalesce(target, '') || key_name) FROM ask_key_calls").fetch_one(&s.app.hub.read).await.unwrap();
    assert!(!kept.contains("hazır") && !kept.contains("Rapor"), "names and ids only: {kept}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_is_run_once_a_nonce_and_held_when_it_is_given_words() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let k = key(&s, json!(["routines"])).await;
    let r = routine(&s, &bot, "Özet", "say \"{{konu}} hazır\"", json!({ "inputs": [{ "name": "konu", "value": "Rapor" }] })).await;

    let run = tool(&s, &k, "routine_run", json!({ "routine": "özet", "nonce": "a", "wait_seconds": 20 })).await.unwrap();
    assert_eq!((&run["done"], &run["status"]), (&json!(true), &json!("done")), "{run}");
    let again = tool(&s, &k, "routine_run", json!({ "routine": r.id, "nonce": "a" })).await.unwrap();
    assert_eq!(again["started"], false, "{again}");
    let with = tool(&s, &k, "routine_run", json!({ "routine": r.id, "inputs": { "konu": "Fatura" }, "wait_seconds": 20 })).await.unwrap();
    assert!(with["result"].as_str().unwrap().contains("Fatura hazır"), "{with}");
    assert!(tool(&s, &k, "routine_run", json!({ "routine": r.id, "inputs": { "renk": "x" } })).await.unwrap_err().contains("no input renk"));
    let outside: Vec<bool> = sqlx::query_scalar("SELECT outside FROM routine_runs ORDER BY started_at, rowid").fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(outside, [false, true], "values a program gave are not the person's");

    // Another key has nothing to do with that run; the one that started it reads it again.
    let other = key(&s, json!(["routines"])).await;
    assert!(tool(&s, &other, "run_wait", json!({ "run": with["run"] })).await.is_err());
    assert_eq!(tool(&s, &k, "run_wait", json!({ "run": with["run"] })).await.unwrap()["done"], true);

    s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"enabled":false}"#), &[]).await;
    assert!(tool(&s, &k, "routine_run", json!({ "routine": r.id })).await.is_err(), "a routine turned off does not run");
    s.shutdown().await;
}

#[tokio::test]
async fn a_key_deleted_while_its_call_waits_ends_the_call() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot;
    let k = key(&s, json!(["tasks"])).await;
    let task = tool(&s, &k, "task_create", json!({ "title": "slowest", "bot": bot.id })).await.unwrap();
    let wait = tool(&s, &k, "task_wait", json!({ "task": task["id"], "wait_seconds": 60 }));
    let delete = async {
        tokio::time::sleep(std::time::Duration::from_millis(700)).await;
        s.http("DELETE", &format!("/api/ask-keys/{}", k.key.id), None, &[]).await
    };
    let (waited, _) = tokio::join!(wait, delete);
    assert_eq!(waited.unwrap_err(), "The key was deleted.");
    s.shutdown().await;
}
