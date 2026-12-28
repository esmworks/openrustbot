//! Threads: a bot hands long work to a chat of its own with `thread_start`, the chat goes on, and when the thread's
//! turn ends its answer wakes the bot in the chat it came from. A thread that fails reports the failure; the person
//! can stop one.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Author, MessageStatus, ServerMsg, ThreadStatus, Threads};
use serde_json::{Value, json};

async fn call(s: &Server, key: &str, tool: &str, args: Value) -> (bool, String) {
    let auth = format!("Bearer {key}");
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
    assert_eq!(status, 200, "{text}");
    let r: Value = serde_json::from_str(&text).unwrap();
    (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
}

async fn threads_of(s: &Server, chat: &str) -> Threads {
    let (status, body) = s.http("GET", &format!("/api/chats/{chat}/threads"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

/// The thread's id from the tool's answer.
fn id_of(text: &str) -> String {
    text.split("thread ").nth(1).unwrap().split(' ').next().unwrap().to_owned()
}

/// The next finished bot message of `chat` on the feed.
async fn finished_in(feed: &mut Feed, chat: &str) -> protocol::ChatMessage {
    loop {
        if let ServerMsg::Message { message, .. } = feed.next().await
            && message.chat == chat
            && matches!(message.author, Author::Bot { .. })
        {
            return message;
        }
    }
}

#[tokio::test]
async fn a_thread_works_on_its_own_and_reports_back_into_the_chat_it_came_from() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let parent = s.chat().await;
    let row = s.app.hub.chat(&parent).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: parent.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let mut feed = s.connect(None).await;

    let auth = format!("Bearer {key}");
    let (_, listed) = s.http("POST", "/mcp", Some(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }).to_string()), &[("Authorization", &auth)]).await;
    assert!(listed.contains("thread_start") && listed.contains("thread_list"));
    assert_eq!(call(&s, &key, "thread_list", json!({})).await.1, "You have no threads.");

    // A thread needs a title and a task.
    assert!(call(&s, &key, "thread_start", json!({ "title": " ", "task": "x" })).await.0);
    assert!(call(&s, &key, "thread_start", json!({ "title": "x", "task": "" })).await.0);

    let (error, text) = call(&s, &key, "thread_start", json!({ "title": "Kestane araştırması", "task": "Kestane fiyatlarını bul" })).await;
    assert!(!error, "{text}");
    let id = id_of(&text);
    let mine = threads_of(&s, &parent).await.threads;
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].id, id);
    let thread_chat = mine[0].chat.clone().expect("the thread has a chat");

    // The thread's chat is a chat of the same bot, marked as a thread of the parent, and not one of the person's own.
    let chats = s.app.hub.chats(&row.owner).await.unwrap();
    let t = chats.iter().find(|c| c.id == thread_chat).unwrap();
    assert_eq!((t.thread_of.as_deref(), t.bot.as_str()), (Some(parent.as_str()), row.bot.id.as_str()));
    assert!(chats.iter().find(|c| c.id == parent).unwrap().thread_of.is_none());
    assert!(!s.app.hub.other_chats(&row.owner, &row.bot.id).await.unwrap().contains(&thread_chat));

    // Its turn answers in the thread's chat, and then the bot is woken in the parent chat with the report.
    let answer = finished_in(&mut feed, &thread_chat).await;
    assert_eq!(answer.status, MessageStatus::Done);
    assert!(text_of(&answer).contains("Kestane fiyatlarını bul"));
    let woken = finished_in(&mut feed, &parent).await;
    assert!(text_of(&woken).contains("Kestane araştırması"), "{}", text_of(&woken));
    let done = threads_of(&s, &parent).await.threads.remove(0);
    assert_eq!(done.status, ThreadStatus::Done);
    assert!(done.report.unwrap().contains("Kestane fiyatlarını bul"));
    assert!(call(&s, &key, "thread_list", json!({})).await.1.contains("done"));

    // Another person's chat has no say over it.
    assert_eq!(s.http("GET", "/api/chats/nope/threads", None, &[]).await.0, 404);

    // A thread cannot open another.
    let inner = s.app.mcp_keys.issue(server::mcp::Caller { chat: thread_chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let (error, text) = call(&s, &inner, "thread_start", json!({ "title": "More", "task": "More work" })).await;
    assert!(error && text.contains("cannot open another"), "{text}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_thread_that_brings_nothing_new_leaves_no_message_in_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let parent = s.chat().await;
    let row = s.app.hub.chat(&parent).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: parent.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let mut feed = s.connect(None).await;

    // The script engine answers with the quoted words, which the thread's title carries into the chat's turn too.
    let (error, text) = call(&s, &key, "thread_start", json!({ "title": "say \"NO_REPLY\"", "task": "Look again" })).await;
    assert!(!error, "{text}");
    let woken = finished_in(&mut feed, &parent).await;
    assert_eq!(text_of(&woken).trim(), "NO_REPLY");
    let mut left = 1;
    for _ in 0..300 {
        left = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM messages WHERE chat = ? AND author_kind = 'bot'").bind(&parent).fetch_one(&s.app.hub.read).await.unwrap();
        if left == 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(left, 0, "the quiet answer stayed in the chat");
    assert_eq!(threads_of(&s, &parent).await.threads.remove(0).status, ThreadStatus::Done);
    s.shutdown().await;
}

#[tokio::test]
async fn a_thread_that_fails_reports_the_failure() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let parent = s.chat().await;
    let row = s.app.hub.chat(&parent).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: parent.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let mut feed = s.connect(None).await;

    // The script engine fails a turn whose text holds the word, which the task carries into the thread's prompt.
    let (error, text) = call(&s, &key, "thread_start", json!({ "title": "Bozuk iş", "task": "please fail" })).await;
    assert!(!error, "{text}");
    // The woken turn reads the failure; the script engine fails it for the word too, so only that it came is checked.
    let woken = finished_in(&mut feed, &parent).await;
    assert!(matches!(woken.author, Author::Bot { .. }));
    let t = threads_of(&s, &parent).await.threads.remove(0);
    assert_eq!(t.status, ThreadStatus::Failed);
    assert!(t.report.unwrap().contains("failed"));
    // Clients read how it ended from the thread's chat, so it is not shown as done.
    let (_, body) = s.http("GET", "/api/state", None, &[]).await;
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    let chat = state.chats.iter().find(|c| Some(&c.id) == t.chat.as_ref()).expect("the thread's chat");
    assert_eq!(chat.thread_status, Some(ThreadStatus::Failed));
    s.shutdown().await;
}

#[tokio::test]
async fn only_a_few_threads_work_at_once_and_the_person_can_stop_one() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let parent = s.chat().await;
    let row = s.app.hub.chat(&parent).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: parent.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });

    let mut ids = vec![];
    for n in 0..server::threads::OPEN_MAX {
        let (error, text) = call(&s, &key, "thread_start", json!({ "title": format!("Uzun iş {n}"), "task": "slowest work" })).await;
        assert!(!error, "{text}");
        ids.push(id_of(&text));
    }
    let (error, text) = call(&s, &key, "thread_start", json!({ "title": "Bir fazla", "task": "one more" })).await;
    assert!(error && text.contains("working already"), "{text}");
    assert_eq!(threads_of(&s, &parent).await.threads.len(), ids.len());

    // Stopping one frees its place and wakes nobody in the parent chat.
    let (status, _) = s.http("POST", &format!("/api/threads/{}/stop", ids[0]), None, &[]).await;
    assert_eq!(status, 204);
    let mut stopped = false;
    for _ in 0..100 {
        let t = threads_of(&s, &parent).await.threads.into_iter().find(|t| t.id == ids[0]).unwrap();
        if t.status == ThreadStatus::Stopped {
            stopped = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(stopped, "the thread ends as stopped");
    assert_eq!(s.http("POST", &format!("/api/threads/{}/stop", ids[0]), None, &[]).await.0, 404, "a thread that ended cannot be stopped again");
    assert_eq!(s.http("POST", "/api/threads/nope/stop", None, &[]).await.0, 404);
    let (error, text) = call(&s, &key, "thread_start", json!({ "title": "Yerine", "task": "slowest again" })).await;
    assert!(!error, "{text}");
    for id in ids.iter().skip(1) {
        s.http("POST", &format!("/api/threads/{id}/stop"), None, &[]).await;
    }
    s.shutdown().await;
}
