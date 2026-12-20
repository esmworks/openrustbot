//! The weekly tidy-up of a whole set of notes merges what repeats and forgets what is over, never touches the
//! person's own or pinned notes, deletes at most a share of the set, and leaves a set alone for a week after. The
//! script engine answers with the operations a note spells out as `tidy-op: {json}`.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use server::notes::{self, Reviewer, Scope};
use std::collections::HashMap;

#[tokio::test]
async fn a_set_of_notes_is_tidied_within_its_limits() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let (owner, bot) = (row.owner.clone(), row.bot.id.clone());
    let hub = &s.app.hub;
    let mut ids = vec![];
    for text in ["Ships on Fridays", "Releases go out on Friday", "Uses Postgres 14", "The office is in Kadıköy", "Old: the launch is in March", "Old: the logo is blue", "Old: Ali leads design"] {
        ids.push(notes::create(hub, &owner, Scope::Bot(&bot), text, false, "bot", None).await.unwrap().0.id);
    }
    let pinned = notes::create(hub, &owner, Scope::Bot(&bot), "Always answer in Turkish", true, "bot", None).await.unwrap().0.id;
    let ops = [
        format!(r#"{{"op":"merge","ids":["{}","{}"],"text":"Releases go out on Fridays"}}"#, ids[0], ids[1]),
        format!(r#"{{"op":"forget","id":"{}"}}"#, ids[4]),
        format!(r#"{{"op":"forget","id":"{}"}}"#, ids[5]),
        // Past the share of the set one tidy-up may delete (3 of 9: the merge took one, so this third forget is one too many).
        format!(r#"{{"op":"forget","id":"{}"}}"#, ids[6]),
        format!(r#"{{"op":"update","id":"{pinned}","text":"changed"}}"#),
    ];
    // The person's own note carries the operations, and is never changed itself.
    let theirs = notes::create(hub, &owner, Scope::Bot(&bot), &format!("tidy-op: {}", ops.join(" tidy-op: ")), false, "person", None).await.unwrap().0.id;

    let done = server::memory_tidy::run_all(&s.app).await.unwrap();
    assert_eq!((done.merged, done.forgot, done.updated), (1, 2, 0), "{done:?}");
    let left: Vec<(String, String)> = notes::list(&hub.read, &owner, Scope::Bot(&bot)).await.unwrap().notes.into_iter().map(|n| (n.id, n.text)).collect();
    let text_of = |id: &str| left.iter().find(|(i, _)| i == id).map(|(_, t)| t.clone());
    assert_eq!(text_of(&ids[0]).as_deref(), Some("Releases go out on Fridays"));
    assert_eq!(text_of(&ids[1]), None, "merged away");
    assert_eq!(text_of(&ids[4]), None);
    assert_eq!(text_of(&ids[5]), None);
    assert!(text_of(&ids[6]).is_some(), "kept: the tidy-up's deletes ran out");
    assert_eq!(text_of(&pinned).as_deref(), Some("Always answer in Turkish"), "a pinned note is read, never changed");
    assert!(text_of(&theirs).is_some());

    // Gone over: not due again for a week, even when it changes.
    notes::create(hub, &owner, Scope::Bot(&bot), "A new fact", false, "bot", None).await.unwrap();
    let again: i64 = sqlx::query_scalar("SELECT tidied_at FROM memory_tidies WHERE owner = ? AND bot = ?").bind(&owner).bind(&bot).fetch_one(&hub.read).await.unwrap();
    run_due(&s).await;
    let after: i64 = sqlx::query_scalar("SELECT tidied_at FROM memory_tidies WHERE owner = ? AND bot = ?").bind(&owner).bind(&bot).fetch_one(&hub.read).await.unwrap();
    assert_eq!(again, after);
    // A week on, the changed set is due.
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("UPDATE memory_tidies SET tidied_at = tidied_at - ?").bind(server::memory_tidy::EVERY_MS + 1).execute(&mut conn).await.unwrap();
    run_due(&s).await;
    let later: i64 = sqlx::query_scalar("SELECT tidied_at FROM memory_tidies WHERE owner = ? AND bot = ?").bind(&owner).bind(&bot).fetch_one(&hub.read).await.unwrap();
    assert!(later >= after, "gone over again");
    s.shutdown().await;
}

#[tokio::test]
async fn a_note_changed_while_the_model_read_it_is_left_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let (owner, bot) = (row.owner.clone(), row.bot.id.clone());
    let hub = &s.app.hub;
    let note = notes::create(hub, &owner, Scope::Bot(&bot), "The meeting is on Thursday", false, "bot", None).await.unwrap().0;
    let read = notes::create(hub, &owner, Scope::Bot(&bot), "Uses Postgres 14", false, "bot", None).await.unwrap().0;
    let seen = HashMap::from([(note.id.clone(), note.text.clone()), (read.id.clone(), read.text.clone())]);
    // A chat's review changes the note while the tidy-up's model is still reading the old one.
    let review = Reviewer { owner: &owner, bot: &bot, by: "review", seen: None };
    notes::update_for_review(hub, review, &note.id, "The meeting moved to Friday").await.unwrap();

    let tidy = Reviewer { owner: &owner, bot: &bot, by: "tidy", seen: Some(&seen) };
    assert!(notes::update_for_review(hub, tidy, &note.id, "The meeting is on Thursday").await.is_err());
    assert!(notes::delete_for_review(hub, tidy, &note.id).await.unwrap().is_none());
    let left = notes::list(&hub.read, &owner, Scope::Bot(&bot)).await.unwrap().notes;
    assert_eq!(left.iter().find(|n| n.id == note.id).map(|n| n.text.as_str()), Some("The meeting moved to Friday"));
    // A note as the model read it is changed as before.
    assert!(notes::update_for_review(hub, tidy, &read.id, "Uses Postgres 16").await.is_ok());
    s.shutdown().await;
}

#[tokio::test]
async fn the_persons_own_notes_are_tidied_only_by_a_bot_of_their_own() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let (owner, bot) = (row.owner.clone(), row.bot.id.clone());
    let hub = &s.app.hub;
    let mut ids = vec![];
    for text in ["Lives in Izmir", "Has a cat", "Old: is moving in May", "Likes tea", "Plays chess"] {
        ids.push(notes::create(hub, &owner, Scope::Person, text, false, "bot", None).await.unwrap().0.id);
    }
    notes::create(hub, &owner, Scope::Person, &format!(r#"tidy-op: {{"op":"forget","id":"{}"}}"#, ids[2]), false, "person", None).await.unwrap();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();

    // The person's only chat is with a bot someone else shared with them: it would run on that owner's key.
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    sqlx::query("UPDATE bots SET owner = 'p-ada' WHERE id = ?").bind(&bot).execute(&mut conn).await.unwrap();
    let done = server::memory_tidy::run_all(&s.app).await.unwrap();
    assert_eq!(done.forgot, 0, "{done:?}");
    let still = notes::list(&hub.read, &owner, Scope::Person).await.unwrap().notes;
    assert!(still.iter().any(|n| n.id == ids[2]));

    // With a bot of their own, they are.
    sqlx::query("UPDATE bots SET owner = ? WHERE id = ?").bind(&owner).bind(&bot).execute(&mut conn).await.unwrap();
    let done = server::memory_tidy::run_all(&s.app).await.unwrap();
    assert_eq!(done.forgot, 1, "{done:?}");
    let after = notes::list(&hub.read, &owner, Scope::Person).await.unwrap().notes;
    assert!(!after.iter().any(|n| n.id == ids[2]));
    s.shutdown().await;
}

/// One pass at a time runs in the whole process, and the other tests' servers, and this one's own memory worker, start
/// theirs whenever a note is written: a pass that found one running is tried again until it is made.
async fn run_due(s: &Server) {
    while !server::memory_tidy::run_due(&s.app).await {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}
