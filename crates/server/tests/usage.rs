//! What turns cost: the usage each turn reports is kept and added up by bot, model and day; limits on the server, a
//! bot and a person stop new turns once spent, whoever asks for them; only the owner and the admins see everyone's
//! spending and change the limits.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Limits, ServerSettings, Today, UsageReport};
use serde_json::json;
use sha2::Digest;

async fn get<T: serde::de::DeserializeOwned>(s: &Server, path: &str, key: Option<&str>) -> T {
    let (status, body) = call(s, "GET", path, None, key).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn call(s: &Server, method: &str, path: &str, body: Option<serde_json::Value>, key: Option<&str>) -> (u16, String) {
    let body = body.map(|b| b.to_string());
    let auth = key.map(|k| format!("Bearer {k}"));
    let mut extra = vec![("Accept-Language", "en")];
    if let Some(a) = &auth {
        extra.push(("Authorization", a.as_str()));
    }
    s.http(method, path, body.as_deref(), &extra).await
}

/// A second person, a member, signed in with a device session of their own.
async fn member(s: &Server, data: &std::path::Path) -> String {
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
        .bind(hash)
        .execute(&mut conn)
        .await
        .unwrap();
    "d-ada.ada-secret".into()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[tokio::test]
async fn each_turn_is_counted_by_bot_model_and_day_and_shown_on_the_day() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let mut feed = s.connect(None).await;
    s.send(&chat, "a", "hello").await;
    feed.until_bot_message().await;
    s.send(&chat, "b", "spend 0.25 please").await;
    feed.until_bot_message().await;

    let r: UsageReport = get(&s, "/api/usage?days=7", None).await;
    assert!(r.everyone);
    assert_eq!(r.days, 7);
    assert_eq!(r.daily.len(), 7);
    assert_eq!((r.total.turns, r.total.unpriced, r.total.no_tokens), (2, 0, 0));
    assert!(close(r.total.cost_usd, 0.26), "{r:?}");
    assert_eq!(r.total.tokens.input, ("hello".len() + "spend 0.25 please".len()) as u64);
    assert_eq!(r.bots.len(), 1);
    assert_eq!((r.bots[0].bot.as_str(), r.bots[0].turns), (bot.as_str(), 2));
    assert_eq!((r.models[0].engine.as_str(), r.models[0].model.as_str(), r.models[0].turns), ("script", "script", 2));
    let today = r.daily.last().unwrap();
    assert_eq!(today.turns, 2);
    assert!(close(today.cost_usd, 0.26));
    assert!(close(r.today.cost_usd, 0.26) && close(r.month.cost_usd, 0.26));
    assert_eq!(r.people.len(), 1);
    assert!(close(r.people[0].month_usd, 0.26));

    let day: Today = get(&s, &format!("/api/today?since={}", server::now_ms() - 3_600_000), None).await;
    assert!(close(day.cost_usd, 0.26));
    assert!(close(day.bots[0].cost_usd, 0.26));
    assert_eq!(day.week.turns, 2);
    assert!(close(day.week.cost_usd, 0.26));

    // Only these lengths.
    assert_eq!(call(&s, "GET", "/api/usage?days=12", None, None).await.0, 400);
    s.shutdown().await;
}

#[tokio::test]
async fn turns_waiting_behind_one_that_cannot_start_are_each_taken_up() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let mut feed = s.connect(None).await;
    assert_eq!(call(&s, "PATCH", "/api/settings", Some(json!({ "monthlyLimitUsd": 0.1 })), None).await.0, 200);
    // A turn that passes the limit, long enough in the writing that two more wait behind it.
    s.send(&chat, "a", &format!("spend 0.2 {}", "uzun ".repeat(300))).await;
    // Two kinds that are not read together as one turn, as a person's messages are.
    s.app.runners.send(&row, server::runner::Command::Message("first behind".into())).await;
    s.app.runners.send(&row, server::runner::Command::Wake { prompt: "a follow-up came due".into(), marks: Default::default() }).await;
    let (_, m) = feed.until_bot_message().await;
    assert_eq!(m.status, protocol::MessageStatus::Done, "{m:?}");
    // Neither can start; each ends with why, the second without waiting for something else to be sent.
    for _ in 0..2 {
        let (_, m) = feed.until_bot_message().await;
        assert_eq!(m.status, protocol::MessageStatus::Failed, "{m:?}");
        assert!(m.error.as_deref().unwrap().contains("spending limit"), "{m:?}");
    }
    s.shutdown().await;
}

