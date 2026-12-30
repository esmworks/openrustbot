//! A bot's instructions taken from a document: read when given, its changed text waiting for a yes and the person
//! told, taken or turned down, and the instructions kept from other changes while it is given.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::json;
use std::sync::{Arc, Mutex};

/// Serves the text in `doc` at `/BOT.md` on this computer; gives its address.
async fn serve(doc: Arc<Mutex<String>>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let app = axum::Router::new().route("/BOT.md", axum::routing::get(move || {
        let doc = doc.clone();
        async move { doc.lock().unwrap().clone() }
    }));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://127.0.0.1:{port}/BOT.md")
}

async fn patch(s: &Server, bot: &str, change: serde_json::Value) -> (u16, String) {
    s.http("PATCH", &format!("/api/bots/{bot}"), Some(&change.to_string()), &[]).await
}

async fn post(s: &Server, bot: &str, what: &str, body: Option<serde_json::Value>) -> (u16, protocol::Bot) {
    let (status, text) = s.http("POST", &format!("/api/bots/{bot}/instructions/{what}"), body.map(|b| b.to_string()).as_deref(), &[]).await;
    (status, serde_json::from_str(&text).unwrap_or_default())
}

#[tokio::test]
async fn a_documents_changed_text_waits_for_a_yes_before_the_bot_follows_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let doc = Arc::new(Mutex::new("Kısa yaz.\n".to_owned()));
    let url = serve(doc.clone()).await;

    for refused in ["http://example.com/BOT.md", "BOT.md"] {
        assert_eq!(patch(&s, &bot, json!({ "instructionsUrl": refused })).await.0, 400, "{refused}");
    }
    let (status, body) = patch(&s, &bot, json!({ "instructionsUrl": url })).await;
    assert_eq!(status, 200, "{body}");
    let given: protocol::Bot = serde_json::from_str(&body).unwrap();
    let read = given.instructions_doc.clone().unwrap();
    assert!(read.checked_at.is_some() && read.error.is_none(), "{read:?}");
    assert_eq!(read.pending.as_deref(), Some("Kısa yaz."), "read at once; the bot does not follow it yet");
    assert_eq!(given.instructions, None);
    let notes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE chat = ? AND author_kind = 'system'").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(notes, 1, "the person is told in the bot's chat");

    // Written instructions are refused while a document gives them.
    assert_eq!(patch(&s, &bot, json!({ "instructions": "Uzun yaz." })).await.0, 400);

    // Taken only as the text the person saw.
    assert_eq!(post(&s, &bot, "accept", Some(json!({ "expected": "Başka" }))).await.0, 409);
    let (status, taken) = post(&s, &bot, "accept", Some(json!({ "expected": "Kısa yaz." }))).await;
    assert_eq!(status, 200);
    assert_eq!((taken.instructions.as_deref(), taken.instructions_doc.unwrap().pending), (Some("Kısa yaz."), None));
    let (_, again) = post(&s, &bot, "check", None).await;
    assert_eq!(again.instructions_doc.unwrap().pending, None, "what it follows already waits for nothing");

    // A change turned down is not asked about again; a later one is.
    *doc.lock().unwrap() = "Uzun yaz.".into();
    let (_, read) = post(&s, &bot, "check", None).await;
    assert_eq!(read.instructions_doc.unwrap().pending.as_deref(), Some("Uzun yaz."));
    let (status, declined) = post(&s, &bot, "decline", Some(json!({ "expected": "Uzun yaz." }))).await;
    assert_eq!((status, declined.instructions.as_deref()), (200, Some("Kısa yaz.")));
    let (_, read) = post(&s, &bot, "check", None).await;
    assert_eq!(read.instructions_doc.unwrap().pending, None);
    *doc.lock().unwrap() = "Orta yaz.".into();
    let (_, read) = post(&s, &bot, "check", None).await;
    assert_eq!(read.instructions_doc.unwrap().pending.as_deref(), Some("Orta yaz."));

    // As long as instructions may be, counted in characters, not bytes; one more is too long.
    let longest = "ş".repeat(32_000);
    *doc.lock().unwrap() = longest.clone();
    let (_, read) = post(&s, &bot, "check", None).await;
    let doc_state = read.instructions_doc.unwrap();
    assert_eq!((doc_state.error, doc_state.pending == Some(longest.clone())), (None, true));
    *doc.lock().unwrap() = "ş".repeat(32_001);
    let (_, read) = post(&s, &bot, "check", None).await;
    let doc_state = read.instructions_doc.unwrap();
    assert!(doc_state.error.unwrap().contains("longer than"), "too long to be instructions");
    assert!(doc_state.pending == Some(longest), "what waited still waits");

    // Without the document, the instructions are written on the page again.
    let (status, body) = patch(&s, &bot, json!({ "instructionsUrl": "", "instructions": "Uzun yaz." })).await;
    assert_eq!(status, 200, "{body}");
    let unlinked: protocol::Bot = serde_json::from_str(&body).unwrap();
    assert_eq!((unlinked.instructions_doc, unlinked.instructions.as_deref()), (None, Some("Uzun yaz.")));
    s.shutdown().await;
}

