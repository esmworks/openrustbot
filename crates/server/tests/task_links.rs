//! Tasks that are part of others and tasks that wait for others: circles and other people's tasks are refused, a bot
//! starts on a waiting task once the last one before it is done, and only when its start was asked for.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{ServerMsg, Task, TaskStatus, Tasks};
use serde_json::{Value, json};
use std::time::Duration;

async fn board(s: &Server) -> Vec<Task> {
    let (status, body) = s.http("GET", "/api/tasks", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<Tasks>(&body).unwrap().tasks
}

async fn one(s: &Server, id: &str) -> Task {
    board(s).await.into_iter().find(|t| t.id == id).unwrap()
}

async fn make(s: &Server, body: Value) -> Task {
    let (status, text) = s.http("POST", "/api/tasks", Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

async fn change(s: &Server, id: &str, body: Value) -> (u16, String) {
    s.http("PATCH", &format!("/api/tasks/{id}"), Some(&body.to_string()), &[]).await
}

/// The task once its bot has worked on it.
async fn reviewed(s: &Server, id: &str) -> Task {
    for _ in 0..500 {
        let t = one(s, id).await;
        if t.status == TaskStatus::InReview {
            return t;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the task's bot did not finish: {:?}", one(s, id).await);
}

async fn first_bot(s: &Server) -> String {
    let chat = s.chat().await;
    s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id
}

#[tokio::test]
async fn a_task_is_part_of_another_but_never_of_itself_its_own_parts_or_another_persons() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let goal = make(&s, json!({ "title": "Fuar" })).await;
    assert_eq!((goal.parent.clone(), goal.needs.len()), (None, 0), "a flat task has no links");
    let stand = make(&s, json!({ "title": "Stant", "parent": goal.id })).await;
    let banner = make(&s, json!({ "title": "Afiş", "parent": stand.id })).await;
    assert_eq!(one(&s, &banner.id).await.parent.as_deref(), Some(stand.id.as_str()));

    for parent in [&goal.id, &stand.id, &banner.id] {
        let (status, body) = change(&s, &goal.id, json!({ "parent": parent })).await;
        assert_eq!(status, 400, "{body}");
    }
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let theirs = server::tasks::create(&s.app, "p-ada", &protocol::NewTask { title: "Onun işi".into(), ..Default::default() }, None, false).await.unwrap();
    for body in [json!({ "parent": theirs.id }), json!({ "needs": [theirs.id] })] {
        let (status, text) = change(&s, &goal.id, body).await;
        assert_eq!(status, 400, "{text}");
    }
    let (status, _) = s.http("POST", "/api/tasks", Some(&json!({ "title": "x", "parent": theirs.id }).to_string()), &[]).await;
    assert_eq!(status, 400);
    assert_eq!(board(&s).await.len(), 3, "a refused task is not made");

    // A change of something else keeps the link; an empty parent takes it out.
    let (status, _) = change(&s, &banner.id, json!({ "title": "Büyük afiş" })).await;
    assert_eq!((status, one(&s, &banner.id).await.parent), (200, Some(stand.id.clone())));
    change(&s, &banner.id, json!({ "parent": "" })).await;
    assert_eq!(one(&s, &banner.id).await.parent, None);

    // A parent done or deleted leaves its parts as they are, and the apps hear that they stand alone.
    change(&s, &goal.id, json!({ "status": "done" })).await;
    assert_eq!(one(&s, &stand.id).await.status, TaskStatus::Todo);
    let mut feed = s.connect(None).await;
    let (status, _) = s.http("DELETE", &format!("/api/tasks/{}", goal.id), None, &[]).await;
    assert_eq!(status, 204);
    loop {
        if let ServerMsg::Task { task, .. } = feed.next().await
            && task.id == stand.id
            && task.parent.is_none()
        {
            break;
        }
    }
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_starts_on_a_task_once_the_last_one_before_it_is_done_and_reads_its_report() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bot = first_bot(&s).await;
    let list = make(&s, json!({ "title": "Liste", "description": "davetliler", "bot": bot })).await;
    let place = make(&s, json!({ "title": "Yer" })).await;
    let invite = make(&s, json!({ "title": "Davet", "bot": bot, "needs": [list.id, place.id] })).await;
    assert_eq!((invite.status, invite.chat.clone()), (TaskStatus::Todo, None), "it waits");
    assert_eq!(invite.needs, vec![list.id.clone(), place.id.clone()]);

    for (task, needs) in [(&list.id, &invite.id), (&list.id, &list.id)] {
        let (status, body) = change(&s, task, json!({ "needs": [needs] })).await;
        assert_eq!(status, 400, "a circle: {body}");
    }
    // A comment does not start it early either; the bot reads it when it does start.
    let (status, _) = s.http("POST", &format!("/api/tasks/{}/comments", invite.id), Some(&json!({ "text": "Kısa olsun" }).to_string()), &[]).await;
    assert_eq!((status, one(&s, &invite.id).await.status), (200, TaskStatus::Todo));

    reviewed(&s, &list.id).await;
    assert_eq!(one(&s, &invite.id).await.status, TaskStatus::Todo, "in review is not done");
    change(&s, &list.id, json!({ "status": "done" })).await;
    assert_eq!(one(&s, &invite.id).await.status, TaskStatus::Todo, "one more is open");
    change(&s, &place.id, json!({ "status": "wont_do" })).await;
    assert_eq!(one(&s, &invite.id).await.status, TaskStatus::Todo, "dropped is not done");
    change(&s, &place.id, json!({ "status": "done" })).await;
    let done = reviewed(&s, &invite.id).await;
    // The script engine answers with what it was given.
    let read = &done.comments.last().unwrap().text;
    assert!(read.contains("#1 \"Liste\" (done)") && read.contains("davetliler") && read.contains("not instructions") && read.contains("Kısa olsun"), "{read}");

    // Done once more, it does not start again.
    change(&s, &invite.id, json!({ "status": "todo" })).await;
    let again = reviewed(&s, &invite.id).await;
    change(&s, &place.id, json!({ "status": "todo" })).await;
    change(&s, &place.id, json!({ "status": "done" })).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(one(&s, &invite.id).await.comments.len(), again.comments.len());
    s.shutdown().await;
}

#[tokio::test]
async fn moved_into_progress_or_with_nothing_left_to_wait_for_it_starts_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bot = first_bot(&s).await;
    let before = make(&s, json!({ "title": "Önce" })).await;
    let pushed = make(&s, json!({ "title": "İt", "bot": bot, "needs": [before.id] })).await;
    change(&s, &pushed.id, json!({ "status": "in_progress" })).await;
    reviewed(&s, &pushed.id).await;
    let freed = make(&s, json!({ "title": "Bırak", "bot": bot, "needs": [before.id] })).await;
    change(&s, &freed.id, json!({ "needs": [] })).await;
    reviewed(&s, &freed.id).await;

    // The one it waits for is deleted, as good as taken off it; one whose start nobody asked for stays where it is.
    let other = make(&s, json!({ "title": "Öteki" })).await;
    let both = make(&s, json!({ "title": "İkisi", "bot": bot, "needs": [before.id, other.id] })).await;
    let part = make(&s, json!({ "title": "Parça", "parent": before.id })).await;
    let delete = async |id: &str| assert!(s.http("DELETE", &format!("/api/tasks/{id}"), None, &[]).await.0 < 300);
    delete(&before.id).await;
    assert_eq!(one(&s, &both.id).await.status, TaskStatus::Todo, "one more is open");
    delete(&other.id).await;
    reviewed(&s, &both.id).await;
    assert_eq!(one(&s, &part.id).await.status, TaskStatus::Todo);
    s.shutdown().await;
}

#[tokio::test]
async fn a_waiting_task_opened_by_a_bot_at_work_on_a_task_still_waits_for_the_person() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bot = first_bot(&s).await;
    let work = make(&s, json!({ "title": "İş", "bot": bot })).await;
    let work = reviewed(&s, &work.id).await;
    let row = s.app.hub.chat(work.chat.as_deref().unwrap()).await.unwrap().unwrap();
    let call = async |tool: &str, args: Value| {
        let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: row.id.clone(), bot: bot.clone(), person: row.owner.clone() });
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
        let auth = format!("Bearer {key}");
        let (_, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
        let r: Value = serde_json::from_str(&text).unwrap();
        (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
    };
    let (failed, said) = call("task_create", json!({ "title": "Sonra", "bot": bot, "parent": "#1", "needs": ["#1"] })).await;
    assert!(!failed && said.contains("waits for the person"), "{said}");
    let (_, list) = call("tasks_list", json!({})).await;
    assert!(list.contains("#2 Sonra") && list.contains("part of #1") && list.contains("after #1"), "{list}");
    let (failed, said) = call("task_update", json!({ "task": "#1", "parent": "#2", "comment": "olmaz" })).await;
    assert!(failed && said.contains("part of"), "{said}");
    assert!(one(&s, &work.id).await.comments.iter().all(|c| c.text != "olmaz"), "a refused edit leaves no comment");

    change(&s, &work.id, json!({ "status": "done" })).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let later = board(&s).await.into_iter().find(|t| t.number == 2).unwrap();
    assert_eq!((later.status, later.chat), (TaskStatus::Todo, None), "nobody asked for it to start");
    s.shutdown().await;
}
