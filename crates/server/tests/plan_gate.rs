//! A Claude bot's work nobody asked for just now waits while its plan is nearly used up, goes on by the clock once
//! the plan starts over, and is kept over a restart; the person's own words and a free backup account let it run.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use std::time::Duration;

async fn claude_chat(s: &Server, backup: Option<&str>) -> server::hub::ChatRow {
    let owner = s.app.hub.chat(&s.chat().await).await.unwrap().unwrap().owner;
    let new = protocol::CreateBot { name: "Ada".into(), ..Default::default() };
    let made = s.app.hub.create_bot(&owner, &new, "claude").await.unwrap();
    if let Some(label) = backup {
        let body = serde_json::json!({ "label": label, "credential": "token", "secret": "t" }).to_string();
        let (status, text) = s.http("POST", "/api/accounts", Some(&body), &[]).await;
        assert_eq!(status, 200, "{text}");
        let added: protocol::AiAccount = serde_json::from_str(&text).unwrap();
        let body = serde_json::json!({ "backupAccounts": [added.id] }).to_string();
        let (status, text) = s.http("PATCH", &format!("/api/bots/{}", made.bot.id), Some(&body), &[]).await;
        assert_eq!(status, 200, "{text}");
    }
    s.app.hub.chat(&made.chat.id).await.unwrap().unwrap()
}

fn fill(s: &Server, account: &str, used: f64, resets_in: i64) {
    let window = engine::plan::PlanWindow { kind: "five_hour".into(), label: None, used: Some(used), resets_at: Some(server::now_ms() + resets_in) };
    s.app.plan.take(&s.app, account, vec![window], false);
}

async fn parked(s: &Server, chat: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM parked_turns WHERE chat = ?").bind(chat).fetch_one(&s.app.hub.read).await.unwrap()
}

async fn turns(s: &Server, chat: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM turns WHERE chat = ?").bind(chat).fetch_one(&s.app.hub.read).await.unwrap()
}

async fn told(s: &Server, chat: &str) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE chat = ? AND author_kind = 'system' AND text LIKE '%plan is nearly used up%'")
        .bind(chat)
        .fetch_one(&s.app.hub.read)
        .await
        .unwrap()
}

async fn wake(s: &Server, row: &server::hub::ChatRow, prompt: &str) {
    s.app.runners.send(row, server::runner::Command::Wake { prompt: prompt.into(), marks: Default::default() }).await;
}

/// Waits until `check` holds, or fails after a few seconds.
async fn until<F: std::future::Future<Output = bool>>(what: &str, mut check: impl FnMut() -> F) {
    for _ in 0..150 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    panic!("{what}");
}

#[tokio::test]
async fn a_wake_waits_while_the_plan_is_nearly_used_up_and_goes_on_when_it_starts_over() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let row = claude_chat(&s, None).await;
    fill(&s, "default", 0.97, 2_000);

    wake(&s, &row, "go on with the report").await;
    wake(&s, &row, "a follow-up came due").await;
    until("both wakes wait", || async { parked(&s, &row.id).await == 2 }).await;
    assert_eq!(told(&s, &row.id).await, 1, "the person is told once");
    assert_eq!(turns(&s, &row.id).await, 0, "nothing ran");

    // The bot reads how full its plan is with the person's words.
    let aside = server::plan_gate::aside(&s.app, &row, false).await;
    assert!(aside.contains("97% used"), "{aside}");

    // Once the window starts over, they go on by themselves.
    until("the wakes go on", || async { parked(&s, &row.id).await == 0 && turns(&s, &row.id).await > 0 }).await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_codex_bots_wake_waits_for_the_codex_login_s_plan_not_for_claudes() {
    let dir = tempfile::tempdir().unwrap();
    let codex_home = dir.path().join("codex-login");
    let s = Server::start_with(dir.path(), |c| c.codex.login_home = Some(codex_home.clone())).await;
    let owner = s.app.hub.chat(&s.chat().await).await.unwrap().unwrap().owner;
    let new = protocol::CreateBot { name: "Kodcu".into(), ..Default::default() };
    let made = s.app.hub.create_bot(&owner, &new, "codex").await.unwrap();
    let row = s.app.hub.chat(&made.chat.id).await.unwrap().unwrap();
    fill(&s, "default", 0.99, 600_000);
    assert_eq!(server::plan_gate::held_until(&s.app, &row, server::now_ms()).await, None, "Claude's plan is another");
    fill(&s, protocol::plan::CODEX_PLAN, 0.97, 600_000);
    let login = engine::sign_in::codex_login(&codex_home);
    std::fs::create_dir_all(&codex_home).unwrap();
    std::fs::write(&login, r#"{"OPENAI_API_KEY":"k","tokens":null}"#).unwrap();
    assert_eq!(server::plan_gate::held_until(&s.app, &row, server::now_ms()).await, None, "an OpenAI key is not held by the plan of the login before");
    std::fs::write(&login, r#"{"tokens":{"access_token":"a"}}"#).unwrap();
    wake(&s, &row, "go on with the report").await;
    until("the wake waits", || async { parked(&s, &row.id).await == 1 }).await;
    assert_eq!(turns(&s, &row.id).await, 0, "nothing ran");
    let aside = server::plan_gate::aside(&s.app, &row, false).await;
    assert!(aside.contains("97% used"), "{aside}");
    s.shutdown().await;
}

#[tokio::test]
async fn what_the_persons_own_act_starts_runs_though_the_plan_is_nearly_used_up() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let row = claude_chat(&s, None).await;
    fill(&s, "default", 0.97, 600_000);
    s.app.runners.send(&row, server::runner::Command::Pressed { prompt: "save that answer as a skill".into(), marks: Default::default() }).await;
    until("it runs at once", || async { turns(&s, &row.id).await > 0 }).await;
    assert_eq!((parked(&s, &row.id).await, told(&s, &row.id).await), (0, 0));
    s.shutdown().await;
}

#[tokio::test]
async fn a_free_backup_account_lets_a_wake_run() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let row = claude_chat(&s, Some("second")).await;
    fill(&s, "default", 0.99, 60_000);
    wake(&s, &row, "go on").await;
    until("the wake runs", || async { turns(&s, &row.id).await > 0 }).await;
    assert_eq!(parked(&s, &row.id).await, 0);
    s.shutdown().await;
}

