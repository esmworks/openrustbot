//! A look over the person's work at its time is left out, with no AI, only when it is known that nothing came since
//! the last one: words said to a bot, new mail or a changed event let it go, and so does everything that cannot be
//! told (another service, a read that failed, words of the person's own as its instructions).
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::extract::{OriginalUri, State};
use common::*;
use protocol::Routine;
use serde_json::{Value, json};
use sqlx::Connection;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The person's followed work on a server of its own, where it is noon for the person whenever the test runs, so a
/// look some seconds ago is one of the same day.
struct Followed {
    s: Server,
    db: sqlx::SqliteConnection,
    routine: String,
    /// Why the last look that did not go was left out.
    why: Option<String>,
    _dir: tempfile::TempDir,
}

impl Followed {
    async fn start() -> Followed {
        let dir = tempfile::tempdir().unwrap();
        let s = Server::start(dir.path()).await;
        s.chat().await;
        let (status, text) = s.http("PATCH", "/api/memory", Some(&json!({ "workFinder": true, "timezone": "UTC" }).to_string()), &[]).await;
        assert_eq!(status, 200, "{text}");
        let db = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
        let mut f = Followed { s, db, routine: String::new(), why: None, _dir: dir };
        f.routine = f.shown().await.id;
        f.stop().await;
        let ahead = 12 - (server::now_ms() / 3_600_000 % 24);
        let zone = if ahead >= 0 { format!("Etc/GMT-{ahead}") } else { format!("Etc/GMT+{}", -ahead) };
        sqlx::query("UPDATE routines SET timezone = ? WHERE id = ?").bind(zone).bind(&f.routine).execute(&mut f.db).await.unwrap();
        f
    }

    /// The routine behind it, as the apps get it.
    async fn shown(&self) -> Routine {
        let (_, text) = self.s.http("GET", "/api/routines", None, &[]).await;
        serde_json::from_str::<Vec<Routine>>(&text).unwrap().into_iter().find(|r| r.follows_work).unwrap()
    }

    /// The state and reason of its newest run.
    async fn newest(&mut self) -> (String, Option<String>) {
        sqlx::query_as("SELECT status, reason FROM routine_runs WHERE routine = ? ORDER BY started_at DESC, rowid DESC LIMIT 1").bind(&self.routine).fetch_one(&mut self.db).await.unwrap()
    }

