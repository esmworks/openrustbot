//! What a bot may use of the vault: all of it until the person limits it, then what it was given, and of the server's
//! own vault only what those who look after the server gave it.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Card, CardState, ServerMsg, ServerVault, VaultAccess, VaultKey, VaultLogin, VaultUses};
use serde_json::{Value, json};
use sha2::Digest;
use std::sync::{Arc, Mutex};

/// The `Authorization` header and body of every request the outside service got.
type Seen = Arc<Mutex<Vec<(String, String)>>>;

const SIGN_IN: &str = r#"<html><head><title>Sign in</title></head><body><form action="/signed" method="post"><input type="email" name="email"><input type="password" name="pw"><button>Sign in</button></form></body></html>"#;

async fn outside(seen: Seen) -> String {
    let answer = move |headers: axum::http::HeaderMap, body: String| async move {
        let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
        seen.lock().unwrap().push((auth, body));
        "ok"
    };
    let app = axum::Router::new()
        .route("/echo", axum::routing::get(answer.clone()).post(answer.clone()))
        .route("/login", axum::routing::get(|| async { axum::response::Html(SIGN_IN) }))
        .route("/signed", axum::routing::post(answer));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

/// The server, a bot of its owner in a running turn, and Ada, who only uses the server, with a bot of hers.
struct Setting {
    s: Server,
    base: String,
    seen: Seen,
    bot: String,
    key: String,
    ada: String,
    hers: String,
    her_key: String,
    _dir: tempfile::TempDir,
}

impl Setting {
    async fn new() -> Self {
        let seen: Seen = Arc::default();
        let base = outside(seen.clone()).await;
        let dir = tempfile::tempdir().unwrap();
        let s = Server::start(dir.path()).await;
        let chat = s.chat().await;
        let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
        s.app.hub.start_turn(&row, &[]).await.unwrap();
        let bot = row.bot.id.clone();
        let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.clone(), person: row.owner.clone() });
        s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
        let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
        let options = sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("openrustbot.sqlite"));
        let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
        sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
            .bind(hash)
            .execute(&mut conn)
            .await
            .unwrap();
        let ada = "Bearer d-ada.ada-secret".to_owned();
        let (_, made) = s.http("POST", "/api/bots", Some(r#"{"name":"Hers","engine":"script"}"#), &[("Authorization", &ada)]).await;
        let hers = serde_json::from_str::<protocol::Created>(&made).unwrap().bot.id;
        let her_key = s.app.mcp_keys.issue(server::mcp::Caller { chat, bot: hers.clone(), person: "p-ada".into() });
        Self { s, base, seen, bot, key, ada, hers, her_key, _dir: dir }
    }

    async fn ok(&self, method: &str, path: &str, body: Value) -> String {
        let (status, text) = self.s.http(method, path, Some(&body.to_string()), &[]).await;
        assert!(status < 300, "{method} {path}: {status} {text}");
        text
    }

    async fn keep_key(&self, path: &str, name: &str) -> VaultKey {
        serde_json::from_str(&self.ok("POST", path, json!({ "name": name, "origin": self.base, "secret": format!("sk-{name}-SECRET") })).await).unwrap()
    }

    async fn limit(&self, limited: bool) -> VaultAccess {
        serde_json::from_str(&self.ok("PUT", &format!("/api/vault/access/{}", self.bot), json!({ "limited": limited })).await).unwrap()
    }

    fn own(&self, kind: &str, item: &str) -> String {
        format!("/api/vault/access/{}/{kind}/{item}", self.bot)
    }

    /// A tool's answer, or the words it was refused with.
    fn call(&self, key: &str, tool: &str, args: Value) -> tokio::task::JoinHandle<Result<String, String>> {
        let (url, key) = (format!("http://{}/mcp", self.s.addr), key.to_owned());
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
        tokio::spawn(async move {
            let v: Value = reqwest::Client::new().post(url).bearer_auth(key).json(&body).send().await.unwrap().json().await.unwrap();
            let text = v["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned();
            if v["result"]["isError"] == true { Err(text) } else { Ok(text) }
        })
    }

    async fn send(&self, name: &str) -> Result<String, String> {
        self.call(&self.key, "api_request", json!({ "key": name, "url": format!("{}/echo", self.base) })).await.unwrap()
    }

    fn sent(&self) -> usize {
        self.seen.lock().unwrap().len()
    }

    async fn logged(&self) -> Vec<(String, Option<String>, String)> {
        sqlx::query_as("SELECT action, name, fields FROM access_log WHERE action LIKE '%vault%' ORDER BY id").fetch_all(&self.s.app.hub.read).await.unwrap()
    }
}

async fn asked_card(feed: &mut Feed) -> Card {
    loop {
        if let ServerMsg::Card { card, .. } = feed.next().await
            && card.state == CardState::Pending
        {
            return *card;
        }
    }
}

async fn press(s: &Server, card: &Card, question: &str, value: &str) {
    let body = json!({ "values": [{ "id": question, "values": [value] }] }).to_string();
    let (status, text) = s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
}

#[tokio::test]
async fn a_bot_uses_the_whole_vault_until_it_is_limited_and_then_only_what_it_was_given() {
    let t = Setting::new().await;
    let crm = t.keep_key("/api/vault/keys", "crm").await;
    t.keep_key("/api/vault/keys", "bank").await;
    assert!(t.send("crm").await.is_ok());

    let access = t.limit(true).await;
    assert!(access.limited && access.items.len() == 2 && access.items.iter().all(|i| !i.granted), "{access:?}");
    let why = t.send("crm").await.unwrap_err();
    assert!(why.contains("has not given it to you") && t.sent() == 1, "{why}");
    let listed = t.call(&t.key, "api_keys_list", json!({})).await.unwrap().unwrap();
    assert!(!listed.contains("crm") && !listed.contains("bank"), "{listed}");

    t.ok("PUT", &t.own("key", &crm.id), json!({})).await;
    assert!(t.send("crm").await.is_ok());
    assert!(t.send("bank").await.is_err());
    // The key typed anew is the same key to the bots that have it.
    t.keep_key("/api/vault/keys", "crm").await;
    assert!(t.send("crm").await.is_ok());
    let access: VaultAccess = serde_json::from_str(&t.s.http("GET", &format!("/api/vault/access/{}", t.bot), None, &[]).await.1).unwrap();
    let crm = access.items.iter().find(|i| i.granted).unwrap().clone();
    assert_eq!((crm.name.as_str(), access.items.iter().filter(|i| i.granted).count()), ("crm", 1));

    let sent = t.sent();
    assert_eq!(t.s.http("DELETE", &t.own("key", &crm.item), None, &[]).await.0, 200);
    assert!(t.send("crm").await.is_err() && t.sent() == sent);
    // Given until a time, it ends by itself; a time gone by is no time.
    assert_eq!(t.s.http("PUT", &t.own("key", &crm.item), Some(r#"{"expiresAt":1}"#), &[]).await.0, 400);
    t.ok("PUT", &t.own("key", &crm.item), json!({ "expiresAt": server::now_ms() + 400 })).await;
    assert!(t.send("crm").await.is_ok());
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert!(t.send("crm").await.is_err());

    t.limit(false).await;
    assert!(t.send("bank").await.is_ok());

    // Every use is written down, and every change of who may, without what it is called.
    let uses: VaultUses = serde_json::from_str(&t.s.http("GET", "/api/vault/uses", None, &[]).await.1).unwrap();
    assert_eq!((uses.uses.len(), uses.uses[0].name.as_str(), uses.uses[0].place.as_str()), (t.sent(), "bank", t.base.as_str()));
    let logged = t.logged().await;
    let actions: Vec<&str> = logged.iter().map(|l| l.0.as_str()).collect();
    assert_eq!(actions, ["vault.limited", "vault.granted", "vault.revoked", "vault.granted", "vault.unlimited"]);
    assert!(!format!("{logged:?}").contains("crm"), "{logged:?}");
    t.s.shutdown().await;
}

#[tokio::test]
async fn no_one_gives_away_what_is_not_theirs() {
    let t = Setting::new().await;
    let mine = t.keep_key("/api/vault/keys", "crm").await;
    let auth = [("Authorization", t.ada.as_str())];
    // Ada neither sees the owner's bot nor gives hers the owner's key.
    assert_eq!(t.s.http("GET", &format!("/api/vault/access/{}", t.bot), None, &auth).await.0, 404);
    assert_eq!(t.s.http("PUT", &format!("/api/vault/access/{}/key/{}", t.hers, mine.id), Some("{}"), &auth).await.0, 404);
    let why = t.call(&t.her_key, "api_request", json!({ "key": "crm", "url": format!("{}/echo", t.base) })).await.unwrap().unwrap_err();
    assert!(why.contains("No key called crm") && t.sent() == 0, "{why}");
    t.s.shutdown().await;
}

#[tokio::test]
async fn what_is_taken_back_while_a_card_waits_is_not_used() {
    let t = Setting::new().await;
    let crm = t.keep_key("/api/vault/keys", "crm").await;
    t.limit(true).await;
    t.ok("PUT", &t.own("key", &crm.id), json!({})).await;
    let mut feed = t.s.connect(None).await;
    let posted = t.call(&t.key, "api_request", json!({ "key": "crm", "method": "POST", "url": format!("{}/echo", t.base), "body": "{}" }));
    let card = asked_card(&mut feed).await;
    assert_eq!(t.s.http("DELETE", &t.own("key", &crm.id), None, &[]).await.0, 200);
    press(&t.s, &card, "confirm", "yes").await;
    let why = posted.await.unwrap().unwrap_err();
    assert!(why.contains("taken back") && t.sent() == 0, "{why}");
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_limited_bot_has_what_it_asked_the_person_for_but_not_a_name_in_use() {
    let t = Setting::new().await;
    t.keep_key("/api/vault/keys", "bank").await;
    t.limit(true).await;
    let why = t.call(&t.key, "credential_request", json!({ "name": "bank", "origin": t.base, "why": "x" })).await.unwrap().unwrap_err();
    assert!(why.contains("has not given it to you"), "{why}");

    let mut feed = t.s.connect(None).await;
    let asked = t.call(&t.key, "credential_request", json!({ "name": "crm", "origin": t.base, "why": "x" }));
    let card = asked_card(&mut feed).await;
    press(&t.s, &card, "secret", "sk-typed").await;
    assert!(asked.await.unwrap().unwrap().contains("kept"));
    assert!(t.send("crm").await.is_ok());

    // Typed anew, a key it was given for a while is its own no longer than that.
    let until = async || sqlx::query_scalar::<_, Option<i64>>("SELECT expires_at FROM vault_grants WHERE kind = 'key'").fetch_one(&t.s.app.hub.read).await.unwrap();
    let item: String = sqlx::query_scalar("SELECT item FROM vault_grants WHERE kind = 'key'").fetch_one(&t.s.app.hub.read).await.unwrap();
    assert_eq!(until().await, None);
    let end = server::now_ms() + 86_400_000;
    t.ok("PUT", &t.own("key", &item), json!({ "expiresAt": end })).await;
    let asked = t.call(&t.key, "credential_request", json!({ "name": "crm", "origin": t.base, "why": "x" }));
    let card = asked_card(&mut feed).await;
    press(&t.s, &card, "secret", "sk-typed-anew").await;
    assert!(asked.await.unwrap().unwrap().contains("kept"));
    assert!(t.send("crm").await.is_ok());
    assert_eq!(until().await, Some(end));
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_trap_key_is_a_trap_for_a_limited_bot_too() {
    let t = Setting::new().await;
    t.ok("POST", "/api/vault/keys", json!({ "name": "payroll", "origin": t.base, "secret": "", "trap": true })).await;
    t.limit(true).await;
    assert!(t.call(&t.key, "api_keys_list", json!({})).await.unwrap().unwrap().contains("payroll"));
    assert!(t.send("payroll").await.unwrap_err().contains("your turn stops"));
    t.s.shutdown().await;
}

#[tokio::test]
async fn the_servers_vault_is_filled_by_its_managers_and_used_only_by_the_bots_it_was_given_to() {
    let t = Setting::new().await;
    let shared = t.keep_key("/api/server-vault/keys", "maps").await;
    // Someone who only uses the server neither sees it, fills it nor gives any of it.
    let auth = [("Authorization", t.ada.as_str())];
    let new = json!({ "name": "x", "origin": "https://api.example.com", "secret": "y" }).to_string();
    let hers = format!("/api/server-vault/access/{}/key/{}", t.hers, shared.id);
    for (method, path, body) in [("GET", "/api/server-vault", None), ("GET", "/api/server-vault/uses", None), ("POST", "/api/server-vault/keys", Some(new.as_str())), ("PUT", &hers, Some("{}"))] {
        assert_eq!(t.s.http(method, path, body, &auth).await.0, 403, "{method} {path}");
    }
    assert_eq!(t.s.http("PUT", &format!("/api/vault/access/{}/key/{}", t.hers, shared.id), Some("{}"), &auth).await.0, 404);

    // A bot has none of it ungiven, whether or not it is limited.
    assert!(t.send("maps").await.unwrap_err().contains("No key called maps"));
    let given: ServerVault = serde_json::from_str(&t.ok("PUT", &format!("/api/server-vault/access/{}/key/{}", t.bot, shared.id), json!({})).await).unwrap();
    assert_eq!(given.bots.iter().filter(|b| b.items == [shared.id.clone()]).map(|b| b.bot.as_str()).collect::<Vec<_>>(), [t.bot.as_str()]);
    assert!(t.send("maps").await.is_ok());
    assert_eq!(t.seen.lock().unwrap()[0].0, "Bearer sk-maps-SECRET");
    t.limit(true).await;
    assert!(t.send("maps").await.is_ok());

    // Its person sees that the bot has it; the managers see its use, and the person's own vault shows none.
    t.ok("PUT", &hers, json!({})).await;
    let access: VaultAccess = serde_json::from_str(&t.s.http("GET", &format!("/api/vault/access/{}", t.hers), None, &auth).await.1).unwrap();
    assert!(access.items.len() == 1 && access.items[0].server && access.items[0].name == "maps", "{access:?}");
    let listed = t.call(&t.her_key, "api_keys_list", json!({})).await.unwrap().unwrap();
    assert!(listed.contains("maps") && !listed.contains("SECRET"), "{listed}");
    let uses: VaultUses = serde_json::from_str(&t.s.http("GET", "/api/server-vault/uses", None, &[]).await.1).unwrap();
    assert!(uses.uses.len() == 2 && uses.uses[0].person.is_some(), "{uses:?}");
    assert!(serde_json::from_str::<VaultUses>(&t.s.http("GET", "/api/vault/uses", None, &[]).await.1).unwrap().uses.is_empty());

    let sent = t.sent();
    assert_eq!(t.s.http("DELETE", &format!("/api/server-vault/access/{}/key/{}", t.bot, shared.id), None, &[]).await.0, 200);
    assert!(t.send("maps").await.is_err() && t.sent() == sent);
    assert_eq!(t.s.http("DELETE", &format!("/api/server-vault/key/{}", shared.id), None, &[]).await.0, 204);
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM vault_grants").fetch_one(&t.s.app.hub.read).await.unwrap();
    assert_eq!(left, 0, "what is gone is given to no one");
    let logged = t.logged().await;
    assert_eq!(logged.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), ["server_vault.kept", "vault.granted", "vault.limited", "vault.granted", "vault.revoked", "server_vault.deleted"]);
    t.s.shutdown().await;
}

#[tokio::test]
async fn a_login_is_typed_only_for_a_bot_that_was_given_it() {
    if let Err(why) = server::browser::find_binary() {
        println!("skipped: no browser to drive here ({why:?})");
        return;
    }
    let t = Setting::new().await;
    t.ok("PATCH", &format!("/api/bots/{}", t.bot), json!({ "browser": true })).await;
    let new = |user: &str| json!({ "site": t.base, "username": user, "password": "S3cret-Pass!" });
    let mine: VaultLogin = serde_json::from_str(&t.ok("POST", "/api/vault/logins", new("ada@example.com")).await).unwrap();
    t.limit(true).await;
    t.call(&t.key, "browser_open", json!({ "url": format!("{}/login", t.base) })).await.unwrap().unwrap();
    let why = t.call(&t.key, "browser_login", json!({})).await.unwrap().unwrap_err();
    assert!(why.contains("has not given it to you") && t.sent() == 0, "{why}");

    // The server's login of another account is used in its place once given.
    let shared: VaultLogin = serde_json::from_str(&t.ok("POST", "/api/server-vault/logins", new("office@example.com")).await).unwrap();
    t.ok("PUT", &format!("/api/server-vault/access/{}/login/{}", t.bot, shared.id), json!({})).await;
    let done = t.call(&t.key, "browser_login", json!({})).await.unwrap().unwrap();
    assert!(!done.contains("S3cret"), "{done}");
    assert!(t.seen.lock().unwrap()[0].1.contains("office%40example.com"), "{:?}", t.seen);

    t.ok("PUT", &t.own("login", &mine.id), json!({})).await;
    t.call(&t.key, "browser_open", json!({ "url": format!("{}/login", t.base) })).await.unwrap().unwrap();
    t.call(&t.key, "browser_login", json!({ "account": "ada@example.com" })).await.unwrap().unwrap();
    assert!(t.seen.lock().unwrap()[1].1.contains("ada%40example.com"), "{:?}", t.seen);
    let uses: VaultUses = serde_json::from_str(&t.s.http("GET", "/api/vault/uses", None, &[]).await.1).unwrap();
    assert_eq!(uses.uses.iter().map(|u| u.name.as_str()).collect::<Vec<_>>(), ["ada@example.com"]);
    t.s.shutdown().await;
}
