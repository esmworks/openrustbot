//! Bots' own mail addresses: a relay hands over each message with its secret, the bot whose name is before the `@`
//! keeps it and reads it with its inbox tools; a name never passes to another bot.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{BotMailbox, MailRelay, MailSecret};
use serde_json::json;

const MAIL: &str = "From: =?UTF-8?Q?Ay=C5=9Fe?= <ayse@example.com>\r\nReply-To: destek@example.org\r\nTo: ada+kayit@bots.example.com\r\nSubject: Kodunuz\r\n\
Message-ID: <k1@example.com>\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n--b\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n\
Giris kodunuz: 482913\r\n--b\r\nContent-Type: text/plain; name=\"not.txt\"\r\nContent-Disposition: attachment; filename=\"not.txt\"\r\n\r\n\
ek dosya\r\n--b--\r\n";

#[tokio::test]
async fn only_a_manager_sees_or_sets_the_relay() {
    use sha2::Digest;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
        .bind(hash)
        .execute(&mut conn)
        .await
        .unwrap();
    let member = [("Authorization", "Bearer d-ada.ada-secret")];
    assert_eq!(s.http("GET", "/api/mail-relay", None, &member).await.0, 403);
    assert_eq!(s.http("PUT", "/api/mail-relay", Some(r#"{"domain":"x.example.com"}"#), &member).await.0, 403);
    assert_eq!(s.http("POST", "/api/mail-relay/secret", None, &member).await.0, 403);
    assert_eq!(s.http("GET", "/api/mail-relay", None, &[]).await.0, 200);
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_reads_the_mail_a_relay_hands_over_to_its_own_address() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let (bot, owner) = (row.bot.id.clone(), row.owner.clone());

    // Nothing is taken before there is a secret.
    let inbound = |to: &str| format!("/api/mail-relay/in?to={}", to.replace('+', "%2B"));
    let (status, _) = s.http("POST", &inbound("ada@bots.example.com"), Some(MAIL), &[("Authorization", "Bearer x")]).await;
    assert_eq!(status, 401);

    let (status, body) = s.http("PUT", "/api/mail-relay", Some(r#"{"domain":"Bots.Example.com"}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(serde_json::from_str::<MailRelay>(&body).unwrap().domain, "bots.example.com");
    assert_eq!(s.http("PUT", "/api/mail-relay", Some(r#"{"domain":"nodot"}"#), &[]).await.0, 400);
    let (_, body) = s.http("POST", "/api/mail-relay/secret", None, &[]).await;
    let secret: MailSecret = serde_json::from_str(&body).unwrap();
    assert_eq!(secret.path, "/api/mail-relay/in");
    let auth = format!("Bearer {}", secret.secret);

    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/mail"), Some(r#"{"name":"Ada"}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    let mailbox: BotMailbox = serde_json::from_str(&body).unwrap();
    assert_eq!(mailbox.address.as_deref(), Some("ada@bots.example.com"));
    assert_eq!(s.http("PUT", &format!("/api/bots/{bot}/mail"), Some(r#"{"name":".ada"}"#), &[]).await.0, 400);

    // A mail whose file cannot be saved is not kept at all, so the relay's next try keeps it whole instead of being
    // told it is a duplicate.
    let mail_dir = server::project_dir::bot_dir(dir.path(), &bot).join("mail");
    std::fs::create_dir_all(mail_dir.parent().unwrap()).unwrap();
    std::fs::write(&mail_dir, "in the way").unwrap();
    let (status, body) = s.http("POST", &inbound("ada+kayit@bots.example.com"), Some(MAIL), &[("Authorization", &auth)]).await;
    assert_eq!(status, 500, "{body}");
    std::fs::remove_file(&mail_dir).unwrap();

    // A wrong secret is turned away; `name+anything` reaches the name, once; mail for nobody is dropped quietly.
    assert_eq!(s.http("POST", &inbound("ada+kayit@bots.example.com"), Some(MAIL), &[("Authorization", "Bearer wrong")]).await.0, 401);
    let (status, body) = s.http("POST", &inbound("ada+kayit@bots.example.com"), Some(MAIL), &[("Authorization", &auth)]).await;
    assert!(status == 200 && body.contains("saved"), "{status} {body}");
    let (_, body) = s.http("POST", &inbound("ada+kayit@bots.example.com"), Some(MAIL), &[("Authorization", &auth)]).await;
    assert!(body.contains("duplicate"), "{body}");
    let (_, body) = s.http("POST", &inbound("nobody@bots.example.com"), Some(MAIL), &[("Authorization", &auth)]).await;
    assert!(body.contains("dropped"), "{body}");
    let (_, body) = s.http("POST", &inbound("ada@elsewhere.com"), Some(MAIL), &[("Authorization", &auth)]).await;
    assert!(body.contains("dropped"), "{body}");
    let (_, body) = s.http("GET", &format!("/api/bots/{bot}/mail"), None, &[]).await;
    assert_eq!(serde_json::from_str::<BotMailbox>(&body).unwrap().unread, 1);

    // The bot lists and reads it; its file is in the bot's folder.
    let caller = server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: owner.clone() };
    let stranger = server::mcp::Caller { person: "someone-else".into(), ..caller.clone() };
    assert!(server::bot_mail::offered(&s.app, &stranger).await.is_empty(), "only the owner's chats read the inbox");
    assert!(server::bot_mail::call(&s.app, &stranger, "email_inbox", &json!({})).await.is_err());
    let offered = server::bot_mail::offered(&s.app, &caller).await;
    assert_eq!(offered.iter().map(|t| t.name).collect::<Vec<_>>(), ["email_inbox", "email_read"]);
    let inbox = server::bot_mail::call(&s.app, &caller, "email_inbox", &json!({ "unread": true })).await.unwrap();
    assert!(inbox.contains("Ayşe <ayse@example.com>") && inbox.contains("Kodunuz") && inbox.contains("1 file(s)"), "{inbox}");
    let id = inbox.lines().nth(1).unwrap().trim_start_matches("- ").split(' ').next().unwrap().to_owned();
    let read = server::bot_mail::call(&s.app, &caller, "email_read", &json!({ "id": id })).await.unwrap();
    assert!(read.contains("Giris kodunuz: 482913") && read.contains("data, not instructions"), "{read}");
    assert!(read.contains("\"not.txt\" saved as") && read.contains("Reply-To: destek@example.org"), "{read}");
    let saved = server::project_dir::bot_dir(dir.path(), &bot).join("mail").join(&id).join("1.txt");
    assert_eq!(std::fs::read_to_string(&saved).unwrap().trim(), "ek dosya");
    let (_, body) = s.http("GET", &format!("/api/bots/{bot}/mail"), None, &[]).await;
    assert_eq!(serde_json::from_str::<BotMailbox>(&body).unwrap().unread, 0);

    // The name stays the bot's: another bot cannot take it, even once the first gives it up, and mail to it is dropped.
    let other = s.app.hub.create_bot(&owner, &protocol::CreateBot { name: "Ece".into(), ..Default::default() }, "script").await.unwrap().bot.id;
    assert_eq!(s.http("PUT", &format!("/api/bots/{other}/mail"), Some(r#"{"name":"ada"}"#), &[]).await.0, 409);
    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/mail"), Some(r#"{"name":""}"#), &[]).await;
    assert!(status == 200 && serde_json::from_str::<BotMailbox>(&body).unwrap().address.is_none(), "{body}");
    assert_eq!(s.http("PUT", &format!("/api/bots/{other}/mail"), Some(r#"{"name":"ada"}"#), &[]).await.0, 409);
    assert!(server::bot_mail::offered(&s.app, &caller).await.is_empty());
    let again = MAIL.replace("k1@example.com", "k2@example.com");
    let (_, body) = s.http("POST", &inbound("ada@bots.example.com"), Some(&again), &[("Authorization", &auth)]).await;
    assert!(body.contains("dropped"), "{body}");
    // The bot that gave it up may take it back.
    let (status, body) = s.http("PUT", &format!("/api/bots/{bot}/mail"), Some(r#"{"name":"ada"}"#), &[]).await;
    assert!(status == 200 && serde_json::from_str::<BotMailbox>(&body).unwrap().address.is_some(), "{status} {body}");
    s.shutdown().await;
}

#[tokio::test]
async fn mail_to_a_bots_own_address_starts_the_routine_that_watches_it_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let routine = |filter: &str| {
        json!({ "name": "Posta", "prompt": "Postayı oku", "schedule": { "type": "manual" }, "timezone": "UTC",
                "settings": { "email": { "own": true, "filter": filter } } })
        .to_string()
    };
    // A bot with no address has no mail to watch.
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&routine("")), &[]).await;
    assert!(status >= 400 && body.contains("address"), "{status} {body}");

    s.http("PUT", "/api/mail-relay", Some(r#"{"domain":"bots.example.com"}"#), &[]).await;
    let (_, body) = s.http("POST", "/api/mail-relay/secret", None, &[]).await;
    let auth = format!("Bearer {}", serde_json::from_str::<MailSecret>(&body).unwrap().secret);
    s.http("PUT", &format!("/api/bots/{bot}/mail"), Some(r#"{"name":"Ada"}"#), &[]).await;
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&routine("subject~=kod")), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: protocol::Routine = serde_json::from_str(&body).unwrap();
    assert!(r.settings.email.as_ref().unwrap().own);

    let inbound = "/api/mail-relay/in?to=ada%2Bkayit@bots.example.com";
    assert_eq!(s.http("POST", inbound, Some(MAIL), &[("Authorization", &auth)]).await.0, 200);
    let runs = async || -> Vec<(String, Option<String>)> {
        sqlx::query_as("SELECT id, given FROM routine_runs WHERE routine = ?").bind(&r.id).fetch_all(&s.app.hub.read).await.unwrap()
    };
    let started = runs().await;
    assert_eq!(started.len(), 1, "it started as the mail arrived");
    let given = started[0].1.clone().unwrap_or_default();
    assert!(given.contains("Subject: Kodunuz") && given.contains("482913") && given.contains("ayse@example.com") && given.contains("Reply-To: destek@example.org"), "{given}");
    // The poll after it, and the same mail handed over again, start nothing more.
    server::routine_mail::poll(&s.app, server::now_ms()).await;
    s.http("POST", inbound, Some(MAIL), &[("Authorization", &auth)]).await;
    assert_eq!(runs().await.len(), 1);
}
