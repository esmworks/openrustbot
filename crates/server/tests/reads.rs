//! A chat read on one of a person's devices is read on their others, and no one else is told.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{ServerMsg, ShareLevel};
use serde_json::json;
use sha2::Digest;

async fn read(s: &Server, who: Option<&str>, chat: &str, at: i64) -> u16 {
    let auth = who.map(|id| format!("Bearer d-{id}.secret"));
    let extra: Vec<(&str, &str)> = auth.iter().map(|a| ("Authorization", a.as_str())).collect();
    s.http("PUT", &format!("/api/chats/{chat}/read"), Some(&json!({ "at": at }).to_string()), &extra).await.0
}

/// The next word of what was read: whose, and each chat with its time.
async fn told(feed: &mut Feed) -> (String, Vec<(String, i64)>) {
    loop {
        if let ServerMsg::ChatsRead { person, reads } = feed.next().await {
            return (person, reads.into_iter().map(|r| (r.chat, r.at)).collect());
        }
    }
}

#[tokio::test]
async fn what_is_read_on_one_device_is_read_on_the_persons_others() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let own = s.chat().await;
    let me = s.app.hub.chat(&own).await.unwrap().unwrap().owner;
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"secret").iter().map(|b| format!("{b:02x}")).collect();
    for (id, name) in [("ada", "Ada"), ("bo", "Bo")] {
        s.app.hub.add_imported_person(id, name, 0, None).await.unwrap();
        sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES (?, ?, ?, 'Mac', 0, 0)")
            .bind(format!("d-{id}"))
            .bind(id)
            .bind(&hash)
            .execute(&mut conn)
            .await
            .unwrap();
    }
    let bot = s.app.hub.create_bot(&me, &protocol::CreateBot { name: "Fiyat".into(), ..Default::default() }, "script").await.unwrap().bot.id;
    s.app.hub.set_shares(&bot, &[("ada".into(), ShareLevel::Talk)]).await.unwrap();
    let (status, body) = s.http("POST", "/api/group-chats", Some(&json!({ "title": "Ekip", "bots": [bot], "people": ["ada"] }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let team = serde_json::from_str::<protocol::Chat>(&body).unwrap().id;

    let (mut other, mut ada) = (s.connect(None).await, s.connect_as("d-ada.secret", None).await);
    assert_eq!(read(&s, None, &own, 50).await, 204);
    assert_eq!(told(&mut other).await, (me.clone(), vec![(own.clone(), 50)]));
    // A device that was away knows less than was read since: nothing moves back, and no one is told.
    assert_eq!(read(&s, None, &own, 20).await, 204);
    assert_eq!(read(&s, None, &team, 60).await, 204);
    assert_eq!(told(&mut other).await, (me.clone(), vec![(team.clone(), 60)]));
    // Each member of a group chat has read it as far as they did, not as far as the others.
    assert_eq!(read(&s, Some("ada"), &team, 30).await, 204);
    assert_eq!(told(&mut ada).await, ("ada".into(), vec![(team.clone(), 30)]), "not told of the owner's reading");
    assert_eq!(read(&s, Some("bo"), &team, 30).await, 404);
    assert_eq!(read(&s, Some("ada"), &own, 30).await, 404);
    // A clock that runs ahead does not hide what is written until then.
    assert_eq!(read(&s, None, &own, i64::MAX).await, 204);
    let now = told(&mut other).await.1[0].1;
    assert!(now > 60 && now <= server::now_ms(), "{now}");

    // A device that connects later is given all of it.
    let mut late = s.connect(None).await;
    let (whose, mut reads) = told(&mut late).await;
    reads.sort_by_key(|r| r.1);
    assert_eq!((whose, reads), (me, vec![(team.clone(), 60), (own, now)]));
    // What was read of a chat goes with the chat.
    let owner = s.app.hub.chat(&team).await.unwrap().unwrap().owner;
    s.app.hub.delete_chats(&owner, &[team]).await.unwrap();
    assert_eq!(s.app.hub.reads("ada").await.unwrap(), []);
    s.shutdown().await;
}
