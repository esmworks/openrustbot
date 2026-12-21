//! How a person writes is learned from what they sent themselves, never from what a bot sent for them, and is kept as
//! a note that is theirs to change or forget. The script engine answers with how many messages it was given.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use server::notes::{self, Scope};
use server::writing_voice;
use axum::extract::Path;
use axum::routing::get;
use base64::Engine;
use serde_json::{Value, json};
use sqlx::Connection;

const LINK: &str = "link1";

async fn db(s: &Server) -> sqlx::SqliteConnection {
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    sqlx::SqliteConnection::connect_with(&options).await.unwrap()
}

async fn message(db: &mut sqlx::SqliteConnection, chat: &str, id: &str, from_me: bool, text: &str) {
    sqlx::query("INSERT OR IGNORE INTO whatsapp_chats (link, chat) VALUES (?, ?)").bind(LINK).bind(chat).execute(&mut *db).await.unwrap();
    sqlx::query("INSERT INTO whatsapp_messages (link, chat, id, from_me, at, text, kept_at) VALUES (?, ?, ?, ?, ?, ?, 1)")
        .bind(LINK)
        .bind(chat)
        .bind(id)
        .bind(from_me)
        .bind(server::now_ms())
        .bind(text)
        .execute(db)
        .await
        .unwrap();
}

/// A server whose owner has a chat with a bot and a WhatsApp link that reads every chat but one.
async fn with_whatsapp(dir: &std::path::Path) -> (Server, String, String) {
    let s = Server::start(dir).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    s.app.locales.lock().unwrap().insert(row.owner.clone(), i18n::Locale::En);
    let mut db = db(&s).await;
    sqlx::query("INSERT INTO whatsapp_links (id, person, number, reads, created_at) VALUES (?, ?, '905320000000', 'all', 1)").bind(LINK).bind(&row.owner).execute(&mut db).await.unwrap();
    sqlx::query("INSERT INTO whatsapp_chats (link, chat, rule) VALUES (?, '905323333333', 'skip')").bind(LINK).execute(&mut db).await.unwrap();
    (s, row.owner, row.bot.id)
}

