//! Bots, groups and chats: made and changed over HTTP, seen by connected clients as events, kept across restarts.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Bot, Chat, Created, Group, ServerMsg, ServerState};

async fn json<T: serde::de::DeserializeOwned>(s: &Server, method: &str, path: &str, body: serde_json::Value) -> T {
    let (status, text) = s.http(method, path, Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{method} {path}: {text}");
    serde_json::from_str(&text).unwrap()
}

async fn state(s: &Server) -> ServerState {
    let (status, text) = s.http("GET", "/api/state", None, &[]).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

#[tokio::test]
async fn bots_groups_and_chats_are_made_changed_and_streamed() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let mut feed = s.connect(None).await;
    assert!(matches!(feed.next().await, ServerMsg::Hello { .. }));
    // The first start's own bot and chat, from the backlog.
    let before = state(&s).await;
    assert_eq!(before.bots.len(), 1);
    assert_eq!(before.bots[0].avatar.as_deref(), Some("object:mascot-forest"), "the first bot wears the app's own figure");

    let work: Group = json(&s, "POST", "/api/groups", serde_json::json!({ "name": " İş " })).await;
    assert_eq!(work.name, "İş");
    assert_eq!(work.position, 0);
    let home: Group = json(&s, "POST", "/api/groups", serde_json::json!({ "name": "Ev" })).await;
    assert_eq!(home.position, 1);

    let made: Created = json(
        &s,
        "POST",
        "/api/bots",
        serde_json::json!({ "name": "Ada", "group": work.id, "avatar": "🦉", "instructions": "Kısa cevap ver.", "model": "haiku",
            "color": "#E91E7A", "description": "Yazışmaları toparlar." }),
    )
    .await;
    assert_eq!(made.bot.group.as_deref(), Some(work.id.as_str()));
    assert_eq!((made.bot.color.as_deref(), made.bot.description.as_deref()), (Some("#E91E7A"), Some("Yazışmaları toparlar.")));
    assert_eq!(made.bot.engine.as_deref(), Some("script"));
    assert_eq!(made.chat.bot, made.bot.id);

    let mut seen = vec![];
    while seen.len() < 4 {
        seen.push(feed.next().await);
    }
    assert!(matches!(&seen[0], ServerMsg::Group { group, .. } if group.id == work.id));
    assert!(matches!(&seen[2], ServerMsg::Bot { bot, .. } if bot.id == made.bot.id));
    assert!(matches!(&seen[3], ServerMsg::Chat { chat, .. } if chat.id == made.chat.id));

    // The new chat answers like the first one.
    s.send(&made.chat.id, "n1", "selam").await;
    let (_, answer) = feed.until_bot_message().await;
    assert_eq!(answer.chat, made.chat.id);

    let second: Chat = json(&s, "POST", &format!("/api/bots/{}/chats", made.bot.id), serde_json::json!({ "title": "Plan" })).await;
    assert_eq!(second.title, "Plan");
    let renamed: Chat = json(&s, "PATCH", &format!("/api/chats/{}", second.id), serde_json::json!({ "title": "Yeni plan" })).await;
    assert_eq!(renamed.title, "Yeni plan");

    let changed: Bot = json(
        &s,
        "PATCH",
        &format!("/api/bots/{}", made.bot.id),
        serde_json::json!({ "instructions": "", "model": "sonnet", "group": home.id, "color": "#2b8152", "description": "" }),
    )
    .await;
    assert_eq!(changed.instructions, None);
    assert_eq!((changed.color.as_deref(), changed.description.as_deref()), (Some("#2b8152"), None));
    let listed = state(&s).await.bots.into_iter().find(|b| b.id == made.bot.id).unwrap();
    assert_eq!(listed.color.as_deref(), Some("#2b8152"));
    assert_eq!(changed.model.as_deref(), Some("sonnet"));
    assert_eq!(changed.avatar.as_deref(), Some("🦉"));
    assert_eq!(changed.group.as_deref(), Some(home.id.as_str()));

    let (status, _) = s.http("DELETE", &format!("/api/groups/{}", home.id), None, &[]).await;
    assert_eq!(status, 204);
    let now = state(&s).await;
    assert_eq!(now.groups.iter().map(|g| g.id.clone()).collect::<Vec<_>>(), vec![work.id.clone()]);
    assert_eq!(now.bots.iter().find(|b| b.id == made.bot.id).unwrap().group, None);
    assert_eq!(now.chats.len(), 3);

    // An archived bot keeps its chats but takes no messages.
    let _: Bot = json(&s, "PATCH", &format!("/api/bots/{}", made.bot.id), serde_json::json!({ "archived": true })).await;
    let body = serde_json::json!({ "clientNonce": "n2", "text": "hâlâ orada mısın" }).to_string();
    let (status, text) = s.http("POST", &format!("/api/chats/{}/messages", made.chat.id), Some(&body), &[]).await;
    assert_eq!(status, 400, "{text}");

    // A client that reconnects from the start reads the same catalog from the backlog.
    let mut fresh = s.connect(None).await;
    let mut store = client::store::ChatStore::default();
    loop {
        let msg = tokio::time::timeout(std::time::Duration::from_secs(2), fresh.next()).await;
        let Ok(msg) = msg else { break };
        let done = matches!(&msg, ServerMsg::Bot { bot, .. } if bot.archived == Some(true));
        store.apply(msg);
        if done {
            break;
        }
    }
    assert_eq!(store.groups().len(), 1);
    assert!(store.bots().iter().any(|b| b.id == made.bot.id && b.archived == Some(true)));

    s.shutdown().await;
    let s = Server::start(dir.path()).await;
    let again = state(&s).await;
    assert_eq!(again.chats.len(), 3);
    assert!(again.bots.iter().any(|b| b.name == "Ada" && b.model.as_deref() == Some("sonnet")));
    s.shutdown().await;
}

#[tokio::test]
async fn bad_input_and_other_peoples_ids_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    for (method, path, body) in [
        ("POST", "/api/bots", serde_json::json!({ "name": "  " })),
        ("POST", "/api/bots", serde_json::json!({ "name": "x".repeat(81) })),
        ("POST", "/api/bots", serde_json::json!({ "name": "A", "model": "two words" })),
        ("POST", "/api/bots", serde_json::json!({ "name": "A", "engine": "gpt" })),
        ("POST", "/api/bots", serde_json::json!({ "name": "A", "color": "blue" })),
        ("POST", "/api/bots", serde_json::json!({ "name": "A", "color": "#12345g" })),
        ("POST", "/api/bots", serde_json::json!({ "name": "A", "description": "x".repeat(501) })),
        ("POST", "/api/groups", serde_json::json!({})),
        ("POST", "/api/bots", serde_json::json!({ "nope": 1 })),
    ] {
        let (status, text) = s.http(method, path, Some(&body.to_string()), &[]).await;
        assert_eq!(status, 400, "{path} {body}: {text}");
    }
    for (method, path, body) in [
        ("POST", "/api/bots", serde_json::json!({ "name": "A", "group": "not-a-group" })),
        ("PATCH", "/api/bots/not-a-bot", serde_json::json!({ "name": "B" })),
        ("POST", "/api/bots/not-a-bot/chats", serde_json::json!({})),
        ("PATCH", "/api/groups/not-a-group", serde_json::json!({ "name": "B" })),
        ("PATCH", "/api/chats/not-a-chat", serde_json::json!({ "title": "B" })),
    ] {
        let (status, text) = s.http(method, path, Some(&body.to_string()), &[]).await;
        assert_eq!(status, 404, "{path}: {text}");
    }
    let (status, _) = s.http("DELETE", "/api/groups/not-a-group", None, &[]).await;
    assert_eq!(status, 404);
    s.shutdown().await;
}

