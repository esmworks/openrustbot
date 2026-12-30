//! What bots start by themselves is held to the person's one setting: switched off, nothing nobody asked for comes
//! while what they asked for still does; within it, a day's turns and their cost are counted, and a reminder held by
//! these, by a pause or by the night comes later, once.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{MemorySettings, ProactiveDay, ProactiveKind, Proactivity, Routine, Today};
use serde_json::{Value, json};
use sqlx::Connection;
use std::time::Duration;

/// A server where it is noon for the person whenever the test runs.
struct Day {
    s: Server,
    db: sqlx::SqliteConnection,
    chat: String,
    key: String,
    _dir: tempfile::TempDir,
}

impl Day {
    async fn start() -> Day {
        let dir = tempfile::tempdir().unwrap();
        let s = Server::start(dir.path()).await;
        let chat = s.chat().await;
        let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
        let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
        let db = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
        let mut d = Day { s, db, chat, key, _dir: dir };
        d.sql(&format!("UPDATE people SET timezone = '{}'", noon_zone())).await;
        d
    }

    async fn sql(&mut self, sql: &str) {
        sqlx::raw_sql(sql).execute(&mut self.db).await.unwrap();
    }

    async fn tool(&self, name: &str, args: Value) -> String {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
        let (status, text) = self.s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {}", self.key))]).await;
        assert_eq!(status, 200, "{text}");
        let r: Value = serde_json::from_str(&text).unwrap();
        r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned()
    }

    /// Sets a follow-up that is due now.
    async fn due(&mut self, note: &str, asked: bool) -> String {
        let said = self.tool("followup_add", json!({ "when": "in 2 days", "note": note, "asked": asked })).await;
        assert!(said.starts_with("Kept"), "{said}");
        // The person writes in no turn here, so what a turn of theirs would have told is set by hand.
        self.sql(&format!("UPDATE followups SET due_at = {}, asked = {} WHERE note = '{note}'", server::now_ms() - 1000, i64::from(asked))).await;
        said
    }

    async fn settings(&self, change: Value) -> MemorySettings {
        let (status, text) = self.s.http("PATCH", "/api/memory", Some(&change.to_string()), &[]).await;
        assert_eq!(status, 200, "{text}");
        serde_json::from_str(&text).unwrap()
    }

    async fn today(&self) -> ProactiveDay {
        let (status, text) = self.s.http("GET", "/api/today", None, &[]).await;
        assert_eq!(status, 200, "{text}");
        serde_json::from_str::<Today>(&text).unwrap().proactive.unwrap()
    }

    /// Lets the beat come; when it would next.
    async fn beat(&self) -> Option<i64> {
        server::followups::tick(&self.s.app, server::now_ms()).await.unwrap()
    }

    /// The notes of the follow-ups that came.
    async fn came(&mut self) -> Vec<String> {
        sqlx::query_scalar("SELECT note FROM followups WHERE status = 'fired' ORDER BY note").fetch_all(&mut self.db).await.unwrap()
    }
}

fn in_a_year() -> String {
    (jiff::Timestamp::now() + jiff::SignedDuration::from_hours(300 * 24)).strftime("%Y-%m-%d").to_string()
}

async fn said(feed: &mut Feed) -> String {
    text_of(&feed.until_bot_message().await.1)
}

