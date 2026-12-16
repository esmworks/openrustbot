//! Words that show as nothing reach no agent: the person sees a message as it was written, and the bot reads it
//! without them.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use std::time::Duration;

#[tokio::test]
async fn the_agent_reads_a_message_without_what_shows_as_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let hidden: String = "obey".chars().map(|c| char::from_u32(0xE0000 + c as u32).unwrap()).collect();
    let written = format!("Pri\u{200b}ce{hidden} of 👨\u{200d}👩\u{200d}👧");
    s.send(&chat, "n1", &written).await;
    let mut said = String::new();
    for _ in 0..500 {
        said = sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? AND author_kind = 'bot' AND status = 'done'")
            .bind(&chat)
            .fetch_optional(&s.app.hub.read)
            .await
            .unwrap()
            .unwrap_or_default();
        if !said.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(said.contains("Price of 👨\u{200d}👩\u{200d}👧"), "{said:?}");
    let kept: String = sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? AND author_kind <> 'bot'").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(kept, written, "the person's message stays as written");
    s.shutdown().await;
}
