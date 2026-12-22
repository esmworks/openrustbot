//! The bot everyone has: the server's first bot becomes it, someone whose bots are their own work gets one beside
//! them, and it stays the person's alone, at the head of their list.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Bot, Person, ServerState};
use serde_json::{Value, json};

async fn state(s: &Server, language: &str) -> ServerState {
    let (status, text) = s.http("GET", "/api/state", None, &[("Accept-Language", language)]).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

async fn change(s: &Server, bot: &str, body: Value) -> u16 {
    s.http("PATCH", &format!("/api/bots/{bot}"), Some(&body.to_string()), &[]).await.0
}

#[tokio::test]
async fn a_new_servers_first_bot_is_the_assistant_and_stays_the_persons_alone() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start_with(dir.path(), |c| c.assistants = true).await;
    let first = state(&s, "tr").await;
    assert_eq!((first.bots.len(), first.chats.len()), (1, 1), "no second bot beside it: {:?}", first.bots);
    let bot = &first.bots[0];
    assert!(bot.assistant);
    assert_eq!((bot.name.as_str(), first.chats[0].title.as_str()), ("Asistan", "Asistan"));
    assert!(first.places.iter().any(|p| p.bot == bot.id && p.pinned));

    // Its name is the person's from then on, whatever language an app reads in.
    assert_eq!(change(&s, &bot.id, json!({ "name": "Defne" })).await, 200);
    let again = state(&s, "en").await;
    assert_eq!((again.bots.len(), again.bots[0].name.as_str()), (1, "Defne"));

    assert_eq!(change(&s, &bot.id, json!({ "archived": true })).await, 409);
    let (status, text) = s.http("PUT", &format!("/api/bots/{}/shares", bot.id), Some(&json!({ "shares": [{ "level": "use" }] }).to_string()), &[]).await;
    assert_eq!(status, 409, "{text}");
    let (_, text) = s.http("POST", "/api/groups", Some(&json!({ "name": "İş" }).to_string()), &[]).await;
    let group = serde_json::from_str::<Value>(&text).unwrap()["id"].clone();
    assert_eq!(change(&s, &bot.id, json!({ "group": group })).await, 409);
    let places = s.app.hub.set_places(&first.me.id, &[protocol::BotPlace { bot: bot.id.clone(), pinned: false, position: 3 }]).await.unwrap();
    assert_eq!((places[0].pinned, places[0].position), (true, 3), "moved among the pinned, not out of them");
    let kept = s.app.hub.bot(&bot.id).await.unwrap().unwrap().1;
    assert!(kept.assistant && kept.archived != Some(true) && kept.shares.is_empty() && kept.group.is_none());
    s.shutdown().await;
}

#[tokio::test]
async fn someone_with_bots_of_their_own_gets_one_beside_them_on_the_same_ai() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let before = state(&s, "tr").await;
    let own = before.bots[0].clone();
    assert!(!own.assistant);
    assert_eq!(change(&s, &own.id, json!({ "engine": "claude", "model": "opus" })).await, 200);
    s.app.hub.set_places(&before.me.id, &[protocol::BotPlace { bot: own.id.clone(), pinned: true, position: 0 }]).await.unwrap();
    s.send(&before.chats[0].id, "n1", "selam").await;

    // Two apps of theirs at once: one assistant.
    let (a, b) = tokio::join!(server::assistant::ensure(&s.app, &before.me), server::assistant::ensure(&s.app, &before.me));
    let (a, b): (Bot, Bot) = (a.unwrap(), b.unwrap());
    assert_eq!(a.id, b.id);
    assert!(a.assistant && a.id != own.id);
    assert_eq!((a.engine.as_deref(), a.model.as_deref()), (Some("claude"), Some("opus")));
    let after = state(&s, "tr").await;
    assert_eq!(after.bots.len(), 2);
    let kept = after.bots.iter().find(|b| b.id == own.id).unwrap();
    assert_eq!((kept.name.as_str(), kept.assistant), (own.name.as_str(), false), "theirs is left as it was");
    let at = |id: &str| after.places.iter().find(|p| p.bot == id).unwrap().position;
    assert!(at(&a.id) < at(&own.id), "it heads the list: {:?}", after.places);

    // Another person has theirs, which the owner does not see.
    assert!(s.app.hub.add_imported_person("ada", "Ada", 1, None).await.unwrap());
    let hers = server::assistant::ensure(&s.app, &Person { id: "ada".into(), name: "Ada".into() }).await.unwrap();
    assert_eq!((hers.owner.as_deref(), hers.assistant), (Some("ada"), true));
    assert_eq!(state(&s, "tr").await.bots.len(), 2);
    s.shutdown().await;
}
