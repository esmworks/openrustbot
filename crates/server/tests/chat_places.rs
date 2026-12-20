//! What a person does to one of their chats from its menu: an icon, a place on top, the archive, a snooze, starting
//! over and deleting it.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::Chat;
use serde_json::json;
use std::time::Duration;

async fn patch(s: &Server, chat: &str, body: serde_json::Value) -> (u16, String) {
    s.http("PATCH", &format!("/api/chats/{chat}"), Some(&body.to_string()), &[]).await
}

async fn changed(s: &Server, chat: &str, body: serde_json::Value) -> Chat {
    let (status, body) = patch(s, chat, body).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn new_chat(s: &Server, bot: &str) -> String {
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/chats"), Some("{}"), &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<Chat>(&body).unwrap().id
}

#[tokio::test]
async fn a_chat_takes_an_icon_a_place_on_top_the_archive_and_a_snooze_and_the_persons_message_brings_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let (bot, me) = (row.bot.id, row.owner);

    let c = changed(&s, &chat, json!({ "icon": "📌", "onTop": true })).await;
    assert_eq!((c.icon.as_deref(), c.on_top), (Some("📌"), true));
    assert!(!c.title.is_empty(), "a change that names no title keeps it");
    let c = changed(&s, &chat, json!({ "icon": "" })).await;
    assert_eq!((c.icon, c.on_top), (None, true), "an empty icon takes it away and leaves the rest");
    for wrong in [json!({ "icon": "ab" }), json!({ "snoozedUntil": 1000 }), json!({})] {
        let (status, body) = patch(&s, &chat, wrong.clone()).await;
        assert_eq!(status, 400, "{wrong}: {body}");
    }

    let later = server::now_ms() + 3_600_000;
    let c = changed(&s, &chat, json!({ "snoozedUntil": later, "archived": true })).await;
    assert_eq!((c.snoozed_until, c.archived), (Some(later), true));
    // The main chat is one not in the archive while there is one.
    let other = new_chat(&s, &bot).await;
    assert_eq!(s.app.hub.main_chat(&me, &bot).await.unwrap().as_deref(), Some(other.as_str()));

    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "Merhaba").await;
    let back = loop {
        match feed.next().await {
            protocol::ServerMsg::Chat { chat: c, .. } if c.id == chat => break c,
            _ => {}
        }
    };
    assert_eq!((back.snoozed_until, back.archived), (None, false), "writing in it brings it back");
    assert_eq!(s.app.hub.main_chat(&me, &bot).await.unwrap().as_deref(), Some(chat.as_str()));
    let c = changed(&s, &chat, json!({ "snoozedUntil": later })).await;
    let c2 = changed(&s, &c.id, json!({ "snoozedUntil": 0 })).await;
    assert_eq!(c2.snoozed_until, None, "0 brings it back now");
}

#[tokio::test]
async fn starting_over_leaves_a_note_and_a_recap_reads_only_what_came_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "eski konu").await;
    feed.until_bot_message().await;
    let before = s.app.hub.chat(&chat).await.unwrap().unwrap().session_id;

    let (status, body) = s.http("POST", &format!("/api/chats/{chat}/fresh"), None, &[("Accept-Language", "tr")]).await;
    assert_eq!(status, 204, "{body}");
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    assert_ne!(row.session_id, before, "the bot's session begins again");
    assert!(!row.handoff, "and is told nothing of before");
    let note: String = sqlx::query_scalar("SELECT fresh_from FROM chats WHERE id = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    let note = s.app.hub.message(&note).await.unwrap().unwrap();
    assert!(matches!(note.author, protocol::Author::System));
    assert!(text_of(&note).starts_with("Baştan başlandı"), "in the person's language: {}", text_of(&note));
    assert!(s.app.hub.handoff_lines(&chat, 50).await.unwrap().is_empty(), "nothing before the note, and not the note");

    s.send(&chat, "n2", "yeni konu").await;
    feed.until_bot_message().await;
    let lines = s.app.hub.handoff_lines(&chat, 50).await.unwrap();
    assert_eq!(lines.first(), Some(&(server::hub::Who::Person, "yeni konu".to_owned())), "{lines:?}");
    assert!(lines.iter().all(|(_, t)| !t.contains("eski")), "{lines:?}");

    // Not while a turn runs, which would go on in the old session.
    s.send(&chat, "n3", "slowest please").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (status, _) = s.http("POST", &format!("/api/chats/{chat}/fresh"), None, &[]).await;
    assert_eq!(status, 409);
}

#[tokio::test]
async fn a_chat_is_deleted_alone_but_a_routines_chat_stays() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let (bot, me) = (row.bot.id, row.owner);
    let other = new_chat(&s, &bot).await;

    let (status, body) = s.http("DELETE", &format!("/api/chats/{chat}"), None, &[]).await;
    assert_eq!(status, 204, "{body}");
    assert!(s.app.hub.chat(&chat).await.unwrap().is_none());
    assert!(s.app.hub.chat(&other).await.unwrap().is_some(), "only that one goes");

    let body = json!({ "name": "Nöbet", "prompt": "check", "schedule": { "type": "interval", "minutes": 30 }, "timezone": "UTC" });
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    let routine: protocol::Routine = serde_json::from_str(&body).unwrap();
    let (status, _) = s.http("DELETE", &format!("/api/chats/{}", routine.chat), None, &[]).await;
    assert_eq!(status, 400, "a routine writes in its chat");
    let (status, _) = s.http("DELETE", "/api/chats/nope", None, &[]).await;
    assert_eq!(status, 404);

    // The last chat of the person's own with the bot gives way to a fresh one, so the bot can still be written to.
    let (status, body) = s.http("DELETE", &format!("/api/chats/{other}"), None, &[]).await;
    assert_eq!(status, 204, "{body}");
    let fresh = s.app.hub.main_chat(&me, &bot).await.unwrap().expect("a new chat with the bot");
    assert_ne!(fresh, other);
    let row = s.app.hub.chat(&fresh).await.unwrap().unwrap();
    assert!(!row.archived && !row.group);
}

#[tokio::test]
async fn a_run_writes_in_the_main_chat_but_never_in_a_guests_nor_one_in_the_archive() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let (bot, me) = (row.bot.id, row.owner);
    let body = json!({ "name": "Nöbet", "prompt": "check", "schedule": { "type": "interval", "minutes": 30 }, "timezone": "UTC" });
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    let routine: protocol::Routine = serde_json::from_str(&body).unwrap();
    assert_eq!(server::run_place::chat_for_run(&s.app, &me, &routine).await.unwrap(), chat);

    // A guest's chat on a chat app is made under the person's name, here before theirs, yet the bot talks there with
    // someone else: it is not the person's main chat, and a run's report does not go to the guest.
    let guest = s.app.hub.create_chat(&me, &bot, "Slack: Ada").await.unwrap();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO guest_chats (chat, name) VALUES (?, 'Ada')").bind(&guest.id).execute(&mut conn).await.unwrap();
    sqlx::query("UPDATE chats SET created_at = 0 WHERE id = ?").bind(&guest.id).execute(&mut conn).await.unwrap();
    assert_eq!(s.app.hub.main_chat(&me, &bot).await.unwrap().as_deref(), Some(chat.as_str()));
    assert_eq!(server::run_place::chat_for_run(&s.app, &me, &routine).await.unwrap(), chat);

    // With the person's only chat in the archive, where they would not see the report, the run writes in its own.
    changed(&s, &chat, json!({ "archived": true })).await;
    assert_eq!(server::run_place::chat_for_run(&s.app, &me, &routine).await.unwrap(), routine.chat);
}
