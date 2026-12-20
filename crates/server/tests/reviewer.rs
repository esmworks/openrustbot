//! The reviewer: while an approval card waits, a second model looks at the step and writes one line on the card
//! when it finds a reason to hesitate. It never decides, writes nothing on a card the person already answered, and
//! what it costs is counted on the turn. The script engine's reviewer finds a concern in any `rm -rf`.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Card, CardState, ServerMsg};
use serde_json::json;
use std::time::Duration;

async fn patch_bot(s: &Server, bot: &str, change: serde_json::Value) -> (u16, String) {
    s.http("PATCH", &format!("/api/bots/{bot}"), Some(&change.to_string()), &[]).await
}

/// The first chat and its bot, asking first and reviewed by Claude.
async fn reviewed(s: &Server) -> (String, String) {
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (status, body) = patch_bot(s, &bot, json!({ "approval": "ask", "reviewer": "claude" })).await;
    assert_eq!(status, 200, "{body}");
    (chat, bot)
}

/// The next change of a waiting card.
async fn pending(feed: &mut Feed) -> Card {
    loop {
        if let ServerMsg::Card { card, .. } = feed.next().await
            && card.state == CardState::Pending
        {
            return *card;
        }
    }
}

async fn answer(s: &Server, card: &Card, choice: &str) {
    let body = json!({ "values": [{ "id": "approval", "values": [choice] }] }).to_string();
    let (status, said) = s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&body), &[]).await;
    assert_eq!(status, 200, "{said}");
}

async fn reviewer_cost(s: &Server) -> f64 {
    sqlx::query_scalar::<_, Option<f64>>("SELECT SUM(cost_usd) FROM turn_usage WHERE model = 'script-reviewer'")
        .fetch_one(&s.app.hub.read)
        .await
        .unwrap()
        .unwrap_or(0.0)
}

#[tokio::test]
async fn a_concern_shows_on_the_waiting_card_and_stays_once_answered() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, bot) = reviewed(&s).await;
    assert_eq!(s.app.hub.bot(&bot).await.unwrap().unwrap().1.reviewer.as_deref(), Some("claude"));
    let mut feed = s.connect(None).await;

    s.send(&chat, "n1", "clean up permit Bash \"rm -rf build\"").await;
    let card = pending(&mut feed).await;
    assert_eq!(card.review, None, "the card shows before the look");
    assert_eq!(s.app.hub.last_person_text(&chat).await.unwrap(), "clean up permit Bash \"rm -rf build\"", "what the reviewer reads as the request");
    let looked = pending(&mut feed).await;
    assert_eq!(looked.id, card.id);
    let note = looked.review.clone().expect("a line from the reviewer");
    assert!(note.contains("deletes files"), "{note}");
    assert!(reviewer_cost(&s).await > 0.0, "the look is counted");
    let on_turn: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM turn_usage WHERE model = 'script-reviewer' AND turn = ?")
        .bind(&card.turn)
        .fetch_one(&s.app.hub.read)
        .await
        .unwrap();
    assert_eq!(on_turn, 1, "on the card's own turn");
    assert!(server::reviewer::spent_on(&card.turn) > 0.0, "and toward the turn's limit while it runs");

    // The reviewer decides nothing: the step waits for the person, and the line stays on the answered card.
    answer(&s, &card, "allow").await;
    let said = text_of(&feed.until_bot_message().await.1);
    assert!(said.contains("permit: allowed"), "{said}");
    let saved = s.app.hub.card(&card.id).await.unwrap().unwrap();
    assert_eq!((saved.state, saved.review.as_deref()), (CardState::Answered, Some(note.as_str())));
    assert_eq!(server::reviewer::spent_on(&card.turn), 0.0, "forgotten once the turn ended");
    assert_eq!(s.app.hub.set_card_review(&card.id, "late").await.unwrap(), None, "an answered card takes no line");
    s.shutdown().await;
}

#[tokio::test]
async fn a_step_with_nothing_to_look_at_keeps_its_card_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, _) = reviewed(&s).await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "run permit Bash \"git status\"").await;
    let card = pending(&mut feed).await;
    // The look is quick in the script engine; its cost shows when it is done.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while reviewer_cost(&s).await == 0.0 {
        assert!(tokio::time::Instant::now() < deadline, "the reviewer never looked");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(s.app.hub.card(&card.id).await.unwrap().unwrap().review, None);
    answer(&s, &card, "deny").await;
    let (seen, _) = feed.until_bot_message().await;
    assert!(!seen.iter().any(|m| matches!(m, ServerMsg::Card { card, .. } if card.review.is_some())));
    s.shutdown().await;
}

#[tokio::test]
async fn without_a_reviewer_nobody_looks_and_an_unknown_one_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, bot) = reviewed(&s).await;
    assert_eq!(patch_bot(&s, &bot, json!({ "reviewer": "gpt" })).await.0, 400);
    let (status, body) = patch_bot(&s, &bot, json!({ "reviewer": "" })).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(s.app.hub.bot(&bot).await.unwrap().unwrap().1.reviewer, None);

    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "clean up permit Bash \"rm -rf build\"").await;
    let card = pending(&mut feed).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(s.app.hub.card(&card.id).await.unwrap().unwrap().review, None);
    assert_eq!(reviewer_cost(&s).await, 0.0);
    answer(&s, &card, "deny").await;
    feed.until_bot_message().await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_routines_step_is_looked_at_with_no_request_though_the_person_wrote_in_its_chat() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, bot) = reviewed(&s).await;
    let made = json!({ "name": "Temizlik", "prompt": "nightly permit Bash \"rm -rf build\"", "schedule": { "type": "manual" }, "timezone": "UTC" });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&made.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: protocol::Routine = serde_json::from_str(&body).unwrap();
    let mut feed = s.connect(None).await;
    // A new card of the run, not a change of one already seen.
    let mut seen = Vec::new();
    let mut run = async || -> Card {
        let (status, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
        assert_eq!(status, 200, "{body}");
        loop {
            let card = pending(&mut feed).await;
            if !seen.contains(&card.id) {
                seen.push(card.id.clone());
                return card;
            }
        }
    };

    // The first run gives the routine its chat; the person then writes there about something else.
    let first = run().await;
    answer(&s, &first, "deny").await;
    let chat = first.chat.clone();
    for _ in 0..500 {
        if s.app.hub.running_turn(&chat).await.is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    s.send(&chat, "n1", "say \"summarized\"").await;
    for _ in 0..500 {
        let answered: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE chat = ? AND text = 'summarized'").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
        if answered > 0 && s.app.hub.running_turn(&chat).await.is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let card = run().await;
    assert_eq!(card.chat, chat);
    let mut note = None;
    for _ in 0..500 {
        note = s.app.hub.card(&card.id).await.unwrap().unwrap().review;
        if note.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let note = note.expect("a line from the reviewer");
    assert!(note.contains("nothing asked for it"), "the person's words were about something else: {note}");
    answer(&s, &card, "deny").await;
    s.shutdown().await;
}
