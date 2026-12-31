//! Whom a group chat's message that names no bot is offered to once its owner wants fewer bots asked: the bots whose
//! labels stand in it, those a small model chooses, or the lead. What names somebody goes where it says.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Author, Chat, GroupRoute, GroupRouting, ServerMsg};
use serde_json::{Value, json};
use std::time::Duration;

struct Group {
    chat: String,
    /// Ada (for prices), Bo (for code) and Cem (for nothing), in the chat's order.
    bots: [String; 3],
}

async fn call(s: &Server, method: &str, path: &str, body: Value) -> (u16, String) {
    s.http(method, path, Some(&body.to_string()), &[]).await
}

async fn group(s: &Server) -> Group {
    let (_, state) = s.http("GET", "/api/state", None, &[]).await;
    let owner = serde_json::from_str::<protocol::ServerState>(&state).unwrap().me.id;
    let mut bots = vec![];
    for (name, labels) in [("Ada", json!(["fiyat"])), ("Bo", json!(["code"])), ("Cem", json!([]))] {
        let id = s.app.hub.create_bot(&owner, &protocol::CreateBot { name: name.into(), ..Default::default() }, "script").await.unwrap().bot.id;
        let (status, body) = call(s, "PUT", &format!("/api/bots/{id}/delegation"), json!({ "labels": labels })).await;
        assert_eq!(status, 200, "{body}");
        bots.push(id);
    }
    let (status, body) = call(s, "POST", "/api/group-chats", json!({ "title": "Ekip", "bots": bots, "people": [] })).await;
    assert_eq!(status, 200, "{body}");
    Group { chat: serde_json::from_str::<Chat>(&body).unwrap().id, bots: bots.try_into().unwrap() }
}

async fn route(s: &Server, g: &Group, route: Value) -> (u16, String) {
    call(s, "PUT", &format!("/api/chats/{}/routing", g.chat), route).await
}

/// Who answered `text`, and the server's lines about whom it was offered to. Whatever comes in the time a turn takes
/// after the last message belongs to it.
async fn said(s: &Server, feed: &mut Feed, g: &Group, nonce: &str, text: &str) -> (Vec<String>, Vec<String>) {
    let (status, body) = call(s, "POST", &format!("/api/chats/{}/messages", g.chat), json!({ "clientNonce": nonce, "text": text })).await;
    assert_eq!(status, 200, "{body}");
    let (mut bots, mut lines) = (std::collections::BTreeSet::new(), vec![]);
    while let Ok(msg) = tokio::time::timeout(Duration::from_millis(2500), feed.next()).await {
        let ServerMsg::Message { message: m, .. } = msg else { continue };
        if m.chat != g.chat {
            continue;
        }
        match &m.author {
            Author::Bot { name, .. } => drop(bots.insert(name.clone())),
            Author::System => lines.push(text_of(&m)),
            _ => {}
        }
    }
    (bots.into_iter().collect(), lines)
}

#[tokio::test]
async fn the_bots_whose_labels_stand_in_a_message_are_asked_and_otherwise_the_lead() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let g = group(&s).await;
    let mut feed = s.connect(None).await;
    // Nobody chose anything: every bot is asked, and the chat is told nothing.
    let (bots, lines) = said(&s, &mut feed, &g, "n1", "say \"code\"").await;
    assert_eq!((bots.len(), lines.len()), (3, 0), "{bots:?}");

    let (status, body) = route(&s, &g, json!({ "routing": "rules", "lead": g.bots[0] })).await;
    assert_eq!(status, 200, "{body}");
    let kept = serde_json::from_str::<Chat>(&body).unwrap().group.unwrap().route;
    assert_eq!(kept, Some(GroupRoute { routing: GroupRouting::Rules, max_candidates: 2, lead: Some(g.bots[0].clone()) }));

    let (bots, lines) = said(&s, &mut feed, &g, "n2", "say \"the code\"").await;
    assert_eq!(bots, ["Bo"]);
    assert!(lines.len() == 1 && lines[0].contains("Bo") && !lines[0].contains("Ada"), "{lines:?}");
    let (bots, lines) = said(&s, &mut feed, &g, "n3", "say \"Fiyatları koda yaz: code\"").await;
    assert_eq!(bots, ["Ada", "Bo"], "{lines:?}");
    let (bots, _) = said(&s, &mut feed, &g, "n4", "say \"nothing of theirs\"").await;
    assert_eq!(bots, ["Ada"], "the lead");

    // One at most: the second whose label stands there is left out.
    route(&s, &g, json!({ "routing": "rules", "maxCandidates": 1 })).await;
    assert_eq!(said(&s, &mut feed, &g, "n5", "say \"fiyat, code\"").await.0, ["Ada"]);
    assert_eq!(said(&s, &mut feed, &g, "n6", "say \"hello\"").await.0, ["Cem"], "without a lead, the last bot");
    s.shutdown().await;
}

