//! A bot flags what it needed but could not find, or a note it saw contradicted; the same gap is counted, not
//! repeated; the person's answer becomes a note (the flagged note's words, for one flagged as wrong).
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::MemoryFlags;
use serde_json::json;
use server::notes::{self, Scope};

#[tokio::test]
async fn a_gap_a_bot_flags_is_answered_into_a_note() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let caller = server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() };
    let call = |args: serde_json::Value| server::tools::call(&s.app, &caller, "memory_flag", args);

    let said = call(json!({ "kind": "missing", "about": "Which carrier ships to Germany", "where": "https://example.com/shipping" })).await.unwrap();
    assert!(said.starts_with("Flagged"), "{said}");
    let said = call(json!({ "kind": "missing", "about": "which carrier ships to germany" })).await.unwrap();
    assert!(said.contains("counted again"), "{said}");
    assert!(call(json!({ "kind": "wrong", "about": "The office address" })).await.is_err(), "a wrong note needs its id");
    assert!(call(json!({ "kind": "missing", "about": "x", "where": "file:///etc/passwd" })).await.is_err());
    let (old, _) = notes::create(&s.app.hub, &row.owner, Scope::Bot(&row.bot.id), "Office in Kadıköy", false, "bot", None).await.unwrap();
    call(json!({ "kind": "wrong", "about": "The office address", "seen": "The site says Beşiktaş", "note": old.id })).await.unwrap();

    let (status, body) = s.http("GET", "/api/memory-flags", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let flags = serde_json::from_str::<MemoryFlags>(&body).unwrap().flags;
    assert_eq!(flags.len(), 2);
    let missing = flags.iter().find(|f| f.kind == "missing").unwrap();
    assert_eq!((missing.times, missing.source.as_deref()), (2, Some("https://example.com/shipping")));
    let wrong = flags.iter().find(|f| f.kind == "wrong").unwrap();
    assert_eq!(wrong.note_text.as_deref(), Some("Office in Kadıköy"));

    // Answered: a new note for the missing one, the flagged note's new words for the wrong one.
    for (flag, text) in [(&missing.id, "DHL ships to Germany"), (&wrong.id, "Office in Beşiktaş")] {
        let (status, body) = s.http("POST", &format!("/api/memory-flags/{flag}/answer"), Some(&json!({ "text": text }).to_string()), &[]).await;
        assert_eq!(status, 204, "{body}");
    }
    let kept: Vec<String> = notes::list(&s.app.hub.read, &row.owner, Scope::Bot(&row.bot.id)).await.unwrap().notes.into_iter().map(|n| n.text).collect();
    assert!(kept.contains(&"DHL ships to Germany".to_owned()), "{kept:?}");
    assert!(kept.contains(&"Office in Beşiktaş".to_owned()) && !kept.contains(&"Office in Kadıköy".to_owned()), "{kept:?}");
    let (_, body) = s.http("GET", "/api/memory-flags", None, &[]).await;
    assert!(serde_json::from_str::<MemoryFlags>(&body).unwrap().flags.is_empty());

    // Dismissed, and an answered one cannot be answered again.
    call(json!({ "kind": "missing", "about": "The VAT number" })).await.unwrap();
    let (_, body) = s.http("GET", "/api/memory-flags", None, &[]).await;
    let id = serde_json::from_str::<MemoryFlags>(&body).unwrap().flags[0].id.clone();
    assert_eq!(s.http("POST", &format!("/api/memory-flags/{id}/dismiss"), None, &[]).await.0, 204);
    assert_eq!(s.http("POST", &format!("/api/memory-flags/{id}/answer"), Some(r#"{"text":"x"}"#), &[]).await.0, 404);

    // An answer that cannot be kept leaves the flag open; two answers at once write one note.
    call(json!({ "kind": "missing", "about": "The tax office" })).await.unwrap();
    let (_, body) = s.http("GET", "/api/memory-flags", None, &[]).await;
    let id = serde_json::from_str::<MemoryFlags>(&body).unwrap().flags[0].id.clone();
    let path = format!("/api/memory-flags/{id}/answer");
    assert!(s.http("POST", &path, Some(r#"{"text":"  "}"#), &[]).await.0 >= 400);
    let (_, body) = s.http("GET", "/api/memory-flags", None, &[]).await;
    assert_eq!(serde_json::from_str::<MemoryFlags>(&body).unwrap().flags.len(), 1, "still open");
    let answer = r#"{"text":"Kadıköy tax office"}"#;
    let (a, b) = tokio::join!(s.http("POST", &path, Some(answer), &[]), s.http("POST", &path, Some(answer), &[]));
    let mut statuses = [a.0, b.0];
    statuses.sort_unstable();
    assert_eq!(statuses, [204, 404]);
    let kept = notes::list(&s.app.hub.read, &row.owner, Scope::Bot(&row.bot.id)).await.unwrap().notes;
    assert_eq!(kept.iter().filter(|n| n.text == "Kadıköy tax office").count(), 1);
    s.shutdown().await;
}