    /// Stops the look that goes: the script engine would take many seconds to write its long words back. Asked once, as
    /// each stop starts the script's wait for its next event over.
    async fn stop(&mut self) {
        let mut asked = false;
        for _ in 0..1000 {
            if self.newest().await.0 != "running" {
                return;
            }
            let chat: Option<String> = sqlx::query_scalar("SELECT chat FROM routine_runs WHERE routine = ? AND status = 'running'").bind(&self.routine).fetch_optional(&mut self.db).await.unwrap().flatten();
            if !asked
                && let Some(chat) = chat
                && self.s.app.hub.running_turn(&chat).await.is_some()
            {
                assert_eq!(self.s.http("POST", &format!("/api/chats/{chat}/stop"), None, &[]).await.0, 204);
                asked = true;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the look did not stop");
    }

    /// How many turns are over.
    async fn over(&mut self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM turns WHERE status != 'running'").fetch_one(&mut self.db).await.unwrap()
    }

    /// Waits until one more turn than `before` is over: a look that comes in the same chat waits behind it, and the
    /// stop meant for the look would stop that turn instead.
    async fn answered(&mut self, before: i64) {
        for _ in 0..1000 {
            if self.over().await > before {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the turn did not end");
    }

    /// Keeps a look that finished `ago` milliseconds ago as the only one that did, and as the week's look over all of it.
    async fn looked(&mut self, ago: i64) -> i64 {
        // What was written just now is before the look, not in the same millisecond.
        tokio::time::sleep(Duration::from_millis(5)).await;
        let at = server::now_ms() - ago;
        sqlx::query("DELETE FROM routine_runs WHERE routine = ? AND status = 'done'").bind(&self.routine).execute(&mut self.db).await.unwrap();
        let id = server::new_id();
        sqlx::query("UPDATE people SET work_sweep = ? WHERE work_finder = ?").bind(&id).bind(&self.routine).execute(&mut self.db).await.unwrap();
        sqlx::query("INSERT INTO routine_runs (id, routine, started_at, ended_at, status, outcome) VALUES (?, ?, ?, ?, 'done', 'ok')")
            .bind(id)
            .bind(&self.routine)
            .bind(at)
            .bind(at)
            .execute(&mut self.db)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(5)).await;
        at
    }

    /// Whether the look goes when its time comes now; one that does is stopped.
    async fn goes(&mut self) -> bool {
        let now = server::now_ms();
        sqlx::query("UPDATE routines SET next_run_at = ? WHERE id = ?").bind(now).bind(&self.routine).execute(&mut self.db).await.unwrap();
        server::routines::tick(&self.s.app, now).await.unwrap();
        let (status, reason) = self.newest().await;
        if status == "skipped" {
            self.why = reason;
            return false;
        }
        self.stop().await;
        true
    }

    /// Runs a statement on the server's database.
    async fn sql(&mut self, sql: &str) {
        sqlx::raw_sql(sql).execute(&mut self.db).await.unwrap();
    }

    /// A signed-in connection of the person's to `catalog`'s service, or to one of their own.
    async fn connect(&mut self, slug: &str, catalog: Option<&str>, tools: Value) {
        self.connect_of(&self.s.app.owner.id.clone(), slug, catalog, tools).await;
    }

    async fn connect_of(&mut self, owner: &str, slug: &str, catalog: Option<&str>, tools: Value) {
        let id = server::new_id();
        let sealed = self.s.app.secrets.seal(&json!({ "token": "tok-0001" }).to_string(), format!("connection:{id}:{owner}").as_bytes());
        sqlx::query(
            "INSERT INTO connections (id, owner, slug, name, catalog, url, auth, secrets, status, tools, all_bots, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, 'https://example.com/mcp', 'token', ?, 'connected', ?, 1, 0, 0)",
        )
        .bind(id)
        .bind(owner)
        .bind(slug)
        .bind(slug)
        .bind(catalog)
        .bind(sealed)
        .bind(tools.to_string())
        .execute(&mut self.db)
        .await
        .unwrap();
    }

    async fn disconnect(&mut self, slug: &str) {
        sqlx::query("DELETE FROM connections WHERE slug = ?").bind(slug).execute(&mut self.db).await.unwrap();
    }
}

#[tokio::test]
async fn a_look_with_nothing_new_is_left_out_and_words_said_to_a_bot_let_it_go() {
    let mut f = Followed::start().await;
    assert!(f.goes().await, "the first look was stopped, so nothing was looked at yet");

    let at = f.looked(0).await;
    assert!(!f.goes().await);
    assert_eq!(f.why.as_deref(), Some("Nothing new came since the last look."));
    assert!(f.shown().await.looked_at.unwrap() > at, "the person sees that it looked");

    // A routine's instructions stand in a chat as the person's message, but they said nothing.
    let chat = f.s.chat().await;
    let bot = f.s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let new = json!({ "name": "Rapor", "prompt": "say .", "schedule": { "type": "manual" }, "timezone": "UTC" }).to_string();
    let (status, text) = f.s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&new), &[]).await;
    assert_eq!(status, 200, "{text}");
    let other = serde_json::from_str::<Routine>(&text).unwrap().id;
    let before = f.over().await;
    assert_eq!(f.s.http("POST", &format!("/api/routines/{other}/run"), None, &[]).await.0, 200);
    let said: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE author_kind = 'person' AND text = 'say .' AND created_at > ?").bind(at).fetch_one(&mut f.db).await.unwrap();
    assert_eq!(said, 1);
    f.answered(before).await;
    assert!(!f.goes().await);

    let before = f.over().await;
    f.s.send(&chat, "n1", "yarın Ayşe'yi arayacağım").await;
    f.answered(before).await;
    assert!(f.goes().await);
    assert!(f.goes().await, "a look that was stopped saw to nothing");
    f.looked(0).await;
    assert!(!f.goes().await);

    // What the person wrote to someone else may hold what they said they would do.
    let (owner, now) = (f.s.app.owner.id.clone(), server::now_ms());
    sqlx::query("INSERT INTO whatsapp_links (id, person, created_at) VALUES ('l', ?, 0)").bind(owner).execute(&mut f.db).await.unwrap();
    sqlx::query("INSERT INTO whatsapp_chats (link, chat) VALUES ('l', 'c')").execute(&mut f.db).await.unwrap();
    sqlx::query("INSERT INTO whatsapp_messages (link, chat, id, from_me, at, text, kept_at) VALUES ('l', 'c', 'm', 1, 0, 'yarın ararım', ?)").bind(now).execute(&mut f.db).await.unwrap();
    assert!(f.goes().await);
    f.looked(0).await;
    assert!(!f.goes().await);

    // The first look of a day goes whatever came.
    f.looked(14 * 3_600_000).await;
    assert!(f.goes().await);

    // So does the week's look over all of it, while none is done.
    f.looked(0).await;
    f.sql("UPDATE people SET work_sweep = NULL;").await;
    assert!(f.goes().await);

    // A routine made before keeps the words it was made with, which are as much its own.
    f.looked(0).await;
    let (now, before) = ("on your first, at the last week.", "on your first, at most the last day.");
    assert!(f.shown().await.prompt.contains(now));
    f.sql(&format!("UPDATE routines SET prompt = replace(prompt, '{now}', '{before}') WHERE id IN (SELECT work_finder FROM people);")).await;
    assert!(!f.goes().await);

    // Instructions of the person's own may ask for more than what came.
    f.looked(0).await;
    sqlx::query("UPDATE routines SET prompt = 'say .' WHERE id = ?").bind(&f.routine).execute(&mut f.db).await.unwrap();
    assert!(f.goes().await);
    f.s.shutdown().await;
}

/// What the fake Google answers with, and the addresses it was asked.
#[derive(Default)]
struct Google {
    mail: Value,
    events: Value,
    asked: Vec<String>,
}

async fn google(s: &Server) -> Arc<Mutex<Google>> {
    async fn answer(State(g): State<Arc<Mutex<Google>>>, OriginalUri(uri): OriginalUri) -> axum::response::Response {
        use axum::response::IntoResponse;
        let mut g = g.lock().unwrap();
        g.asked.push(uri.to_string());
        let found = if uri.path().starts_with("/gmail") { &g.mail } else { &g.events };
        match found {
            Value::Null => axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            Value::String(page) => page.clone().into_response(),
            found => axum::Json(found.clone()).into_response(),
        }
    }
    let g = Arc::new(Mutex::new(Google { mail: json!({ "resultSizeEstimate": 0 }), events: json!({ "items": [] }), asked: vec![] }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let router = axum::Router::new().fallback(answer).with_state(g.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    s.app.connections.set_gmail(server::connections::GmailAddresses { api: format!("{base}/gmail"), ..s.app.connections.gmail() });
    s.app.connections.set_calendar_api(&format!("{base}/calendar"));
    g
}

#[tokio::test]
async fn new_mail_a_changed_event_and_what_cannot_be_told_let_a_look_go() {
    let mut f = Followed::start().await;
    let g = google(&f.s).await;
    f.connect("gmail", Some("gmail"), json!([])).await;
    f.connect("google-calendar", Some("google-calendar"), json!([])).await;
    f.looked(0).await;
    assert!(!f.goes().await);
    let asked = std::mem::take(&mut g.lock().unwrap().asked);
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked.iter().any(|u| !u.contains("labelIds") && u.contains("q=after:")) && asked.iter().any(|u| u.contains("updatedMin=")), "{asked:?}");

    let set = |mail: Value, events: Value| {
        let mut g = g.lock().unwrap();
        (g.mail, g.events) = (mail, events);
    };
    let none = || (json!({}), json!({ "items": [] }));
    for (what, mail, events) in [
        ("a mail", json!({ "messages": [{ "id": "a" }] }), none().1),
        ("an event", none().0, json!({ "items": [{ "id": "e", "status": "cancelled" }] })),
        ("an empty page with more to come", none().0, json!({ "items": [], "nextPageToken": "p2" })),
        ("a read that failed", Value::Null, none().1),
        ("an answer that is no JSON", json!("<html>Sign in to the network</html>"), none().1),
    ] {
        set(mail, events);
        assert!(f.goes().await, "{what}");
    }
    set(none().0, none().1);
    assert!(!f.goes().await);

    // What waited in a mailbox before the person opened it to their bots is older than the look, and new to it.
    let id: String = sqlx::query_scalar("SELECT id FROM connections WHERE slug = 'gmail'").fetch_one(&mut f.db).await.unwrap();
    let (status, text) = f.s.http("PATCH", &format!("/api/connections/{id}"), Some(&json!({ "allBots": true }).to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    assert!(f.goes().await);
    f.looked(0).await;
    assert!(!f.goes().await);

    // Another service with a tool a look may call can hold anything; one with none, or only looked up in, cannot.
    let tool = |name: &str| json!([{ "name": name, "enabled": true }]);
    for (catalog, tools, goes) in [(Some("notion"), tool("search_pages"), true), (None, tool("list_items"), true), (Some("notion"), tool("create_page"), false), (Some("context7"), tool("get_docs"), false)] {
        f.connect("other", catalog, tools.clone()).await;
        assert_eq!(f.goes().await, goes, "{catalog:?} {tools}");
        f.disconnect("other").await;
    }
    f.s.shutdown().await;
}

#[tokio::test]
async fn what_waits_on_the_server_and_settings_of_the_person_s_own_let_a_look_go() {
    let mut f = Followed::start().await;
    f.looked(0).await;
    assert!(!f.goes().await);

    let (status, text) = f.s.http("POST", "/api/tasks", Some(&json!({ "title": "Teklifi bugün gönder" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    assert!(f.goes().await, "a task on the person's board");
    f.looked(0).await;
    assert!(!f.goes().await);

    let bot = f.shown().await.bot;
    let owner = f.s.app.owner.id.clone();
    f.sql(&format!(
        "INSERT INTO people (id, name, created_at) VALUES ('p2', 'Ayşe', 0);
         INSERT INTO chats (id, owner, bot, title, session_id, created_at, group_chat) VALUES ('g', '{owner}', '{bot}', 'g', 'g', 0, 1);"
    ))
    .await;
    let now = server::now_ms();
    f.sql(&format!(
        "INSERT INTO turns (id, chat, bot, status, started_at) VALUES ('t', 'g', '{bot}', 'running', 0);
         INSERT INTO cards (id, chat, turn, bot, spec, state, created_at) VALUES ('k', 'g', 't', '{bot}', '{{}}', 'pending', {now});"
    ))
    .await;
    assert!(f.goes().await, "a bot's question that waits");
    f.looked(0).await;
    assert!(!f.goes().await, "one that waited at the last look is not new");

    let now = server::now_ms();
    f.sql(&format!(
        "INSERT INTO messages (id, chat, author_kind, author_id, parts, text, status, client_nonce, created_at, rev)
         VALUES ('m', 'g', 'person', 'p2', '[]', 'Sözleşmeyi bugün gönderir misin?', 'done', 'n', {now}, 0);"
    ))
    .await;
    assert!(f.goes().await, "words of someone else in a group chat");
    f.looked(0).await;
    assert!(!f.goes().await);

    // A chat app link that cannot be opened does not say that the assistant is in none.
    f.sql(&format!("INSERT INTO chat_app_links (bot, kind, token, account_id, name, person, paired_user, created_at) VALUES ('{bot}', 'slack', x'00', 'a', 'a', '{owner}', 'u', 0);")).await;
    assert!(f.goes().await);
    f.sql("DELETE FROM chat_app_links;").await;
    assert!(!f.goes().await);

    f.sql("UPDATE routines SET settings = json_set(settings, '$.carryReport', json('true')) WHERE id IN (SELECT work_finder FROM people);").await;
    assert!(f.goes().await, "settings of the person's own");
    f.s.shutdown().await;
}

#[tokio::test]
async fn everyone_s_looks_are_asked_about_at_once() {
    /// Gives an empty mailbox only once both people's are asked for.
    async fn both(State(b): State<Arc<tokio::sync::Barrier>>) -> axum::response::Response {
        use axum::response::IntoResponse;
        match tokio::time::timeout(Duration::from_secs(5), b.wait()).await {
            Ok(_) => axum::Json(json!({})).into_response(),
            Err(_) => axum::http::StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        }
    }
    let mut f = Followed::start().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}", listener.local_addr().unwrap());
    let router = axum::Router::new().fallback(both).with_state(Arc::new(tokio::sync::Barrier::new(2)));
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    f.s.app.connections.set_gmail(server::connections::GmailAddresses { api, ..f.s.app.connections.gmail() });

    let first = f.routine.clone();
    f.sql(&format!(
        "INSERT INTO people (id, name, created_at, work_finder) VALUES ('p2', 'Ayşe', 0, 'r2');
         CREATE TEMP TABLE copied AS SELECT * FROM routines WHERE id = '{first}';
         UPDATE copied SET id = 'r2', owner = 'p2';
         INSERT INTO routines SELECT * FROM copied;"
    ))
    .await;
    f.connect("gmail", Some("gmail"), json!([])).await;
    f.connect_of("p2", "gmail", Some("gmail"), json!([])).await;
    f.looked(0).await;
    f.routine = "r2".into();
    f.looked(0).await;

    let now = server::now_ms();
    f.sql(&format!("UPDATE routines SET next_run_at = {now};")).await;
    server::routines::tick(&f.s.app, now).await.unwrap();
    assert_eq!(f.newest().await.0, "skipped");
    f.routine = first;
    assert_eq!(f.newest().await.0, "skipped");
    f.s.shutdown().await;
}

#[tokio::test]
async fn looks_whose_words_go_unanswered_are_spaced_out_until_the_person_reacts() {
    let mut f = Followed::start().await;
    f.looked(0).await;
    let chat = f.s.chat().await;
    let bot = f.shown().await.bot;
    let base = server::now_ms() - 600_000;
    let told = |n: i64| {
        format!(
            "INSERT INTO messages (id, chat, author_kind, author_id, parts, text, status, created_at, rev) VALUES ('m{n}', '{chat}', 'bot', '{bot}', '[]', 'x', 'done', {at}, 0);
             INSERT INTO routine_runs (id, routine, started_at, ended_at, status, outcome, message, chat) VALUES ('r{n}', '{}', {at}, {at}, 'done', 'ok', 'm{n}', '{chat}');",
            f.routine,
            at = base + n * 1000,
        )
    };
    let all: Vec<String> = (0..6).map(told).collect();
    // Something new comes below, so only the silence can hold a look back.
    for one in &all[..5] {
        f.sql(one).await;
    }
    let (status, text) = f.s.http("POST", "/api/tasks", Some(&json!({ "title": "Teklifi bugün gönder" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    assert!(f.goes().await, "five are not enough");
    f.sql(&all[5]).await;
    assert!(!f.goes().await);
    assert!(f.why.as_deref().unwrap().contains("did not react"), "{:?}", f.why);
    assert!(f.shown().await.looked_at.is_some());

    // Closing or putting off one of its matters is a reaction, and so are words in the chat.
    let routine = f.routine.clone();
    let alert = |column: &str| format!("INSERT INTO routine_alerts (routine, key, title, first_at, updated_at, {column}) VALUES ('{routine}', 'k', 't', 0, 0, {});", server::now_ms());
    for column in ["closed_at", "snoozed_until"] {
        f.sql(&alert(column)).await;
        assert!(f.goes().await, "{column}");
        f.sql("DELETE FROM routine_alerts;").await;
        assert!(!f.goes().await);
    }
    let before = f.over().await;
    f.s.send(&chat, "n1", "tamam").await;
    f.answered(before).await;
    assert!(f.goes().await);
    f.s.shutdown().await;
}
