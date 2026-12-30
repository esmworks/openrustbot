//! A person's turn that failed as the AI provider was overloaded, before it did anything, is tried again by itself at
//! growing spans, until the person writes again; one that took a step carries on from where it was cut instead.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use std::time::Duration;

const OVERLOADED: &str = "fail-saying:API Error: 529 overloaded_error";

async fn kept(s: &Server, chat: &str) -> Option<(i64, i64)> {
    sqlx::query_as("SELECT attempt, next_at FROM outage_retries WHERE chat = ?").bind(chat).fetch_optional(&s.app.hub.read).await.unwrap()
}

/// Moves the kept try of `chat` to a moment from now and takes the kept tries up, as a start does.
async fn due_now(s: &Server, dir: &std::path::Path, chat: &str) {
    use sqlx::Connection;
    let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.join("openrustbot.sqlite").display())).await.unwrap();
    sqlx::query("UPDATE outage_retries SET next_at = ? WHERE chat = ?").bind(server::now_ms() + 100).bind(chat).execute(&mut conn).await.unwrap();
    tokio::spawn(server::outage_retry::rearm(s.app.clone()));
}

async fn until<F: std::future::Future<Output = bool>>(what: &str, mut check: impl FnMut() -> F) {
    for _ in 0..150 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    panic!("{what}");
}

#[tokio::test]
async fn an_overloaded_turn_is_tried_again_by_itself_until_the_person_writes() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", OVERLOADED).await;
    feed.until_bot_message().await;
    until("a try again is kept", || async { kept(&s, &chat).await.is_some() }).await;
    let (attempt, at) = kept(&s, &chat).await.unwrap();
    assert_eq!(attempt, 0);
    let wait = at - server::now_ms();
    assert!((100_000..=120_000).contains(&wait), "two minutes: {wait}");
    let said: String = sqlx::query_scalar("SELECT COALESCE(error, '') FROM messages WHERE chat = ? AND author_kind = 'bot' ORDER BY created_at DESC LIMIT 1")
        .bind(&chat)
        .fetch_one(&s.app.hub.read)
        .await
        .unwrap();
    assert!(said.contains("try again by myself in 2 min"), "{said}");

    // At its time it runs again, as the person's turn with their words; failing again, the next comes later.
    due_now(&s, dir.path(), &chat).await;
    until("the second try is kept", || async { kept(&s, &chat).await.is_some_and(|(a, _)| a == 1) }).await;
    let (_, at) = kept(&s, &chat).await.unwrap();
    assert!(at - server::now_ms() > 14 * 60_000, "fifteen minutes");

    // Once the person writes again, the kept try is dropped.
    s.send(&chat, "n2", "hello").await;
    feed.until_bot_message().await;
    due_now(&s, dir.path(), &chat).await;
    until("the try is dropped", || async { kept(&s, &chat).await.is_none() }).await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_turn_cut_after_a_step_carries_on_where_it_stopped_and_is_not_run_again() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", &format!("tool {OVERLOADED}")).await;
    let (_, m) = feed.until_bot_message().await;
    assert_eq!(m.status, protocol::MessageStatus::Done, "{:?}", m.error);
    let said = text_of(&m);
    assert!(said.contains("Carry on from where you stopped"), "it is asked to carry on: {said}");
    // The note that says why it carries on came between the two, so each is a text of its own.
    let texts: Vec<&str> = m.parts.iter().filter_map(|p| if let protocol::Part::Text { text } = p { Some(text.as_str()) } else { None }).collect();
    let after = texts.iter().position(|t| t.starts_with("You wrote: The connection"));
    let before = after.and_then(|at| at.checked_sub(1)).map(|at| texts[at]);
    assert!(before.is_some_and(|t| t.ends_with("overloaded_error")), "what it wrote before the cut stays, in a paragraph of its own: {texts:?}");
    let notes: Vec<String> = sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? AND author_kind = 'system'").bind(&chat).fetch_all(&s.app.hub.read).await.unwrap();
    assert!(notes.iter().any(|n| n.contains("carries on from where it stopped")), "the chat says why: {notes:?}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(kept(&s, &chat).await.is_none());
    s.shutdown().await;
}

#[tokio::test]
async fn a_try_that_was_sent_is_not_sent_again_after_a_restart() {
    use sqlx::Connection;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", OVERLOADED).await;
    feed.until_bot_message().await;
    until("a try again is kept", || async { kept(&s, &chat).await.is_some() }).await;
    // The provider is back: the try goes through this time.
    let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
    sqlx::query("UPDATE outage_retries SET sent = 'hi'").execute(&mut conn).await.unwrap();
    due_now(&s, dir.path(), &chat).await;
    let (_, m) = feed.until_bot_message().await;
    assert!(text_of(&m).contains("hi"), "{}", text_of(&m));
    let answers = || async {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM messages WHERE chat = ? AND author_kind = 'bot'").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap()
    };
    let before = answers().await;
    // Started again twice: the try that went is not sent again.
    tokio::spawn(server::outage_retry::rearm(s.app.clone()));
    tokio::spawn(server::outage_retry::rearm(s.app.clone()));
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(answers().await, before);
    s.shutdown().await;
}

#[tokio::test]
async fn words_written_while_the_failing_turn_ran_are_not_paired_with_its_try() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    // The person writes again while the failing turn still runs; their words wait for a turn of their own, which
    // answers them, so nothing of the failed one is left to send after it.
    s.send(&chat, "n1", &format!("slow {OVERLOADED}")).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    s.send(&chat, "n2", "hello").await;
    let (_, first) = feed.until_bot_message().await;
    let (_, second) = feed.until_bot_message().await;
    assert!(text_of(&second).contains("hello"), "{} / {}", text_of(&first), text_of(&second));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(kept(&s, &chat).await.is_none());
    s.shutdown().await;
}