#[tokio::test]
async fn limits_stop_new_turns_once_spent_whoever_asks() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let mut feed = s.connect(None).await;

    // The server's monthly limit: the turn that passes it finishes; the next one does not start.
    let (status, body) = call(&s, "PATCH", "/api/settings", Some(json!({ "monthlyLimitUsd": 0.1, "timezone": "Europe/Istanbul" })), None).await;
    assert_eq!(status, 200, "{body}");
    let set: ServerSettings = serde_json::from_str(&body).unwrap();
    assert_eq!((set.monthly_limit_usd, set.timezone.as_str()), (Some(0.1), "Europe/Istanbul"));
    s.send(&chat, "a", "spend 0.2").await;
    feed.until_bot_message().await;
    let body = json!({ "clientNonce": "b", "text": "more" }).to_string();
    let (status, said) = s.http("POST", &format!("/api/chats/{chat}/messages"), Some(&body), &[("Accept-Language", "tr")]).await;
    assert_eq!(status, 403, "{said}");
    assert!(said.contains("bu ayki harcama sınırına ulaşıldı ($0.20 / $0.10)"), "{said}");

    // A turn asked for by something other than the person (a routine, another bot) ends failed with the reason.
    s.app.runners.send(&row, server::runner::Command::Message("from elsewhere".into())).await;
    let (_, m) = feed.until_bot_message().await;
    assert_eq!(m.status, protocol::MessageStatus::Failed);
    assert!(m.error.as_deref().unwrap().contains("This month's spending limit for this server is reached"), "{m:?}");

    // Lifted, then a bot's own daily limit.
    assert_eq!(call(&s, "PATCH", "/api/settings", Some(json!({ "monthlyLimitUsd": 0 })), None).await.0, 200);
    let (status, body) = call(&s, "PUT", &format!("/api/bots/{}/limits", row.bot.id), Some(json!({ "dailyLimitUsd": 0.2 })), None).await;
    assert_eq!(status, 200, "{body}");
    let l: Limits = serde_json::from_str(&body).unwrap();
    assert_eq!(l.today.limit_usd, Some(0.2));
    assert!(close(l.today.cost_usd, 0.2));
    let body = json!({ "clientNonce": "c", "text": "more" }).to_string();
    let (status, said) = s.http("POST", &format!("/api/chats/{chat}/messages"), Some(&body), &[]).await;
    assert_eq!(status, 403, "{said}");
    assert!(said.contains("spending limit for today is reached"), "{said}");
    assert_eq!(call(&s, "PUT", &format!("/api/bots/{}/limits", row.bot.id), Some(json!({})), None).await.0, 200);
    s.send(&chat, "d", "fine again").await;
    let (_, m) = feed.until_bot_message().await;
    assert_eq!(m.status, protocol::MessageStatus::Done);

    // Wrong values.
    assert_eq!(call(&s, "PATCH", "/api/settings", Some(json!({ "dailyLimitUsd": -1 })), None).await.0, 400);
    assert_eq!(call(&s, "PATCH", "/api/settings", Some(json!({ "timezone": "Mars/Base" })), None).await.0, 400);
    // The owner has no limit of their own.
    let owner = s.app.owner.id.clone();
    assert_eq!(call(&s, "PUT", &format!("/api/people/{owner}/limits"), Some(json!({ "monthlyLimitUsd": 5 })), None).await.0, 400);
    s.shutdown().await;
}

#[tokio::test]
async fn a_member_sees_only_their_own_spending_and_changes_no_limits() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    s.send(&chat, "a", "spend 1").await;
    feed.until_bot_message().await;
    let ada = member(&s, dir.path()).await;

    let r: UsageReport = get(&s, "/api/usage?days=30", Some(&ada)).await;
    assert!(!r.everyone);
    assert_eq!((r.total.turns, r.total.cost_usd), (0, 0.0));
    assert!(r.people.is_empty());
    assert_eq!(call(&s, "PATCH", "/api/settings", Some(json!({ "monthlyLimitUsd": 1 })), Some(&ada)).await.0, 403);
    assert_eq!(call(&s, "PUT", "/api/people/p-ada/limits", Some(json!({ "monthlyLimitUsd": 1 })), Some(&ada)).await.0, 403);
    let owner = s.app.owner.id.clone();
    assert_eq!(call(&s, "GET", &format!("/api/people/{owner}/limits"), None, Some(&ada)).await.0, 403);
    // The owner sets the member's limit; the member sees it.
    assert_eq!(call(&s, "PUT", "/api/people/p-ada/limits", Some(json!({ "monthlyLimitUsd": 2.5 })), None).await.0, 200);
    let mine: Limits = get(&s, "/api/people/p-ada/limits", Some(&ada)).await;
    assert_eq!(mine.month.limit_usd, Some(2.5));
    let all: UsageReport = get(&s, "/api/usage?days=30", None).await;
    let p = all.people.iter().find(|p| p.person == "p-ada").unwrap();
    assert_eq!(p.monthly_limit_usd, Some(2.5));
    s.shutdown().await;
}

