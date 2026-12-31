//! A goal the person sets keeps its bot going, turn after turn, until the command that shows it is reached ends well,
//! and never past its turns, its money or the person's stop.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Author, ChatGoal, MessageStatus, ServerMsg};
use serde_json::{Value, json};
use std::time::Duration;

/// Sets a goal whose command is `make test`; the script reads what it does in a turn from the goal's words.
async fn set(s: &Server, chat: &str, text: &str, more: Value) -> ChatGoal {
    let mut body = json!({ "text": text, "command": "make test" });
    body.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    let (status, answer) = s.http("POST", &format!("/api/chats/{chat}/goal"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{answer}");
    serde_json::from_str(&answer).unwrap()
}

/// The next word of the feed on the chat's goal for which `is` holds.
async fn goal(feed: &mut Feed, is: impl Fn(Option<&ChatGoal>) -> bool) -> Option<ChatGoal> {
    loop {
        if let ServerMsg::Goal { goal, .. } = feed.next().await
            && is(goal.as_ref())
        {
            return goal;
        }
    }
}

/// The server's own lines in the chat, once one starts with `last`.
async fn lines(s: &Server, chat: &str, last: &str) -> Vec<String> {
    for _ in 0..200 {
        let (events, _) = s.app.hub.subscribe(Some(0)).await.unwrap();
        let said: Vec<String> = events
            .iter()
            .filter_map(|e| match e {
                ServerMsg::Message { message, .. } if message.chat == chat && matches!(message.author, Author::System) => Some(text_of(message)),
                _ => None,
            })
            .collect();
        if said.iter().any(|l| l.starts_with(last)) {
            return said;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("no line that starts with {last:?}");
}

async fn database(data: &std::path::Path) -> sqlx::SqliteConnection {
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap()
}

/// The bot's answers, by status, without those still being written.
async fn answers(s: &Server, chat: &str) -> Vec<(String, bool)> {
    told_as_no_news(s, chat).await
}

#[tokio::test]
async fn the_bot_goes_on_until_the_command_ends_well_and_only_the_last_turn_is_news() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    let set = set(&s, &chat, "checks \"make test\" on turn 3", json!({})).await;
    assert_eq!((set.turn, set.turns), (0, 10));
    let failed = goal(&mut feed, |g| g.is_some_and(|g| g.ended_well == Some(false))).await.unwrap();
    assert_eq!(failed.turn, 1);
    goal(&mut feed, |g| g.is_none()).await;
    let said = lines(&s, &chat, "Goal reached").await;
    assert!(said[0].starts_with("Goal: checks"), "{said:?}");
    let answers = answers(&s, &chat).await;
    assert_eq!(answers.iter().map(|a| a.1).collect::<Vec<_>>(), [true, true, false], "{answers:?}");
    assert!(answers[2].0.contains("This is turn 3 of 10") && answers[2].0.contains("did not end well"), "{answers:?}");
    // Reached, it starts nothing more.
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(told_as_no_news(&s, &chat).await.len(), 3);
    s.shutdown().await;
}

#[tokio::test]
async fn it_ends_when_its_turns_or_its_money_run_out() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    set(&s, &chat, "checks \"make test\" on turn 9", json!({ "turns": 2 })).await;
    lines(&s, &chat, "The goal is not reached, and its 2 turns are used up").await;
    let told = answers(&s, &chat).await;
    assert_eq!(told.iter().map(|a| a.1).collect::<Vec<_>>(), [true, false], "{told:?}");

    set(&s, &chat, "checks \"make test\" on turn 9 and spend 2.5", json!({ "maxUsd": 2 })).await;
    lines(&s, &chat, "The goal is not reached, and it has spent $2.50 of its $2.00").await;
    assert_eq!(answers(&s, &chat).await.len(), 3);
    s.shutdown().await;
}

#[tokio::test]
async fn a_command_left_in_the_background_or_another_command_does_not_reach_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    set(&s, &chat, "checks \"make test\" left", json!({ "turns": 1 })).await;
    assert_eq!(goal(&mut feed, |g| g.is_some_and(|g| g.ended_well.is_some())).await.unwrap().ended_well, Some(false));
    lines(&s, &chat, "The goal is not reached").await;
    goal(&mut feed, |g| g.is_none()).await;

    set(&s, &chat, "checks \"make test || true\" on turn 1", json!({ "turns": 1 })).await;
    let mut last = None;
    while let Some(now) = goal(&mut feed, |_| true).await {
        last = Some(now);
    }
    assert_eq!(last.unwrap().ended_well, None);
    s.shutdown().await;
}

#[tokio::test]
async fn after_a_turn_that_failed_it_waits_for_the_persons_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    set(&s, &chat, "fail", json!({})).await;
    assert_eq!(goal(&mut feed, |g| g.is_some_and(|g| g.waits)).await.unwrap().turn, 1);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(answers(&s, &chat).await.len(), 1, "it does not try again by itself");
    s.send(&chat, "n1", "hello").await;
    let again = goal(&mut feed, |g| g.is_some_and(|g| g.turn == 2)).await.unwrap();
    assert!(!again.waits);
    s.shutdown().await;
}

