//! Routines that start from outside the clock: a new mail, a row the person adds or changes, an event of the
//! calendar. Each starts a run once per item whatever the number of times it is seen, passes only what its filter
//! lets through, and starts nothing for what was there before it was turned on or for what a bot wrote. Gmail and
//! Google Calendar are played by a small server; the Slack trigger is tested with the Slack tests, which have the
//! fake workspace.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::extract::{Path, Query, State};
use axum::routing::get;
use base64::Engine;
use common::*;
use protocol::{Routine, RoutineHealth, RoutineRun, RunStatus};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const TOKEN: &str = "google-token-0001";

#[derive(Default)]
struct Google {
    /// Gmail's messages, as `format=full` shows them.
    mail: Vec<Value>,
    /// The calendar's events.
    events: Vec<Value>,
    /// The bearer tokens the APIs were called with.
    bearers: Vec<String>,
}

type Shared = Arc<Mutex<Google>>;

fn bearer(f: &Shared, headers: &axum::http::HeaderMap) {
    f.lock().unwrap().bearers.push(headers.get("authorization").and_then(|h| h.to_str().ok()).unwrap_or_default().to_owned());
}

async fn fake_google() -> (Shared, String) {
    let shared = Shared::default();
    let router = axum::Router::new()
        .route(
            "/gmail/messages",
            get(|State(f): State<Shared>, h: axum::http::HeaderMap, Query(q): Query<std::collections::HashMap<String, String>>| async move {
                bearer(&f, &h);
                // Newest first, a page at a time, as Gmail lists them.
                let size: usize = q.get("maxResults").and_then(|m| m.parse().ok()).unwrap_or(100);
                let from: usize = q.get("pageToken").and_then(|p| p.strip_prefix('p')).and_then(|p| p.parse().ok()).unwrap_or(0);
                let all: Vec<Value> = f.lock().unwrap().mail.iter().rev().map(|m| json!({ "id": m["id"] })).collect();
                let page: Vec<Value> = all.iter().skip(from).take(size).cloned().collect();
                let next = (from + size < all.len()).then(|| format!("p{}", from + size));
                axum::Json(json!({ "messages": page, "nextPageToken": next }))
            }),
        )
        .route(
            "/gmail/messages/{id}",
            get(|State(f): State<Shared>, Path(id): Path<String>| async move {
                let found = f.lock().unwrap().mail.iter().find(|m| m["id"] == id.as_str()).cloned();
                axum::Json(found.unwrap_or_default())
            }),
        )
        .route(
            "/calendar/calendars/primary/events",
            get(|State(f): State<Shared>, h: axum::http::HeaderMap| async move {
                bearer(&f, &h);
                axum::Json(json!({ "items": f.lock().unwrap().events.clone() }))
            }),
        )
        .with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (shared, base)
}

/// A message as Gmail's API gives it with `format=full`.
fn message(id: &str, at: i64, from: &str, subject: &str, text: &str) -> Value {
    let data = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(text);
    json!({ "id": id, "internalDate": at.to_string(), "snippet": text, "payload": {
        "mimeType": "multipart/alternative",
        "headers": [{ "name": "From", "value": from }, { "name": "To", "value": "me@example.com" }, { "name": "Subject", "value": subject }],
        "parts": [{ "mimeType": "text/plain", "body": { "data": data } }] } })
}

fn at(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).unwrap().to_string()
}

fn event(id: &str, title: &str, start: i64, end: i64) -> Value {
    json!({ "id": id, "summary": title, "start": { "dateTime": at(start) }, "end": { "dateTime": at(end) },
        "attendees": [{ "email": "ann@example.com" }], "organizer": { "email": "boss@example.com" } })
}

/// A connection of the server's owner that is signed in with a token, as a catalog service's would be.
async fn connect(s: &Server, dir: &std::path::Path, catalog: &str) {
    use sqlx::Connection;
    let (id, owner) = (server::new_id(), s.app.owner.id.clone());
    let sealed = s.app.secrets.seal(&json!({ "token": TOKEN }).to_string(), format!("connection:{id}:{owner}").as_bytes());
    let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.join("openrustbot.sqlite").display())).await.unwrap();
    sqlx::query(
        "INSERT INTO connections (id, owner, slug, name, catalog, url, auth, secrets, status, tools, all_bots, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, 'https://example.com/mcp', 'token', ?, 'connected', '[]', 1, 0, 0)",
    )
    .bind(id)
    .bind(owner)
    .bind(catalog)
    .bind(catalog)
    .bind(catalog)
    .bind(sealed)
    .execute(&mut conn)
    .await
    .unwrap();
}

