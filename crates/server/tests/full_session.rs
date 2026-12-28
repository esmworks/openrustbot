//! A session that fills again right after each summing up is left: the message that waited is answered in a new one.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{MessageStatus, ServerMsg};

#[tokio::test]
async fn a_message_that_waited_goes_to_the_new_session() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "f1", "Remember the blue folder").await;
    feed.until_bot_message().await;
    let before = s.app.hub.chat(&chat).await.unwrap().unwrap().session_id;

    s.send(&chat, "f2", "slow tool fail-saying: Autocompact is thrashing: the context refilled to the limit").await;
    // Sent once the turn runs, or both would be one turn's words.
    while !matches!(feed.next().await, ServerMsg::Delta { .. }) {}
    s.send(&chat, "f3", "recall").await;
    let (_, failed) = feed.until_bot_message().await;
    assert_eq!(failed.status, MessageStatus::Failed, "{failed:?}");
    let (_, answer) = feed.until_bot_message().await;
    let told = text_of(&answer);
    // Only a new session is told what came before it. How the answer ends says nothing here: the script reads its order to
    // fail again in what it is told.
    assert!(told.contains("Remember the blue folder"), "{told}");
    assert_ne!(s.app.hub.chat(&chat).await.unwrap().unwrap().session_id, before);
    s.shutdown().await;
}