async fn due_again(s: &Server) {
    sqlx::query("UPDATE writing_voice SET looked_at = 0").execute(&mut db(s).await).await.unwrap();
    // The memory worker may be making a pass of its own.
    while !writing_voice::run_due(&s.app).await {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

async fn voice(s: &Server, owner: &str) -> Vec<protocol::Note> {
    notes::list(&s.app.hub.read, owner, Scope::Person).await.unwrap().notes
}

#[tokio::test]
async fn only_what_the_person_wrote_to_others_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let (s, owner, bot) = with_whatsapp(dir.path()).await;
    let mut db = db(&s).await;
    message(&mut db, "905321111111", "mine", true, "Olur, yarın bakarım").await;
    message(&mut db, "905321111111", "theirs", false, "Bakar mısın?").await;
    message(&mut db, "905321111111", "bots", true, "Merhaba, umarım iyisinizdir.").await;
    message(&mut db, "905320000000", "self", true, "The bot's answer in the chat with oneself").await;
    message(&mut db, "905323333333", "kept", true, "In a chat bots may not read").await;
    sqlx::query("INSERT INTO whatsapp_drafts (id, link, chat, text, state, message, created_at) VALUES ('d', ?, '905321111111', 'x', 'sent', 'bots', 1)").bind(LINK).execute(&mut db).await.unwrap();
    assert_eq!(writing_voice::samples(&s.app, &owner, &bot).await.unwrap(), vec!["[WhatsApp] Olur, yarın bakarım"]);
    // What a bot typed into WhatsApp's page has no draft, only its digests.
    message(&mut db, "905321111111", "typed", true, "Siparişiniz bugün kargoya verildi, iyi günler dileriz.").await;
    writing_voice::wrote(&s.app, &owner, "Siparişiniz bugün kargoya verildi, iyi günler dileriz.").await;
    assert_eq!(writing_voice::samples(&s.app, &owner, &bot).await.unwrap(), vec!["[WhatsApp] Olur, yarın bakarım"]);
    s.shutdown().await;
}

#[tokio::test]
async fn the_manner_is_a_note_given_to_bots_until_the_person_makes_it_theirs() {
    let dir = tempfile::tempdir().unwrap();
    let (s, owner, _) = with_whatsapp(dir.path()).await;
    let mut conn = db(&s).await;
    for n in 0..7 {
        message(&mut conn, &format!("90532111000{n}"), "m", true, "Tamamdır, bakıyorum").await;
    }
    due_again(&s).await;
    assert!(voice(&s, &owner).await.is_empty(), "too few messages show no manner");

    message(&mut conn, "905321110009", "m", true, "Yarın hallederiz").await;
    due_again(&s).await;
    let [note] = <[_; 1]>::try_from(voice(&s, &owner).await).unwrap();
    assert!(note.essential && note.origin == "bot" && note.text.ends_with("Short and direct. Seen in 8 messages."), "{note:?}");
    let chat = s.app.hub.chat(&s.chat().await).await.unwrap().unwrap();
    assert!(server::turn_context::block(&s.app, &chat).await.unwrap().contains("Seen in 8 messages"));

    // Learned again from newer messages, in the same note.
    message(&mut conn, "905321110010", "m", true, "Olur").await;
    due_again(&s).await;
    let [again] = <[_; 1]>::try_from(voice(&s, &owner).await).unwrap();
    assert!(again.id == note.id && again.text.contains("Seen in 9 messages"), "{again:?}");

    // Changed for the person by a bot they told to: no longer the server's words.
    notes::update(&s.app.hub, &note.id, Some("Signs off with Selamlar"), None, "bot", None).await.unwrap();
    due_again(&s).await;
    assert_eq!(voice(&s, &owner).await[0].text, "Signs off with Selamlar");

    // Words changed on a card go when WhatsApp's own messages of that age do.
    let old = server::now_ms() - (server::whatsapp::inbox::KEEP_DAYS + 1) * 86_400_000;
    sqlx::query("INSERT INTO writing_voice_edits (id, person, before, after, at) VALUES ('old', ?, 'a', 'b', ?), ('new', ?, 'c', 'd', ?)")
        .bind(&owner)
        .bind(old)
        .bind(&owner)
        .bind(server::now_ms())
        .execute(&mut conn)
        .await
        .unwrap();
    due_again(&s).await;
    let left: Vec<String> = sqlx::query_scalar("SELECT id FROM writing_voice_edits").fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(left, ["new"]);

    // Forgotten: not written again.
    notes::delete(&s.app.hub, &note.id, "person").await.unwrap();
    due_again(&s).await;
    assert!(voice(&s, &owner).await.is_empty());
    s.shutdown().await;
}

#[tokio::test]
async fn the_note_is_written_anew_within_what_the_other_notes_leave() {
    let dir = tempfile::tempdir().unwrap();
    let (s, owner, _) = with_whatsapp(dir.path()).await;
    let mut conn = db(&s).await;
    for n in 0..9 {
        message(&mut conn, &format!("90532111000{n}"), "m", true, "Tamamdır, bakıyorum").await;
    }
    due_again(&s).await;
    let first = voice(&s, &owner).await[0].clone();
    assert!(first.text.contains("Seen in 9 messages"), "{first:?}");
    // The person pins notes of their own until not a byte is left.
    loop {
        let all = notes::list(&s.app.hub.read, &owner, Scope::Person).await.unwrap();
        let left = (all.essential_budget - all.essential_bytes) as usize;
        if left == 0 {
            break;
        }
        let text = format!("{:x<1$}", all.notes.len(), left.min(900));
        notes::create(&s.app.hub, &owner, Scope::Person, &text, true, "person", None).await.unwrap();
    }
    // A tenth message makes the new text a byte longer than the old one.
    message(&mut conn, "905321110010", "m", true, "Olur").await;
    due_again(&s).await;
    let again = voice(&s, &owner).await.into_iter().find(|n| n.id == first.id).unwrap();
    assert!(again.text.ends_with("Short and direct.") && again.origin == "bot", "{again:?}");
    let looked_at: i64 = sqlx::query_scalar("SELECT looked_at FROM writing_voice").fetch_one(&mut conn).await.unwrap();
    assert!(looked_at > server::now_ms() - 60_000, "done for the week, not tried again tomorrow");
    s.shutdown().await;
}

#[tokio::test]
async fn nothing_is_learned_for_a_person_who_turned_reviews_off() {
    let dir = tempfile::tempdir().unwrap();
    let (s, owner, _) = with_whatsapp(dir.path()).await;
    let mut conn = db(&s).await;
    for n in 0..9 {
        message(&mut conn, &format!("90532111000{n}"), "m", true, "Tamamdır").await;
    }
    sqlx::query("UPDATE people SET memory_review_every = 0").execute(&mut conn).await.unwrap();
    due_again(&s).await;
    assert!(voice(&s, &owner).await.is_empty());
    s.shutdown().await;
}

/// A sent mail as Gmail's API gives it, and the program its `Received` header names.
fn sent_mail(received: &str, text: &str) -> Value {
    let data = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(text);
    json!({ "payload": { "mimeType": "multipart/alternative", "headers": [{ "name": "Received", "value": received }],
        "parts": [{ "mimeType": "text/plain", "body": { "data": data } }] } })
}

#[tokio::test]
async fn sent_mail_is_read_without_quotes_and_without_what_bots_wrote() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let row = s.app.hub.chat(&s.chat().await).await.unwrap().unwrap();
    let router = axum::Router::new()
        .route("/messages", get(async || axum::Json(json!({ "messages": [{ "id": "gone" }, { "id": "mine" }, { "id": "bots" }, { "id": "touched" }, { "id": "older" }] }))))
        .route(
            "/messages/{id}",
            get(async |Path(id): Path<String>| {
                if id == "gone" {
                    return Err(axum::http::StatusCode::NOT_FOUND);
                }
                Ok(axum::Json(match id.as_str() {
                    "mine" => sent_mail("by mail.google.com", "Selam Ada,\r\nyarın bakarım.\r\n\r\nOn Mon, Ada wrote:\r\n> Bakar mısınız?\r\n"),
                    "bots" => sent_mail("by mail.google.com", "Merhaba Ada,\r\numarım iyisinizdir.\r\n"),
                    "touched" => sent_mail("by mail.google.com", "Selam Can,\r\n\r\nTeklifimizin son günü 7 Ocak 2027'dir. Sorularınız olursa memnuniyetle yanıtlarız.\r\n"),
                    _ => sent_mail("from 1 named unknown by gmailapi.google.com with HTTPREST", "Sent for the person before digests were kept"),
                }))
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    s.app.connections.set_gmail(server::connections::GmailAddresses { api, ..s.app.connections.gmail() });
    let sealed = s.app.secrets.seal(&json!({ "token": "t" }).to_string(), format!("connection:c1:{}", row.owner).as_bytes());
    sqlx::query(
        "INSERT INTO connections (id, owner, slug, name, catalog, url, auth, secrets, status, tools, all_bots, created_at, updated_at)
         VALUES ('c1', ?, 'gmail', 'Gmail', 'gmail', 'https://example.com/mcp', 'token', ?, 'connected', '[]', 1, 0, 0)",
    )
    .bind(&row.owner)
    .bind(sealed)
    .execute(&mut db(&s).await)
    .await
    .unwrap();
    writing_voice::wrote(&s.app, &row.owner, "Merhaba Ada, umarım iyisinizdir.").await;
    // Sent with another greeting and another date than the bot's draft had.
    writing_voice::wrote(&s.app, &row.owner, "Sayın Can Bey,\n\nTeklifimizin son günü 5 Ocak 2027'dir. Sorularınız olursa memnuniyetle yanıtlarız.").await;
    assert_eq!(writing_voice::samples(&s.app, &row.owner, &row.bot.id).await.unwrap(), vec!["[mail] Selam Ada, yarın bakarım."]);

    // The latest chat is with a bot kept from Gmail: the one that sees it is asked.
    let mut conn = db(&s).await;
    s.app.locales.lock().unwrap().insert(row.owner.clone(), i18n::Locale::En);
    sqlx::query("UPDATE connections SET all_bots = 0").execute(&mut conn).await.unwrap();
    sqlx::query("INSERT INTO connection_bots (connection, bot) VALUES ('c1', ?)").bind(&row.bot.id).execute(&mut conn).await.unwrap();
    let (status, body) = s.http("POST", "/api/bots", Some(&json!({ "name": "Newer" }).to_string()), &[]).await;
    assert!(status == 200 || status == 201, "{status} {body}");
    let others: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM chats c WHERE c.bot != ? AND c.created_at >= (SELECT MAX(created_at) FROM chats WHERE bot = ?)").bind(&row.bot.id).bind(&row.bot.id).fetch_one(&mut conn).await.unwrap();
    assert_eq!(others, 1, "the newer bot has a chat");
    for n in 0..8 {
        sqlx::query("INSERT INTO writing_voice_edits (id, person, before, after, at) VALUES (?, ?, 'a', 'b', ?)").bind(format!("e{n}")).bind(&row.owner).bind(server::now_ms()).execute(&mut conn).await.unwrap();
    }
    due_again(&s).await;
    let asked: Vec<String> = sqlx::query_scalar("SELECT bot FROM turn_usage WHERE turn LIKE 'writing-voice-%'").fetch_all(&mut conn).await.unwrap();
    assert_eq!(asked, [row.bot.id.as_str()]);
    assert!(voice(&s, &row.owner).await[0].text.contains("Seen in 1 messages"), "with its mail read");
    s.shutdown().await;
}