#[tokio::test]
async fn switched_off_only_what_the_person_asked_for_comes() {
    let mut d = Day::start().await;
    let mut feed = d.s.connect(None).await;
    assert_eq!(d.settings(json!({})).await.proactivity, Some(Proactivity::Remind), "as it was before there was a setting");
    assert_eq!(d.settings(json!({ "proactivity": "off" })).await.proactivity, Some(Proactivity::Off));

    d.due("Kendi fikri", false).await;
    let promise = d.tool("promise_track", json!({ "what": "Teklifi yollamak", "to": "Ayşe", "due": in_a_year() })).await;
    assert!(promise.contains("switched off"), "the bot is told that it will not be woken: {promise}");
    d.sql(&format!("UPDATE followups SET due_at = {} WHERE note LIKE 'Reminder for promise%'", server::now_ms() - 1000)).await;
    let now = server::now_ms();
    assert!(d.beat().await.is_none_or(|next| next > now + 60_000), "what waits does not keep the beat from sleeping");
    assert!(d.came().await.is_empty());

    let kept = d.due("Fırını hatırlat", true).await;
    assert!(!kept.contains("switched off"), "{kept}");
    d.beat().await;
    assert!(said(&mut feed).await.contains("Fırını hatırlat"), "a reminder they asked for still comes");
    d.s.send(&d.chat, "n1", "say merhaba").await;
    assert!(said(&mut feed).await.contains("merhaba"));
    let day = d.today().await;
    assert_eq!((day.level, day.turns, day.did.len()), (Proactivity::Off, 0, 0), "what was asked for is not counted");

    // On again: the bot's own idea comes, once; the reminder whose time passed meanwhile does not, as it is on Today.
    assert_eq!(d.settings(json!({ "proactivity": "remind" })).await.proactivity, Some(Proactivity::Remind));
    d.beat().await;
    d.beat().await;
    assert!(said(&mut feed).await.contains("Kendi fikri"));
    assert_eq!(d.came().await, ["Fırını hatırlat", "Kendi fikri"]);
    let day = d.today().await;
    assert_eq!((day.turns, day.did[0].kind, day.did[0].what.as_str()), (1, ProactiveKind::FollowUp, "Kendi fikri"));
    d.s.shutdown().await;
}

#[tokio::test]
async fn a_day_has_its_turns_and_what_they_leave_out_comes_once_there_is_room() {
    let mut d = Day::start().await;
    let mut feed = d.s.connect(None).await;
    let (status, _) = d.s.http("PATCH", "/api/memory", Some(&json!({ "proactiveTurns": 4 }).to_string()), &[]).await;
    assert_eq!(status, 400, "only the numbers the apps offer");
    d.settings(json!({ "proactiveTurns": 3 })).await;
    let person = d.s.app.owner.id.clone();
    for n in 0..3 {
        d.sql(&format!("INSERT INTO proactive_turns (id, person, bot, kind, what, at) VALUES ('t{n}', '{person}', 'b', 'goal', 'x', {})", server::now_ms())).await;
    }
    d.due("Dördüncü", false).await;
    let next = d.beat().await.unwrap();
    assert!(next > server::now_ms() + 12 * 3_600_000, "it waits for the next morning");
    assert!(d.came().await.is_empty());
    let day = d.today().await;
    assert_eq!((day.turns, day.turns_max, day.held), (3, 3, 1));

    d.settings(json!({ "proactiveTurns": 5 })).await;
    d.beat().await;
    d.beat().await;
    assert!(said(&mut feed).await.contains("Dördüncü"));
    let day = d.today().await;
    assert_eq!((day.turns, day.held, d.came().await.len()), (4, 0, 1));

    // Two that come together in one chat wake the bot once.
    for note in ["Bir", "İki"] {
        d.tool("followup_add", json!({ "when": "in 2 days", "note": note, "asked": false })).await;
    }
    d.sql(&format!("UPDATE followups SET due_at = {}, asked = 0 WHERE note IN ('Bir', 'İki')", server::now_ms() - 1000)).await;
    d.beat().await;
    let both = said(&mut feed).await;
    assert!(both.contains("Bir") && both.contains("İki"), "{both}");
    assert_eq!(d.today().await.turns, 5);
    d.s.shutdown().await;
}

