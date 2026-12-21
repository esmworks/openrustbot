//! The time goes with each turn a person starts, so a bot in a chat that goes on for days knows what "tomorrow" is.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;

#[tokio::test]
async fn a_persons_turn_is_told_the_time_once_and_a_command_goes_as_it_was_written() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "recall").await;
    let told = text_of(&feed.until_bot_message().await.1);
    assert!(told.starts_with("[Now: 20") && told.matches("[Now: ").count() == 1 && told.ends_with("recall"), "{told}");
    assert!(!told.contains("You last wrote here"), "nothing was written before: {told}");
    s.send(&chat, "n2", "/status recall").await;
    let told = text_of(&feed.until_bot_message().await.1);
    assert!(!told.contains("[Now: "), "{told}");
}