#[tokio::test]
async fn the_persons_words_are_answered_and_it_goes_on_after_them_until_they_stop_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    set(&s, &chat, "keep at it", json!({})).await;
    goal(&mut feed, |g| g.is_some_and(|g| g.turn == 1)).await;
    s.send(&chat, "n1", "how is it going").await;
    goal(&mut feed, |g| g.is_some_and(|g| g.turn == 2)).await;
    assert!(answers(&s, &chat).await.iter().any(|a| a.0.contains("how is it going")));
    assert_eq!(s.http("POST", &format!("/api/chats/{chat}/stop"), None, &[]).await.0, 204);
    assert!(goal(&mut feed, |_| true).await.is_none());
    lines(&s, &chat, "The goal was stopped").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(s.app.hub.running_turn(&chat).await.is_none(), "nothing goes on after a stop");

    // Ended from its own line in the app, its turn stops too, and the next set starts at the first turn again.
    set(&s, &chat, "keep at it", json!({})).await;
    goal(&mut feed, |g| g.is_some_and(|g| g.turn == 1)).await;
    assert_eq!(s.http("DELETE", &format!("/api/chats/{chat}/goal"), None, &[]).await.0, 204);
    loop {
        let (_, m) = feed.until_bot_message().await;
        if m.status == MessageStatus::Stopped {
            break;
        }
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.app.hub.running_turn(&chat).await.is_none());
    s.shutdown().await;
}

#[tokio::test]
async fn it_goes_on_after_the_server_starts_again() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    set(&s, &chat, "checks \"make test\" on turn 2", json!({})).await;
    goal(&mut feed, |g| g.is_some_and(|g| g.turn == 1)).await;
    drop(feed);
    s.shutdown().await;

    let s = Server::start(dir.path()).await;
    let mut feed = s.connect(None).await;
    goal(&mut feed, |g| g.is_some_and(|g| g.text.starts_with("checks"))).await;
    lines(&s, &chat, "Goal reached").await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_model_of_unknown_price_does_not_go_on_under_a_limit() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    set(&s, &chat, "unpriced", json!({ "maxUsd": 2 })).await;
    lines(&s, &chat, "The goal is not reached, and its limit of $2.00 cannot be held").await;
    assert_eq!(answers(&s, &chat).await.len(), 1);
    s.shutdown().await;
}