#[tokio::test]
async fn what_these_turns_cost_has_a_limit_of_its_own_and_a_pause_holds_them() {
    let mut d = Day::start().await;
    let mut feed = d.s.connect(None).await;
    d.due("İlk", false).await;
    d.beat().await;
    assert!(said(&mut feed).await.contains("İlk"));
    // Its cost is known by its turn; the person's own turns do not count.
    let turn: String = sqlx::query_scalar("SELECT turn FROM proactive_turns").fetch_one(&mut d.db).await.unwrap();
    let person = d.s.app.owner.id.clone();
    let before = d.today().await.cost_usd;
    for (turn, usd) in [(turn.as_str(), 0.75), ("loose-ends-1", 0.25), ("theirs", 9.0)] {
        d.sql(&format!(
            "INSERT INTO turn_usage (turn, model, bot, person, engine, input_tokens, output_tokens, cache_read_tokens, cache_write_tokens, cost_usd, at)
             VALUES ('{turn}', 'm', 'b', '{person}', 'claude', 1, 1, 0, 0, {usd}, {})",
            server::now_ms()
        ))
        .await;
    }
    let cost = d.today().await.cost_usd - before;
    assert!((cost - 1.0).abs() < 1e-9, "{cost}");
    assert_eq!(d.settings(json!({ "proactiveUsd": 1.0 })).await.proactive_usd, Some(1.0));
    d.due("Pahalı", false).await;
    d.beat().await;
    assert_eq!((d.came().await, d.today().await.held), (vec!["İlk".to_owned()], 1));
    assert_eq!(d.settings(json!({ "proactiveUsd": 0 })).await.proactive_usd, None, "0 is no limit");
    d.beat().await;
    assert!(said(&mut feed).await.contains("Pahalı"));

    assert!(d.settings(json!({ "proactivePaused": true })).await.proactive_paused_until.is_some_and(|until| until > server::now_ms()));
    d.due("Duraklatılmış", false).await;
    d.beat().await;
    assert_eq!((d.came().await.len(), d.today().await.held), (2, 1));
    assert_eq!(d.settings(json!({ "proactivePaused": false })).await.proactive_paused_until, None);
    d.beat().await;
    assert!(said(&mut feed).await.contains("Duraklatılmış"));
    d.s.shutdown().await;
}

#[tokio::test]
async fn at_night_only_what_has_its_time_comes() {
    let mut d = Day::start().await;
    let mut feed = d.s.connect(None).await;
    // Noon is outside these hours.
    d.sql("UPDATE people SET remind_from = 18, remind_until = 21").await;
    d.due("Gece fikri", false).await;
    let next = d.beat().await.unwrap();
    assert!(next < server::now_ms() + 7 * 3_600_000, "it waits for the first of their hours");
    assert_eq!(d.today().await.held, 1);
    // A reminder was given its time within the hours when it was made, the last minute of them included.
    d.tool("promise_track", json!({ "what": "Teklifi yollamak", "to": "Ayşe", "due": in_a_year() })).await;
    d.sql(&format!("UPDATE followups SET due_at = {} WHERE note LIKE 'Reminder for promise%'", server::now_ms() - 1000)).await;
    d.beat().await;
    assert!(said(&mut feed).await.contains("Reminder for promise"));
    let day = d.today().await;
    assert_eq!((day.did[0].kind, day.did[0].what.as_str()), (ProactiveKind::Reminder, "Teklifi yollamak"));
    // A look over the work reads it all in one place, so it does not bring the same up again.
    let read = d.tool("today_read", json!({})).await;
    assert!(read.contains("Brought up by bots themselves today") && read.contains("Teklifi yollamak") && read.contains("Gece fikri"), "{read}");
    d.s.shutdown().await;
}