#[tokio::test]
async fn a_held_wake_is_dropped_once_the_person_writes_and_kept_ones_go_on_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let row = claude_chat(&s, None).await;
    fill(&s, "default", 0.97, 1_500);
    wake(&s, &row, "go on").await;
    until("the wake waits", || async { parked(&s, &row.id).await == 1 }).await;
    let person = s.app.hub.person(&row.owner).await.unwrap().unwrap();
    tokio::time::sleep(Duration::from_millis(5)).await;
    s.app.hub.add_person_message(&row.id, &person, "n1", "never mind").await.unwrap();
    until("the wake is taken up", || async { parked(&s, &row.id).await == 0 }).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(turns(&s, &row.id).await, 0, "the person's own words took it over");

    // One kept from before a restart goes on at its time.
    let other = claude_chat(&s, None).await;
    let soon = server::now_ms() + 300;
    {
        use sqlx::Connection;
        let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
        sqlx::query("INSERT INTO parked_turns (chat, prompt, thread, asked, parked_at, until) VALUES (?, 'go on', NULL, 0, ?, ?)")
            .bind(&other.id)
            .bind(server::now_ms())
            .bind(soon)
            .execute(&mut conn)
            .await
            .unwrap();
    }
    tokio::spawn(server::plan_gate::rearm(s.app.clone()));
    until("the kept wake goes on", || async { parked(&s, &other.id).await == 0 && turns(&s, &other.id).await > 0 }).await;
    s.shutdown().await;
}

#[tokio::test]
async fn work_goes_on_early_once_the_plan_shows_room_again() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let row = claude_chat(&s, None).await;
    let lifts = server::now_ms() + 3 * 86_400_000;
    let week = |used: f64| vec![engine::plan::PlanWindow { kind: "seven_day".into(), label: None, used: Some(used), resets_at: Some(lifts) }];
    s.app.runners.resting.rest("default", lifts + 30_000);
    s.app.plan.take(&s.app, "default", week(1.0), false);
    wake(&s, &row, "go on with the report").await;
    until("the wake waits", || async { parked(&s, &row.id).await == 1 }).await;

    // A run of the bot's routine that failed at the limit waits for it as well.
    let body = serde_json::json!({ "name": "Rapor", "prompt": "all is well", "schedule": { "type": "manual" }, "timezone": "UTC" }).to_string();
    let (status, text) = s.http("POST", &format!("/api/bots/{}/routines", row.bot.id), Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
    let routine: protocol::Routine = serde_json::from_str(&text).unwrap();
    {
        use sqlx::Connection;
        let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
        sqlx::query("INSERT INTO routine_runs (id, routine, status, started_at, ended_at, resume_at, retried) VALUES ('waits', ?, 'failed', ?, ?, ?, 1)")
            .bind(&routine.id)
            .bind(server::now_ms())
            .bind(server::now_ms())
            .bind(server::now_ms() + 3_600_000)
            .execute(&mut conn)
            .await
            .unwrap();
    }

    // Asked again, the plan is as full as before: both wait on.
    s.app.plan.take(&s.app, "default", week(1.0), true);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!((parked(&s, &row.id).await, turns(&s, &row.id).await), (1, 0));

    // The person moved to a larger plan.
    s.app.plan.take(&s.app, "default", week(0.3), true);
    until("the wake goes on, days before the time named", || async { parked(&s, &row.id).await == 0 && turns(&s, &row.id).await > 0 }).await;
    until("the run is taken up", || async {
        let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_runs WHERE id = 'waits' AND resume_at IS NOT NULL").fetch_one(&s.app.hub.read).await.unwrap();
        left == 0
    })
    .await;
    s.shutdown().await;
}
