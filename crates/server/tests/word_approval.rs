//! An approval card is answered by a plain yes or no written in the chat, as by its buttons, and "Allow for 12 hours"
//! lets the step through without a card until the hours pass. The script engine raises the requests.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Card, CardState, ServerMsg};
use serde_json::json;
use std::time::Duration;

async fn asking(s: &Server) -> (String, String) {
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (status, body) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(&json!({ "approval": "ask" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    (chat, bot)
}

async fn pending(feed: &mut Feed) -> Card {
    loop {
        if let ServerMsg::Card { card, .. } = feed.next().await
            && card.state == CardState::Pending
        {
            return *card;
        }
    }
}

async fn said(feed: &mut Feed) -> String {
    text_of(&feed.until_bot_message().await.1)
}

#[tokio::test]
async fn a_plain_yes_or_no_written_in_the_chat_answers_an_approval() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, _) = asking(&s).await;
    let mut feed = s.connect(None).await;

    s.send(&chat, "n1", "run permit Bash \"git status -s\"").await;
    pending(&mut feed).await;
    s.send(&chat, "n2", "Evet.").await;
    let words = said(&mut feed).await;
    assert!(words.contains("permit: allowed"), "{words}");

    s.send(&chat, "n3", "again permit Bash \"git status -s\"").await;
    pending(&mut feed).await;
    s.send(&chat, "n4", "hayır").await;
    let words = said(&mut feed).await;
    assert!(words.contains("permit: refused: The person did not allow it."), "{words}");

    // More than a yes is words for the bot, which do not allow the step.
    s.send(&chat, "n5", "once more permit Bash \"git status -s\"").await;
    pending(&mut feed).await;
    s.send(&chat, "n6", "evet ama önce yedek al").await;
    let words = said(&mut feed).await;
    assert!(words.contains("wrote instead"), "{words}");

    // In a guest's chat the words arrive in the owner's name, so they never allow a step.
    use sqlx::Connection;
    let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
    sqlx::query("INSERT INTO guest_chats (chat, name) VALUES (?, 'Guest')").bind(&chat).execute(&mut conn).await.unwrap();
    s.send(&chat, "n7", "guest permit Bash \"git status -s\"").await;
    pending(&mut feed).await;
    s.send(&chat, "n8", "evet").await;
    let words = said(&mut feed).await;
    assert!(words.contains("wrote instead"), "{words}");
    s.shutdown().await;
}

#[tokio::test]
async fn words_do_not_allow_a_step_whose_card_needs_the_button() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, _) = asking(&s).await;
    let mut feed = s.connect(None).await;
    // A compound command can only be allowed once, on the card.
    s.send(&chat, "c1", "run permit Bash \"git status -s && rm -rf x\"").await;
    pending(&mut feed).await;
    s.send(&chat, "c2", "evet").await;
    let words = said(&mut feed).await;
    assert!(words.contains("wrote instead"), "{words}");
    s.shutdown().await;
}

#[tokio::test]
async fn allow_for_twelve_hours_lets_the_step_through_until_the_hours_pass() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, bot) = asking(&s).await;
    let mut feed = s.connect(None).await;

    s.send(&chat, "h1", "run permit Bash \"git status -s\"").await;
    let card = pending(&mut feed).await;
    let body = json!({ "values": [{ "id": "approval", "values": ["hours"] }] }).to_string();
    assert_eq!(s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&body), &[]).await.0, 200);
    assert!(said(&mut feed).await.contains("permit: allowed"));
    let kept = s.app.hub.bot(&bot).await.unwrap().unwrap().1;
    assert!(kept.allow_rules.is_empty(), "kept for some hours, not in the bot's list: {:?}", kept.allow_rules);

    // Within the hours, no card.
    s.send(&chat, "h2", "again permit Bash \"git status -s\"").await;
    assert!(said(&mut feed).await.contains("permit: allowed"));

    // Once they passed, it is asked again.
    use sqlx::Connection;
    let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
    sqlx::query("UPDATE timed_allows SET until = ?").bind(server::now_ms() - 1).execute(&mut conn).await.unwrap();
    s.send(&chat, "h3", "later permit Bash \"git status -s\"").await;
    let asked = tokio::time::timeout(Duration::from_secs(10), pending(&mut feed)).await;
    assert!(asked.is_ok(), "asked again once the hours passed");
    s.shutdown().await;
}
