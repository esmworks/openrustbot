//! While a person writes in a group chat the others in it are told so; the person themself, those outside the chat and a
//! chat no one else reads are not.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{ServerMsg, ShareLevel};
use serde_json::json;
use sha2::Digest;

/// Ada, Bo and Cem with a device each, whose key is `d-<id>.secret`.
async fn people(s: &Server, data: &std::path::Path) {
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"secret").iter().map(|b| format!("{b:02x}")).collect();
    for (id, name) in [("ada", "Ada"), ("bo", "Bo"), ("cem", "Cem")] {
        s.app.hub.add_imported_person(id, name, 0, None).await.unwrap();
        sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES (?, ?, ?, 'Mac', 0, 0)")
            .bind(format!("d-{id}"))
            .bind(id)
            .bind(&hash)
            .execute(&mut conn)
            .await
            .unwrap();
    }
}

async fn typing(s: &Server, who: Option<&str>, chat: &str, on: bool) -> u16 {
    let auth = who.map(|id| format!("Bearer d-{id}.secret"));
    let extra: Vec<(&str, &str)> = auth.iter().map(|a| ("Authorization", a.as_str())).collect();
    s.http("POST", &format!("/api/chats/{chat}/typing"), Some(&json!({ "on": on }).to_string()), &extra).await.0
}

/// Who is said to write or to have stopped, up to and including the owner's last word, `on: false`.
async fn told(feed: &mut Feed, owner: &str) -> Vec<(String, String, bool)> {
    let mut out = vec![];
    loop {
        if let ServerMsg::Typing { chat, person, on } = feed.next().await {
            let last = person.id == owner && !on;
            out.push((chat, person.name, on));
            if last {
                return out;
            }
        }
    }
}

#[tokio::test]
async fn the_others_in_a_group_chat_are_told_who_writes() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    people(&s, dir.path()).await;
    let own = s.chat().await;
    let me = s.app.hub.chat(&own).await.unwrap().unwrap().owner;
    let bot = s.app.hub.create_bot(&me, &protocol::CreateBot { name: "Fiyat".into(), ..Default::default() }, "script").await.unwrap().bot.id;
    s.app.hub.set_shares(&bot, &[("ada".into(), ShareLevel::Talk), ("bo".into(), ShareLevel::Talk)]).await.unwrap();
    let group = |title: &str, people: &[&str]| json!({ "title": title, "bots": [bot], "people": people }).to_string();
    let mut chats = vec![];
    for (title, people) in [("Ekip", vec!["ada", "bo"]), ("Son", vec!["ada", "bo"])] {
        let (status, body) = s.http("POST", "/api/group-chats", Some(&group(title, &people)), &[]).await;
        assert_eq!(status, 200, "{body}");
        chats.push(serde_json::from_str::<protocol::Chat>(&body).unwrap().id);
    }
    let [team, last] = &chats[..] else { unreachable!() };
    let owner_name = s.app.hub.person(&me).await.unwrap().unwrap().name;

    let (mut ada, mut bo) = (s.connect_as("d-ada.secret", None).await, s.connect_as("d-bo.secret", None).await);
    // What the person writes in a chat of their own is no one's to hear of.
    assert_eq!(typing(&s, None, &own, true).await, 204);
    assert_eq!(typing(&s, Some("ada"), team, true).await, 204);
    assert_eq!(typing(&s, Some("ada"), team, false).await, 204);
    // Someone outside the chat neither writes in it nor learns that it exists.
    assert_eq!(typing(&s, Some("cem"), team, true).await, 404);
    assert_eq!(typing(&s, Some("ada"), "nothing", true).await, 404);
    assert_eq!(typing(&s, None, last, false).await, 204);

    let end = (last.clone(), owner_name, false);
    assert_eq!(told(&mut bo, &me).await, [(team.clone(), "Ada".into(), true), (team.clone(), "Ada".into(), false), end.clone()]);
    assert_eq!(told(&mut ada, &me).await, [end], "not her own writing");
    s.shutdown().await;
}