#[tokio::test]
async fn a_turn_that_spends_past_its_bots_turn_limit_is_stopped_and_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let mut feed = s.connect(None).await;
    let (status, body) = call(&s, "PUT", &format!("/api/bots/{bot}/limits"), Some(json!({ "turnLimitUsd": 0.5 })), None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(serde_json::from_str::<Limits>(&body).unwrap().turn_limit_usd, Some(0.5));

    s.send(&chat, "a", "a long one, spending 0.4 so far").await;
    let (_, m) = feed.until_bot_message().await;
    assert_eq!(m.status, protocol::MessageStatus::Done, "within its limit: {m:?}");

    s.send(&chat, "b", "a long one, spending 0.6 so far").await;
    let (_, m) = feed.until_bot_message().await;
    assert_eq!(m.status, protocol::MessageStatus::Failed, "{m:?}");
    assert!(m.error.as_deref().unwrap().contains("reached its limit of $0.50 a turn ($0.60 spent)"), "{m:?}");

    // The next turn starts: the limit is on one turn, not on the day.
    s.send(&chat, "c", "short").await;
    let (_, m) = feed.until_bot_message().await;
    assert_eq!(m.status, protocol::MessageStatus::Done);

    assert_eq!(call(&s, "PUT", &format!("/api/bots/{bot}/limits"), Some(json!({ "turnLimitUsd": -1 })), None).await.0, 400);
    let (status, body) = call(&s, "PUT", &format!("/api/bots/{bot}/limits"), Some(json!({ "dailyLimitUsd": 3 })), None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(serde_json::from_str::<Limits>(&body).unwrap().turn_limit_usd, None, "the limits are set together");
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_made_without_an_engine_starts_on_the_one_the_settings_choose_for_new_bots() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (status, body) = call(&s, "PATCH", "/api/settings", Some(json!({ "newBotEngine": "codezal", "newBotModel": "openai/gpt-5" })), None).await;
    assert_eq!(status, 200, "{body}");
    let saved: ServerSettings = serde_json::from_str(&body).unwrap();
    assert_eq!((saved.new_bot_engine.as_str(), saved.new_bot_model.as_str()), ("codezal", "openai/gpt-5"));

    let made = |body: serde_json::Value| {
        let s = &s;
        async move {
            let (status, body) = call(s, "POST", "/api/bots", Some(body), None).await;
            assert_eq!(status, 200, "{body}");
            serde_json::from_str::<protocol::Created>(&body).unwrap().bot
        }
    };
    let plain = made(json!({ "name": "Plain" })).await;
    assert_eq!((plain.engine.as_deref(), plain.model.as_deref()), (Some("codezal"), Some("openai/gpt-5")));
    // A bot that names its own engine or model keeps them.
    let own = made(json!({ "name": "Own", "engine": "script" })).await;
    assert_eq!(own.engine.as_deref(), Some("script"));

    // A model the engine cannot run, an unknown engine, and a model without an engine are refused.
    assert_eq!(call(&s, "PATCH", "/api/settings", Some(json!({ "newBotEngine": "codezal", "newBotModel": "nowhere/x" })), None).await.0, 400);
    assert_eq!(call(&s, "PATCH", "/api/settings", Some(json!({ "newBotEngine": "steam" })), None).await.0, 400);
    // Back to the server's own default: the model goes with the engine.
    assert_eq!(call(&s, "PATCH", "/api/settings", Some(json!({ "newBotEngine": "", "newBotModel": "opus" })), None).await.0, 200);
    let back: ServerSettings = get(&s, "/api/settings", None).await;
    assert_eq!((back.new_bot_engine.as_str(), back.new_bot_model.as_str()), ("", ""));
    let plain = made(json!({ "name": "Plain again" })).await;
    assert_eq!(plain.engine.as_deref(), Some("script"));
    s.shutdown().await;
}

#[tokio::test]
async fn the_skills_the_bots_load_are_counted_with_what_their_instructions_take() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let skill = server::project_dir::bot_dir(dir.path(), &bot).join(".claude").join("skills").join("pdf");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(skill.join("SKILL.md"), "x".repeat(400)).unwrap();
    let mut feed = s.connect(None).await;
    s.send(&chat, "a", "read it loadskill:pdf").await;
    feed.until_bot_message().await;
    s.send(&chat, "b", "again loadskill:pdf").await;
    feed.until_bot_message().await;
    s.send(&chat, "c", "and loadskill:gone").await;
    feed.until_bot_message().await;

    let r: UsageReport = get(&s, "/api/usage?days=7", None).await;
    let shown: Vec<(&str, u32, u64, u32)> = r.skills.iter().map(|u| (u.skill.as_str(), u.loads, u.tokens, u.bots)).collect();
    assert_eq!(shown, [("pdf", 2, 200, 1), ("gone", 1, 0, 1)], "the most loaded first; a skill with no file takes no known tokens");
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_s_runs_are_counted_on_their_own_and_the_days_come_as_csv() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let mut feed = s.connect(None).await;
    s.send(&chat, "a", "hello").await;
    feed.until_bot_message().await;
    let made = json!({ "name": "=Nightly", "prompt": "spend 0.25 please", "schedule": { "type": "manual" }, "timezone": "UTC" });
    let (status, body) = call(&s, "POST", &format!("/api/bots/{bot}/routines"), Some(made), None).await;
    assert_eq!(status, 200, "{body}");
    let routine: protocol::Routine = serde_json::from_str(&body).unwrap();
    let (status, body) = call(&s, "POST", &format!("/api/routines/{}/run", routine.id), None, None).await;
    assert_eq!(status, 200, "{body}");
    let run: protocol::RoutineRun = serde_json::from_str(&body).unwrap();
    for _ in 0..3000 {
        let runs: protocol::RoutineRuns = get(&s, &format!("/api/routines/{}/runs", routine.id), None).await;
        if runs.runs.iter().any(|r| r.id == run.id && r.status != protocol::RunStatus::Running) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }

    let r: UsageReport = get(&s, "/api/usage?days=7", None).await;
    assert_eq!(r.routines.len(), 1, "{r:?}");
    let used = &r.routines[0];
    assert_eq!((used.routine.as_str(), used.runs, used.unpriced), (routine.id.as_str(), 1, 0));
    assert!(close(used.cost_usd, 0.25), "only the run's turn, not the chat's other one: {used:?}");
    // The routine's run history is cut to its latest runs; what its turns cost stays counted.
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("DELETE FROM routine_runs").execute(&mut conn).await.unwrap();
    let r: UsageReport = get(&s, "/api/usage?days=7", None).await;
    assert_eq!((r.routines.len(), r.routines[0].runs), (1, 1), "{r:?}");
    assert!(close(r.routines[0].cost_usd, 0.25));

    let (status, csv) = call(&s, "GET", "/api/usage/csv?days=7", None, None).await;
    assert_eq!(status, 200, "{csv}");
    let lines: Vec<&str> = csv.trim_start_matches('\u{feff}').trim_end().split("\r\n").collect();
    assert_eq!(lines[0], "date,bot,routine,model,input_tokens,output_tokens,cache_read_tokens,cache_write_tokens,cost_usd");
    assert_eq!(lines.len(), 3, "{csv}");
    assert!(lines.iter().any(|l| l.contains(",'=Nightly,script,") && l.ends_with(",0.2500")), "{csv}");
    assert!(lines.iter().any(|l| l.contains(",,script,")), "a turn of no routine: {csv}");
    assert_eq!(call(&s, "GET", "/api/usage/csv?days=12", None, None).await.0, 400);
    s.shutdown().await;
}