#[tokio::test]
async fn instructions_written_on_the_page_are_as_long_as_a_documents() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (longest, longer) = ("ş".repeat(32_000), "ş".repeat(32_001));

    let (status, body) = patch(&s, &bot, json!({ "instructions": longest })).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = patch(&s, &bot, json!({ "instructions": longer })).await;
    assert!(status == 400 && body.contains("at most 32000 characters"), "{status}: {body}");
    assert!(s.app.hub.bot(&bot).await.unwrap().unwrap().1.instructions == Some(longest.clone()), "the refused text changed nothing");

    for (instructions, expected) in [(longest, 200), (longer, 400)] {
        let made = json!({ "name": "Uzun", "instructions": instructions }).to_string();
        assert_eq!(s.http("POST", "/api/bots", Some(&made), &[]).await.0, expected);
    }
    s.shutdown().await;
}

#[tokio::test]
async fn a_read_that_ends_after_the_address_changed_keeps_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    // A document that answers only once let go, so the address can change while it is read; each reading says
    // something new.
    let (asked, go) = (Arc::new(tokio::sync::Notify::new()), Arc::new(tokio::sync::Notify::new()));
    let reads = Arc::new(Mutex::new(0));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://127.0.0.1:{}/BOT.md", listener.local_addr().unwrap().port());
    let (a, g, r) = (asked.clone(), go.clone(), reads.clone());
    let slow = axum::Router::new().route("/BOT.md", axum::routing::get(move || {
        let (a, g, r) = (a.clone(), g.clone(), r.clone());
        async move {
            a.notify_one();
            g.notified().await;
            let mut n = r.lock().unwrap();
            *n += 1;
            format!("Belge {n}.")
        }
    }));
    tokio::spawn(async move { axum::serve(listener, slow).await.unwrap() });

    // Given, it is read at once.
    go.notify_one();
    let (status, body) = patch(&s, &bot, json!({ "instructionsUrl": url })).await;
    assert_eq!(status, 200, "{body}");
    asked.notified().await;

    let app = s.app.clone();
    let reading = tokio::spawn({
        let bot = bot.clone();
        async move { server::instructions_doc::check(&app, &bot).await }
    });
    asked.notified().await;
    let (status, body) = patch(&s, &bot, json!({ "instructionsUrl": "" })).await;
    assert_eq!(status, 200, "{body}");
    go.notify_one();
    assert!(reading.await.unwrap().unwrap().is_none(), "the read is about an address the bot no longer has");

    assert_eq!(*reads.lock().unwrap(), 2);
    assert_eq!(s.app.hub.bot(&bot).await.unwrap().unwrap().1.instructions_doc, None);
    let pending: Option<String> = sqlx::query_scalar("SELECT instructions_pending FROM bots WHERE id = ?").bind(&bot).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(pending, None, "nothing from the old document waits");
    let notes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE chat = ? AND author_kind = 'system'").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(notes, 1, "told of the first reading only");
    s.shutdown().await;
}

#[tokio::test]
async fn a_text_that_came_while_the_person_looked_at_another_is_not_turned_down_unseen() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let doc = Arc::new(Mutex::new("Kısa yaz.".to_owned()));
    let url = serve(doc.clone()).await;
    assert_eq!(patch(&s, &bot, json!({ "instructionsUrl": url })).await.0, 200);

    // The person looks at "Kısa yaz."; the document changes before they say no.
    *doc.lock().unwrap() = "Uzun yaz.".into();
    let (_, read) = post(&s, &bot, "check", None).await;
    assert_eq!(read.instructions_doc.unwrap().pending.as_deref(), Some("Uzun yaz."));
    assert_eq!(post(&s, &bot, "decline", Some(json!({ "expected": "Kısa yaz." }))).await.0, 409);
    let (_, read) = post(&s, &bot, "check", None).await;
    assert_eq!(read.instructions_doc.unwrap().pending.as_deref(), Some("Uzun yaz."), "the newer text is still asked about");

    // An app made before the text was sent asks with no body, and is still heard.
    let (status, _) = s.http("POST", &format!("/api/bots/{bot}/instructions/decline"), None, &[("Content-Type", "")]).await;
    assert_eq!(status, 200);
    let (_, read) = post(&s, &bot, "check", None).await;
    assert_eq!(read.instructions_doc.unwrap().pending, None);
    s.shutdown().await;
}
