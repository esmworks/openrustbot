//! What bots remember beyond keywords: search by meaning through the person's own embeddings provider (played by a
//! small server), notes that run out, and a bot going over a chat to update its notes without touching what the
//! person wrote or pinned.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use common::*;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct Fake {
    /// The authorization header, the model and the number of texts of each request.
    asked: Vec<(String, String, usize)>,
    failing: bool,
}

/// Texts about cars and about food point two ways; anything else a third, so words do not decide.
fn vector(text: &str) -> Vec<f64> {
    let t = text.to_lowercase();
    if ["vehicle", "automobile", "tyre"].iter().any(|w| t.contains(w)) {
        vec![1.0, 0.0, 0.0]
    } else if ["pasta", "dinner"].iter().any(|w| t.contains(w)) {
        vec![0.0, 1.0, 0.0]
    } else {
        vec![0.0, 0.0, 1.0]
    }
}

async fn embeddings(State(fake): State<Arc<Mutex<Fake>>>, headers: HeaderMap, Json(body): Json<Value>) -> Result<Json<Value>, StatusCode> {
    let inputs: Vec<String> = body["input"].as_array().unwrap().iter().map(|t| t.as_str().unwrap().to_owned()).collect();
    let mut f = fake.lock().unwrap();
    let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    f.asked.push((auth, body["model"].as_str().unwrap_or_default().to_owned(), inputs.len()));
    if f.failing {
        return Err(StatusCode::INTERNAL_SERVER_ERROR);
    }
    // Out of order on purpose: the server reads the `index`.
    let data: Vec<Value> = inputs.iter().enumerate().rev().map(|(i, t)| json!({ "index": i, "embedding": vector(t) })).collect();
    Ok(Json(json!({ "data": data })))
}

async fn fake_provider() -> (String, Arc<Mutex<Fake>>) {
    let fake = Arc::new(Mutex::new(Fake::default()));
    let router = Router::new().route("/v1/embeddings", post(embeddings)).with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{addr}/v1"), fake)
}