#[tokio::test]
async fn use_kept_without_a_price_is_priced_once_the_list_knows_the_model() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    // As kept by a server whose list did not have the model yet, and a turn that told no tokens.
    for (turn, model, input) in [("t1", "claude-haiku-4-5", 1_000_000), ("t2", "claude-haiku-4-5", 0), ("t3", "no-such-model", 1000)] {
        sqlx::query("INSERT INTO turn_usage (turn, model, bot, person, engine, input_tokens, cost_usd, at) VALUES (?, ?, 'b', 'p', 'claude', ?, NULL, 1)")
            .bind(turn)
            .bind(model)
            .bind(input)
            .execute(&mut conn)
            .await
            .unwrap();
    }
    assert_eq!(server::usage::reprice(&s.app).await.unwrap(), 1);
    let costs: Vec<(String, Option<f64>)> = sqlx::query_as("SELECT turn, cost_usd FROM turn_usage ORDER BY turn").fetch_all(&mut conn).await.unwrap();
    assert!(costs[0].1.is_some_and(|c| c > 0.0), "{costs:?}");
    assert_eq!((costs[1].1, costs[2].1), (None, None), "no tokens, or a model still unknown, stays unpriced");
    assert_eq!(server::usage::reprice(&s.app).await.unwrap(), 0, "priced once");
    s.shutdown().await;
}

