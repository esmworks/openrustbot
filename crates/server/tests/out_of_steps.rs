//! A person's turn that runs out of steps goes on by itself in the next turn, a few times an hour at most; any
//! other failure ends the turn as before.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::MessageStatus;

#[tokio::test]
async fn a_turn_that_ran_out_of_steps_goes_on_by_itself_five_times_an_hour() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    let out_of_steps = format!("fail-saying:{}", engine::OUT_OF_STEPS);

    for n in 0..server::out_of_steps::PER_HOUR {
        s.send(&chat, &format!("n{n}"), &out_of_steps).await;
        let (_, cut) = feed.until_bot_message().await;
        assert_eq!(cut.status, MessageStatus::Failed);
        assert_eq!(cut.error.as_deref(), Some(server::out_of_steps::GOING_ON), "{cut:?}");
        // The next turn goes on with no message of the person's.
        let (_, went_on) = feed.until_bot_message().await;
        assert_eq!(went_on.status, MessageStatus::Done, "{went_on:?}");
    }

    // Past the hour's share it asks the person, as before.
    s.send(&chat, "last", &out_of_steps).await;
    let (_, cut) = feed.until_bot_message().await;
    assert_eq!(cut.error.as_deref(), Some(engine::OUT_OF_STEPS), "{cut:?}");

    // Another failure never goes on.
    s.send(&chat, "other", "fail").await;
    let (_, failed) = feed.until_bot_message().await;
    assert_eq!(failed.error.as_deref(), Some("The script was asked to fail."));
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let latest: String = sqlx::query_scalar("SELECT id FROM messages WHERE chat = ? AND author_kind = 'bot' ORDER BY rowid DESC LIMIT 1")
        .bind(&chat)
        .fetch_one(&s.app.hub.read)
        .await
        .unwrap();
    assert_eq!(latest, failed.id, "nothing followed the failure");
    s.shutdown().await;
}
