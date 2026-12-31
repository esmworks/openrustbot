//! What a bot does and may do is kept at each change and can be brought back: by whom it was changed, what differs,
//! and what someone who only edits the bot may not bring back. The words of a document come back with its address.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Bot, BotVersion, BotVersionWhole, BotVersions};
use serde_json::{Value, json};
use sha2::Digest;

async fn conn(dir: &std::path::Path) -> sqlx::SqliteConnection {
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(dir.join("openrustbot.sqlite"));
    <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap()
}

/// Ada, another person here, with a device session of her own; her Authorization header.
async fn ada(s: &Server, dir: &std::path::Path) -> &'static str {
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    let mut conn = conn(dir).await;
    sqlx::query("UPDATE people SET role = 'admin', account = 'acct-ada' WHERE id = 'p-ada'").execute(&mut conn).await.unwrap();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
        .bind(hash)
        .execute(&mut conn)
        .await
        .unwrap();
    "Bearer d-ada.ada-secret"
}

async fn call(s: &Server, method: &str, path: &str, body: Value) -> String {
    let (status, said) = s.http(method, path, Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{method} {path}: {said}");
    said
}

async fn new_bot(s: &Server, instructions: &str) -> String {
    let made: protocol::Created = serde_json::from_str(&call(s, "POST", "/api/bots", json!({ "name": "Scout", "instructions": instructions })).await).unwrap();
    made.bot.id
}

async fn patch(s: &Server, bot: &str, change: Value) -> Bot {
    serde_json::from_str(&call(s, "PATCH", &format!("/api/bots/{bot}"), change).await).unwrap()
}

async fn versions(s: &Server, bot: &str) -> Vec<BotVersion> {
    let (status, body) = s.http("GET", &format!("/api/bots/{bot}/versions"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<BotVersions>(&body).unwrap().versions
}

async fn whole(s: &Server, bot: &str, id: &str, extra: &[(&str, &str)]) -> BotVersionWhole {
    let (status, body) = s.http("GET", &format!("/api/bots/{bot}/versions/{id}"), None, extra).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn restore(s: &Server, bot: &str, id: &str, seen: &str, extra: &[(&str, &str)]) -> (u16, String) {
    s.http("POST", &format!("/api/bots/{bot}/versions/{id}/restore"), Some(&json!({ "current": seen }).to_string()), extra).await
}

#[tokio::test]
async fn instructions_and_gates_replaced_by_mistake_are_brought_back() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let ada = ada(&s, dir.path()).await;
    let bot = new_bot(&s, "Write short.").await;
    patch(&s, &bot, json!({ "approval": "ask", "blockRules": ["Bash(rm *)"], "askRules": ["Bash(git push)"] })).await;
    call(&s, "PUT", &format!("/api/bots/{bot}/second-rules"), json!({ "rules": ["Bash(git push)"] })).await;
    call(&s, "PUT", &format!("/api/bots/{bot}/delegation"), json!({ "labels": ["research"], "limited": true })).await;
    let good = versions(&s, &bot).await;
    let changed: Vec<Vec<&str>> = good.iter().map(|v| v.fields.iter().map(String::as_str).collect()).collect();
    assert_eq!(changed, vec![vec!["delegation"], vec!["secondYes"], vec!["approval", "askRules", "blockRules"], vec![]], "the newest first");
    assert!(good.iter().all(|v| v.by == "person" && v.who.is_some()), "{good:?}");

    // A change that touches nothing kept makes no version, nor does one that sends what is there already.
    patch(&s, &bot, json!({ "name": "Scout 2", "instructions": "Write short." })).await;
    assert_eq!(versions(&s, &bot).await.len(), 4);

    patch(&s, &bot, json!({ "instructions": "Write long.", "approval": "full", "blockRules": [], "askRules": [] })).await;
    call(&s, "PUT", &format!("/api/bots/{bot}/second-rules"), json!({ "rules": [] })).await;
    call(&s, "PUT", &format!("/api/bots/{bot}/delegation"), json!({})).await;
    let now = versions(&s, &bot).await;
    assert_eq!((now.len(), now[0].preview.as_str()), (7, "Write long."));
    let before = whole(&s, &bot, &now[2].id, &[]).await;
    assert_eq!((before.content.instructions.as_deref(), before.before.unwrap().instructions.as_deref()), (Some("Write long."), Some("Write short.")), "what it changed can be read");

    // Decided on an older look at the bot, it is refused and changes nothing.
    assert_eq!(restore(&s, &bot, &good[0].id, &now[1].id, &[]).await.0, 409);
    assert_eq!(versions(&s, &bot).await, now);
    let (status, body) = restore(&s, &bot, &good[0].id, &now[0].id, &[]).await;
    assert_eq!(status, 200, "{body}");
    let back: Bot = serde_json::from_str(&body).unwrap();
    assert_eq!((back.instructions.as_deref(), back.approval.as_deref(), back.name.as_str()), (Some("Write short."), Some("ask"), "Scout 2"), "its name is not part of it");
    assert_eq!((back.block_rules, back.ask_rules), (vec!["Bash(rm *)".to_owned()], vec!["Bash(git push)".to_owned()]));
    let after = versions(&s, &bot).await;
    assert_eq!((after.len(), after[0].by.as_str(), after[0].source.clone()), (8, "restored", Some(good[0].at.to_string())), "one version, though written in steps");
    assert_eq!(whole(&s, &bot, &after[0].id, &[]).await.content, whole(&s, &bot, &good[0].id, &[]).await.content);
    let (_, log) = s.http("GET", "/api/access-log", None, &[]).await;
    assert!(log.contains("bot.restored") && !log.contains("Write short."), "what was done is logged, not the words: {log}");

    // Another person's bot is not there for her at all.
    assert_eq!(s.http("GET", &format!("/api/bots/{bot}/versions"), None, &[("Authorization", ada)]).await.0, 404);
    s.shutdown().await;
}

#[tokio::test]
async fn an_editor_brings_back_words_but_not_the_owners_gates() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let ada = ada(&s, dir.path()).await;
    let ada = [("Authorization", ada)];
    let bot = new_bot(&s, "First.").await;
    call(&s, "PUT", &format!("/api/bots/{bot}/second-rules"), json!({ "rules": ["Bash(git push)"] })).await;
    patch(&s, &bot, json!({ "instructions": "Second." })).await;
    let (status, said) = s.http("PUT", &format!("/api/bots/{bot}/shares"), Some(&json!({ "shares": [{ "person": "p-ada", "level": "edit" }] }).to_string()), &[]).await;
    assert!(status < 300, "{status} {said}");
    let list = versions(&s, &bot).await;

    assert_eq!(whole(&s, &bot, &list[0].id, &[]).await.content.second_yes, ["Bash(git push)"]);
    let hers = whole(&s, &bot, &list[0].id, &ada).await;
    assert!(hers.content.second_yes.is_empty() && hers.before.unwrap().second_yes.is_empty(), "the owner's to read");
    assert_eq!(restore(&s, &bot, &list[2].id, &list[0].id, &ada).await.0, 403, "it had no second yes");
    let (status, body) = restore(&s, &bot, &list[1].id, &list[0].id, &ada).await;
    assert_eq!(status, 200, "{body}");
    let after = versions(&s, &bot).await;
    assert_eq!((after[0].preview.as_str(), after[0].who.as_deref()), ("First.", Some("Ada")));
    assert_eq!(whole(&s, &bot, &after[0].id, &[]).await.content.second_yes, ["Bash(git push)"], "still asked for");
    s.shutdown().await;
}

#[tokio::test]
async fn a_documents_words_come_back_with_its_address() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bot = new_bot(&s, "By hand.").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://127.0.0.1:{}/BOT.md", listener.local_addr().unwrap().port());
    tokio::spawn(async move { axum::serve(listener, axum::Router::new().route("/BOT.md", axum::routing::get(|| async { "From the document." }))).await.unwrap() });
    patch(&s, &bot, json!({ "instructionsUrl": url })).await;
    call(&s, "POST", &format!("/api/bots/{bot}/instructions/accept"), json!({ "expected": "From the document." })).await;
    let linked = versions(&s, &bot).await;
    assert_eq!((linked[0].by.as_str(), linked[0].source.as_deref()), ("document", Some(url.as_str())));

    let first = linked.last().unwrap();
    let (status, body) = restore(&s, &bot, &first.id, &linked[0].id, &[]).await;
    assert_eq!(status, 200, "{body}");
    let by_hand: Bot = serde_json::from_str(&body).unwrap();
    assert_eq!((by_hand.instructions.as_deref(), by_hand.instructions_doc), (Some("By hand."), None), "no longer the document's");

    let now = versions(&s, &bot).await;
    let (status, body) = restore(&s, &bot, &linked[0].id, &now[0].id, &[]).await;
    assert_eq!(status, 200, "{body}");
    let back: Bot = serde_json::from_str(&body).unwrap();
    assert_eq!(back.instructions.as_deref(), Some("From the document."));
    let doc = back.instructions_doc.unwrap();
    assert_eq!((doc.url, doc.pending), (url, None));
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_from_before_versions_has_one_to_go_back_to_and_old_ones_go() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bot = new_bot(&s, "0").await;
    s.shutdown().await;
    sqlx::query("DELETE FROM bot_versions").execute(&mut conn(dir.path()).await).await.unwrap();
    let s = Server::start(dir.path()).await;
    let list = versions(&s, &bot).await;
    assert_eq!((list.len(), list[0].by.as_str(), list[0].preview.as_str()), (1, "server", "0"));

    for n in 1..=55 {
        patch(&s, &bot, json!({ "instructions": n.to_string() })).await;
    }
    let list = versions(&s, &bot).await;
    assert_eq!((list.len(), list[0].preview.as_str(), list[49].preview.as_str()), (50, "55", "6"));
    // Long replaced they go, but what the bot did until today's change stays, however old it is.
    sqlx::query("UPDATE bot_versions SET at = 1").execute(&mut conn(dir.path()).await).await.unwrap();
    patch(&s, &bot, json!({ "instructions": "today" })).await;
    let left: Vec<String> = versions(&s, &bot).await.into_iter().map(|v| v.preview).collect();
    assert_eq!(left, ["today", "55"]);
    s.shutdown().await;
}