#[tokio::test]
async fn it_does_not_go_on_for_a_bot_that_was_archived() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let mut feed = s.connect(None).await;
    set(&s, &chat, "slow work", json!({})).await;
    goal(&mut feed, |g| g.is_some_and(|g| g.turn == 1)).await;
    let (status, body) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(&json!({ "archived": true }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    lines(&s, &chat, "The goal was stopped").await;
    assert_eq!(answers(&s, &chat).await.len(), 1);
    s.shutdown().await;
}

#[tokio::test]
async fn it_does_not_go_on_for_a_person_the_bot_is_no_longer_shared_with() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    set(&s, &chat, "slow work", json!({})).await;
    goal(&mut feed, |g| g.is_some_and(|g| g.turn == 1)).await;
    // The chat becomes one of a person who has no use of its bot.
    let mut db = database(dir.path()).await;
    sqlx::query("INSERT INTO people (id, name, created_at) VALUES ('bob', 'Bob', 0)").execute(&mut db).await.unwrap();
    sqlx::query("UPDATE chats SET owner = 'bob' WHERE id = ?").bind(&chat).execute(&mut db).await.unwrap();
    assert!(goal(&mut feed, |g| g.is_none()).await.is_none());
    s.shutdown().await;
}

#[tokio::test]
async fn it_ends_when_its_chat_is_opened_to_others() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let mut feed = s.connect(None).await;
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let together = format!("/api/chats/{chat}/together");
    let share = json!({ "shares": [{ "person": "p-ada", "level": "talk" }], "together": true });

    // Shared with the bot for the first time, which opens the chat, and opened by itself.
    for (path, body) in [(format!("/api/bots/{bot}/shares"), share), (together.clone(), json!({ "together": true }))] {
        set(&s, &chat, "slow work", json!({})).await;
        goal(&mut feed, |g| g.is_some_and(|g| g.turn == 1)).await;
        let (status, answer) = s.http("PUT", &path, Some(&body.to_string()), &[]).await;
        assert_eq!(status, 200, "{answer}");
        assert!(goal(&mut feed, |_| true).await.is_none());
        // The turn that ran is left to end, and nothing follows it.
        assert_eq!(feed.until_bot_message().await.1.status, MessageStatus::Done);
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(s.app.hub.running_turn(&chat).await.is_none());
        assert_eq!(s.http("PUT", &together, Some(&json!({ "together": false }).to_string()), &[]).await.0, 200);
    }
    s.shutdown().await;
}

#[tokio::test]
async fn the_word_stop_ends_one_that_waits_and_does_not_set_it_going() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    set(&s, &chat, "fail", json!({})).await;
    goal(&mut feed, |g| g.is_some_and(|g| g.waits)).await;
    s.send(&chat, "n1", "dur").await;
    lines(&s, &chat, "The goal was stopped").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(answers(&s, &chat).await.len(), 1, "the word is not answered");
    s.shutdown().await;
}

#[tokio::test]
async fn it_no_longer_waits_as_soon_as_the_persons_words_are_answered() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    set(&s, &chat, "fail", json!({})).await;
    goal(&mut feed, |g| g.is_some_and(|g| g.waits)).await;
    s.send(&chat, "n1", "hello").await;
    let next = goal(&mut feed, |g| g.is_some_and(|g| !g.waits)).await.unwrap();
    assert_eq!(next.turn, 1, "it is told and kept before the next turn starts, which may be held");
    s.shutdown().await;
}

#[tokio::test]
async fn set_anew_while_the_bot_is_busy_only_the_new_one_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "n1", "slow answer").await;
    set(&s, &chat, "the first one", json!({ "turns": 2 })).await;
    set(&s, &chat, "the second one", json!({ "turns": 2 })).await;
    goal(&mut feed, |g| g.is_some_and(|g| g.turn == 1)).await;
    lines(&s, &chat, "The goal is not reached").await;
    let told = answers(&s, &chat).await;
    assert!(!told.iter().any(|a| a.0.contains("the first one")), "{told:?}");
    // Its first turn is the goal's alone, so it is no news.
    assert_eq!(told.iter().map(|a| a.1).collect::<Vec<_>>(), [false, true, false], "{told:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn ending_one_set_in_the_place_of_another_stops_the_turn_of_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    set(&s, &chat, "slowest work", json!({})).await;
    goal(&mut feed, |g| g.is_some_and(|g| g.turn == 1)).await;
    set(&s, &chat, "other work", json!({})).await;
    assert_eq!(s.http("DELETE", &format!("/api/chats/{chat}/goal"), None, &[]).await.0, 204);
    assert_eq!(feed.until_bot_message().await.1.status, MessageStatus::Stopped);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(s.app.hub.running_turn(&chat).await.is_none());
    s.shutdown().await;
}

