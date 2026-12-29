//! One bot on two servers: linked by its owner on each, brought in line without anything of the server it is on being
//! lost or loosened, and gone from one without the other noticing.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Bot, BotChanges, BotPart, ExportedTemplate, LinkedBot, LinkedBots};
use serde_json::{Value, json};

async fn ask(s: &Server, method: &str, path: &str, body: Value) -> (u16, String) {
    let body = (!body.is_null()).then(|| body.to_string());
    s.http(method, path, body.as_deref(), &[]).await
}

async fn ok<T: serde::de::DeserializeOwned>(s: &Server, method: &str, path: &str, body: Value) -> T {
    let (status, text) = ask(s, method, path, body).await;
    assert_eq!(status, 200, "{method} {path}: {text}");
    serde_json::from_str(&text).unwrap()
}

async fn new_bot(s: &Server, name: &str) -> Bot {
    ok::<protocol::Created>(s, "POST", "/api/bots", json!({ "name": name })).await.bot
}

async fn bot(s: &Server, id: &str) -> Bot {
    s.app.hub.bot(id).await.unwrap().unwrap().1
}

/// Another person of the server, by the words their app signs in with.
async fn person(s: &Server, dir: &std::path::Path) -> String {
    use sha2::Digest;
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)").bind(hash).execute(&mut conn).await.unwrap();
    "Bearer d-ada.ada-secret".into()
}

fn parts(c: &BotChanges) -> Vec<BotPart> {
    c.changes.iter().map(|c| c.part).collect()
}

