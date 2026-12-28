//! The numbers a routine's run may write to on WhatsApp without a card: only a listed direct number goes, and only
//! while a run of that routine goes on; a group, a number not listed, a run that ended or waits, and a send past the
//! hour's limit all wait for the person as before, and a run outside words started stays held. Only the person sets
//! the list, and an empty one changes nothing.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use async_trait::async_trait;
use common::*;
use protocol::{WhatsAppDrafts, WhatsAppLinks, WhatsAppRecipients, WhatsAppState, WhatsAppStatus};
use serde_json::{Value, json};
use server::whatsapp::{Event, Incoming, Library, Session};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;

const GROUP: &str = "120363000000000001@g.us";
const ALI: &str = "905551112233";
const VELI: &str = "905554443322";

#[derive(Default)]
struct Fake {
    events: Vec<mpsc::UnboundedSender<Event>>,
    /// Every message sent: the chat and the words.
    sent: Vec<(String, String)>,
    /// The numbers WhatsApp has no account for.
    no_account: Vec<String>,
}

/// A WhatsApp library that links at once and keeps what it sends.
#[derive(Clone, Default)]
struct FakeLibrary(Arc<Mutex<Fake>>);

struct FakeSession(Arc<Mutex<Fake>>);

#[async_trait]
impl Library for FakeLibrary {
    async fn start(&self, store: &Path, _: Option<String>, events: mpsc::UnboundedSender<Event>, _: mpsc::UnboundedSender<Incoming>) -> anyhow::Result<Arc<dyn Session>> {
        std::fs::write(store, b"keys").unwrap();
        self.0.lock().unwrap().events.push(events);
        Ok(Arc::new(FakeSession(self.0.clone())))
    }
}

#[async_trait]
impl Session for FakeSession {
    fn me(&self) -> (Option<String>, Option<String>) {
        (Some("905321234567".into()), Some("Ada".into()))
    }

    async fn groups(&self) -> anyhow::Result<Vec<(String, Option<String>)>> {
        Ok(vec![(GROUP.into(), Some("Tahsilat".into()))])
    }

    async fn group_subject(&self, _: &str) -> anyhow::Result<Option<String>> {
        Ok(None)
    }

    async fn account_of(&self, number: &str) -> anyhow::Result<Option<String>> {
        let known = !self.0.lock().unwrap().no_account.iter().any(|n| n == number);
        Ok(known.then(|| number.to_owned()))
    }

    async fn send_text(&self, chat: &str, text: &str) -> anyhow::Result<String> {
        let mut f = self.0.lock().unwrap();
        f.sent.push((chat.to_owned(), text.to_owned()));
        Ok(format!("SENT{}", f.sent.len()))
    }

    async fn logout(&self) {}

    async fn stop(&self) {}
}

impl FakeLibrary {
    fn sent(&self) -> Vec<(String, String)> {
        self.0.lock().unwrap().sent.clone()
    }
}

/// A server with one connected link; its routine (no trigger) and the routine bot's key, working in the routine's
/// chat, and the link's id.
struct Setup {
    s: Server,
    fake: FakeLibrary,
    link: String,
    routine: protocol::Routine,
    key: String,
    dir: PathBuf,
}