#[tokio::test]
async fn a_turn_that_goes_on_past_its_steps_is_still_the_goals() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    set(&s, &chat, "takes every step", json!({ "turns": 2 })).await;
    lines(&s, &chat, "The goal is not reached, and its 2 turns are used up").await;
    let went_on: Vec<_> = answers(&s, &chat).await.into_iter().filter(|a| a.0.contains("The previous turn was cut off")).map(|a| a.1).collect();
    assert_eq!(went_on, [true, false], "only the last is news");
    s.shutdown().await;
}

#[tokio::test]
async fn a_turn_a_restart_cut_is_still_the_goals_when_it_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    set(&s, &chat, "slow tool say \"a long enough answer to still be writing\"", json!({ "turns": 2 })).await;
    goal(&mut feed, |g| g.is_some_and(|g| g.turn == 1)).await;
    s.app.draining.send_replace(true);
    let mut cut = 0i64;
    for _ in 0..500 {
        cut = sqlx::query_scalar("SELECT COUNT(*) FROM turns_to_resume WHERE settled = 1").fetch_one(&s.app.hub.read).await.unwrap();
        if cut == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(cut, 1);
    drop(feed);
    s.shutdown().await;

    let s = Server::start(dir.path()).await;
    let mut went_on = None;
    for _ in 0..500 {
        went_on = answers(&s, &chat).await.into_iter().find(|a| a.0.contains("The previous turn was cut off"));
        if went_on.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(went_on.is_some_and(|a| a.1), "another turn of the goal's follows, so it is no news");
    s.shutdown().await;
}

#[tokio::test]
async fn one_whose_last_turn_a_crash_cut_is_over_when_the_server_starts() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    s.shutdown().await;
    let kept = json!({ "text": "The tests pass", "command": "make test", "turn": 2, "turns": 2, "setAt": 1 });
    sqlx::query("INSERT INTO person_goals (chat, goal, set_at) VALUES (?, ?, 1)").bind(&chat).bind(kept.to_string()).execute(&mut database(dir.path()).await).await.unwrap();

    let s = Server::start(dir.path()).await;
    lines(&s, &chat, "The goal is not reached, and its 2 turns are used up").await;
    assert!(s.app.goals.all().is_empty());
    s.shutdown().await;
}

#[tokio::test]
async fn a_goal_needs_its_words_a_command_of_one_line_and_a_number_of_turns() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    for body in [
        json!({ "text": " ", "command": "make test" }),
        json!({ "text": "The tests pass", "command": "" }),
        json!({ "text": "The tests pass", "command": "make\nmake test" }),
        json!({ "text": "The tests pass", "command": "make test", "turns": 0 }),
        json!({ "text": "The tests pass", "command": "make test", "turns": 51 }),
        json!({ "text": "The tests pass", "command": "make test", "maxUsd": -1 }),
    ] {
        assert_eq!(s.http("POST", &format!("/api/chats/{chat}/goal"), Some(&body.to_string()), &[]).await.0, 400, "{body}");
    }
    assert!(s.app.goals.all().is_empty());
    // One that is not there is ended already.
    assert_eq!(s.http("DELETE", &format!("/api/chats/{chat}/goal"), None, &[]).await.0, 204);
    s.shutdown().await;
}
