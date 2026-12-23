//! A chat nobody uses keeps no runner in memory, and the next message to it is answered as if it had.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use std::time::Duration;

async fn wait_until_it_left(s: &Server, chat: &str) {
    for _ in 0..200 {
        if !s.app.runners.has_runner(chat).await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the runner of a chat at rest is still kept");
}

#[tokio::test]
async fn a_chat_at_rest_keeps_no_runner_and_answers_the_next_message() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start_with(dir.path(), |c| c.idle_close = Duration::from_millis(200)).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    for (nonce, text) in [("n1", "echo first"), ("n2", "echo second")] {
        s.send(&chat, nonce, text).await;
        loop {
            let (_, m) = feed.until_bot_message().await;
            if m.chat == chat && m.turn.is_some() {
                assert_eq!(m.status, protocol::MessageStatus::Done, "{:?}", m.error);
                break;
            }
        }
        wait_until_it_left(&s, &chat).await;
    }
    s.shutdown().await;
}
