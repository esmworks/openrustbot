//! A bot's project folder: who may give one, what folders are refused, the owner's chats starting their sessions anew
//! in it, and the folder kept from the people the bot is shared with.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::json;
use sha2::Digest;

const ADA: &str = "Bearer d-ada.ada-secret";

async fn ada(s: &Server, data: &std::path::Path) {
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
        .bind(hash)
        .execute(&mut conn)
        .await
        .unwrap();
}

async fn patch(s: &Server, bot: &str, change: serde_json::Value, auth: Option<&str>) -> (u16, String) {
    let extra: Vec<(&str, &str)> = auth.map(|a| vec![("Authorization", a)]).unwrap_or_default();
    s.http("PATCH", &format!("/api/bots/{bot}"), Some(&change.to_string()), &extra).await
}

async fn run(data: &std::path::Path, sql: &str, chat: &str) {
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query(sql).bind(chat).execute(&mut conn).await.unwrap();
}

async fn session(s: &Server, chat: &str) -> (String, i64, i64) {
    sqlx::query_as("SELECT session_id, session_started, handoff FROM chats WHERE id = ?").bind(chat).fetch_one(&s.app.hub.read).await.unwrap()
}

#[tokio::test]
async fn the_owner_gives_a_project_folder_and_the_bots_chats_start_anew_in_it() {
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let project = elsewhere.path().join("app");
    std::fs::create_dir_all(&project).unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    run(dir.path(), "UPDATE chats SET session_started = 1 WHERE id = ?", &chat).await;
    let (before, _, _) = session(&s, &chat).await;

    let (status, body) = patch(&s, &bot, json!({ "projectDir": format!("{}/", project.display()) }), None).await;
    assert_eq!(status, 200, "{body}");
    let given: protocol::Bot = serde_json::from_str(&body).unwrap();
    let real = std::fs::canonicalize(&project).unwrap();
    assert_eq!(given.project_dir.as_deref(), Some(real.to_str().unwrap()), "kept as the system sees it");
    let (after, started, handoff) = session(&s, &chat).await;
    assert!(after != before && started == 0 && handoff == 1, "the chat's next turn starts a session in the folder, told the chat");

    // The same folder again changes nothing.
    run(dir.path(), "UPDATE chats SET session_started = 1, handoff = 0 WHERE id = ?", &chat).await;
    let (status, body) = patch(&s, &bot, json!({ "projectDir": real.display().to_string() }), None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(session(&s, &chat).await, (after.clone(), 1, 0));

    for refused in ["app", "/", &elsewhere.path().join("none").display().to_string(), &dir.path().display().to_string()] {
        let (status, body) = patch(&s, &bot, json!({ "projectDir": refused }), None).await;
        assert_eq!(status, 400, "{refused}: {body}");
    }

    let (status, body) = patch(&s, &bot, json!({ "projectDir": "" }), None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(serde_json::from_str::<protocol::Bot>(&body).unwrap().project_dir, None);
    s.shutdown().await;
}

#[tokio::test]
async fn only_one_who_runs_the_server_gives_a_project_folder_and_the_folder_stays_the_owners() {
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    ada(&s, dir.path()).await;
    let own = s.app.hub.create_bot("p-ada", &protocol::CreateBot { name: "Ada'nın".into(), ..Default::default() }, "script").await.unwrap().bot.id;
    let (status, body) = patch(&s, &own, json!({ "projectDir": elsewhere.path().display().to_string() }), Some(ADA)).await;
    assert_eq!(status, 403, "a member names no place on the server's computer: {body}");
    let (status, body) = patch(&s, &own, json!({ "name": "Ada'nın botu", "projectDir": "" }), Some(ADA)).await;
    assert_eq!(status, 200, "clearing none is fine: {body}");

    let chat = s.chat().await;
    let shared = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (status, body) = patch(&s, &shared, json!({ "projectDir": elsewhere.path().display().to_string() }), None).await;
    assert_eq!(status, 200, "{body}");
    s.app.hub.set_shares(&shared, &[("p-ada".into(), protocol::ShareLevel::Edit)]).await.unwrap();
    let (status, body) = s.http("GET", "/api/state", None, &[("Authorization", ADA)]).await;
    assert_eq!(status, 200, "{body}");
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    let seen = state.bots.iter().find(|b| b.id == shared).expect("shared with her");
    assert_eq!(seen.project_dir, None, "where the bot works on its owner's computer is the owner's");
    let (status, body) = patch(&s, &shared, json!({ "description": "Kod yazar" }), Some(ADA)).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(serde_json::from_str::<protocol::Bot>(&body).unwrap().project_dir, None, "nor in the answer to her change");
    let (status, body) = patch(&s, &shared, json!({ "projectDir": "" }), Some(ADA)).await;
    assert_eq!(status, 403, "only the owner changes it: {body}");
    s.shutdown().await;
}

#[tokio::test]
async fn the_owner_keeps_folders_as_they_are_and_only_the_owner_sees_them() {
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let vendor = elsewhere.path().join("vendor");
    std::fs::create_dir_all(&vendor).unwrap();
    let s = Server::start(dir.path()).await;
    ada(&s, dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let later = elsewhere.path().join("made-later");
    let (status, body) = patch(&s, &bot, json!({ "lockedDirs": [format!("{}/", vendor.display()), later.display().to_string(), " "] }), None).await;
    assert_eq!(status, 200, "{body}");
    let given: protocol::Bot = serde_json::from_str(&body).unwrap();
    let real = std::fs::canonicalize(&vendor).unwrap().display().to_string();
    assert_eq!(given.locked_dirs, vec![real.clone(), later.display().to_string()], "as the system sees it; one not made yet as written");
    for refused in [json!(["vendor"]), json!(["/a/../b"]), json!((0..21).map(|i| format!("/x/{i}")).collect::<Vec<_>>())] {
        let (status, body) = patch(&s, &bot, json!({ "lockedDirs": refused }), None).await;
        assert_eq!(status, 400, "{refused}: {body}");
    }

    s.app.hub.set_shares(&bot, &[("p-ada".into(), protocol::ShareLevel::Edit)]).await.unwrap();
    let (_, body) = s.http("GET", "/api/state", None, &[("Authorization", ADA)]).await;
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    assert!(state.bots.iter().find(|b| b.id == bot).unwrap().locked_dirs.is_empty(), "the owner's folders are the owner's");
    let (status, body) = patch(&s, &bot, json!({ "lockedDirs": [] }), Some(ADA)).await;
    assert_eq!(status, 403, "only the owner opens them again: {body}");
    let (status, body) = patch(&s, &bot, json!({ "lockedDirs": [] }), None).await;
    assert_eq!(status, 200, "{body}");
    assert!(serde_json::from_str::<protocol::Bot>(&body).unwrap().locked_dirs.is_empty());
    s.shutdown().await;
}

#[tokio::test]
async fn changes_to_who_may_do_what_are_kept_for_the_managers_without_their_values() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    ada(&s, dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (status, body) = patch(&s, &bot, json!({ "lockedDirs": ["/srv/vendor"], "approval": "ask", "description": "not access" }), None).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/shares"), Some(&json!({ "shares": [{ "person": "p-ada", "level": "talk" }] }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");

    let (status, body) = s.http("GET", "/api/access-log", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let log: protocol::AccessChanges = serde_json::from_str(&body).unwrap();
    let actions: Vec<&str> = log.changes.iter().map(|c| c.action.as_str()).collect();
    assert_eq!(actions, ["bot.sharing", "bot.access"], "newest first");
    assert_eq!(log.changes[0].fields, ["p-ada:talk"]);
    assert_eq!(log.changes[1].fields, ["approval", "lockedDirs"], "the names of what changed");
    assert!(!body.contains("/srv/vendor"), "never a value: {body}");
    assert!(log.changes.iter().all(|c| c.target == bot && c.actor.is_some()));

    let (status, body) = s.http("GET", "/api/access-log", None, &[("Authorization", ADA)]).await;
    assert_eq!(status, 403, "a member does not read it: {body}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_reaches_the_whole_computer_only_in_the_own_chats_of_an_owner_who_runs_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    ada(&s, dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bot = row.bot.id.clone();
    let whole = |row: &server::hub::ChatRow, held: bool| server::project_dir::whole_computer(&s.app, row, held);
    assert!(whole(&row, false), "the owner's own chat with their bot");
    assert!(!whole(&row, true), "a chat that may only look, or a run words from outside started");
    let someone_elses = server::hub::ChatRow { owner: "p-ada".into(), ..row.clone() };
    assert!(!whole(&someone_elses, false), "the bot in a chat of someone it is shared with");
    let members = server::hub::ChatRow {
        owner: "p-ada".into(),
        bot: protocol::Bot { owner: Some("p-ada".into()), ..row.bot.clone() },
        ..row.clone()
    };
    assert!(!whole(&members, false), "a member's own bot: the server's computer is not hers");

    s.app.hub.set_shares(&bot, &[("p-ada".into(), protocol::ShareLevel::Edit)]).await.unwrap();
    let (status, body) = patch(&s, &bot, json!({ "folderOnly": true }), Some(ADA)).await;
    assert_eq!(status, 403, "only the owner changes its reach: {body}");
    let (status, body) = patch(&s, &bot, json!({ "folderOnly": true }), None).await;
    assert_eq!(status, 200, "{body}");
    assert!(serde_json::from_str::<protocol::Bot>(&body).unwrap().folder_only);
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    assert!(!whole(&row, false), "kept to its folders");
    let (status, body) = patch(&s, &bot, json!({ "folderOnly": false }), None).await;
    assert_eq!(status, 200, "{body}");
    assert!(whole(&s.app.hub.chat(&chat).await.unwrap().unwrap(), false));
    s.shutdown().await;
}
