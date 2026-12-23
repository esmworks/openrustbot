//! The board: a task given to a bot starts it in a chat of the task's own, its reply comes back as the task's
//! comment and the task waits for review, or is blocked when the turn fails; the person's comment sends the bot
//! back. Bots read and change the board with tools, and another person sees none of it.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Card, CardState, ServerMsg, Task, TaskStatus, Tasks};
use serde_json::{Value, json};
use sha2::Digest;
use std::time::Duration;

async fn tasks(s: &Server, key: Option<&str>) -> Vec<Task> {
    let auth = key.map(|k| format!("Bearer {k}"));
    let extra: Vec<(&str, &str)> = auth.as_deref().map(|a| vec![("Authorization", a)]).unwrap_or_default();
    let (status, body) = s.http("GET", "/api/tasks", None, &extra).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<Tasks>(&body).unwrap().tasks
}

/// The task once its bot is no longer working on it.
async fn settled(s: &Server, id: &str) -> Task {
    for _ in 0..500 {
        let task = tasks(s, None).await.into_iter().find(|t| t.id == id).unwrap();
        if task.status != TaskStatus::InProgress {
            return task;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the task's bot did not finish");
}

async fn post(s: &Server, path: &str, body: Value) -> (u16, String) {
    s.http("POST", path, Some(&body.to_string()), &[]).await
}

async fn another_person(s: &Server, data: &std::path::Path) -> String {
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
        .bind(hash)
        .execute(&mut conn)
        .await
        .unwrap();
    "d-ada.ada-secret".into()
}

#[tokio::test]
async fn a_task_given_to_a_bot_comes_back_for_review_and_a_comment_sends_the_bot_back() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let mut feed = s.connect(None).await;

    let (status, body) = post(&s, "/api/tasks", json!({ "title": "  ", "bot": bot })).await;
    assert_eq!(status, 400, "{body}");

    let (status, body) = post(&s, "/api/tasks", json!({ "title": "Raporu yaz", "description": "Haftalık", "bot": bot, "labels": ["iş", "İŞ", " rapor "] })).await;
    assert_eq!(status, 200, "{body}");
    let task: Task = serde_json::from_str(&body).unwrap();
    assert_eq!((task.number, task.status), (1, TaskStatus::InProgress));
    assert_eq!(task.labels, vec!["iş", "rapor"]);
    let worked_in = task.chat.clone().expect("the bot works in a chat of the task's own");
    let row = s.app.hub.chat(&worked_in).await.unwrap().unwrap();
    assert_eq!(row.bot.id, bot);
    let (_, body) = s.http("GET", "/api/state", None, &[]).await;
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    assert_eq!(state.chats.iter().find(|c| c.id == worked_in).and_then(|c| c.task.clone()), Some(task.id.clone()));

    let done = settled(&s, &task.id).await;
    assert_eq!(done.status, TaskStatus::InReview);
    assert_eq!(done.comments.len(), 1);
    assert_eq!(done.comments[0].bot.as_deref(), Some(bot.as_str()));
    assert!(done.comments[0].text.contains("Task #1 was given to you") && done.comments[0].text.contains("Haftalık"), "{}", done.comments[0].text);
    // The person heard of each change.
    let heard = loop {
        if let ServerMsg::Task { task: t, .. } = feed.next().await
            && t.status == TaskStatus::InReview
        {
            break t;
        }
    };
    assert_eq!(heard.id, task.id);

    // The person's comment sends the bot back, in the same chat.
    let (status, body) = post(&s, &format!("/api/tasks/{}/comments", task.id), json!({ "text": "Kısalt" })).await;
    assert_eq!(status, 200, "{body}");
    let again = settled(&s, &task.id).await;
    assert_eq!(again.status, TaskStatus::InReview);
    assert_eq!(again.chat.as_deref(), Some(worked_in.as_str()));
    let who: Vec<bool> = again.comments.iter().map(|c| c.bot.is_some()).collect();
    assert_eq!(who, vec![true, false, true]);
    assert!(again.comments[2].text.contains("Kısalt"), "{}", again.comments[2].text);

    // Done, it stays done; a comment then does not send the bot back.
    let (status, body) = s.http("PATCH", &format!("/api/tasks/{}", task.id), Some(r#"{"status":"done"}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    let (_, body) = post(&s, &format!("/api/tasks/{}/comments", task.id), json!({ "text": "Teşekkürler" })).await;
    let closed: Task = serde_json::from_str(&body).unwrap();
    assert_eq!((closed.status, closed.comments.len()), (TaskStatus::Done, 4));

    // A task without a bot waits; given one, it starts; a failed turn blocks it.
    let (_, body) = post(&s, "/api/tasks", json!({ "title": "Bozuk iş", "description": "fail" })).await;
    let waiting: Task = serde_json::from_str(&body).unwrap();
    assert_eq!((waiting.number, waiting.status, waiting.chat.as_deref()), (2, TaskStatus::Todo, None));
    let (status, body) = s.http("PATCH", &format!("/api/tasks/{}", waiting.id), Some(&json!({ "bot": bot }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(serde_json::from_str::<Task>(&body).unwrap().status, TaskStatus::InProgress);
    let blocked = settled(&s, &waiting.id).await;
    assert_eq!(blocked.status, TaskStatus::Blocked);
    assert!(blocked.comments[0].text.contains("stopped midway"), "{}", blocked.comments[0].text);

    // Another person sees none of it and can change none of it.
    let ada = another_person(&s, dir.path()).await;
    assert!(tasks(&s, Some(&ada)).await.is_empty());
    let auth = format!("Bearer {ada}");
    let (status, _) = s.http("PATCH", &format!("/api/tasks/{}", task.id), Some(r#"{"title":"x"}"#), &[("Authorization", &auth)]).await;
    assert_eq!(status, 404);
    let (status, _) = s.http("DELETE", &format!("/api/tasks/{}", task.id), None, &[("Authorization", &auth)]).await;
    assert_eq!(status, 404);

    // Deleted, the task takes its chat with it.
    let (status, _) = s.http("DELETE", &format!("/api/tasks/{}", task.id), None, &[]).await;
    assert_eq!(status, 204);
    assert!(s.app.hub.chat(&worked_in).await.unwrap().is_none());
    assert_eq!(tasks(&s, None).await.iter().map(|t| t.number).collect::<Vec<_>>(), vec![2]);
    s.shutdown().await;
}

/// The next card that waits for an answer.
async fn asked_card(feed: &mut Feed) -> Card {
    loop {
        if let ServerMsg::Card { card, .. } = feed.next().await
            && card.state == CardState::Pending
        {
            return *card;
        }
    }
}

async fn press(s: &Server, card: &Card, value: &str) {
    let body = json!({ "values": [{ "id": "confirm", "values": [value] }] }).to_string();
    let (status, text) = s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
}

#[tokio::test]
async fn bots_read_open_and_change_tasks_and_a_task_opened_from_a_task_waits() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let call = async |chat: &str, tool: &str, args: Value| {
        let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.into(), bot: row.bot.id.clone(), person: row.owner.clone() });
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
        let auth = format!("Bearer {key}");
        let (_, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
        let r: Value = serde_json::from_str(&text).unwrap();
        (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
    };

    let (failed, said) = call(&chat, "task_create", json!({ "title": "Bak", "bot": row.bot.name, "priority": "high" })).await;
    assert!(!failed && said.contains("started"), "{said}");
    let first = tasks(&s, None).await.remove(0);
    assert_eq!(first.created_by_bot.as_deref(), Some(row.bot.id.as_str()));
    let first = settled(&s, &first.id).await;
    // The chat that asked is told what came of it, in a turn of its bot.
    let mut told = vec![];
    for _ in 0..300 {
        told = sqlx::query_scalar::<_, String>("SELECT text FROM messages WHERE chat = ? AND author_kind = 'bot'").bind(&chat).fetch_all(&s.app.hub.read).await.unwrap();
        if told.iter().any(|t| t.contains("Task #1 \"Bak\"")) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(told.iter().any(|t| t.contains("Task #1 \"Bak\"") && t.contains("is done")), "{told:?}");

    // From the task's own chat, a new task for a bot waits for the person.
    let task_chat = first.chat.clone().unwrap();
    let (failed, said) = call(&task_chat, "task_create", json!({ "title": "Sonra", "bot": row.bot.id })).await;
    assert!(!failed && said.contains("waits for the person"), "{said}");
    let (_, list) = call(&chat, "tasks_list", json!({})).await;
    assert!(list.contains("#2 Sonra (todo") && list.contains("#1 Bak (in_review, high priority"), "{list}");

    let (failed, said) = call(&task_chat, "task_update", json!({ "task": "#1", "status": "done", "comment": "Bitti" })).await;
    assert!(!failed && said.contains("done"), "{said}");
    let (_, list) = call(&chat, "tasks_list", json!({})).await;
    assert!(!list.contains("#1"), "done is not open: {list}");
    let (failed, said) = call(&chat, "task_update", json!({ "task": "#9", "status": "done" })).await;
    assert!(failed && said.contains("no task"), "{said}");
    let (failed, said) = call(&chat, "task_update", json!({ "task": "#2", "status": "later" })).await;
    assert!(failed && said.contains("not a status"), "{said}");

    // An edit that is refused saves its comment neither, so the bot's retry does not show it twice.
    let long = "x".repeat(server::tasks::TITLE_MAX + 1);
    let (failed, said) = call(&chat, "task_update", json!({ "task": "#2", "title": long, "comment": "Başlığı düzelttim" })).await;
    assert!(failed, "{said}");
    let (failed, said) = call(&chat, "task_update", json!({ "task": "#2", "title": "Sonra bak", "comment": "Başlığı düzelttim" })).await;
    assert!(!failed, "{said}");
    let second = tasks(&s, None).await.into_iter().find(|t| t.number == 2).unwrap();
    assert_eq!(second.comments.iter().filter(|c| c.text == "Başlığı düzelttim").count(), 1, "{:?}", second.comments);
    s.shutdown().await;
}

#[tokio::test]
async fn a_task_is_deleted_only_when_the_person_presses_delete() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    s.app.hub.update_bot(&row.bot.id, &protocol::UpdateBot { approval: Some("ask".into()), ..Default::default() }).await.unwrap();
    let call = async |chat: &str, tool: &str, args: Value| {
        let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.into(), bot: row.bot.id.clone(), person: row.owner.clone() });
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
        let auth = format!("Bearer {key}");
        let (_, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
        let r: Value = serde_json::from_str(&text).unwrap();
        (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
    };
    let mut feed = s.connect(None).await;
    // A card shows in a chat that runs a turn, as a person's message opens one; a person then reads the chat, so
    // the card can be answered.
    s.app.hub.start_turn(&row, &[]).await.unwrap();

    // Opened from another chat, which is told what came of it, so this one's turn is left alone.
    let asking = s.app.hub.create_bot(&row.owner, &protocol::CreateBot { name: "Ada".into(), ..Default::default() }, "script").await.unwrap().chat.id;
    let (failed, said) = call(&asking, "task_create", json!({ "title": "Bak", "description": "Haftalık rapor", "bot": row.bot.name })).await;
    assert!(!failed && said.contains("started"), "{said}");
    let first = tasks(&s, None).await.remove(0);
    let first = settled(&s, &first.id).await;

    // A task not there is not offered on a card at all.
    let (failed, said) = call(&chat, "task_delete", json!({ "task": "#9" })).await;
    assert!(failed && said.contains("no task"), "{said}");

    // Kept: nothing goes, and the bot is told the person's wish.
    // The tool waits for the press, so the card is pressed while the call is still open.
    let (closed, card) = tokio::join!(call(&chat, "task_delete", json!({ "task": "#1" })), async {
        let card = asked_card(&mut feed).await;
        press(&s, &card, "no").await;
        card
    });
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    assert!(questions[0].question.contains("Bak"), "the card says which task: {}", questions[0].question);
    let detail = questions[0].detail.clone().unwrap_or_default();
    assert!(detail.contains("Haftalık rapor") && detail.contains("go with it"), "and what goes with it: {detail}");
    let (failed, said) = closed;
    assert!(!failed && said.contains("was not deleted"), "{said}");
    assert!(tasks(&s, None).await.iter().any(|t| t.number == 1));

    // Pressed: the task goes with its comments and the chat its bot worked on it in.
    let worked_in = first.chat.clone().unwrap();
    let (closed, ()) = tokio::join!(call(&chat, "task_delete", json!({ "task": "#1" })), async {
        let card = asked_card(&mut feed).await;
        press(&s, &card, "yes").await;
    });
    let (failed, said) = closed;
    assert!(!failed && said.contains("Deleted task #1"), "{said}");
    assert!(tasks(&s, None).await.is_empty());
    assert!(s.app.hub.chat(&worked_in).await.unwrap().is_none());
    s.shutdown().await;
}

#[tokio::test]
async fn the_person_s_comment_on_a_task_is_learned_from_once_the_bot_answered_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (_, body) = post(&s, "/api/tasks", json!({ "title": "Raporu yaz", "bot": bot })).await;
    let task: Task = serde_json::from_str(&body).unwrap();
    let worked_in = settled(&s, &task.id).await.chat.unwrap();
    // The task's first turn has no comment of the person's in it: nothing is gone over.
    let reviews: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM memory_reviews WHERE chat = ?").bind(&worked_in).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(reviews, 0);

    let op = json!({ "op": "write", "about": "bot", "text": "Reports are one page at most." });
    let (status, body) = post(&s, &format!("/api/tasks/{}/comments", task.id), json!({ "text": format!("Too long. memory-op: {op}") })).await;
    assert_eq!(status, 200, "{body}");
    settled(&s, &task.id).await;
    let mut learned = false;
    for _ in 0..100 {
        let (_, body) = s.http("GET", &format!("/api/bots/{bot}/notes"), None, &[]).await;
        learned = serde_json::from_str::<protocol::Notes>(&body).unwrap().notes.iter().any(|n| n.text == "Reports are one page at most." && n.origin == "bot");
        if learned {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(learned, "the review of the task's chat wrote the note");
    // The comment is kept as asked for, so a review that fails is not asked again after every turn.
    let asked: i64 = sqlx::query_scalar("SELECT asked_until FROM memory_reviews WHERE chat = ?").bind(&worked_in).fetch_one(&s.app.hub.read).await.unwrap();
    assert!(asked > 0);
    s.shutdown().await;
}

#[tokio::test]
async fn a_task_given_to_another_bot_midway_is_the_new_bots_to_finish() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let first = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (status, body) = s.http("POST", "/api/bots", Some(&json!({ "name": "İkinci", "engine": "claude" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let second = serde_json::from_str::<protocol::Created>(&body).unwrap().bot.id;
    let (_, body) = post(&s, "/api/tasks", json!({ "title": "Uzun iş", "description": "slow", "bot": first })).await;
    let task: Task = serde_json::from_str(&body).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    // Given to the second bot while the first still writes: the first is stopped, and its end leaves the task alone.
    let (status, body) = s.http("PATCH", &format!("/api/tasks/{}", task.id), Some(&json!({ "bot": second, "description": "quick" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let done = settled(&s, &task.id).await;
    assert_eq!(done.status, TaskStatus::InReview, "{:?}", done.comments);
    assert!(done.comments.iter().all(|c| c.bot.as_deref() == Some(second.as_str())), "{:?}", done.comments);
    s.shutdown().await;
}

#[tokio::test]
async fn a_follow_up_that_fails_blocks_the_task_it_had_moved_to_review() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (_, body) = post(&s, "/api/tasks", json!({ "title": "Rapor", "bot": bot })).await;
    let task: Task = serde_json::from_str(&body).unwrap();
    // A comment while the bot still works queues a follow-up, which fails after the first turn moved the task to review.
    let (status, body) = post(&s, &format!("/api/tasks/{}/comments", task.id), json!({ "text": "fail" })).await;
    assert_eq!(status, 200, "{body}");
    let mut last = None;
    for _ in 0..500 {
        let t = tasks(&s, None).await.into_iter().find(|t| t.id == task.id).unwrap();
        // The comment is written just before the status it ends in.
        if t.comments.len() == 3 && t.status != TaskStatus::InProgress {
            last = Some(t);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let last = last.expect("both turns ended");
    assert!(last.comments[2].text.contains("stopped midway"), "{:?}", last.comments);
    assert_eq!(last.status, TaskStatus::Blocked);
    s.shutdown().await;
}
