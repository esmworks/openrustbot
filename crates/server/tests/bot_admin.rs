//! A bot helping its person look after the server: only with the rights given, only when they ask, and only while the
//! rights stand.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::BotAdmin;
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

struct Setting {
    s: Server,
    chat: String,
    bot: String,
    key: String,
    data: std::path::PathBuf,
}

impl Setting {
    async fn new(dir: &Path) -> Self {
        let s = Server::start(dir).await;
        let chat = s.chat().await;
        let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
        let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner });
        Self { chat, bot: row.bot.id, key, s, data: dir.to_owned() }
    }

    async fn feature(&self, on: bool) {
        let (status, text) = self.s.http("PATCH", "/api/settings", Some(&json!({ "features": { "botAdmin": on } }).to_string()), &[]).await;
        assert_eq!(status, 200, "{text}");
    }

    async fn put(&self, grant: Value) -> (u16, String) {
        self.s.http("PUT", &format!("/api/bots/{}/server-admin", self.bot), Some(&grant.to_string()), &[]).await
    }

    async fn given(&self, rights: &[&str]) -> BotAdmin {
        let (status, text) = self.put(json!({ "rights": rights })).await;
        assert_eq!(status, 200, "{text}");
        serde_json::from_str(&text).unwrap()
    }

    async fn mcp(&self, method: &str, params: Value) -> Value {
        self.mcp_as(&self.key, method, params).await
    }

    async fn mcp_as(&self, key: &str, method: &str, params: Value) -> Value {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let (status, text) = self.s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
        assert_eq!(status, 200, "{text}");
        serde_json::from_str::<Value>(&text).unwrap()["result"].clone()
    }

    async fn call(&self, args: Value) -> (bool, String) {
        let r = self.mcp("tools/call", json!({ "name": "server_admin", "arguments": args })).await;
        (r["isError"] != true, r["content"][0]["text"].as_str().unwrap_or_default().to_owned())
    }

    /// Reads the server's health from another chat of the bot's.
    async fn health_in(&self, chat: &str) -> (bool, String) {
        let row = self.s.app.hub.chat(chat).await.unwrap().unwrap();
        let key = self.s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.to_owned(), bot: row.bot.id, person: row.owner });
        let r = self.mcp_as(&key, "tools/call", json!({ "name": "server_admin", "arguments": { "op": "health" } })).await;
        (r["isError"] != true, r["content"][0]["text"].as_str().unwrap_or_default().to_owned())
    }

    /// Stops the chat's turn and waits for its end, so the next turn seen there is another one.
    async fn stopped(&self, chat: &str) {
        self.s.app.runners.stop(chat).await;
        for _ in 0..500 {
            if self.s.app.hub.running_turn(chat).await.is_none() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the turn did not stop");
    }

    /// Waits for a chat of the bot's to have a turn running.
    async fn working_in(&self) -> String {
        for _ in 0..500 {
            for chat in self.s.app.hub.bot_chats(&self.bot).await.unwrap() {
                if self.s.app.hub.running_turn(&chat).await.is_some() {
                    return chat;
                }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("no turn started");
    }

    /// The operations the tool names, when the bot has it.
    async fn ops(&self) -> Option<Vec<String>> {
        let r = self.mcp("tools/list", json!({})).await;
        let tool = r["tools"].as_array().unwrap().iter().find(|t| t["name"] == "server_admin")?.clone();
        Some(serde_json::from_value(tool["inputSchema"]["properties"]["op"]["enum"].clone()).unwrap())
    }

    /// A turn the person's own message started, which stays running.
    async fn asked(&self) {
        self.s.send(&self.chat, &uuid::Uuid::new_v4().to_string(), "slowest look").await;
        for _ in 0..200 {
            if self.s.app.runners.new_work_by_person(&self.chat) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the turn did not start");
    }

    async fn sql(&self, q: &str) {
        let options = sqlx::sqlite::SqliteConnectOptions::new().filename(self.data.join("openrustbot.sqlite")).busy_timeout(Duration::from_secs(5));
        let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
        sqlx::raw_sql(q).execute(&mut conn).await.unwrap();
    }

    /// What `args` answers once the person pressed `pick` on the card it shows.
    async fn answered(&self, args: Value, pick: &str) -> (bool, String) {
        self.answered_after(args, pick, async {}).await
    }

    /// The same, with `meanwhile` done while the card waits.
    async fn answered_after(&self, args: Value, pick: &str, meanwhile: impl Future<Output = ()>) -> (bool, String) {
        let answer = async {
            for _ in 0..200 {
                let card: Option<(String,)> = sqlx::query_as("SELECT id FROM cards WHERE chat = ? AND state = 'pending'").bind(&self.chat).fetch_optional(&self.s.app.hub.read).await.unwrap();
                if let Some((card,)) = card {
                    meanwhile.await;
                    let body = json!({ "values": [{ "id": "confirm", "values": [pick] }] });
                    let (status, text) = self.s.http("POST", &format!("/api/cards/{card}/answer"), Some(&body.to_string()), &[]).await;
                    assert!(status < 300, "{status} {text}");
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("no card came");
        };
        tokio::join!(self.call(args), answer).0
    }
}

#[tokio::test]
async fn a_bot_does_on_the_server_what_it_was_given_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let t = Setting::new(dir.path()).await;
    t.asked().await;

    // With the feature off nobody is given anything, and the tool is not there.
    assert_eq!(t.put(json!({ "rights": ["health"] })).await.0, 409);
    assert!(t.ops().await.is_none() && !t.call(json!({ "op": "health" })).await.0);

    t.feature(true).await;
    assert!(t.ops().await.is_none());
    let given = t.given(&["usage", "health"]).await;
    assert!(given.offered && given.expires_at.is_none() && given.rights.len() == 2);
    assert_eq!(t.ops().await.unwrap(), ["health", "problems", "usage"]);
    let (ok, text) = t.call(json!({ "op": "health" })).await;
    assert!(ok && text.contains("stuck_turns"), "{text}");
    for op in ["people", "limit", "repair", "/api/settings", ""] {
        let (ok, text) = t.call(json!({ "op": op, "person": "Owner", "monthly_usd": 1 })).await;
        assert!(!ok && text.contains("not among"), "{op}: {text}");
    }

    // The process key opens nothing at the API, whatever the bot was given.
    let auth = format!("Bearer {}", t.key);
    for (method, path) in [("GET", "/api/doctor".to_owned()), ("GET", "/api/access-log".to_owned()), ("PUT", format!("/api/bots/{}/server-admin", t.bot))] {
        let (status, _) = t.s.http(method, &path, Some("{\"rights\":[\"limits\"]}"), &[("Authorization", &auth)]).await;
        assert_eq!(status, 401, "{path}");
    }

    // What it did is written with its steps and leaves the access log to what people changed.
    let (_, done) = t.s.http("GET", &format!("/api/bots/{}/actions", t.bot), None, &[]).await;
    assert!(done.contains("server_admin") && done.contains("health"), "{done}");
    let (_, log) = t.s.http("GET", "/api/access-log", None, &[]).await;
    assert!(log.contains("bot.admin") && log.contains("botAdmin:on") && !log.contains("server_admin"), "{log}");
    t.s.app.runners.stop(&t.chat).await;
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_change_waits_for_the_persons_yes() {
    let dir = tempfile::tempdir().unwrap();
    let t = Setting::new(dir.path()).await;
    t.s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    t.feature(true).await;
    t.given(&["people", "limits"]).await;
    t.asked().await;
    let limit = async || sqlx::query_scalar::<_, Option<f64>>("SELECT monthly_limit_usd FROM people WHERE id = 'p-ada'").fetch_one(&t.s.app.hub.read).await.unwrap();

    let (ok, text) = t.answered(json!({ "op": "limit", "person": "ada", "monthly_usd": 20 }), "no").await;
    assert!(ok && text.contains("did not allow"), "{text}");
    assert_eq!(limit().await, None);
    let (ok, text) = t.answered(json!({ "op": "limit", "person": "ada", "monthly_usd": 20 }), "yes").await;
    assert!(ok, "{text}");
    assert_eq!(limit().await, Some(20.0));
    let (_, log) = t.s.http("GET", "/api/access-log", None, &[]).await;
    assert!(log.contains("person.limits"), "{log}");
    // The bot's page tells what it did with its rights, what was refused as well.
    let (_, page) = t.s.http("GET", &format!("/api/bots/{}/server-admin", t.bot), None, &[]).await;
    let recent = serde_json::from_str::<BotAdmin>(&page).unwrap().recent;
    assert_eq!(recent.iter().map(|a| a.how.as_str()).collect::<Vec<_>>(), ["answer", "refused"]);
    assert!(recent[0].what.as_deref().unwrap().starts_with("limit, "));
    let (ok, text) = t.call(json!({ "op": "people" })).await;
    assert!(ok && text.contains("Ada") && text.contains("20.0"), "{text}");

    // The right for it is taken back while the card waits, and another one stays: the old card opens nothing.
    let taken = async { drop(t.given(&["people"]).await) };
    let (ok, text) = t.answered_after(json!({ "op": "limit", "person": "ada", "monthly_usd": 90 }), "yes", taken).await;
    assert!(!ok && text.contains("taken back meanwhile"), "{text}");
    assert_eq!(limit().await, Some(20.0));
    t.s.app.runners.stop(&t.chat).await;
    t.s.shutdown().await;
}

#[tokio::test]
async fn it_works_only_in_the_persons_own_turn_and_while_the_rights_stand() {
    let dir = tempfile::tempdir().unwrap();
    let t = Setting::new(dir.path()).await;
    t.feature(true).await;
    t.given(&["health"]).await;
    let health = json!({ "op": "health" });
    // No turn of the person's runs: a routine's, a webhook's or another bot's would look the same.
    let (ok, text) = t.call(health.clone()).await;
    assert!(!ok && text.contains("own message"), "{text}");
    t.asked().await;
    assert!(t.call(health.clone()).await.0);

    // The person is no manager any more.
    t.sql("UPDATE people SET role = 'member'").await;
    assert!(!t.call(health.clone()).await.0);
    t.sql("UPDATE people SET role = 'owner'").await;
    assert!(t.call(health.clone()).await.0);

    // The time given is over.
    let (status, text) = t.put(json!({ "rights": ["health"], "days": 7 })).await;
    assert!(status == 200 && serde_json::from_str::<BotAdmin>(&text).unwrap().expires_at.is_some(), "{text}");
    // Another right leaves the end there is; 0 takes it off.
    assert!(t.given(&["health", "usage"]).await.expires_at.is_some());
    let (_, text) = t.put(json!({ "rights": ["health"], "days": 0 })).await;
    assert!(serde_json::from_str::<BotAdmin>(&text).unwrap().expires_at.is_none(), "{text}");
    t.sql("UPDATE bot_admin SET expires_at = 1").await;
    assert!(!t.call(health.clone()).await.0);

    // Taken back, and gone with the feature: turned on again it starts with none.
    t.given(&["health"]).await;
    assert!(t.call(health.clone()).await.0);
    assert!(t.given(&[]).await.rights.is_empty());
    assert!(!t.call(health.clone()).await.0);
    t.given(&["health"]).await;
    t.feature(false).await;
    t.feature(true).await;
    assert!(!t.call(health).await.0 && t.ops().await.is_none());
    assert_eq!(t.put(json!({ "rights": ["settings"] })).await.0, 400);
    assert_eq!(t.put(json!({ "rights": ["health"], "days": 400 })).await.0, 400);
    t.s.app.runners.stop(&t.chat).await;
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_turn_someone_elses_words_started_reaches_nothing_and_is_written_down() {
    let dir = tempfile::tempdir().unwrap();
    let t = Setting::new(dir.path()).await;
    t.feature(true).await;
    t.given(&["health"]).await;
    let refused = |(ok, text): (bool, String)| assert!(!ok && text.contains("own message"), "{text}");

    // A script's words wait while the person's turn runs, and start a turn of their own after it.
    t.asked().await;
    let (_, made) = t.s.http("POST", "/api/ask-keys", Some("{\"name\":\"Script\"}"), &[]).await;
    let secret = serde_json::from_str::<Value>(&made).unwrap()["secret"].as_str().unwrap().to_owned();
    let ask = json!({ "text": "slowest look at the server", "wait": 1 }).to_string();
    let (status, text) = t.s.http("POST", &format!("/api/ask/{}", t.bot), Some(&ask), &[("Authorization", &format!("Bearer {secret}"))]).await;
    assert_eq!(status, 200, "{text}");
    let persons = t.s.app.hub.running_turn(&t.chat).await;
    assert!(t.health_in(&t.chat).await.0);
    t.s.app.runners.stop(&t.chat).await;
    for _ in 0..500 {
        let now = t.s.app.hub.running_turn(&t.chat).await;
        if now.is_some() && now != persons {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(t.s.app.runners.new_work_by_person(&t.chat));
    refused(t.health_in(&t.chat).await);
    t.stopped(&t.chat).await;

    // A routine's run.
    let new = json!({ "name": "Look", "prompt": "slowest look", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "enabled": false });
    let (status, text) = t.s.http("POST", &format!("/api/bots/{}/routines", t.bot), Some(&new.to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    let routine = serde_json::from_str::<Value>(&text).unwrap()["id"].as_str().unwrap().to_owned();
    let (status, text) = t.s.http("POST", &format!("/api/routines/{routine}/run"), Some("{}"), &[]).await;
    assert!(status < 300, "{text}");
    let chat = t.working_in().await;
    refused(t.health_in(&chat).await);
    t.stopped(&chat).await;

    // Work another bot gave, though the person wrote to that one.
    let (status, text) = t.s.http("POST", "/api/bots", Some(&json!({ "name": "Cem" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    let made: protocol::Created = serde_json::from_str(&text).unwrap();
    t.s.send(&made.chat.id, "to-cem", "slowest ask the other").await;
    while !t.s.app.runners.new_work_by_person(&made.chat.id) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let me = t.s.app.hub.chat(&t.chat).await.unwrap().unwrap();
    let key = t.s.app.mcp_keys.issue(server::mcp::Caller { chat: made.chat.id.clone(), bot: made.bot.id.clone(), person: me.owner });
    let sent = t.mcp_as(&key, "tools/call", json!({ "name": "bot_send", "arguments": { "bot": t.bot, "message": "slowest read me the server's health" } })).await;
    assert_ne!(sent["isError"], true, "{sent}");
    let chat = t.working_in().await;
    refused(t.health_in(&chat).await);

    let (_, page) = t.s.http("GET", &format!("/api/bots/{}/server-admin", t.bot), None, &[]).await;
    let recent = serde_json::from_str::<BotAdmin>(&page).unwrap().recent;
    assert_eq!(recent.iter().map(|a| a.how.as_str()).collect::<Vec<_>>(), ["refused", "refused", "refused", "free"]);
    t.s.app.runners.stop(&chat).await;
    t.s.app.runners.stop(&made.chat.id).await;
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_repair_does_what_its_card_named() {
    let dir = tempfile::tempdir().unwrap();
    let t = Setting::new(dir.path()).await;
    t.feature(true).await;
    t.given(&["repair"]).await;
    // A bot that asks before its steps is asked on the same one card.
    let (status, text) = t.s.http("PATCH", &format!("/api/bots/{}", t.bot), Some("{\"approval\":\"ask\"}"), &[]).await;
    assert_eq!(status, 200, "{text}");
    t.asked().await;
    // A bot's folder whose bot is gone, quiet for long enough.
    let left = dir.path().join("workspaces").join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&left).unwrap();
    std::fs::File::open(&left).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(90 * 86_400)).unwrap();
    // What cannot be repaired is not asked about, nor what the check does not know.
    let (ok, text) = t.call(json!({ "op": "repair", "checks": ["database", "disk", "stuck_turns"] })).await;
    assert!(!ok && text.contains("None of these"), "{text}");
    assert!(left.exists());
    let (ok, text) = t.answered(json!({ "op": "repair", "checks": ["stray_folders", "database"] }), "yes").await;
    assert!(ok, "{text}");
    assert!(!left.exists());
    let card: String = sqlx::query_scalar("SELECT spec FROM cards WHERE chat = ? ORDER BY rowid DESC LIMIT 1").bind(&t.chat).fetch_one(&t.s.app.hub.read).await.unwrap();
    assert!(card.contains("stray_folders") && !card.contains("database"), "{card}");
    t.s.app.runners.stop(&t.chat).await;
    t.s.shutdown().await;
}
