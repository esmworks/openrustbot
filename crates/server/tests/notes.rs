//! Notes: the person's screen (API) and the agent's tools, who sees which note, search with Turkish endings, and
//! the budget of notes that are always given.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};

async fn call(s: &Server, key: &str, tool: &str, args: Value) -> (bool, String) {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    let auth = format!("Bearer {key}");
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
    assert_eq!(status, 200, "{text}");
    let r: Value = serde_json::from_str(&text).unwrap();
    (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
}

fn id_in(said: &str) -> String {
    said.trim_end_matches('.').rsplit(' ').next().unwrap().to_owned()
}

#[tokio::test]
async fn the_person_keeps_notes_within_the_budget() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;

    let (status, body) = s.http("POST", "/api/notes", Some(&json!({ "text": "  Ada çayı şekersiz içer. ", "essential": true }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let note: protocol::Note = serde_json::from_str(&body).unwrap();
    assert_eq!((note.text.as_str(), note.essential, note.bot.as_deref()), ("Ada çayı şekersiz içer.", true, None));
    // The same text again is the same note.
    let (_, again) = s.http("POST", "/api/notes", Some(&json!({ "text": "Ada çayı şekersiz içer." }).to_string()), &[]).await;
    assert_eq!(serde_json::from_str::<protocol::Note>(&again).unwrap().id, note.id);

    let (status, _) = s.http("POST", "/api/notes", Some(&json!({ "text": "   " }).to_string()), &[]).await;
    assert_eq!(status, 400);
    let big = "x".repeat(1960);
    for _ in 0..2 {
        let (status, _) = s.http("POST", "/api/notes", Some(&json!({ "text": format!("{big}{}", server::new_id()), "essential": true }).to_string()), &[]).await;
        assert_eq!(status, 200);
    }
    let (status, body) = s.http("POST", "/api/notes", Some(&json!({ "text": "z".repeat(100), "essential": true }).to_string()), &[]).await;
    assert_eq!(status, 400, "the person's budget is 4096 bytes: {body}");
    // Searchable notes have no budget.
    let (status, _) = s.http("POST", "/api/notes", Some(&json!({ "text": "one more searchable" }).to_string()), &[]).await;
    assert_eq!(status, 200);
    let (_, body) = s.http("POST", "/api/notes", Some(&json!({ "text": "one more searchable", "essential": true }).to_string()), &[]).await;
    assert!(serde_json::from_str::<protocol::Note>(&body).unwrap().essential, "saving it again as always given marks it");
    let (_, body) = s.http("PATCH", "/api/notes/x", Some(&json!({ "essential": false }).to_string()), &[]).await;
    assert!(body.contains("No such note"), "{body}");

    let (_, body) = s.http("GET", "/api/notes", None, &[]).await;
    let list: protocol::Notes = serde_json::from_str(&body).unwrap();
    assert_eq!(list.notes.len(), 4);
    assert!(list.notes.iter().all(|n| n.essential), "{:?}", list.notes);
    assert!(list.essential_bytes <= list.essential_budget);

    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/notes"), Some(&json!({ "text": "Raporlar cuma günleri gider.", "essential": true }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let bot_note: protocol::Note = serde_json::from_str(&body).unwrap();
    assert_eq!(bot_note.bot.as_deref(), Some(bot.as_str()));
    let context = server::notes::context(&s.app.hub.read, &s.app.owner.id, &bot).await.unwrap().unwrap();
    assert!(context.contains("Raporlar cuma") && context.contains("Ada çayı"), "{context}");

    let (status, body) = s.http("PATCH", &format!("/api/notes/{}", bot_note.id), Some(&json!({ "essential": false }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let context = server::notes::context(&s.app.hub.read, &s.app.owner.id, &bot).await.unwrap().unwrap();
    assert!(!context.contains("Raporlar cuma"));
    assert_eq!(s.http("DELETE", &format!("/api/notes/{}", bot_note.id), None, &[]).await.0, 204);
    assert_eq!(s.http("DELETE", &format!("/api/notes/{}", bot_note.id), None, &[]).await.0, 404);
    assert_eq!(s.http("GET", "/api/bots/nope/notes", None, &[]).await.0, 404);
    s.shutdown().await;
}

#[tokio::test]
async fn agents_write_find_and_forget_notes_they_may_see() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let other = s.app.hub.create_bot(&row.owner, &protocol::CreateBot { name: "Ada".into(), ..Default::default() }, "script").await.unwrap();
    let caller = |chat: &str, bot: &str| server::mcp::Caller { chat: chat.into(), bot: bot.into(), person: row.owner.clone() };
    let first = s.app.mcp_keys.issue(caller(&chat, &row.bot.id));
    let second = s.app.mcp_keys.issue(caller(&other.chat.id, &other.bot.id));

    let (failed, said) = call(&s, &first, "memory_write", json!({ "text": "Raporlar cuma günleri İZMİR şubesine gider." })).await;
    assert!(!failed, "{said}");
    let report = id_in(&said);
    let (failed, said) = call(&s, &first, "memory_write", json!({ "text": "Kişi kısa yanıtları sever.", "about": "person" })).await;
    assert!(!failed, "{said}");
    let (_, said) = call(&s, &second, "memory_write", json!({ "text": "Ada'nın raporları pazartesi." })).await;
    let others = id_in(&said);

    // Another ending of the same word, and the dotted capital İ, find the note.
    let (_, found) = call(&s, &first, "memory_search", json!({ "query": "raporları izmir" })).await;
    assert!(found.contains(&report), "{found}");
    assert!(!found.contains(&others), "another bot's note: {found}");
    // Short words match whole only; longer ones also by their stem.
    let (_, found) = call(&s, &first, "memory_search", json!({ "query": "yanıt" })).await;
    assert_eq!(found, "No notes match.");
    let (_, found) = call(&s, &first, "memory_search", json!({ "query": "yanıtlar" })).await;
    assert!(found.contains("kısa yanıtları") && found.contains("about the person"), "{found}");
    // The person's notes are seen by all their bots.
    let (_, found) = call(&s, &second, "memory_search", json!({ "query": "yanıtları" })).await;
    assert!(found.contains("kısa yanıtları"), "{found}");
    let (_, found) = call(&s, &first, "memory_search", json!({ "query": "zzzz" })).await;
    assert_eq!(found, "No notes match.");
    // Written without spaces: a word inside is found, and only with its letters side by side.
    let (failed, said) = call(&s, &first, "memory_write", json!({ "text": "東京支店の売上報告は毎週金曜日" })).await;
    assert!(!failed, "{said}");
    let (_, found) = call(&s, &first, "memory_search", json!({ "query": "売上" })).await;
    assert!(found.contains("東京支店"), "{found}");
    let (_, found) = call(&s, &first, "memory_search", json!({ "query": "上売" })).await;
    assert_eq!(found, "No notes match.");

    let (failed, said) = call(&s, &first, "memory_write", json!({ "id": report, "text": "Raporlar perşembe gider." })).await;
    assert!(!failed, "{said}");
    let (_, found) = call(&s, &first, "memory_search", json!({ "query": "perşembe" })).await;
    assert!(found.contains(&report), "{found}");
    let (_, found) = call(&s, &first, "memory_search", json!({ "query": "cuma" })).await;
    assert_eq!(found, "No notes match.", "the old text is gone from the index");

    let (failed, _) = call(&s, &first, "memory_forget", json!({ "id": others })).await;
    assert!(failed, "a bot cannot forget another bot's note");
    let (failed, _) = call(&s, &first, "memory_write", json!({ "id": others, "text": "x" })).await;
    assert!(failed, "nor change it");
    let (failed, said) = call(&s, &first, "memory_forget", json!({ "id": report })).await;
    assert!(!failed, "{said}");
    let (_, found) = call(&s, &first, "memory_search", json!({ "query": "perşembe" })).await;
    assert_eq!(found, "No notes match.");

    // Agents write searchable notes, unless they ask for one given always, within its small budget.
    let (_, body) = s.http("GET", &format!("/api/bots/{}/notes", other.bot.id), None, &[]).await;
    let list: protocol::Notes = serde_json::from_str(&body).unwrap();
    assert_eq!(list.notes.len(), 1);
    assert!(!list.notes[0].essential && list.notes[0].origin == "bot");
    let (failed, said) = call(&s, &second, "memory_write", json!({ "text": "Ada'ya hep 'siz' diye hitap et.", "always": true })).await;
    assert!(!failed, "{said}");
    let (_, body) = s.http("GET", &format!("/api/bots/{}/notes", other.bot.id), None, &[]).await;
    let list: protocol::Notes = serde_json::from_str(&body).unwrap();
    assert!(list.notes.iter().any(|n| n.essential && n.text.contains("siz")), "{list:?}");
    let mut refused = None;
    for i in 0..6 {
        let (failed, said) = call(&s, &second, "memory_write", json!({ "text": format!("{i}{}", "x".repeat(1990)), "always": true })).await;
        if failed {
            refused = Some(said);
            break;
        }
    }
    assert!(refused.is_some(), "the budget of notes given always holds");
    s.shutdown().await;
}

async fn listed(s: &Server, key: &str) -> Vec<String> {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    let (_, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    let r: Value = serde_json::from_str(&text).unwrap();
    r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_owned()).collect()
}

#[tokio::test]
async fn every_bot_keeps_its_notes_even_when_an_older_app_asks_to_turn_memory_off() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let (status, body) = s.http("PATCH", &format!("/api/bots/{}", row.bot.id), Some(&json!({ "memory": false }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(listed(&s, &key).await.contains(&"memory_write".to_owned()));
    let (failed, said) = call(&s, &key, "memory_write", json!({ "text": "Ada çayı şekersiz içer.", "about": "person" })).await;
    assert!(!failed, "{said}");
    s.shutdown().await;
}

async fn bot_notes(s: &Server, bot: &str) -> Vec<protocol::Note> {
    let (_, body) = s.http("GET", &format!("/api/bots/{bot}/notes"), None, &[]).await;
    serde_json::from_str::<protocol::Notes>(&body).unwrap().notes
}

/// Stops the turn that goes on in `chat` and waits for the message it ends with. A `slowest` turn goes on for as long as
/// a test needs it to; written to its end it took five minutes.
async fn stop_turn(s: &Server, feed: &mut Feed, chat: &str) {
    s.app.runners.stop(chat).await;
    feed.until_bot_message().await;
}

/// Waits until a turn starts in `chat`.
async fn turn_started(feed: &mut Feed, chat: &str) {
    loop {
        if let protocol::ServerMsg::TurnStarted { chat: c, .. } = feed.next().await
            && c == chat
        {
            return;
        }
    }
}

#[tokio::test]
async fn a_note_a_bot_writes_keeps_the_message_it_learned_it_from_and_search_tells_what_it_said_before() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bot = row.bot.id.clone();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: row.owner.clone() });
    let mut feed = s.connect(None).await;

    // Written while the person's message is being answered, it keeps that message.
    let first = s.send(&chat, "n1", "slowest: faturalar ayın beşinde kesilir.").await;
    turn_started(&mut feed, &chat).await;
    let (_, said) = call(&s, &key, "memory_write", json!({ "text": "Faturalar ayın 5'inde kesilir." })).await;
    let id = id_in(&said);
    let note = bot_notes(&s, &bot).await.into_iter().find(|n| n.id == id).unwrap();
    let source = note.source.expect("it keeps where it was learned");
    assert_eq!((source.chat.as_str(), source.message.as_str()), (chat.as_str(), first.message.id.as_str()));
    stop_turn(&s, &mut feed, &chat).await;

    // Written with no person's turn running (a follow-up, a routine, work coming back), it keeps none.
    let (_, said) = call(&s, &key, "memory_write", json!({ "text": "Ofisin kapısı 9'da açılır." })).await;
    let other = id_in(&said);
    assert!(bot_notes(&s, &bot).await.into_iter().find(|n| n.id == other).unwrap().source.is_none());

    // A change learned later points at the later message, and search tells what the note said before.
    let second = s.send(&chat, "n2", "slowest: artık ayın onunda kesiliyor.").await;
    turn_started(&mut feed, &chat).await;
    let (error, said) = call(&s, &key, "memory_write", json!({ "id": id, "text": "Faturalar ayın 10'unda kesilir." })).await;
    assert!(!error, "{said}");
    let note = bot_notes(&s, &bot).await.into_iter().find(|n| n.id == id).unwrap();
    assert_eq!(note.source.unwrap().message, second.message.id);
    let (_, found) = call(&s, &key, "memory_search", json!({ "query": "faturalar" })).await;
    assert!(found.contains("learned ") && found.contains("It said before: Faturalar ayın 5'inde kesilir."), "{found}");
    stop_turn(&s, &mut feed, &chat).await;

    // Rewritten where no person's message says why, it no longer points at the old message.
    let (error, said) = call(&s, &key, "memory_write", json!({ "id": id, "text": "Faturalar ayın 11'inde kesilir." })).await;
    assert!(!error, "{said}");
    assert!(bot_notes(&s, &bot).await.into_iter().find(|n| n.id == id).unwrap().source.is_none());

    // Once the person rewrites it, it is theirs: no source, and the bot is not told what they took out.
    let (status, body) = s.http("PATCH", &format!("/api/notes/{id}"), Some(&json!({ "text": "Faturalar ayın 15'inde kesilir." }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let note = bot_notes(&s, &bot).await.into_iter().find(|n| n.id == id).unwrap();
    assert!(note.source.is_none());
    let (_, found) = call(&s, &key, "memory_search", json!({ "query": "faturalar" })).await;
    assert!(!found.contains("It said before"), "{found}");

    // The person's own note keeps none.
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/notes"), Some(&json!({ "text": "Ofis Bornova'da." }).to_string()), &[]).await;
    let theirs: protocol::Note = serde_json::from_str(&body).unwrap();
    assert!(theirs.source.is_none());
    s.shutdown().await;
}

#[tokio::test]
async fn the_notes_go_with_a_turn_once_and_again_when_they_change_without_starting_the_agent_again() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    let answer = async |feed: &mut Feed, n: &str, text: &str| {
        s.send(&chat, n, text).await;
        text_of(&feed.until_bot_message().await.1)
    };
    // Without notes or a profile, nothing is told.
    let first = answer(&mut feed, "n0", "hello").await;
    assert!(!first.contains("<notes_you_keep>"), "{first}");
    let (status, body) = s.http("POST", "/api/notes", Some(&json!({ "text": "Ada drinks tea without sugar.", "essential": true }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let note: protocol::Note = serde_json::from_str(&body).unwrap();
    let told = answer(&mut feed, "n1", "what do I drink").await;
    assert!(told.contains("<notes_you_keep>") && told.contains("Ada drinks tea without sugar."), "{told}");
    let again = answer(&mut feed, "n2", "and now").await;
    assert!(!again.contains("<notes_you_keep>"), "seen as it is: {again}");
    let (status, _) = s.http("PATCH", &format!("/api/notes/{}", note.id), Some(&json!({ "text": "Ada drinks coffee." }).to_string()), &[]).await;
    assert_eq!(status, 200);
    let changed = answer(&mut feed, "n3", "and now").await;
    assert!(changed.contains("Ada drinks coffee.") && !changed.contains("tea"), "{changed}");
    // Forgotten, the session is told it keeps none.
    let (status, _) = s.http("DELETE", &format!("/api/notes/{}", note.id), None, &[]).await;
    assert_eq!(status, 204);
    let gone = answer(&mut feed, "n4", "and now").await;
    assert!(gone.contains("<notes_you_keep>") && gone.contains("no notes"), "{gone}");
    let quiet = answer(&mut feed, "n5", "and now").await;
    assert!(!quiet.contains("<notes_you_keep>"), "{quiet}");
}

#[tokio::test]
async fn a_note_that_fits_the_message_goes_with_the_turn_once_without_the_bot_searching() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    let answer = async |feed: &mut Feed, n: &str, text: &str| {
        s.send(&chat, n, text).await;
        text_of(&feed.until_bot_message().await.1)
    };
    let (status, body) = s.http("POST", "/api/notes", Some(&json!({ "text": "Dana wants every invoice as a PDF." }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let unrelated = answer(&mut feed, "r0", "what is the weather").await;
    assert!(!unrelated.contains("<notes_that_may_help>"), "{unrelated}");
    let fits = answer(&mut feed, "r1", "write Dana's invoices for March").await;
    assert!(fits.contains("<notes_that_may_help>") && fits.contains("Dana wants every invoice as a PDF."), "{fits}");
    // The session has it now: it is not handed again.
    let again = answer(&mut feed, "r2", "and the invoices for April").await;
    assert!(!again.contains("<notes_that_may_help>"), "{again}");
}