async fn setup(dir: &Path, settings: Value) -> Setup {
    let fake = FakeLibrary::default();
    let library = fake.clone();
    let s = Server::start_prepared(dir, |_| {}, move |app| app.whatsapp.set_library(Arc::new(library))).await;
    let (code, body) = s.http("POST", "/api/whatsapp/links", Some(&json!({ "phone": null }).to_string()), &[]).await;
    assert_eq!(code, 200, "{body}");
    fake.0.lock().unwrap().events.last().unwrap().send(Event::Connected).unwrap();
    let mut link = String::new();
    for _ in 0..100 {
        let (_, body) = s.http("GET", "/api/whatsapp", None, &[]).await;
        let links: Vec<WhatsAppStatus> = serde_json::from_str::<WhatsAppLinks>(&body).unwrap().links;
        if let Some(l) = links.into_iter().find(|l| l.state == WhatsAppState::Connected) {
            link = l.id;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(!link.is_empty(), "the link did not connect");
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let body = json!({ "name": "Günlük rapor", "prompt": "Günün raporunu yaz ve gönder.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "settings": settings });
    let (code, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(code, 200, "{body}");
    let routine: protocol::Routine = serde_json::from_str(&body).unwrap();
    let row = s.app.hub.chat(&routine.chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: routine.chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    Setup { s, fake, link, routine, key, dir: dir.to_owned() }
}

impl Setup {
    /// A connection of its own to the server's database, to set a run as a test needs it.
    async fn connection(&self) -> sqlx::SqliteConnection {
        let options = sqlx::sqlite::SqliteConnectOptions::new().filename(self.dir.join("openrustbot.sqlite"));
        <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap()
    }

    /// A run of the routine in its chat, as it stands in `status`; `outside` when words from outside started it.
    async fn run(&self, status: &str, outside: bool) -> String {
        let id = format!("run-{}", server::now_ms());
        let mut w = self.connection().await;
        sqlx::query("INSERT INTO routine_runs (id, routine, started_at, status, chat, outside) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(&id)
            .bind(&self.routine.id)
            .bind(server::now_ms())
            .bind(status)
            .bind(&self.routine.chat)
            .bind(outside)
            .execute(&mut w)
            .await
            .unwrap();
        id
    }

    async fn set_run(&self, run: &str, status: &str) {
        let mut w = self.connection().await;
        sqlx::query("UPDATE routine_runs SET status = ?, ended_at = ? WHERE id = ?").bind(status).bind(server::now_ms()).bind(run).execute(&mut w).await.unwrap();
    }

    async fn put(&self, link: &str, numbers: &[&str]) -> (u16, String) {
        let body = json!({ "link": link, "numbers": numbers }).to_string();
        self.s.http("PUT", &format!("/api/routines/{}/whatsapp-recipients", self.routine.id), Some(&body), &[]).await
    }

    async fn list(&self) -> WhatsAppRecipients {
        let (code, body) = self.s.http("GET", &format!("/api/routines/{}/whatsapp-recipients", self.routine.id), None, &[]).await;
        assert_eq!(code, 200, "{body}");
        serde_json::from_str(&body).unwrap()
    }

    async fn tool(&self, name: &str, args: Value) -> Result<String, String> {
        let auth = format!("Bearer {}", self.key);
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
        let (_, text) = self.s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
        let r: Value = serde_json::from_str(&text).unwrap();
        let said = r["result"]["content"][0]["text"].as_str().map(str::to_owned).or_else(|| r["error"]["message"].as_str().map(str::to_owned)).unwrap_or(text.clone());
        if r["result"]["isError"] == true || r.get("error").is_some() { Err(said) } else { Ok(said) }
    }

    async fn send(&self, chat: &str, text: &str) -> String {
        self.tool("whatsapp_send", json!({ "chat": chat, "text": text })).await.unwrap_or_else(|e| e)
    }

    async fn drafts(&self) -> usize {
        let (code, body) = self.s.http("GET", "/api/whatsapp/drafts", None, &[]).await;
        assert_eq!(code, 200, "{body}");
        serde_json::from_str::<WhatsAppDrafts>(&body).unwrap().drafts.len()
    }
}

#[tokio::test]
async fn a_listed_number_goes_without_a_card_and_one_not_listed_waits_as_a_draft() {
    let dir = tempfile::tempdir().unwrap();
    let t = setup(dir.path(), json!({})).await;
    t.run("running", false).await;

    // With no list, a run's message waits for the person as before.
    assert_eq!(t.list().await, WhatsAppRecipients::default());
    let said = t.send(ALI, "Rapor hazır").await;
    assert!(said.contains("draft"), "{said}");
    assert!(t.fake.sent().is_empty());

    // The number is kept as its digits, however it was written, and matched so.
    let (code, body) = t.put(&t.link, &["+90 555 111 22 33", "0090 555 111 22 33"]).await;
    assert_eq!(code, 200, "{body}");
    assert_eq!(t.list().await, WhatsAppRecipients { link: t.link.clone(), numbers: vec![ALI.into()] });
    let said = t.send("+90 (555) 111-22-33", "Günün raporu").await;
    assert!(said.starts_with("Sent"), "{said}");
    assert_eq!(t.fake.sent(), vec![(ALI.to_owned(), "Günün raporu".to_owned())]);

    // A number not on the list waits for the person.
    let said = t.send(VELI, "Merhaba Veli").await;
    assert!(said.contains("draft"), "{said}");
    assert_eq!(t.fake.sent().len(), 1);
    assert_eq!(t.drafts().await, 2);

    // The send is written down as what the bot did, by the person's list.
    let how: Vec<(String, Option<String>)> = sqlx::query_as("SELECT how, rule FROM bot_actions WHERE tool = 'whatsapp_send'").fetch_all(&t.s.app.hub.read).await.unwrap();
    assert!(how.iter().any(|(h, r)| h == "rule" && r.as_deref() == Some("allowed WhatsApp recipient")), "{how:?}");

    // An empty list takes every number off.
    assert_eq!(t.put("", &[]).await.0, 200);
    assert_eq!(t.list().await, WhatsAppRecipients::default());
    let said = t.send(ALI, "Bir daha").await;
    assert!(said.contains("draft"), "{said}");
    assert_eq!(t.fake.sent().len(), 1);
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_listed_line_written_the_other_way_goes_to_the_number_its_account_has() {
    let dir = tempfile::tempdir().unwrap();
    let t = setup(dir.path(), json!({})).await;
    t.run("running", false).await;
    let (listed, account) = ("5215512345678", "525512345678");
    assert_eq!(t.put(&t.link, &[listed]).await.0, 200);
    t.fake.0.lock().unwrap().no_account = vec![listed.into(), "525587654321".into(), "5215587654321".into()];
    // Either way of the listed line is the listed line; the message goes to the one with an account.
    for (n, to) in [listed, account].into_iter().enumerate() {
        let said = t.send(to, &format!("Rapor {n}")).await;
        assert!(said.starts_with("Sent"), "{said}");
    }
    assert_eq!(t.fake.sent(), vec![(account.to_owned(), "Rapor 0".to_owned()), (account.to_owned(), "Rapor 1".to_owned())]);
    // One WhatsApp knows neither way keeps the way it was given.
    let said = t.send("525587654321", "Merhaba").await;
    assert!(said.contains("draft") && said.contains("525587654321") && !said.contains("5215587654321"), "{said}");
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_group_or_a_hidden_id_is_never_listed_and_a_run_writing_to_a_group_waits() {
    let dir = tempfile::tempdir().unwrap();
    let t = setup(dir.path(), json!({})).await;
    assert_eq!(t.put(&t.link, &[ALI]).await.0, 200);

    for wrong in [GROUP, "123456789012@lid", "0555 111 22 33", "yok"] {
        let (code, body) = t.put(&t.link, &[ALI, wrong]).await;
        assert_eq!(code, 400, "{wrong}: {body}");
    }
    let many: Vec<String> = (0..=protocol::WHATSAPP_RECIPIENTS_MAX).map(|i| format!("90555{i:07}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert_eq!(t.put(&t.link, &many).await.0, 400);
    // A link that is not the person's is not found.
    assert_eq!(t.put("someone-elses", &[ALI]).await.0, 404);
    // What was refused changed nothing.
    assert_eq!(t.list().await.numbers, vec![ALI.to_owned()]);

    t.run("running", false).await;
    let said = t.send(GROUP, "Gruba rapor").await;
    assert!(said.contains("draft"), "{said}");
    assert!(t.fake.sent().is_empty());
    t.s.shutdown().await;
}

#[tokio::test]
async fn bots_cannot_read_or_change_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let t = setup(dir.path(), json!({})).await;
    assert_eq!(t.put(&t.link, &[ALI]).await.0, 200);

    // No tool offered to the bot names the list.
    let auth = format!("Bearer {}", t.key);
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }).to_string();
    let (code, text) = t.s.http("POST", "/mcp", Some(&body), &[("Authorization", &auth)]).await;
    assert_eq!(code, 200, "{text}");
    let tools: Value = serde_json::from_str(&text).unwrap();
    let names: Vec<&str> = tools["result"]["tools"].as_array().unwrap().iter().filter_map(|t| t["name"].as_str()).collect();
    assert!(names.contains(&"whatsapp_send"), "{names:?}");
    assert!(!names.iter().any(|n| n.contains("recipient")), "{names:?}");

    // A routine's tools carry no list: what they are given for one changes nothing.
    let id = t.routine.id.clone();
    let _ = t.tool("routine_update", json!({ "id": id, "settings": { "whatsappRecipients": [VELI] }, "whatsappRecipients": [VELI] })).await;
    let _ = t.tool("routine_set", json!({ "id": id, "values": { "whatsappRecipients": [VELI] } })).await;
    let _ = t.tool("routine_copy", json!({ "id": id })).await;
    assert_eq!(t.list().await.numbers, vec![ALI.to_owned()]);
    let copies: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_whatsapp_recipients WHERE routine != ?").bind(&id).fetch_one(&t.s.app.hub.read).await.unwrap();
    assert_eq!(copies, 0);

    // The bot's key is not the person's session: the API refuses it.
    let path = format!("/api/routines/{id}/whatsapp-recipients");
    let put = json!({ "link": t.link, "numbers": [ALI, VELI] }).to_string();
    let (code, _) = t.s.http("PUT", &path, Some(&put), &[("Authorization", &auth)]).await;
    assert!(code == 401 || code == 403, "{code}");
    let (code, _) = t.s.http("GET", &path, None, &[("Authorization", &auth)]).await;
    assert!(code == 401 || code == 403, "{code}");
    assert_eq!(t.list().await.numbers, vec![ALI.to_owned()]);

    // The list goes with its routine.
    assert_eq!(t.s.http("DELETE", &format!("/api/routines/{id}"), None, &[]).await.0, 204);
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_whatsapp_recipients").fetch_one(&t.s.app.hub.read).await.unwrap();
    assert_eq!(left, 0);
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_listed_number_still_gets_only_a_few_messages_an_hour() {
    let dir = tempfile::tempdir().unwrap();
    let t = setup(dir.path(), json!({})).await;
    assert_eq!(t.put(&t.link, &[ALI]).await.0, 200);
    t.run("running", false).await;
    let cap = usize::try_from(server::whatsapp::drafts::ANSWERS_PER_CHAT).unwrap();
    for n in 0..cap {
        let said = t.send(ALI, &format!("Rapor {n}")).await;
        assert!(said.starts_with("Sent"), "{said}");
    }
    let said = t.send(ALI, "Bir tane daha").await;
    assert!(said.contains("draft"), "{said}");
    assert_eq!(t.fake.sent().len(), cap);
    assert_eq!(t.drafts().await, 1);
    t.s.shutdown().await;
}

#[tokio::test]
async fn only_a_run_going_on_that_the_person_started_writes_without_a_card() {
    let dir = tempfile::tempdir().unwrap();
    let t = setup(dir.path(), json!({})).await;
    assert_eq!(t.put(&t.link, &[ALI]).await.0, 200);

    // No run: the routine's chat between runs is the person's.
    let said = t.send(ALI, "Koşu yok").await;
    assert!(said.contains("draft"), "{said}");

    // A run that waits, and one words from outside started, are held as before.
    let waiting = t.run("waiting", false).await;
    let said = t.send(ALI, "Bekleyen koşu").await;
    assert!(said.contains("draft"), "{said}");
    t.set_run(&waiting, "done").await;
    let outside = t.run("running", true).await;
    let said = t.send(ALI, "Dışarıdan başlayan").await;
    // Such a run asks the person for each step already; with nobody to ask, the message does not go.
    assert!(!said.starts_with("Sent"), "{said}");
    assert!(t.fake.sent().is_empty());
    t.set_run(&outside, "done").await;

    // A run going on sends; once it ended, the next message waits.
    let run = t.run("running", false).await;
    let said = t.send(ALI, "Koşu sürüyor").await;
    assert!(said.starts_with("Sent"), "{said}");
    t.set_run(&run, "done").await;
    let said = t.send(ALI, "Koşu bitti").await;
    assert!(said.contains("draft"), "{said}");
    assert_eq!(t.fake.sent(), vec![(ALI.to_owned(), "Koşu sürüyor".to_owned())]);
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_routine_that_only_looks_sends_nothing_to_a_listed_number() {
    let dir = tempfile::tempdir().unwrap();
    let t = setup(dir.path(), json!({ "reportOnly": true })).await;
    assert_eq!(t.put(&t.link, &[ALI]).await.0, 200);
    t.run("running", false).await;
    let said = t.send(ALI, "Sadece bakan rutin").await;
    assert!(!said.starts_with("Sent"), "{said}");
    assert!(t.fake.sent().is_empty());
    t.s.shutdown().await;
}