#[tokio::test]
async fn a_turn_that_told_no_tokens_is_counted_apart_from_one_without_a_price() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    for (turn, model, input) in [("t1", "no-such-model", 1000), ("t2", "claude-haiku-4-5", 0)] {
        sqlx::query("INSERT INTO turn_usage (turn, model, bot, person, engine, input_tokens, cost_usd, at) VALUES (?, ?, ?, 'p', 'claude', ?, NULL, ?)")
            .bind(turn)
            .bind(model)
            .bind(&bot)
            .bind(input)
            .bind(now)
            .execute(&mut conn)
            .await
            .unwrap();
    }
    let r: UsageReport = get(&s, "/api/usage?days=7", None).await;
    assert_eq!((r.total.turns, r.total.unpriced, r.total.no_tokens), (2, 2, 1), "{r:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn the_prompt_cache_and_the_context_limit_are_kept_and_reach_the_agents_settings() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let set: ServerSettings = get(&s, "/api/settings", None).await;
    assert_eq!((set.prompt_cache_hour, set.context_limit_tokens), (false, 0), "five minutes and the default limit");
    assert_eq!(server::usage::agent_cache(&s.app).await, (false, engine::DEFAULT_CONTEXT_LIMIT));

    let (status, body) = call(&s, "PATCH", "/api/settings", Some(json!({ "promptCacheHour": true, "contextLimitTokens": 100_000 })), None).await;
    assert_eq!(status, 200, "{body}");
    let set: ServerSettings = serde_json::from_str(&body).unwrap();
    assert_eq!((set.prompt_cache_hour, set.context_limit_tokens), (true, 100_000));
    assert_eq!(server::usage::agent_cache(&s.app).await, (true, 100_000));

    // Out of range, nothing changes; 0 goes back to the default.
    assert_eq!(call(&s, "PATCH", "/api/settings", Some(json!({ "contextLimitTokens": 5_000 })), None).await.0, 400);
    assert_eq!(call(&s, "PATCH", "/api/settings", Some(json!({ "contextLimitTokens": 2_000_000, "promptCacheHour": false })), None).await.0, 400);
    assert_eq!(server::usage::agent_cache(&s.app).await, (true, 100_000));
    assert_eq!(call(&s, "PATCH", "/api/settings", Some(json!({ "contextLimitTokens": 0, "promptCacheHour": false })), None).await.0, 200);
    assert_eq!(server::usage::agent_cache(&s.app).await, (false, engine::DEFAULT_CONTEXT_LIMIT));
    s.shutdown().await;
}

#[tokio::test]
async fn work_on_a_plan_is_set_against_what_the_plans_cost() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let ada = member(&s, dir.path()).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;
    // Billed by use: the account has told of no plan.
    s.send(&chat, "a", "spend 0.25 please").await;
    feed.until_bot_message().await;
    let window = engine::plan::PlanWindow { kind: "five_hour".into(), label: None, used: Some(0.2), resets_at: Some(server::now_ms() + 3_600_000) };
    s.app.plan.take(&s.app, protocol::DEFAULT_ACCOUNT, vec![window], false);
    s.send(&chat, "b", "spend 0.50 please").await;
    feed.until_bot_message().await;
    let plans = |r: UsageReport| r.plans.map(|p| (p.month_usd, p.fee_usd));
    assert_eq!(plans(get(&s, "/api/usage?days=7", None).await), Some((0.5, None)));

    let (status, body) = call(&s, "PATCH", "/api/settings", Some(json!({ "plansMonthlyUsd": 20 })), None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(plans(get(&s, "/api/usage?days=7", None).await), Some((0.5, Some(20.0))));
    assert_eq!(get::<ServerSettings>(&s, "/api/settings", None).await.monthly_limit_usd, None);
    assert_eq!(plans(get(&s, "/api/usage?days=7", Some(&ada)).await), None, "a member sees their own spending alone");
    s.shutdown().await;
}