#[tokio::test]
async fn a_small_model_chooses_when_no_label_does_and_only_among_the_bots_of_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let g = group(&s).await;
    let mut feed = s.connect(None).await;
    assert_eq!(route(&s, &g, json!({ "routing": "model" })).await.0, 200);
    assert_eq!(said(&s, &mut feed, &g, "n1", "say \"pick:Ada\"").await.0, ["Ada"]);
    assert_eq!(said(&s, &mut feed, &g, "n2", "say \"code pick:Ada\"").await.0, ["Bo"], "a label needs no model");
    assert_eq!(said(&s, &mut feed, &g, "n3", "say \"nobody\"").await.0, ["Cem"], "it chose nobody of the chat");
    let paid: Vec<String> = sqlx::query_scalar("SELECT bot FROM turn_usage WHERE turn LIKE 'group-route-%'").fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(paid, [g.bots[2].clone(), g.bots[2].clone()], "it counts as the lead's use, once for each time it was asked");
    s.shutdown().await;
}

#[tokio::test]
async fn a_message_that_says_whom_it_is_for_goes_there_whatever_the_routing() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let g = group(&s).await;
    let mut feed = s.connect(None).await;
    route(&s, &g, json!({ "routing": "rules", "maxCandidates": 1 })).await;
    let (bots, lines) = said(&s, &mut feed, &g, "n1", "@Cem say \"code\"").await;
    assert_eq!((bots.as_slice(), lines.len()), (["Cem".to_owned()].as_slice(), 0));
    assert_eq!(said(&s, &mut feed, &g, "n2", "@everyone say \"code\"").await.0.len(), 3);
    // A bot that asked something is answered first; of the others only those the message is about may add to it.
    assert_eq!(said(&s, &mut feed, &g, "n3", "@Cem say \"Which one?\"").await.0, ["Cem"]);
    assert_eq!(said(&s, &mut feed, &g, "n4", "say \"the code\"").await.0, ["Cem"], "one at most");
    route(&s, &g, json!({ "routing": "rules", "maxCandidates": 2 })).await;
    assert_eq!(said(&s, &mut feed, &g, "n5", "@Cem say \"Which one?\"").await.0, ["Cem"]);
    assert_eq!(said(&s, &mut feed, &g, "n6", "say \"the code\"").await.0, ["Bo", "Cem"]);
    s.shutdown().await;
}

#[tokio::test]
async fn what_the_owner_chose_is_checked_kept_and_loses_a_lead_that_left() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let g = group(&s).await;
    for wrong in [json!({ "routing": "dice" }), json!({ "routing": "rules", "maxCandidates": 0 }), json!({ "routing": "rules", "maxCandidates": 9 }), json!({ "routing": "rules", "lead": "x" })] {
        assert_eq!(route(&s, &g, wrong.clone()).await.0, 400, "{wrong}");
    }
    let own = s.chat().await;
    assert_eq!(call(&s, "PUT", &format!("/api/chats/{own}/routing"), json!({ "routing": "rules" })).await.0, 400, "not a group chat");
    assert_eq!(route(&s, &g, json!({ "routing": "model", "lead": g.bots[1] })).await.0, 200);
    s.shutdown().await;

    let s = Server::start(dir.path()).await;
    let (status, body) = call(&s, "PUT", &format!("/api/chats/{}/members", g.chat), json!({ "bots": [g.bots[0], g.bots[2]], "people": [] })).await;
    assert_eq!(status, 200, "{body}");
    let now = serde_json::from_str::<Chat>(&body).unwrap().group.unwrap().route.unwrap();
    assert_eq!((now.routing, now.lead), (GroupRouting::Model, None));
    let (_, body) = route(&s, &g, json!({ "routing": "all" })).await;
    assert_eq!(serde_json::from_str::<Chat>(&body).unwrap().group.unwrap().route, None);
    s.shutdown().await;
}