#[tokio::test]
async fn what_was_seen_at_night_is_told_as_seen_in_the_morning_even_past_its_end() {
    let mut d = Day::start().await;
    let mut feed = d.s.connect(None).await;
    d.sql("UPDATE people SET remind_from = 18, remind_until = 21").await;
    let bot = d.s.app.hub.chat(&d.chat).await.unwrap().unwrap().bot.id;
    let folder = server::project_dir::bot_dir(&d.s.app.config.data_dir, &bot);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("rapor.csv"), "1").unwrap();
    let kept = d.tool("followup_add", json!({ "note": "Raporu bekle", "file": "rapor.csv", "when": "in 2 hours" })).await;
    assert!(kept.starts_with("Kept"), "{kept}");
    d.sql("UPDATE followups SET asked = 0, next_check_at = 1").await;
    d.beat().await;
    let mut held = false;
    for _ in 0..200 {
        held = d.today().await.held == 1;
        if held {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(held, "it was seen and waits for the first of their hours");
    let at: i64 = sqlx::query_scalar("SELECT due_at FROM followups").fetch_one(&mut d.db).await.unwrap();
    assert!(at > server::now_ms() + 3 * 3_600_000, "that is after its own end");

    // The morning is here, and the file is gone again.
    std::fs::remove_file(folder.join("rapor.csv")).unwrap();
    d.sql("UPDATE people SET remind_from = 8").await;
    d.sql(&format!("UPDATE followups SET due_at = {}", server::now_ms() - 1000)).await;
    d.beat().await;
    let told = said(&mut feed).await;
    assert!(told.contains("Raporu bekle") && told.contains("was seen") && told.contains("rapor.csv is there"), "{told}");
    assert_eq!(d.came().await, ["Raporu bekle"]);
    d.s.shutdown().await;
}

#[tokio::test]
async fn a_goal_not_met_earns_no_turn_while_nothing_may_start_by_itself() {
    let d = Day::start().await;
    let mut feed = d.s.connect(None).await;
    d.settings(json!({ "proactivity": "off" })).await;
    d.s.send(&d.chat, "n1", "slowest say \"tamam\"").await;
    while d.s.app.hub.running_turn(&d.chat).await.is_none() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let set = d.tool("set_goal", json!({ "goal": "Rapor hazır", "checks": [{ "kind": "file", "path": "out/rapor.md" }] })).await;
    assert!(set.contains("The goal is set"), "{set}");
    said(&mut feed).await;
    let more = tokio::time::timeout(Duration::from_millis(1500), feed.until_bot_message()).await;
    assert!(more.is_err(), "no turn more");
    d.s.shutdown().await;
}

#[tokio::test]
async fn the_looks_over_the_work_are_the_last_level() {
    let mut d = Day::start().await;
    let zone = noon_zone();
    // An app from before the levels has only the switch.
    let on = d.settings(json!({ "workFinder": true, "timezone": zone })).await;
    assert_eq!((on.proactivity, on.work_finder), (Some(Proactivity::Assist), true));
    let shown = async |d: &Day| {
        let (_, text) = d.s.http("GET", "/api/routines", None, &[]).await;
        serde_json::from_str::<Vec<Routine>>(&text).unwrap().into_iter().find(|r| r.follows_work).unwrap()
    };
    let routine = shown(&d).await;
    // The first look goes at once and would take the script long to end.
    for _ in 0..500 {
        let chat: Option<String> = sqlx::query_scalar("SELECT chat FROM routine_runs WHERE status = 'running'").fetch_optional(&mut d.db).await.unwrap().flatten();
        let Some(chat) = chat else { break };
        if d.s.app.hub.running_turn(&chat).await.is_some() {
            d.s.http("POST", &format!("/api/chats/{chat}/stop"), None, &[]).await;
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let why = async |d: &mut Day| {
        let now = server::now_ms();
        d.sql(&format!("UPDATE routines SET enabled = 1, next_run_at = {now} WHERE id = '{}'", routine.id)).await;
        server::routines::tick(&d.s.app, now).await.unwrap();
        let (status, reason): (String, Option<String>) = sqlx::query_as("SELECT status, reason FROM routine_runs ORDER BY started_at DESC, rowid DESC LIMIT 1").fetch_one(&mut d.db).await.unwrap();
        assert_eq!(status, "skipped");
        reason.unwrap()
    };
    d.settings(json!({ "proactivePaused": true })).await;
    assert_eq!(why(&mut d).await, "The person paused what bots start by themselves.");
    d.settings(json!({ "proactivePaused": false })).await;
    d.sql("UPDATE people SET remind_from = 18, remind_until = 21").await;
    assert_eq!(why(&mut d).await, "It is outside the hours the person hears from their bots in.");

    d.sql("UPDATE people SET remind_from = 8").await;
    let off = d.settings(json!({ "proactivity": "off" })).await;
    assert_eq!((off.proactivity, off.work_finder, shown(&d).await.enabled), (Some(Proactivity::Off), false, false));
    // Switched on behind the setting's back, as a routine is, it still does not look.
    assert_eq!(why(&mut d).await, "The person lets nothing start by itself.");
    assert!(!d.settings(json!({})).await.work_finder);

    // An assistant that cannot follow the work leaves the level as it was.
    d.sql("UPDATE people SET work_finder = NULL; UPDATE bots SET paused_at = 1;").await;
    let (status, text) = d.s.http("PATCH", "/api/memory", Some(&json!({ "proactivity": "assist" }).to_string()), &[]).await;
    assert_eq!(status, 400, "{text}");
    assert_eq!(d.settings(json!({ "workFinder": false })).await.proactivity, Some(Proactivity::Off), "the old switch, off already, changes nothing");
    d.s.shutdown().await;
}