#[tokio::test]
async fn a_bot_is_linked_by_its_owner_on_each_server_and_leaves_one_alone() {
    let (here_dir, there_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (here, there) = (Server::start(here_dir.path()).await, Server::start(there_dir.path()).await);
    let (a, b, other) = (new_bot(&here, "Books").await, new_bot(&there, "Accounts").await, new_bot(&there, "Other").await);
    assert!(ok::<LinkedBots>(&here, "GET", "/api/linked-bots", Value::Null).await.bots.is_empty(), "off until asked for");

    let first: LinkedBot = ok(&here, "PUT", &format!("/api/bots/{}/link", a.id), json!({})).await;
    let again: LinkedBot = ok(&here, "PUT", &format!("/api/bots/{}/link", a.id), json!({})).await;
    assert_eq!(first, again);
    assert_eq!(ask(&there, "PUT", &format!("/api/bots/{}/link", b.id), json!({ "link": "Books" })).await.0, 400);
    let second: LinkedBot = ok(&there, "PUT", &format!("/api/bots/{}/link", b.id), json!({ "link": first.link })).await;
    assert_eq!((second.link.as_str(), second.bot.as_str()), (first.link.as_str(), b.id.as_str()));

    // One place on each server, and one link for each bot.
    assert_eq!(ask(&there, "PUT", &format!("/api/bots/{}/link", other.id), json!({ "link": first.link })).await.0, 409);
    let fresh: LinkedBot = ok(&there, "PUT", &format!("/api/bots/{}/link", other.id), json!({})).await;
    assert_eq!(ask(&there, "PUT", &format!("/api/bots/{}/link", b.id), json!({ "link": fresh.link })).await.0, 409);

    // The bot itself says nothing of it, to anyone.
    let (_, state) = ask(&here, "GET", "/api/state", Value::Null).await;
    assert!(!state.contains(&first.link));

    assert_eq!(ask(&there, "DELETE", &format!("/api/bots/{}/link", b.id), Value::Null).await.0, 204);
    assert_eq!(ok::<LinkedBots>(&there, "GET", "/api/linked-bots", Value::Null).await.bots, [fresh]);
    assert_eq!(ok::<LinkedBots>(&here, "GET", "/api/linked-bots", Value::Null).await.bots, [first]);
    there.shutdown().await;
    here.shutdown().await;
}

#[tokio::test]
async fn another_person_neither_links_a_bot_nor_sees_its_link() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let a = new_bot(&s, "Books").await;
    let link: LinkedBot = ok(&s, "PUT", &format!("/api/bots/{}/link", a.id), json!({})).await;
    let ada = person(&s, dir.path()).await;
    let as_ada = |method: &'static str, path: String, body: Value| {
        let (s, ada) = (&s, ada.clone());
        async move { s.http(method, &path, (!body.is_null()).then(|| body.to_string()).as_deref(), &[("Authorization", &ada)]).await }
    };
    for (method, path, body) in [
        ("PUT", format!("/api/bots/{}/link", a.id), json!({ "link": link.link })),
        ("DELETE", format!("/api/bots/{}/link", a.id), Value::Null),
        ("GET", format!("/api/bots/{}/definition", a.id), Value::Null),
        ("POST", format!("/api/bots/{}/match", a.id), json!({ "link": link.link, "template": {} })),
    ] {
        let (status, text) = as_ada(method, path.clone(), body).await;
        assert_eq!(status, 404, "{method} {path}: {text}");
    }
    let (status, text) = as_ada("GET", "/api/linked-bots".into(), Value::Null).await;
    assert_eq!((status, text.contains(&link.link)), (200, false), "{text}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_is_brought_in_line_once_looked_at_and_keeps_what_is_its_servers() {
    let (here_dir, there_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (here, there) = (Server::start(here_dir.path()).await, Server::start(there_dir.path()).await);
    let (a, b) = (new_bot(&here, "Books").await, new_bot(&there, "Accounts").await);
    let link: LinkedBot = ok(&here, "PUT", &format!("/api/bots/{}/link", a.id), json!({})).await;
    let link = link.link;

    let _: Bot = ok(&here, "PATCH", &format!("/api/bots/{}", a.id), json!({ "description": "Keeps the books.", "instructions": "Write every bill down.", "askRules": ["Bash(git push *)"], "allowRules": ["Bash(ls *)"] })).await;
    let _: Value = ok(&here, "PUT", &format!("/api/bots/{}/skills/bills", a.id), json!({ "description": "When a bill comes", "body": "File it." })).await;
    let routine = json!({ "name": "Month's end", "prompt": "Add the bills up.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "Europe/Istanbul", "enabled": true });
    let _: Value = ok(&here, "POST", &format!("/api/bots/{}/routines", a.id), routine).await;

    // What is only there: a tighter hand, a rule, a skill, a step let through and a switched on routine of the same name.
    let _: Bot = ok(&there, "PATCH", &format!("/api/bots/{}", b.id), json!({ "approval": "ask", "askRules": ["Bash(rm *)"], "allowRules": ["Bash(cat *)"] })).await;
    let _: Value = ok(&there, "PUT", &format!("/api/bots/{}/skills/own", b.id), json!({ "description": "When asked", "body": "Do it." })).await;
    let own = json!({ "name": "Month's end", "prompt": "Old words.", "schedule": { "type": "daily", "time": "08:00" }, "timezone": "Europe/Berlin", "enabled": true, "settings": { "hookSecret": "stays-here" } });
    let own: protocol::Routine = ok(&there, "POST", &format!("/api/bots/{}/routines", b.id), own).await;

    let out: ExportedTemplate = ok(&here, "GET", &format!("/api/bots/{}/definition", a.id), Value::Null).await;
    let at = format!("/api/bots/{}/match", b.id);
    let sent = |seen: Option<&str>| json!({ "link": link, "template": out.template, "timezone": "Europe/Istanbul", "seen": seen });
    assert_eq!(ask(&there, "POST", &at, sent(None)).await.0, 409, "not onto a bot that is not linked");
    let _: LinkedBot = ok(&there, "PUT", &format!("/api/bots/{}/link", b.id), json!({ "link": link })).await;

    let shown: BotChanges = ok(&there, "POST", &at, sent(None)).await;
    assert_eq!(parts(&shown), [BotPart::Name, BotPart::Description, BotPart::Instructions, BotPart::Rules, BotPart::Skill, BotPart::Routine], "{shown:?}");
    assert_eq!(shown.notes.len(), 1, "{:?}", shown.notes);
    assert!(!shown.done && bot(&there, &b.id).await.name == "Accounts", "looking changes nothing");

    // Changed meanwhile: what was looked at is not what would be done.
    let _: Bot = ok(&there, "PATCH", &format!("/api/bots/{}", b.id), json!({ "description": "Counts." })).await;
    assert_eq!(ask(&there, "POST", &at, sent(Some(&shown.seen))).await.0, 409);
    let shown: BotChanges = ok(&there, "POST", &at, sent(None)).await;
    assert!(ok::<BotChanges>(&there, "POST", &at, sent(Some(&shown.seen))).await.done);

    let now = bot(&there, &b.id).await;
    assert_eq!((now.name.as_str(), now.instructions.as_deref(), now.approval.as_deref()), ("Books", Some("Write every bill down."), Some("ask")));
    assert_eq!((now.ask_rules, now.allow_rules), (vec!["Bash(rm *)".to_owned(), "Bash(git push *)".into()], vec!["Bash(cat *)".to_owned()]));
    let (_, skills) = ask(&there, "GET", &format!("/api/bots/{}/skills", b.id), Value::Null).await;
    assert!(skills.contains("bills") && skills.contains("own"), "{skills}");
    let (_, r) = server::routines::get(&there.app, &own.id).await.unwrap().unwrap();
    assert_eq!((r.prompt.as_str(), r.enabled, r.timezone.as_str(), r.settings.hook_secret.as_deref()), ("Add the bills up.", true, "Europe/Berlin", Some("stays-here")));

    let same: BotChanges = ok(&there, "POST", &at, sent(None)).await;
    assert!(same.changes.is_empty(), "asked again there is nothing left to do: {same:?}");
    there.shutdown().await;
    here.shutdown().await;
}

#[tokio::test]
async fn a_new_routine_comes_switched_off_and_a_key_in_the_words_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let b = new_bot(&s, "Books").await;
    let link: LinkedBot = ok(&s, "PUT", &format!("/api/bots/{}/link", b.id), json!({})).await;
    let at = format!("/api/bots/{}/match", b.id);
    let template = |instructions: &str| {
        json!({ "version": 1, "name": "Books", "agents": [{ "key": "books", "name": "Books", "instructions": instructions }],
            "routines": [{ "key": "end", "agent": "books", "name": "End", "prompt": "Add up.", "schedule": { "type": "daily", "time": "09:00" } }] })
    };
    let sent = |t: Value, seen: Option<&str>| json!({ "link": link.link, "template": t, "seen": seen });
    let (status, text) = ask(&s, "POST", &at, sent(template("Use sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGH"), None)).await;
    assert!(status == 400 && !text.contains("sk-ant"), "{status} {text}");
    let mut odd = template("Add.");
    odd["agents"][0]["allowRules"] = json!(["Bash"]);
    assert_eq!(ask(&s, "POST", &at, sent(odd, None)).await.0, 400, "a field that would let a bot do more is not one");

    let shown: BotChanges = ok(&s, "POST", &at, sent(template("Add."), None)).await;
    assert_eq!(parts(&shown), [BotPart::Instructions, BotPart::Routine]);
    let _: BotChanges = ok(&s, "POST", &at, sent(template("Add."), Some(&shown.seen))).await;
    let have: Vec<protocol::Routine> = ok(&s, "GET", "/api/routines", Value::Null).await;
    assert_eq!(have.iter().map(|r| (r.name.as_str(), r.enabled)).collect::<Vec<_>>(), [("End", false)]);
    s.shutdown().await;
}
