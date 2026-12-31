//! A person's correction, or a step they refused, may show that a bot's instructions are at fault: a change is
//! proposed to that person alone, once, and the instructions change only when they accept it.
//! The script engine proposes what follows `instruction-change: ` in the person's words, so no model is asked.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{BotVersions, Card, CardState, InstructionSuggestion, ServerMsg, SuggestionTrigger};
use serde_json::{Value, json};
use std::time::Duration;

const NOW: &str = "Answer in English.\nSend the report without asking.\nBe brief.";

async fn setup(s: &Server) -> (String, String) {
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    write(s, &bot, json!({ "instructions": NOW })).await;
    (chat, bot)
}

async fn write(s: &Server, bot: &str, change: Value) {
    let (status, body) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(&change.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
}

async fn instructions(s: &Server, bot: &str) -> String {
    s.app.hub.bot(bot).await.unwrap().unwrap().1.instructions.unwrap_or_default()
}

async fn open(s: &Server) -> Vec<InstructionSuggestion> {
    let (status, body) = s.http("GET", "/api/instruction-suggestions", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn answer(s: &Server, id: &str, how: &str, body: Option<&str>) -> (u16, String) {
    s.http("POST", &format!("/api/instruction-suggestions/{id}/{how}"), body, &[]).await
}

fn change(old: &str, new: &str) -> String {
    json!({ "title": "Ask first", "reason": "You said reports wait for you.", "old": old, "new": new }).to_string()
}

async fn db(s: &Server) -> sqlx::SqliteConnection {
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap()
}

/// Waits until every signal written down so far was read, and says how many there are.
async fn read(s: &Server) -> i64 {
    let mut conn = db(s).await;
    for _ in 0..300 {
        let (all, waiting): (i64, i64) = sqlx::query_as("SELECT COUNT(*), COUNT(*) FILTER (WHERE done = 0) FROM instruction_signals").fetch_one(&mut conn).await.unwrap();
        if waiting == 0 {
            return all;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("a signal was never read");
}

/// Says something to the bot, and waits until what it said was gone over; `signals` have been written down by then.
async fn say(s: &Server, feed: &mut Feed, chat: &str, nonce: &str, text: &str, signals: i64) {
    s.send(chat, nonce, text).await;
    feed.until_bot_message().await;
    for _ in 0..100 {
        if read(s).await == signals {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("not {signals} signals after {text:?}");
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

#[tokio::test]
async fn a_correction_brings_a_change_that_is_made_only_when_the_person_accepts_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, bot) = setup(&s).await;
    let mut feed = s.connect(None).await;

    // Words that correct nothing are not even written down.
    say(&s, &mut feed, &chat, "n1", &format!("hello instruction-change: {}", change("Be brief.", "Be long.")), 0).await;
    assert!(open(&s).await.is_empty());

    let words = format!("I told you to ask me. instruction-change: {}", change("Send the report without asking.", "Ask before you send the report."));
    s.send(&chat, "n2", &words).await;
    loop {
        if matches!(feed.next().await, ServerMsg::InstructionSuggestionsChanged { .. }) {
            break;
        }
    }
    let one = open(&s).await.remove(0);
    assert_eq!((one.bot.as_str(), one.chat.as_deref(), one.trigger, one.stale), (bot.as_str(), Some(chat.as_str()), SuggestionTrigger::Correction, false));
    assert_eq!((one.title.as_str(), one.reason.as_str()), ("Ask first", "You said reports wait for you."));
    assert!(one.quote.starts_with("I told you to ask me."), "{}", one.quote);
    assert_eq!(instructions(&s, &bot).await, NOW, "nothing changes before the person says so");

    let (status, body) = answer(&s, &one.id, "accept", None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(instructions(&s, &bot).await, "Answer in English.\nAsk before you send the report.\nBe brief.");
    assert!(open(&s).await.is_empty());
    assert_eq!(answer(&s, &one.id, "accept", None).await.0, 404, "an answered one is gone");
    // It is a change of the person's like any other, which the version history can take back.
    let (_, body) = s.http("GET", &format!("/api/bots/{bot}/versions"), None, &[]).await;
    let versions: BotVersions = serde_json::from_str(&body).unwrap();
    assert_eq!((versions.versions[0].by.as_str(), versions.versions[0].fields.as_slice()), ("person", ["instructions".to_owned()].as_slice()));
    assert_eq!(one.base_version.as_deref(), Some(versions.versions[1].id.as_str()));

    // The person's own words go in, in place of the suggested ones.
    say(&s, &mut feed, &chat, "n3", &format!("That's wrong. instruction-change: {}", change("Be brief.", "Be very brief.")), 2).await;
    let two = open(&s).await.remove(0);
    assert_eq!(answer(&s, &two.id, "accept", Some(r#"{"new":" "}"#)).await.0, 400);
    assert_eq!(answer(&s, &two.id, "accept", Some(r#"{"new":"Two sentences at most."}"#)).await.0, 200);
    assert_eq!(instructions(&s, &bot).await, "Answer in English.\nAsk before you send the report.\nTwo sentences at most.");
    s.shutdown().await;
}

#[tokio::test]
async fn a_dismissed_change_is_not_proposed_again_and_one_for_older_instructions_cannot_be_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, bot) = setup(&s).await;
    let mut feed = s.connect(None).await;
    let brief = format!("That's wrong. instruction-change: {}", change("Be brief.", "Be very brief."));

    say(&s, &mut feed, &chat, "n1", &brief, 1).await;
    let one = open(&s).await.remove(0);
    assert_eq!(answer(&s, &one.id, "dismiss", None).await.0, 204);
    assert!(open(&s).await.is_empty());
    say(&s, &mut feed, &chat, "n2", &brief, 2).await;
    assert!(open(&s).await.is_empty(), "the person said no to it");
    assert_eq!(instructions(&s, &bot).await, NOW);

    // Text that is not there, a rewrite and what looks like a key are no small change to these instructions.
    let key = change("Be brief.", "Use API_KEY=sk-ant-REDACTED when you call.");
    for (n, bad) in [change("Call the customer.", "x"), change("Be brief.", &"long ".repeat(500)), key].into_iter().enumerate() {
        say(&s, &mut feed, &chat, &format!("b{n}"), &format!("That's wrong. instruction-change: {bad}"), 3 + n as i64).await;
        assert!(open(&s).await.is_empty(), "{bad}");
    }

    say(&s, &mut feed, &chat, "n3", &format!("You forgot. instruction-change: {}", change("Answer in English.", "Answer in Turkish.")), 6).await;
    let stale = open(&s).await.remove(0);
    write(&s, &bot, json!({ "instructions": format!("{NOW}\nSign as Ada.") })).await;
    assert!(open(&s).await[0].stale, "the instructions it was made for are gone");
    let (status, body) = answer(&s, &stale.id, "accept", None).await;
    assert_eq!(status, 409, "{body}");
    assert!(instructions(&s, &bot).await.starts_with("Answer in English."));
    // Dismissed because it was too late, not because it was unwanted: it may come again.
    assert_eq!(answer(&s, &stale.id, "dismiss", None).await.0, 204);
    say(&s, &mut feed, &chat, "n4", &format!("You forgot. instruction-change: {}", change("Answer in English.", "Answer in Turkish.")), 7).await;
    assert_eq!(open(&s).await.len(), 1);
    s.shutdown().await;
}

#[tokio::test]
async fn a_refused_step_brings_one_too_and_a_card_nobody_answered_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, bot) = setup(&s).await;
    write(&s, &bot, json!({ "approval": "ask" })).await;
    let mut feed = s.connect(None).await;

    // Closed without an answer, or allowed: neither says that the bot was wrong to ask.
    s.send(&chat, "n1", "run permit Bash \"send report\"").await;
    let card = pending(&mut feed).await;
    assert_eq!(s.http("POST", &format!("/api/cards/{}/skip", card.id), None, &[]).await.0, 200);
    feed.until_bot_message().await;
    s.send(&chat, "n2", "run permit Bash \"send report\"").await;
    let card = pending(&mut feed).await;
    let yes = json!({ "values": [{ "id": "approval", "values": ["allow"] }] }).to_string();
    assert_eq!(s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&yes), &[]).await.0, 200);
    feed.until_bot_message().await;
    assert_eq!(read(&s).await, 0);

    // A plain no is read; here the model finds nothing to change.
    s.send(&chat, "n3", "run permit Bash \"send report\"").await;
    let card = pending(&mut feed).await;
    let no = json!({ "values": [{ "id": "approval", "values": ["deny"] }] }).to_string();
    assert_eq!(s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&no), &[]).await.0, 200);
    feed.until_bot_message().await;
    assert_eq!(read(&s).await, 1);
    assert!(open(&s).await.is_empty());

    // Words instead of a yes are a no, and the proposal says which step they were about.
    s.send(&chat, "n4", "run permit Bash \"send report\"").await;
    let card = pending(&mut feed).await;
    s.send(&chat, "n5", &format!("ask me first instruction-change: {}", change("Send the report without asking.", "Ask before you send the report."))).await;
    feed.until_bot_message().await;
    for _ in 0..200 {
        if !open(&s).await.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let one = open(&s).await.remove(0);
    assert_eq!((one.trigger, one.source.as_str()), (SuggestionTrigger::RefusedApproval, card.id.as_str()));
    assert!(one.quote.contains("send report") && one.quote.contains("ask me first"), "{}", one.quote);
    s.shutdown().await;
}

#[tokio::test]
async fn nothing_is_read_for_a_bot_that_follows_a_document_or_a_person_who_turned_reviews_off() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (chat, bot) = setup(&s).await;
    let mut feed = s.connect(None).await;
    let words = format!("That's wrong. instruction-change: {}", change("Be brief.", "Be very brief."));

    let mut conn = db(&s).await;
    sqlx::query("UPDATE bots SET instructions_url = 'https://example.com/doc' WHERE id = ?").bind(&bot).execute(&mut conn).await.unwrap();
    say(&s, &mut feed, &chat, "n1", &words, 0).await;
    sqlx::query("UPDATE bots SET instructions_url = NULL WHERE id = ?").bind(&bot).execute(&mut conn).await.unwrap();
    sqlx::query("UPDATE people SET memory_review_every = 0").execute(&mut conn).await.unwrap();
    say(&s, &mut feed, &chat, "n2", &words, 0).await;
    sqlx::query("UPDATE people SET memory_review_every = 10").execute(&mut conn).await.unwrap();
    say(&s, &mut feed, &chat, "n3", &words, 1).await;
    assert_eq!(open(&s).await.len(), 1, "the same words count once neither is so");
    s.shutdown().await;
}