async fn make(s: &Server, bot: &str, settings: Value) -> (u16, String) {
    let body = json!({ "name": "Tetikli", "prompt": "Gelene bak.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "settings": settings });
    s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await
}

async fn routine_of(s: &Server, bot: &str, settings: Value) -> Routine {
    let (status, body) = make(s, bot, settings).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn runs(s: &Server, routine: &str) -> Vec<RoutineRun> {
    let (_, body) = s.http("GET", &format!("/api/routines/{routine}/runs"), None, &[]).await;
    serde_json::from_str::<protocol::RoutineRuns>(&body).unwrap().runs
}

/// Waits until no run goes, so the next item does not meet a routine that is busy.
async fn settled(s: &Server, routine: &str) -> Vec<RoutineRun> {
    for _ in 0..1000 {
        let all = runs(s, routine).await;
        if all.iter().all(|r| r.status != RunStatus::Running) {
            return all;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("a run did not end");
}

async fn given_to(s: &Server, run: &str) -> String {
    sqlx::query_scalar("SELECT output FROM routine_step_runs WHERE run = ? AND position = 0").bind(run).fetch_one(&s.app.hub.read).await.unwrap()
}

async fn bot_of(s: &Server) -> String {
    let chat = s.chat().await;
    s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id
}

#[tokio::test]
async fn each_new_mail_that_passes_the_filter_starts_one_run_and_old_mail_none() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bot = bot_of(&s).await;
    let (google, base) = fake_google().await;
    s.app.connections.set_gmail(server::connections::GmailAddresses {
        mcp: format!("{base}/mcp"),
        authorize: format!("{base}/authorize"),
        token: format!("{base}/token"),
        revoke: format!("{base}/revoke"),
        api: format!("{base}/gmail"),
    });
    let r = routine_of(&s, &bot, json!({ "email": { "filter": "from~=boss@example.com\nsubject~=fatura" } })).await;
    assert_eq!(r.settings.email.as_ref().map(|t| t.filter.as_str()), Some("from~=boss@example.com\nsubject~=fatura"));

    // Without a Gmail connection nothing runs, and the routine says why.
    server::routine_mail::poll(&s.app, server::now_ms()).await;
    assert!(runs(&s, &r.id).await.is_empty());
    let (_, body) = s.http("GET", &format!("/api/routines/{}/health", r.id), None, &[]).await;
    assert_eq!(serde_json::from_str::<RoutineHealth>(&body).unwrap().trigger_problems, ["email-needs-gmail"]);

    connect(&s, dir.path(), "gmail").await;
    let now = server::now_ms();
    google.lock().unwrap().mail = vec![
        message("old1", now - 3_600_000, "Boss <boss@example.com>", "Eski fatura", "Önceden gelmişti."),
        message("new1", now + 1000, "Boss <boss@example.com>", "Fatura 42", "Merhaba, faturayı ekledim."),
        message("new2", now + 2000, "Biri <spam@example.org>", "Fatura 43", "Bu süzgeçten geçmez."),
    ];
    server::routine_mail::poll(&s.app, now + 5000).await;
    let all = settled(&s, &r.id).await;
    assert_eq!(all.len(), 1, "one mail passes: the old one is older than the trigger, the other is from someone else");
    let said = given_to(&s, &all[0].id).await;
    assert!(said.contains("Subject: Fatura 42") && said.contains("faturayı ekledim") && said.contains("<given>"), "{said}");
    assert!(google.lock().unwrap().bearers.iter().all(|b| b == &format!("Bearer {TOKEN}")));
    let (_, body) = s.http("GET", &format!("/api/routines/{}/health", r.id), None, &[]).await;
    assert!(serde_json::from_str::<RoutineHealth>(&body).unwrap().trigger_problems.is_empty(), "the problem is gone once Gmail answers");

    // Seen again, the same mail starts nothing; a new one starts one more.
    server::routine_mail::poll(&s.app, now + 10_000).await;
    assert_eq!(settled(&s, &r.id).await.len(), 1);
    google.lock().unwrap().mail.push(message("new3", now + 20_000, "boss@example.com", "FATURA 44", "İkinci."));
    server::routine_mail::poll(&s.app, now + 30_000).await;
    assert_eq!(settled(&s, &r.id).await.len(), 2);

    // Keys older than 60 days go; the point mail counts from stays.
    {
        use sqlx::Connection;
        let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
        sqlx::query("UPDATE routine_events SET at = 0 WHERE key IN ('mail:new1', 'since:email')").execute(&mut conn).await.unwrap();
    }
    server::routine_triggers::prune(&s.app, server::now_ms()).await;
    let left: Vec<String> = sqlx::query_scalar("SELECT key FROM routine_events WHERE routine = ? ORDER BY key").bind(&r.id).fetch_all(&s.app.hub.read).await.unwrap();
    assert!(!left.contains(&"mail:new1".to_owned()) && left.contains(&"since:email".to_owned()) && left.contains(&"mail:new3".to_owned()), "{left:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn more_new_mail_than_one_poll_reads_is_all_read_oldest_first() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bot = bot_of(&s).await;
    let (google, base) = fake_google().await;
    s.app.connections.set_gmail(server::connections::GmailAddresses {
        mcp: format!("{base}/mcp"),
        authorize: format!("{base}/authorize"),
        token: format!("{base}/token"),
        revoke: format!("{base}/revoke"),
        api: format!("{base}/gmail"),
    });
    connect(&s, dir.path(), "gmail").await;
    // A filter no mail passes, so no run keeps the routine busy: what is read is what is left seen.
    let r = routine_of(&s, &bot, json!({ "email": { "filter": "subject~=hiçbiri" } })).await;
    let now = server::now_ms();
    // More than a page of the list, and more than one poll reads.
    google.lock().unwrap().mail = (0..150).map(|n| message(&format!("m{n}"), now + 1000 + n, "a@example.com", &format!("Mail {n}"), "x")).collect();
    let seen = || async {
        let keys: Vec<String> = sqlx::query_scalar("SELECT key FROM routine_events WHERE routine = ? AND key LIKE 'mail:%'").bind(&r.id).fetch_all(&s.app.hub.read).await.unwrap();
        keys
    };
    server::routine_mail::poll(&s.app, now + 10 * 60_000).await;
    let first = seen().await;
    assert!(first.len() < 150 && first.contains(&"mail:m0".to_owned()), "the oldest are read first: {first:?}");
    for n in 0..10 {
        server::routine_mail::poll(&s.app, now + (11 + n) * 60_000).await;
    }
    assert_eq!(seen().await.len(), 150, "every mail is read in the end, none passed over");
    s.shutdown().await;
}

#[tokio::test]
async fn an_event_starts_one_run_shortly_before_it_begins() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bot = bot_of(&s).await;
    let (google, base) = fake_google().await;
    s.app.connections.set_calendar_api(&format!("{base}/calendar"));
    connect(&s, dir.path(), "google-calendar").await;
    let r = routine_of(&s, &bot, json!({ "calendar": { "when": "before", "minutes": 15, "filter": "title~=sync\nguest=ann@example.com" } })).await;
    assert_eq!(r.settings.calendar.as_ref().map(|c| c.minutes), Some(15));

    let now = server::now_ms();
    let min = 60_000;
    let mut all_day = event("allday", "Sync gün boyu", now + 10 * min, now + 20 * min);
    all_day["start"] = json!({ "date": "2026-12-08" });
    let mut cancelled = event("gone", "Sync iptal", now + 10 * min, now + 40 * min);
    cancelled["status"] = json!("cancelled");
    google.lock().unwrap().events = vec![
        event("soon", "Haftalık Sync", now + 10 * min, now + 40 * min),
        event("later", "Sync yarın", now + 120 * min, now + 150 * min),
        event("other", "Öğle yemeği", now + 10 * min, now + 40 * min),
        all_day,
        cancelled,
    ];
    server::routine_calendar::poll(&s.app, now).await;
    let all = settled(&s, &r.id).await;
    assert_eq!(all.len(), 1, "only the event that is near, passes the filter, has a time and is not cancelled");
    let said = given_to(&s, &all[0].id).await;
    assert!(said.contains("Haftalık Sync") && said.contains("ann@example.com"), "{said}");
    server::routine_calendar::poll(&s.app, now + 5 * min).await;
    assert_eq!(settled(&s, &r.id).await.len(), 1, "the same event does not run twice");

    // Past its grace an event that was never seen is left alone, and one that ended starts an `after` routine.
    let late = routine_of(&s, &bot, json!({ "calendar": { "when": "after", "minutes": 0, "filter": "" } })).await;
    google.lock().unwrap().events = vec![event("ended", "Bitti", now - 40 * min, now - 5 * min), event("stale", "Eski", now - 200 * min, now - 100 * min)];
    server::routine_calendar::poll(&s.app, now).await;
    let all = settled(&s, &late.id).await;
    assert_eq!(all.len(), 1);
    assert!(given_to(&s, &all[0].id).await.contains("Bitti"));
    s.shutdown().await;
}

async fn tool(s: &Server, key: &str, name: &str, args: Value) -> String {
    let auth = format!("Bearer {key}");
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    let (_, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
    let r: Value = serde_json::from_str(&text).unwrap();
    assert!(r["result"]["isError"] != true, "{name}: {text}");
    r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned()
}

#[tokio::test]
async fn a_row_the_person_writes_starts_one_run_and_a_row_a_bot_writes_none() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    tool(&s, &key, "table_define", json!({ "name": "Siparişler", "columns": [{ "name": "Ürün", "kind": "text" }, { "name": "Durum", "kind": "text" }] })).await;
    let (_, body) = s.http("GET", &format!("/api/bots/{}/tables", row.bot.id), None, &[]).await;
    let table = serde_json::from_str::<protocol::BotTables>(&body).unwrap().tables.remove(0);

    // The table must be the person's and the filter must name its columns.
    let bad = |settings: Value| async { make(&s, &row.bot.id, settings).await };
    let (status, body) = bad(json!({ "table": { "table": "yok", "filter": "" } })).await;
    assert!(status == 400 && body.contains("not one of yours"), "{body}");
    let (status, body) = bad(json!({ "table": { "table": table.id, "filter": "Renk=kırmızı" } })).await;
    assert!(status == 400 && body.contains("renk"), "{body}");
    let r = routine_of(&s, &row.bot.id, json!({ "table": { "table": table.id, "filter": "Durum=yeni" } })).await;

    let add = |cells: Value| {
        let (s, id) = (&s, table.id.clone());
        async move {
            let (status, body) = s.http("POST", &format!("/api/tables/{id}/rows"), Some(&json!({ "cells": cells }).to_string()), &[]).await;
            assert_eq!(status, 200, "{body}");
            serde_json::from_str::<protocol::RowAdded>(&body).unwrap().id
        }
    };
    add(json!(["Fındık", "yeni"])).await;
    assert_eq!(settled(&s, &r.id).await.len(), 1);
    let said = given_to(&s, &settled(&s, &r.id).await[0].id).await;
    assert!(said.contains("Siparişler") && said.contains("Ürün: Fındık") && said.contains("Durum: yeni"), "{said}");

    // A row that does not pass, and an empty one, start nothing; the first changes to pass and starts a run, once.
    let second = add(json!(["Bal", "bitti"])).await;
    add(json!(["", ""])).await;
    assert_eq!(settled(&s, &r.id).await.len(), 1);
    let patch = |id: &str, cells: Value| {
        let path = format!("/api/tables/{}/rows/{id}", table.id);
        let (s, body) = (&s, json!({ "cells": cells }).to_string());
        async move { assert_eq!(s.http("PATCH", &path, Some(&body), &[]).await.0, 204) }
    };
    patch(&second, json!(["Bal", "yeni"])).await;
    assert_eq!(settled(&s, &r.id).await.len(), 2);
    patch(&second, json!(["Bal (kavanoz)", "yeni"])).await;
    assert_eq!(settled(&s, &r.id).await.len(), 2, "the same row does not run twice");

    // Rows that come while a run goes wait in the routine's line: each starts its run in turn.
    add(json!(["Ceviz", "yeni"])).await;
    add(json!(["Badem", "yeni"])).await;
    add(json!(["Fıstık", "yeni"])).await;
    let mut all = Vec::new();
    for _ in 0..1000 {
        all = settled(&s, &r.id).await;
        if all.len() >= 5 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(all.len(), 5, "no row is lost while the routine is busy");

    // An old row's key stays as long as the row does: changed again after many weeks, it does not run again.
    use sqlx::Connection;
    let old = server::now_ms() - 400 * 86_400_000;
    let mut db = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
    sqlx::query("UPDATE routine_events SET at = ? WHERE routine = ?").bind(old).bind(&r.id).execute(&mut db).await.unwrap();
    sqlx::query("INSERT INTO routine_events (routine, key, at) VALUES (?1, 'table:gone-row', ?2), (?1, 'teamsmsg:19:x:1', ?2), (?1, 'slackreact:C1:1:ok:U1', ?2), (?1, 'alert:sig:1', ?2), (?1, 'mend:t1', ?2), (?1, 'since:email', ?2)")
        .bind(&r.id)
        .bind(old)
        .execute(&mut db)
        .await
        .unwrap();
    server::routine_triggers::prune(&s.app, server::now_ms()).await;
    let left: Vec<String> = sqlx::query_scalar("SELECT key FROM routine_events WHERE routine = ? ORDER BY key").bind(&r.id).fetch_all(&mut db).await.unwrap();
    assert!(left.contains(&format!("table:{second}")) && left.contains(&"since:email".to_owned()), "{left:?}");
    assert!(left.iter().all(|k| (k.starts_with("table:") && k != "table:gone-row") || k == "since:email"), "{left:?}");
    patch(&second, json!(["Bal (büyük kavanoz)", "yeni"])).await;
    assert_eq!(settled(&s, &r.id).await.len(), 5, "an old row does not run twice");

    // A bot writes its rows through its tools: no run, so it cannot start itself.
    tool(&s, &key, "row_add", json!({ "table": "Siparişler", "rows": [{ "Ürün": "Zeytin", "Durum": "yeni" }] })).await;
    assert_eq!(settled(&s, &r.id).await.len(), 5);
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_checks_a_table_with_no_ai_before_it_runs_at_its_time() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    tool(&s, &key, "table_define", json!({ "name": "Stok", "columns": [{ "name": "Ürün", "kind": "text" }, { "name": "Adet", "kind": "number" }] })).await;
    let (_, body) = s.http("GET", &format!("/api/bots/{}/tables", row.bot.id), None, &[]).await;
    let table = serde_json::from_str::<protocol::BotTables>(&body).unwrap().tables.remove(0);

    // The table must be the person's and the filter must name its columns, as for a trigger.
    let (status, body) = make(&s, &row.bot.id, json!({ "checkTable": { "table": "yok", "filter": "" } })).await;
    assert!(status == 400 && body.contains("not one of yours"), "{body}");
    let (status, body) = make(&s, &row.bot.id, json!({ "checkTable": { "table": table.id, "filter": "Renk=kırmızı" } })).await;
    assert!(status == 400 && body.contains("renk"), "{body}");
    let r = routine_of(&s, &row.bot.id, json!({ "checkTable": { "table": table.id, "filter": "Adet<5" } })).await;
    assert_eq!(r.settings.check_table.as_ref().map(|t| t.filter.as_str()), Some("Adet<5"));

    let look = async || {
        let now = server::now_ms();
        let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
        sqlx::query("UPDATE routines SET next_run_at = ? WHERE id = ?").bind(now - 1000).bind(&r.id).execute(&mut conn).await.unwrap();
        server::routines::tick(&s.app, now).await.unwrap();
        settled(&s, &r.id).await.into_iter().next().unwrap()
    };
    let add = |cells: Value| {
        let (s, id) = (&s, table.id.clone());
        async move {
            let (status, body) = s.http("POST", &format!("/api/tables/{id}/rows"), Some(&json!({ "cells": cells }).to_string()), &[]).await;
            assert_eq!(status, 200, "{body}");
        }
    };
    add(json!(["Fındık", "40"])).await;
    let held = look().await;
    assert!(held.status == RunStatus::Skipped && held.reason.as_deref().unwrap().contains("No row of the table \"Stok\""), "{held:?}");
    add(json!(["Bal", "2"])).await;
    let ran = look().await;
    assert_ne!(ran.status, RunStatus::Skipped, "{ran:?}");
    s.shutdown().await;
}
