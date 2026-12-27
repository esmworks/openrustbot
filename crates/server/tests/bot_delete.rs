//! Deleting an archived bot for good: everything that was only its goes, for everyone it was shared with too, and
//! what is the person's or another bot's stays.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{ServerMsg, ServerState};
use serde_json::{Value, json};
use sha2::Digest;

const ADA: &str = "Bearer d-ada.ada-secret";
const ADA_KEY: &str = "d-ada.ada-secret";

async fn ask(s: &Server, who: Option<&str>, method: &str, path: &str, body: Option<Value>) -> (u16, String) {
    let extra: Vec<(&str, &str)> = who.map(|a| vec![("Authorization", a)]).unwrap_or_default();
    s.http(method, path, body.map(|b| b.to_string()).as_deref(), &extra).await
}

/// As [`ask`] by the owner, for what must go well.
async fn done(s: &Server, method: &str, path: &str, body: Option<Value>) -> Value {
    let (status, text) = ask(s, None, method, path, body).await;
    assert!((200..300).contains(&status), "{method} {path}: {status} {text}");
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

async fn state(s: &Server, who: Option<&str>) -> ServerState {
    let (status, body) = ask(s, who, "GET", "/api/state", None).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn bot(s: &Server, name: &str) -> (String, String) {
    let made = done(s, "POST", "/api/bots", Some(json!({ "name": name }))).await;
    (made["bot"]["id"].as_str().unwrap().into(), made["chat"]["id"].as_str().unwrap().into())
}

async fn database(data: &std::path::Path) -> sqlx::SqliteConnection {
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap()
}

/// A second person, with a device of their own.
async fn ada(s: &Server, data: &std::path::Path) {
    let mut conn = database(data).await;
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)").bind(hash).execute(&mut conn).await.unwrap();
}

/// The tables, by name, with a row that has `id` in any of its columns.
async fn tables_with(s: &Server, id: &str) -> Vec<String> {
    let tables: Vec<String> = sqlx::query_scalar("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '%_fts%' ORDER BY name")
        .fetch_all(&s.app.hub.read)
        .await
        .unwrap();
    let mut found = vec![];
    for table in tables {
        let columns: Vec<String> = sqlx::query_scalar(&format!("SELECT name FROM pragma_table_info('{table}')")).fetch_all(&s.app.hub.read).await.unwrap();
        let any = columns.iter().map(|c| format!("instr(CAST(\"{c}\" AS TEXT), ?1) > 0")).collect::<Vec<_>>().join(" OR ");
        let n: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM \"{table}\" WHERE {any}")).bind(id).fetch_one(&s.app.hub.read).await.unwrap();
        if n > 0 {
            found.push(table);
        }
    }
    found
}