async fn call(s: &Server, key: &str, tool: &str, args: Value) -> (bool, String) {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert_eq!(status, 200, "{text}");
    let r: Value = serde_json::from_str(&text).unwrap();
    (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
}

fn id_in(said: &str) -> String {
    said.trim_end_matches('.').rsplit(' ').next().unwrap().to_owned()
}

/// A bot's key to the tools, for the first chat.
async fn agent(s: &Server) -> (String, String, String) {
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    (key, chat, row.bot.id)
}

async fn notes_of(s: &Server, path: &str) -> protocol::Notes {
    let (status, body) = s.http("GET", path, None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn choose_model(s: &Server, base: &str) {
    let (status, body) = s.http("PUT", "/api/providers/custom", Some(&json!({ "key": "own-key", "baseUrl": base }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = s.http("PATCH", "/api/memory", Some(&json!({ "embeddings": "custom/embed-1" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
}

#[tokio::test]
async fn search_finds_a_note_that_shares_no_word_with_the_question() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, _, _) = agent(&s).await;
    let (base, fake) = fake_provider().await;
    choose_model(&s, &base).await;

    let (_, said) = call(&s, &key, "memory_write", json!({ "text": "The vehicle needs new tyres before winter." })).await;
    let car = id_in(&said);
    call(&s, &key, "memory_write", json!({ "text": "Pasta is the usual dinner on Fridays." })).await;
    call(&s, &key, "memory_write", json!({ "text": "Reports go out on Mondays." })).await;

    let (_, found) = call(&s, &key, "memory_search", json!({ "query": "automobile repair" })).await;
    assert!(found.contains(&car), "{found}");
    assert!(!found.contains("Pasta") && !found.contains("Reports"), "only the near meaning: {found}");
    {
        let f = fake.lock().unwrap();
        assert!(f.asked.iter().all(|(auth, model, n)| auth == "Bearer own-key" && model == "embed-1" && *n <= 16), "{:?}", f.asked);
    }
    // A word in common still finds it, and ranks above a note that only means the same.
    let (_, found) = call(&s, &key, "memory_search", json!({ "query": "Reports vehicle", "limit": 2 })).await;
    assert!(found.contains("Reports") && found.contains(&car), "{found}");
    // Searching marked what it returned.
    let used: Option<i64> = sqlx::query_scalar("SELECT used_at FROM notes WHERE id = ?").bind(&car).fetch_one(&s.app.hub.read).await.unwrap();
    assert!(used.is_some());
    // The note's text is changed: its old vector is not used for the new text.
    call(&s, &key, "memory_write", json!({ "id": car, "text": "Dentist on Thursday." })).await;
    let (_, found) = call(&s, &key, "memory_search", json!({ "query": "automobile repair" })).await;
    assert_eq!(found, "No notes match.", "{found}");
    s.shutdown().await;
}

#[tokio::test]
async fn search_uses_keywords_when_meaning_is_off_or_the_provider_fails() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, _, _) = agent(&s).await;
    let (base, fake) = fake_provider().await;
    call(&s, &key, "memory_write", json!({ "text": "The vehicle needs new tyres before winter." })).await;

    // Off by default: the provider is never asked, and a question with no shared word finds nothing.
    let (_, found) = call(&s, &key, "memory_search", json!({ "query": "automobile" })).await;
    assert_eq!(found, "No notes match.");
    let (_, found) = call(&s, &key, "memory_search", json!({ "query": "tyres" })).await;
    assert!(found.contains("vehicle"), "{found}");
    assert!(fake.lock().unwrap().asked.is_empty());

    choose_model(&s, &base).await;
    fake.lock().unwrap().failing = true;
    let (failed, found) = call(&s, &key, "memory_search", json!({ "query": "tyres" })).await;
    assert!(!failed && found.contains("vehicle"), "keywords carry on when the provider fails: {found}");
    assert!(!fake.lock().unwrap().asked.is_empty());

    // A model that cannot serve embeddings, or a choice of review that does not exist, is refused.
    for body in [json!({ "embeddings": "anthropic/claude" }), json!({ "embeddings": "nowhere/x" }), json!({ "reviewEvery": 7 })] {
        assert_eq!(s.http("PATCH", "/api/memory", Some(&body.to_string()), &[]).await.0, 400, "{body}");
    }
    let (_, body) = s.http("PATCH", "/api/memory", Some(&json!({ "embeddings": "" }).to_string()), &[]).await;
    let settings: protocol::MemorySettings = serde_json::from_str(&body).unwrap();
    assert_eq!((settings.embeddings.as_str(), settings.review_every), ("", 20));
    s.shutdown().await;
}

#[tokio::test]
async fn expired_notes_leave_the_prompt_and_search_but_stay_listed() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, _, bot) = agent(&s).await;

    let (failed, said) = call(&s, &key, "memory_write", json!({ "text": "Trip to Izmir.", "until": "2001-01-01" })).await;
    assert!(failed && said.contains("past"), "{said}");
    let (failed, said) = call(&s, &key, "memory_write", json!({ "text": "Trip to Izmir.", "until": "someday" })).await;
    assert!(failed, "{said}");
    let (failed, said) = call(&s, &key, "memory_write", json!({ "text": "Conference badge is blue.", "until": "2999-01-01" })).await;
    assert!(!failed, "{said}");
    let badge = id_in(&said);
    let list = notes_of(&s, &format!("/api/bots/{bot}/notes")).await;
    assert!(list.notes[0].expires_at.unwrap() > 32_000_000_000_000, "the end of 2999 in ms");

    // A pinned note of the person's, ended in two seconds.
    let (_, body) = s.http("POST", "/api/notes", Some(&json!({ "text": "Ada drinks tea without sugar.", "essential": true }).to_string()), &[]).await;
    let pinned: protocol::Note = serde_json::from_str(&body).unwrap();
    let soon = jiff::Timestamp::now().checked_add(jiff::SignedDuration::from_secs(2)).unwrap().to_string();
    let (failed, said) = call(&s, &key, "memory_write", json!({ "id": pinned.id, "text": "Ada drinks tea without sugar.", "until": soon })).await;
    assert!(!failed, "{said}");
    let owner = s.app.owner.id.clone();
    assert!(server::notes::context(&s.app.hub.read, &owner, &bot).await.unwrap().unwrap().contains("tea"));
    tokio::time::sleep(Duration::from_millis(3200)).await;
    assert!(server::notes::context(&s.app.hub.read, &owner, &bot).await.unwrap().is_none(), "the prompt leaves it out");
    let (_, found) = call(&s, &key, "memory_search", json!({ "query": "tea sugar" })).await;
    assert_eq!(found, "No notes match.");
    let list = notes_of(&s, "/api/notes").await;
    assert_eq!(list.notes.len(), 1, "still listed for the person");
    assert!(list.notes[0].expires_at.is_some() && list.essential_bytes == 0, "{list:?}");

    // The date can be taken off again; the note is back.
    let (failed, said) = call(&s, &key, "memory_write", json!({ "id": pinned.id, "text": "Ada drinks tea without sugar.", "until": "" })).await;
    assert!(!failed, "{said}");
    assert!(server::notes::context(&s.app.hub.read, &owner, &bot).await.unwrap().unwrap().contains("tea"));
    let (_, found) = call(&s, &key, "memory_search", json!({ "query": "badge" })).await;
    assert!(found.contains(&badge) && found.contains("until 2999"), "{found}");
    assert_eq!(s.http("DELETE", &format!("/api/notes/{}", pinned.id), None, &[]).await.0, 204);
    s.shutdown().await;
}

#[tokio::test]
async fn a_review_writes_notes_but_never_changes_what_the_person_wrote_or_pinned() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, chat, bot) = agent(&s).await;
    let mut feed = s.connect(None).await;

    let (_, body) = s.http("POST", "/api/notes", Some(&json!({ "text": "Ada prefers short answers." }).to_string()), &[]).await;
    let theirs: protocol::Note = serde_json::from_str(&body).unwrap();
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/notes"), Some(&json!({ "text": "Reports go out on Fridays.", "essential": true }).to_string()), &[]).await;
    let pinned: protocol::Note = serde_json::from_str(&body).unwrap();
    let (_, said) = call(&s, &key, "memory_write", json!({ "text": "Old guess about the office." })).await;
    let guess = id_in(&said);

    let (status, body) = s.http("PATCH", "/api/memory", Some(&json!({ "reviewEvery": 10 }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let op = |v: Value| format!("memory-op: {v}");
    let asks = [
        op(json!({ "op": "write", "about": "bot", "text": "The person wants weekly reports in Turkish.", "essential": true })),
        op(json!({ "op": "write", "about": "person", "text": "Ada lives in Izmir.", "from": 3 })),
        op(json!({ "op": "update", "id": theirs.id, "text": "Ada wants long answers." })),
        op(json!({ "op": "forget", "id": theirs.id })),
        op(json!({ "op": "update", "id": pinned.id, "text": "Reports never go out." })),
        op(json!({ "op": "forget", "id": pinned.id })),
        op(json!({ "op": "forget", "id": guess })),
        op(json!({ "op": "forget", "id": "no-such-note" })),
        op(json!({ "op": "skill", "name": "weekly-report", "description": "Writing the weekly report", "body": "1. Read the week's mail.\n2. Write it in Turkish." })),
        op(json!({ "op": "skill", "name": "second-skill", "description": "Only one is proposed", "body": "Nothing." })),
    ];
    for n in 0..10 {
        let text = asks.get(n).cloned().unwrap_or_else(|| format!("just talking {n}"));
        s.send(&chat, &format!("n{n}"), &text).await;
        let (_, reply) = feed.until_bot_message().await;
        assert_eq!(reply.chat, chat);
    }
    // The review runs beside the turns; wait for its note.
    let mut mine = vec![];
    for _ in 0..100 {
        mine = notes_of(&s, &format!("/api/bots/{bot}/notes")).await.notes;
        if mine.iter().any(|n| n.text.contains("weekly reports")) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let written = mine.iter().find(|n| n.text.contains("weekly reports")).expect("the review wrote a note");
    assert_eq!((written.origin.as_str(), written.essential), ("bot", false), "never pinned");
    let kept = mine.iter().find(|n| n.id == pinned.id).expect("the pinned note stays");
    assert_eq!((kept.text.as_str(), kept.essential, kept.origin.as_str()), ("Reports go out on Fridays.", true, "person"));
    assert!(!mine.iter().any(|n| n.id == guess), "a note a bot wrote is forgotten when the review says so");
    let person = notes_of(&s, "/api/notes").await.notes;
    let own = person.iter().find(|n| n.id == theirs.id).expect("the person's note stays");
    assert_eq!((own.text.as_str(), own.origin.as_str()), ("Ada prefers short answers.", "person"));
    let izmir = person.iter().find(|n| n.text == "Ada lives in Izmir." && n.origin == "bot").expect("the review wrote about the person");
    // The line it named is the third the review read, counted as the review counts them.
    let third: String = sqlx::query_scalar(
        "SELECT id FROM messages WHERE chat = ? AND text <> '' AND author_kind IN ('person', 'bot') ORDER BY created_at, rowid LIMIT 1 OFFSET 2",
    )
    .bind(&chat)
    .fetch_one(&s.app.hub.read)
    .await
    .unwrap();
    let source = izmir.source.clone().expect("it keeps the line it was learned from");
    assert_eq!((source.chat.as_str(), source.message.as_str()), (chat.as_str(), third.as_str()));
    assert!(written.source.is_none(), "a write that names no line keeps none");

    // A skill is only proposed, and one at most: the person decides.
    let mut proposed: Vec<protocol::SkillSuggestion> = vec![];
    for _ in 0..100 {
        let (_, body) = s.http("GET", "/api/skill-suggestions", None, &[]).await;
        proposed = serde_json::from_str(&body).unwrap();
        if !proposed.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(proposed.iter().map(|p| (p.name.as_str(), p.chat.as_deref())).collect::<Vec<_>>(), [("weekly-report", Some(chat.as_str()))]);
    assert!(proposed[0].body.contains("Write it in Turkish"));
    let (_, body) = s.http("GET", &format!("/api/bots/{bot}/skills"), None, &[]).await;
    assert!(!body.contains("weekly-report"), "not a skill before the person accepts it: {body}");

    // What was read is not read twice: the next ten turns have nothing in them to ask for.
    let reviewed: i64 = sqlx::query_scalar("SELECT reviewed_until FROM memory_reviews WHERE chat = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert!(reviewed > 0);
    s.shutdown().await;
}

#[tokio::test]
async fn a_review_runs_with_the_notes_given_and_the_skills_loaded_in_its_chat() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, chat, bot) = agent(&s).await;
    let skill = server::project_dir::bot_dir(dir.path(), &bot).join(".claude").join("skills").join("pdf");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(skill.join("SKILL.md"), "Make the PDF.").unwrap();
    let (_, body) = s.http("POST", "/api/notes", Some(&json!({ "text": "Invoices for Dana go out as PDF files." }).to_string()), &[]).await;
    let note: protocol::Note = serde_json::from_str(&body).unwrap();
    let (status, body) = s.http("PATCH", "/api/memory", Some(&json!({ "reviewEvery": 10 }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let mut feed = s.connect(None).await;
    s.send(&chat, "a", "write the invoices for Dana loadskill:pdf").await;
    feed.until_bot_message().await;
    let op = json!({ "op": "write", "about": "bot", "text": "Dana's invoices are numbered by year." });
    s.send(&chat, "b", &format!("no, number them by year memory-op: {op}")).await;
    feed.until_bot_message().await;
    for n in 0..8 {
        s.send(&chat, &format!("c{n}"), "ok").await;
        feed.until_bot_message().await;
    }
    // The load is kept with its chat, the note handed with the first turn counts as used, and the review that reads
    // both ends with its note written.
    let loaded: Option<String> = sqlx::query_scalar("SELECT chat FROM skill_loads WHERE skill = 'pdf'").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(loaded.as_deref(), Some(chat.as_str()));
    let used: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM note_uses WHERE note = ? AND chat = ?").bind(&note.id).bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(used, 1, "handed once, in this chat");
    let mut written = false;
    for _ in 0..100 {
        written = notes_of(&s, &format!("/api/bots/{bot}/notes")).await.notes.iter().any(|n| n.text == "Dana's invoices are numbered by year.");
        if written {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(written, "the review ran");
    s.shutdown().await;
}

#[tokio::test]
async fn a_review_writes_back_nothing_the_person_removed_and_no_fact_about_them_without_their_words() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, chat, bot) = agent(&s).await;
    // A note the bot wrote, which the person then forgot.
    let (_, said) = call(&s, &key, "memory_write", json!({ "text": "Reports go out on Mondays." })).await;
    let (status, _) = s.http("DELETE", &format!("/api/notes/{}", id_in(&said)), None, &[]).await;
    assert_eq!(status, 204);
    // Facts about the person a review wrote before: one changed with no words of theirs, one with them.
    let owner = s.app.owner.id.clone();
    let (tea, _) = server::notes::create(&s.app.hub, &owner, server::notes::Scope::Person, "Ada drinks tea.", false, "bot", None).await.unwrap();
    let (city, _) = server::notes::create(&s.app.hub, &owner, server::notes::Scope::Person, "Ada works in Bursa.", false, "bot", None).await.unwrap();
    let (status, body) = s.http("PATCH", "/api/memory", Some(&json!({ "reviewEvery": 10 }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let op = |v: Value| format!("memory-op: {v}");
    let asks = [
        op(json!({ "op": "write", "about": "bot", "text": "reports go out on mondays" })),
        op(json!({ "op": "write", "about": "person", "text": "Ada is vegetarian." })),
        op(json!({ "op": "write", "about": "person", "text": "Ada has a cat.", "from": 3, "quote": "a dog" })),
        op(json!({ "op": "write", "about": "person", "text": "Ada lives in Izmir.", "from": 7, "quote": "Ada lives in Izmir" })),
        op(json!({ "op": "write", "about": "bot", "text": "Reports go out on Fridays." })),
        op(json!({ "op": "update", "id": tea.id, "text": "Ada drinks coffee." })),
        op(json!({ "op": "update", "id": city.id, "text": "Ada works in Ankara.", "from": 13, "quote": "Ada works in Ankara" })),
    ];
    let mut feed = s.connect(None).await;
    for n in 0..10 {
        let text = asks.get(n).cloned().unwrap_or_else(|| format!("just talking {n}"));
        s.send(&chat, &format!("n{n}"), &text).await;
        feed.until_bot_message().await;
    }
    let mut mine = vec![];
    for _ in 0..100 {
        mine = notes_of(&s, &format!("/api/bots/{bot}/notes")).await.notes;
        if mine.iter().any(|n| n.text == "Reports go out on Fridays.") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let texts: Vec<&str> = mine.iter().map(|n| n.text.as_str()).collect();
    assert_eq!(texts, ["Reports go out on Fridays."], "the removed one is not back");
    // The review's last operation changes a note about the person; wait for it.
    let mut person: Vec<String> = vec![];
    for _ in 0..100 {
        person = notes_of(&s, "/api/notes").await.notes.into_iter().map(|n| n.text).collect();
        if person.iter().any(|t| t == "Ada works in Ankara.") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    person.sort();
    assert_eq!(
        person,
        ["Ada drinks tea.", "Ada lives in Izmir.", "Ada works in Ankara."],
        "only facts quoted from the person's own lines, written or changed"
    );
    s.shutdown().await;
}

#[tokio::test]
async fn a_short_chat_that_went_quiet_is_learned_from_without_reaching_the_count() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_key, chat, bot) = agent(&s).await;
    let (status, body) = s.http("PATCH", "/api/memory", Some(&json!({ "reviewEvery": 40 }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let mut feed = s.connect(None).await;
    let turns = server::memory_quiet::TURNS;
    for n in 0..turns {
        let text = if n == 0 { format!("memory-op: {}", json!({ "op": "write", "about": "bot", "text": "Invoices go to the finance folder." })) } else { format!("just talking {n}") };
        s.send(&chat, &format!("q{n}"), &text).await;
        feed.until_bot_message().await;
    }
    // Still being talked in: not yet.
    assert_eq!(server::memory_quiet::queue_quiet(&s.app).await.unwrap(), 0);
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    // Left more than a day ago, as a chat from before this way of reviewing: it waits for its count.
    let back = |ms: i64| sqlx::query("UPDATE messages SET created_at = created_at - ? WHERE chat = ?").bind(ms).bind(chat.clone());
    back(server::memory_quiet::RECENT_MS + 1).execute(&mut conn).await.unwrap();
    assert_eq!(server::memory_quiet::queue_quiet(&s.app).await.unwrap(), 0);
    back(-server::memory_quiet::RECENT_MS - 1 + server::memory_quiet::QUIET_MS + 1).execute(&mut conn).await.unwrap();
    assert_eq!(server::memory_quiet::queue_quiet(&s.app).await.unwrap(), 1);
    // Asked once: its turns are counted again from nought.
    assert_eq!(server::memory_quiet::queue_quiet(&s.app).await.unwrap(), 0);
    let mut texts = vec![];
    for _ in 0..100 {
        texts = notes_of(&s, &format!("/api/bots/{bot}/notes")).await.notes.into_iter().map(|n| n.text).collect::<Vec<_>>();
        if !texts.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(texts, ["Invoices go to the finance folder."]);
    s.shutdown().await;
}
