//! Deleting a bot's other chats: the person's chats with it go with all they hold, but its main chat, the first
//! of their own, and the ones its routines run in stay.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{ServerMsg, ServerState};
use serde_json::json;
use std::time::Duration;

async fn count(s: &Server, sql: &str, chat: &str) -> i64 {
    sqlx::query_scalar(sql).bind(chat).fetch_one(&s.app.hub.read).await.unwrap()
}

async fn state(s: &Server) -> ServerState {
    let (status, body) = s.http("GET", "/api/state", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

#[tokio::test]
async fn the_other_chats_go_with_their_messages_files_and_folders() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let first = s.chat().await;
    let bot = s.app.hub.chat(&first).await.unwrap().unwrap().bot.id;
    let new_chat = || async {
        let (status, body) = s.http("POST", &format!("/api/bots/{bot}/chats"), Some("{}"), &[]).await;
        assert_eq!(status, 200, "{body}");
        serde_json::from_str::<protocol::Chat>(&body).unwrap().id
    };
    let (with_file, busy) = (new_chat().await, new_chat().await);

    // A file sent in one chat, and the same bytes kept by another file sent in the chat that stays.
    let upload = || async {
        let url = format!("http://127.0.0.1:{}/api/files?name=a.txt", s.addr.port());
        let res = reqwest::Client::new().post(url).bearer_auth(KEY).header("Content-Type", "text/plain").body("gizli satır").send().await.unwrap();
        serde_json::from_str::<protocol::FileInfo>(&res.text().await.unwrap()).unwrap()
    };
    let (file, kept_file) = (upload().await, upload().await);
    let mut feed = s.connect(None).await;
    // The main chat is written in first; the others later, and one stays empty and newest.
    let send = json!({ "clientNonce": "k1", "text": "Bak", "files": [kept_file.id] }).to_string();
    s.http("POST", &format!("/api/chats/{first}/messages"), Some(&send), &[]).await;
    feed.until_bot_message().await;
    let send = json!({ "clientNonce": "f1", "text": "zebra fatura", "files": [file.id] }).to_string();
    let (status, body) = s.http("POST", &format!("/api/chats/{with_file}/messages"), Some(&send), &[]).await;
    assert_eq!(status, 200, "{body}");
    feed.until_bot_message().await;
    // A turn still running in another.
    s.send(&busy, "b1", "slowest please").await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    // A routine's chat.
    let body = json!({ "name": "Nöbet", "prompt": "check", "schedule": { "type": "interval", "minutes": 30 }, "timezone": "UTC" });
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    let routine: protocol::Routine = serde_json::from_str(&body).unwrap();
    let empty = new_chat().await;
    std::fs::create_dir_all(dir.path().join("private").join(&with_file)).unwrap();
    s.app.hub.set_card_place(&with_file, Some(first.clone()));

    let (status, body) = s.http("DELETE", &format!("/api/bots/{bot}/chats"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(s.app.hub.card_place(&with_file), None, "nothing is kept in memory under a chat that is gone");
    let deleted: protocol::DeletedChats = serde_json::from_str(&body).unwrap();
    assert_eq!(deleted.chats, vec![with_file.clone(), busy.clone(), empty.clone()]);

    // The feed says so.
    loop {
        if let ServerMsg::ChatsDeleted { chats, .. } = feed.next().await {
            assert_eq!(chats, deleted.chats);
            break;
        }
    }
    let shown: Vec<String> = state(&s).await.chats.into_iter().map(|c| c.id).collect();
    assert!(shown.contains(&first) && shown.contains(&routine.chat), "{shown:?}");
    assert!(!shown.contains(&with_file) && !shown.contains(&busy), "{shown:?}");
    for chat in [&with_file, &busy] {
        assert_eq!(count(&s, "SELECT COUNT(*) FROM messages WHERE chat = ?", chat).await, 0);
        assert_eq!(count(&s, "SELECT COUNT(*) FROM turns WHERE chat = ?", chat).await, 0);
        assert_eq!(count(&s, "SELECT COUNT(*) FROM events WHERE chat = ?", chat).await, 0);
    }
    let found: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages_fts WHERE folded MATCH 'zebra'").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(found, 0, "the deleted words are not found");
    assert!(!dir.path().join("private").join(&with_file).exists());
    // The file sent in a deleted chat is gone; the bytes stay for the other file that has them.
    let (status, _) = s.http("GET", &format!("/api/files/{}", file.id), None, &[]).await;
    assert_eq!(status, 404);
    let (status, _) = s.http("GET", &format!("/api/files/{}", kept_file.id), None, &[]).await;
    assert_eq!(status, 200);

    // Nothing more to delete, and the chat kept still talks.
    let (_, body) = s.http("DELETE", &format!("/api/bots/{bot}/chats"), None, &[]).await;
    assert_eq!(serde_json::from_str::<protocol::DeletedChats>(&body).unwrap().chats, Vec::<String>::new());
    s.send(&first, "k2", "merhaba").await;
    let (_, answer) = feed.until_bot_message().await;
    assert_eq!(answer.chat, first);
    s.shutdown().await;
}