#[tokio::test]
async fn an_archived_bot_goes_with_all_that_was_only_its() {
    let dir = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("work.txt"), "the person's").unwrap();
    let s = Server::start(dir.path()).await;
    ada(&s, dir.path()).await;
    let ((gone, chat), (stays, _)) = (bot(&s, "Giden").await, bot(&s, "Kalan").await);
    done(&s, "PATCH", &format!("/api/bots/{gone}"), Some(json!({ "instructions": "secret instructions", "projectDir": project.path() }))).await;

    // Said by both people, each in a chat of their own.
    for id in [&gone, &stays] {
        done(&s, "PUT", &format!("/api/bots/{id}/shares"), Some(json!({ "shares": [{ "person": "p-ada", "level": "talk" }] }))).await;
    }
    let mut feed = s.connect(None).await;
    s.send(&chat, "k1", "zebra").await;
    feed.until_bot_message().await;
    let (status, body) = ask(&s, Some(ADA), "POST", &format!("/api/bots/{gone}/chats"), Some(json!({}))).await;
    assert_eq!(status, 200, "{body}");
    let adas = serde_json::from_str::<protocol::Chat>(&body).unwrap().id;
    let mut ada_feed = s.connect_as(ADA_KEY, None).await;
    let (status, body) = ask(&s, Some(ADA), "POST", &format!("/api/chats/{adas}/messages"), Some(json!({ "clientNonce": "a1", "text": "giraffe" }))).await;
    assert_eq!(status, 200, "{body}");
    ada_feed.until_bot_message().await;

    // A routine, a note, a task it works on, its place in the list and its folders.
    let routine = json!({ "name": "Nöbet", "prompt": "check", "schedule": { "type": "interval", "minutes": 30 }, "timezone": "UTC" });
    done(&s, "POST", &format!("/api/bots/{gone}/routines"), Some(routine)).await;
    done(&s, "POST", &format!("/api/bots/{gone}/notes"), Some(json!({ "kind": "fact", "text": "likes okapi" }))).await;
    done(&s, "PUT", "/api/places", Some(json!({ "places": [{ "bot": gone, "pinned": true, "position": 0 }] }))).await;
    let mut tasks = vec![];
    for title in ["Rapor", "Yarım"] {
        tasks.push(done(&s, "POST", "/api/tasks", Some(json!({ "title": title, "bot": gone }))).await["id"].as_str().unwrap().to_owned());
    }
    for folder in [format!("workspaces/{gone}"), format!("browsers/{gone}"), format!("browsers/{gone}-own"), format!("workspaces/{stays}")] {
        std::fs::create_dir_all(dir.path().join(&folder)).unwrap();
        std::fs::write(dir.path().join(&folder).join("a.txt"), "a").unwrap();
    }

    // A group chat with the other bot, whose row names the one that goes, and one it is alone in.
    let group = done(&s, "POST", "/api/group-chats", Some(json!({ "title": "Ekip", "bots": [gone, stays], "people": ["p-ada"] }))).await["id"].as_str().unwrap().to_owned();
    let alone = done(&s, "POST", "/api/group-chats", Some(json!({ "title": "Yalnız", "bots": [gone], "people": [] }))).await["id"].as_str().unwrap().to_owned();
    s.send(&group, "g1", "@Giden hello").await;
    loop {
        if let ServerMsg::Message { message, .. } = feed.next().await
            && message.chat == group
            && matches!(message.author, protocol::Author::Bot { .. })
        {
            break;
        }
    }

    // Behind walls each chat has a home for the bot, and a group chat one for each of its bots.
    for home in [adas.clone(), format!("{group}/{gone}"), format!("{group}/{stays}")] {
        std::fs::create_dir_all(dir.path().join("private").join(home).join("home")).unwrap();
    }

    // Not while it is in use, and not by someone it is only shared with.
    let path = format!("/api/bots/{gone}");
    assert_eq!(ask(&s, None, "DELETE", &path, None).await.0, 409, "archived first");
    done(&s, "PATCH", &path, Some(json!({ "archived": true }))).await;
    assert_eq!(ask(&s, Some(ADA), "DELETE", &path, None).await.0, 404, "its owner alone");
    assert!(state(&s, None).await.bots.iter().any(|b| b.id == gone));
    // One task it had finished, and one its archiving cut short.
    for (task, status) in tasks.iter().zip(["in_review", "in_progress"]) {
        sqlx::query("UPDATE tasks SET status = ? WHERE id = ?").bind(status).bind(task).execute(&mut database(dir.path()).await).await.unwrap();
    }

    let (status, body) = ask(&s, None, "DELETE", &path, None).await;
    assert_eq!(status, 204, "{body}");

    // Both apps hear of it, whichever version they are.
    for feed in [&mut feed, &mut ada_feed] {
        loop {
            if let ServerMsg::BotUnshared { id, .. } = feed.next().await
                && id == gone
            {
                break;
            }
        }
    }
    for who in [None, Some(ADA)] {
        let now = state(&s, who).await;
        assert!(now.bots.iter().all(|b| b.id != gone) && now.chats.iter().all(|c| c.bot != gone && c.id != alone), "{who:?}");
        let room = now.chats.iter().find(|c| c.id == group).expect("the group chat goes on");
        assert_eq!(room.bot, stays);
        assert!(now.bots.iter().any(|b| b.id == stays));
    }
    assert!(state(&s, None).await.routines.is_empty());
    let left: Vec<String> = sqlx::query_scalar("SELECT text FROM messages ORDER BY created_at").fetch_all(&s.app.hub.read).await.unwrap();
    assert!(left.iter().any(|t| t.contains("hello")) && left.iter().all(|t| !t.contains("zebra") && !t.contains("giraffe")), "{left:?}");
    for (task, status) in tasks.iter().zip(["in_review", "todo"]) {
        let now: (Option<String>, String) = sqlx::query_as("SELECT bot, status FROM tasks WHERE id = ?").bind(task).fetch_one(&s.app.hub.read).await.unwrap();
        assert_eq!(now, (None, status.to_owned()), "the tasks stay on the board, the one cut short to be started again");
    }

    // Its name stays only where what was spent, who deleted it and what it said to others are kept.
    let named = tables_with(&s, &gone).await;
    assert!(named.iter().all(|t| ["access_log", "events", "messages", "skill_loads", "task_comments", "turn_usage"].contains(&t.as_str())), "{named:?}");
    let told: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM events WHERE payload LIKE '%secret instructions%' OR payload LIKE '%okapi%'").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(told, 0, "the change log keeps nothing of what the bot was");
    let notes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notes_fts WHERE notes_fts MATCH 'okapi'").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(notes, 0);

    let there = |p: &str| dir.path().join(p).exists();
    assert!(!there(&format!("workspaces/{gone}")) && !there(&format!("browsers/{gone}")) && !there(&format!("browsers/{gone}-own")));
    assert!(there(&format!("workspaces/{stays}/a.txt")));
    assert!(!there(&format!("private/{adas}")) && !there(&format!("private/{group}/{gone}")) && there(&format!("private/{group}/{stays}/home")));
    assert_eq!(std::fs::read_to_string(project.path().join("work.txt")).unwrap(), "the person's");

    // The group chat still answers, and the bot is gone for a second try.
    s.send(&group, "g2", "@Kalan are you there").await;
    loop {
        if let ServerMsg::Message { message, .. } = feed.next().await
            && let protocol::Author::Bot { id, .. } = &message.author
        {
            assert_eq!((&message.chat, id), (&group, &stays));
            break;
        }
    }
    assert_eq!(ask(&s, None, "DELETE", &path, None).await.0, 404);
    s.shutdown().await;
}
