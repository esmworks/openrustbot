//! A bot that set a goal and ends its turn with a check still open is woken once more, and only then: not when the
//! checks are met, not when the person stopped it, and not a second time. The woken turn carries the mark of the
//! words that led to it, and a goal's checks cannot point outside the bot's folder.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{MadeAskKey, MessageStatus, Part, ProofGoal, ServerMsg};
use serde_json::json;
use std::time::Duration;

async fn tool(s: &Server, chat: &str, name: &str, args: serde_json::Value) -> (bool, String) {
    let row = s.app.hub.chat(chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.into(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert_eq!(status, 200, "{text}");
    let r: serde_json::Value = serde_json::from_str(&text).unwrap();
    (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
}

async fn a_turn(s: &Server, chat: &str) {
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while s.app.hub.running_turn(chat).await.is_none() {
        assert!(std::time::Instant::now() < deadline, "a turn starts");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The next finished message of a bot: its words without spaces (the script sends them in pieces) and its goal.
async fn answer(feed: &mut Feed) -> (String, Option<ProofGoal>) {
    loop {
        if let ServerMsg::Message { message, .. } = feed.next().await
            && matches!(message.author, protocol::Author::Bot { .. })
            && matches!(message.status, MessageStatus::Done | MessageStatus::Stopped)
        {
            let goal = message.parts.iter().find_map(|p| if let Part::Proof { goal, .. } = p { goal.clone() } else { None });
            return (text_of(&message).split_whitespace().collect(), goal);
        }
    }
}

/// No bot message comes for a while.
async fn quiet(feed: &mut Feed) {
    let more = tokio::time::timeout(Duration::from_millis(1500), answer(feed)).await;
    assert!(more.is_err(), "no turn more: {:?}", more.ok());
}

fn a_report() -> serde_json::Value {
    json!({ "goal": "Rapor hazır", "checks": [{ "kind": "file", "path": "out/rapor.md" }] })
}

#[tokio::test]
async fn a_goal_takes_only_checks_the_server_can_see_in_the_bots_folder() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let check = |checks: serde_json::Value| json!({ "goal": "Bitti", "checks": checks });
    for (checks, why) in [
        (json!([]), "one to"),
        (json!([{ "kind": "task" }, { "kind": "task" }, { "kind": "mail" }, { "kind": "routine" }]), "one to"),
        (json!([{ "kind": "feeling" }]), "kind"),
        (json!([{ "kind": "file" }]), "path"),
        (json!([{ "kind": "file", "path": "../other-bot/secret.md" }]), "inside your folder"),
        (json!([{ "kind": "file", "path": "/etc/hosts" }]), "inside your folder"),
    ] {
        let (failed, said) = tool(&s, &chat, "set_goal", check(checks.clone())).await;
        assert!(failed && said.contains(why), "{checks}: {said}");
    }
    let (failed, said) = tool(&s, &chat, "set_goal", a_report()).await;
    assert!(failed && said.contains("while your turn runs"), "{said}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_that_ends_with_its_goal_open_goes_on_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;

    s.send(&chat, "n1", "slowest say \"tamam\"").await;
    a_turn(&s, &chat).await;
    let (failed, said) = tool(&s, &chat, "set_goal", a_report()).await;
    assert!(!failed, "{said}");
    let (_, goal) = answer(&mut feed).await;
    let goal = goal.expect("the goal shows under the answer");
    assert_eq!((goal.text.as_str(), goal.checks[0].met), ("Rapor hazır", false));

    // Woken once, told what is open; the woken turn ends with it still open and is not woken again.
    let (said, goal) = answer(&mut feed).await;
    assert!(said.contains("goalnotmet") && said.contains("out/rapor.md"), "{said}");
    assert!(goal.is_some_and(|g| !g.checks[0].met));
    quiet(&mut feed).await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_goal_met_or_a_turn_stopped_wakes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;

    s.send(&chat, "n1", "slowest say \"tamam\"").await;
    a_turn(&s, &chat).await;
    let (failed, said) = tool(&s, &chat, "set_goal", json!({ "goal": "Takip açıldı", "checks": [{ "kind": "task" }] })).await;
    assert!(!failed, "{said}");
    let (failed, said) = tool(&s, &chat, "task_create", json!({ "title": "Teklifi takip et" })).await;
    assert!(!failed, "{said}");
    let (_, goal) = answer(&mut feed).await;
    assert!(goal.is_some_and(|g| g.checks[0].met), "met by the task the turn opened");
    quiet(&mut feed).await;

    s.send(&chat, "n2", "slowest say \"tamam\"").await;
    a_turn(&s, &chat).await;
    let (failed, said) = tool(&s, &chat, "set_goal", a_report()).await;
    assert!(!failed, "{said}");
    s.app.runners.stop(&chat).await;
    answer(&mut feed).await;
    quiet(&mut feed).await;
    s.shutdown().await;
}

#[tokio::test]
async fn the_turn_a_scripts_goal_wakes_carries_its_mark() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let mut feed = s.connect(None).await;
    let (_, body) = s.http("POST", "/api/ask-keys", Some(&json!({ "name": "Script" }).to_string()), &[]).await;
    let made: MadeAskKey = serde_json::from_str(&body).unwrap();
    let asked = json!({ "text": "slowest say \"tamam\"", "wait": 1 }).to_string();
    let (status, body) = s.http("POST", &format!("/api/ask/{bot}"), Some(&asked), &[("Authorization", &format!("Bearer {}", made.secret))]).await;
    assert_eq!(status, 200, "{body}");
    a_turn(&s, &chat).await;
    let (failed, said) = tool(&s, &chat, "set_goal", a_report()).await;
    assert!(!failed, "{said}");
    answer(&mut feed).await;
    let (said, _) = answer(&mut feed).await;
    assert!(said.contains("goalnotmet"), "the woken turn ran: {said}");
    let (failed, said) = tool(&s, &chat, "memory_write", json!({ "text": "Raporlar out/ altında." })).await;
    assert!(failed && said.contains("ask key"), "{said}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_message_the_person_wrote_while_the_turn_ran_goes_first_and_ends_the_goal() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;

    s.send(&chat, "n1", "slowest say \"tamam\"").await;
    a_turn(&s, &chat).await;
    let (failed, said) = tool(&s, &chat, "set_goal", a_report()).await;
    assert!(!failed, "{said}");
    s.send(&chat, "n2", "say \"başka bir şey\"").await;
    answer(&mut feed).await;
    let (said, goal) = answer(&mut feed).await;
    assert!(said.contains("başkabirşey") && goal.is_none(), "{said}");
    quiet(&mut feed).await;
    s.shutdown().await;
}