#[tokio::test]
async fn a_person_pins_and_orders_bots_in_their_sidebar() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let first = state(&s).await;
    assert!(first.places.is_empty(), "no bot is placed at first");
    let own = first.bots[0].id.clone();
    let made: Created = json(&s, "POST", "/api/bots", serde_json::json!({ "name": "Ada" })).await;
    let ada = made.bot.id.clone();
    let mut feed = s.connect(None).await;
    assert!(matches!(feed.next().await, ServerMsg::Hello { .. }));

    let set = serde_json::json!({ "places": [
        { "bot": ada, "pinned": true, "position": 0 },
        { "bot": own, "pinned": false, "position": 1 },
    ] });
    let kept: Vec<protocol::BotPlace> = json(&s, "PUT", "/api/places", set).await;
    assert_eq!(kept.len(), 2);
    let event = loop {
        if let ServerMsg::Places { places, .. } = feed.next().await {
            break places;
        }
    };
    assert_eq!(event, kept);

    // Placing one bot again leaves the other where it was.
    let _: Vec<protocol::BotPlace> =
        json(&s, "PUT", "/api/places", serde_json::json!({ "places": [{ "bot": ada, "pinned": false, "position": 2 }] })).await;
    let places = state(&s).await.places;
    let of = |id: &str| places.iter().find(|p| p.bot == id).cloned().unwrap();
    assert_eq!((of(&ada).pinned, of(&ada).position), (false, 2));
    assert_eq!((of(&own).pinned, of(&own).position), (false, 1));

    // A bot the person may not use cannot be placed.
    let (status, _) = s.http("PUT", "/api/places", Some(r#"{"places":[{"bot":"nope","pinned":true}]}"#), &[]).await;
    assert_eq!(status, 404);
    s.shutdown().await;
}
