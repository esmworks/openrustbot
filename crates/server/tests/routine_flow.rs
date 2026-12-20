//! A routine's steps can loop back a bounded number of times, send the run elsewhere when a condition does not hold,
//! wait for a reply or a call, take a change at an approval; a call can be posted as it came; a routine can be copied,
//! held back by a check with a note said instead, and built whole from the bot's chat.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Routine, RoutineRun, RunStatus, StepStatus};
use serde_json::{Value, json};
use std::time::Duration;

async fn runs(s: &Server, routine: &str) -> Vec<RoutineRun> {
    let (status, body) = s.http("GET", &format!("/api/routines/{routine}/runs"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<protocol::RoutineRuns>(&body).unwrap().runs
}

async fn until(s: &Server, routine: &str, run: &str, done: impl Fn(&RoutineRun) -> bool) -> RoutineRun {
    for _ in 0..3000 {
        if let Some(r) = runs(s, routine).await.into_iter().find(|r| r.id == run && done(r)) {
            return r;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the run did not get there: {:?}", runs(s, routine).await);
}

async fn ended(s: &Server, routine: &str, run: &str) -> RoutineRun {
    until(s, routine, run, |r| !matches!(r.status, RunStatus::Running | RunStatus::Waiting)).await
}

async fn waiting_at(s: &Server, routine: &str, run: &str, position: u32) -> RoutineRun {
    until(s, routine, run, |r| r.status == RunStatus::Waiting && r.steps.iter().any(|st| st.position == position && st.status == StepStatus::Waiting)).await
}

async fn made(s: &Server, bot: &str, prompt: &str, steps: Value, settings: Value) -> Routine {
    let body = json!({ "name": "Akış", "prompt": prompt, "schedule": { "type": "manual" }, "timezone": "UTC", "steps": steps, "settings": settings });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn start(s: &Server, r: &Routine) -> RoutineRun {
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn output(s: &Server, run: &str, position: u32) -> String {
    sqlx::query_scalar::<_, Option<String>>("SELECT output FROM routine_step_runs WHERE run = ? AND position = ?")
        .bind(run)
        .bind(position as i64)
        .fetch_one(&s.app.hub.read)
        .await
        .unwrap()
        .unwrap_or_default()
}

async fn webhook(s: &Server, r: &Routine) -> String {
    let (status, body) = s.http("POST", &format!("/api/routines/{}/webhook", r.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let token = serde_json::from_str::<Routine>(&body).unwrap().webhook.unwrap();
    format!("/api/hooks/routines/{}/{token}", r.id)
}

async fn bot_of(s: &Server) -> String {
    let chat = s.chat().await;
    s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id
}

#[tokio::test]
async fn a_route_back_loops_and_a_loop_without_end_stops_after_twenty_backs() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bot = bot_of(&s).await;
    let r = made(&s, &bot, "Look", json!([{ "id": "a", "kind": "notify", "text": "bir" }, { "id": "b", "kind": "notify", "text": "iki", "next": "a" }]), json!({})).await;
    let run = start(&s, &r).await;
    let run = ended(&s, &r.id, &run.id).await;
    assert_eq!(run.status, RunStatus::Failed, "{run:?}");
    assert!(run.reason.as_deref().unwrap_or_default().contains("more than 20 times"), "{run:?}");
    let backs: i64 = sqlx::query_scalar("SELECT backs FROM routine_runs WHERE id = ?").bind(&run.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(backs, 21);
    s.shutdown().await;
}

#[tokio::test]
async fn a_condition_that_does_not_hold_sends_the_run_to_another_step() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bot = bot_of(&s).await;
    let steps = json!([
        { "id": "a", "kind": "notify", "text": "bir", "when": { "contains": "olmayan söz", "otherwise": "goto", "goto": "c" } },
        { "id": "b", "kind": "notify", "text": "atlanır" },
        { "id": "c", "kind": "notify", "text": "üç" }
    ]);
    let r = made(&s, &bot, "Look", steps, json!({})).await;
    let run = start(&s, &r).await;
    let run = ended(&s, &r.id, &run.id).await;
    assert_eq!(run.status, RunStatus::Done, "{run:?}");
    let status = |p: u32| run.steps.iter().find(|st| st.position == p).map(|st| st.status);
    assert_eq!((status(1), status(2), status(3)), (Some(StepStatus::Skipped), Some(StepStatus::Skipped), Some(StepStatus::Done)), "{run:?}");
    // A goto without a step to go to is refused.
    let body = json!({ "name": "x", "prompt": "Look", "schedule": { "type": "manual" }, "timezone": "UTC",
                       "steps": [{ "id": "a", "kind": "notify", "text": "x", "when": { "contains": "y", "otherwise": "goto" } }] });
    let (status, _) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 400);
    s.shutdown().await;
}

#[tokio::test]
async fn a_wait_step_goes_on_with_the_persons_reply_or_a_call_and_stops_when_nothing_comes() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bot = bot_of(&s).await;

    // A reply in the run's chat is what the step waits for; it reaches the next step and starts no turn of its own.
    let steps = json!([{ "id": "w", "kind": "wait", "on": "reply", "days": 1 }, { "id": "n", "kind": "notify", "text": "Gelen:", "withBefore": true }]);
    let r = made(&s, &bot, "Look", steps, json!({})).await;
    let run = start(&s, &r).await;
    let run = waiting_at(&s, &r.id, &run.id, 1).await;
    s.send(run.chat.as_deref().unwrap(), "reply-1", "evet, tamam").await;
    let done = ended(&s, &r.id, &run.id).await;
    assert_eq!(done.status, RunStatus::Done, "{done:?}");
    assert!(output(&s, &run.id, 2).await.contains("evet, tamam"));

    // A call to the routine's address, which passes the step's filter, is what the next one waits for.
    let steps = json!([{ "id": "w", "kind": "wait", "on": "webhook", "days": 1, "filter": "status=paid" }, { "id": "n", "kind": "notify", "text": "Ödeme:", "withBefore": true }]);
    let r = made(&s, &bot, "Look", steps.clone(), json!({})).await;
    let hook = webhook(&s, &r).await;
    let run = start(&s, &r).await;
    waiting_at(&s, &r.id, &run.id, 1).await;
    let (status, body) = s.http("POST", &hook, Some(r#"{"status":"paid","id":7}"#), &[("Content-Type", "application/json")]).await;
    assert_eq!(status, 202, "{body}");
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["run"], json!(run.id));
    assert_eq!(ended(&s, &r.id, &run.id).await.status, RunStatus::Done);

    // Nothing coming within its days stops the run, saying so.
    let r = made(&s, &bot, "Look", steps, json!({})).await;
    webhook(&s, &r).await;
    let run = start(&s, &r).await;
    waiting_at(&s, &r.id, &run.id, 1).await;
    server::routines::tick(&s.app, server::now_ms() + 2 * 86_400_000).await.unwrap();
    let stopped = ended(&s, &r.id, &run.id).await;
    assert_eq!(stopped.status, RunStatus::Stopped, "{stopped:?}");
    assert!(stopped.reason.as_deref().unwrap_or_default().contains("did not come within 1 days"), "{stopped:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn an_approval_answered_with_a_change_does_the_bot_step_again_and_asks_again() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bot = bot_of(&s).await;
    let steps = json!([{ "id": "d", "kind": "agent", "prompt": "recall" }, { "id": "ok", "kind": "approval", "question": "Gönderilsin mi?", "days": 1 }]);
    let r = made(&s, &bot, "Look", steps, json!({})).await;
    let run = start(&s, &r).await;
    waiting_at(&s, &r.id, &run.id, 2).await;
    let (status, body) = s.http("POST", &format!("/api/routines/{}/waiting", r.id), Some(r#"{"yes":false,"change":"daha kısa yaz"}"#), &[]).await;
    assert!(status < 300, "{status} {body}");
    // The step runs again with the change and the approval waits once more.
    for _ in 0..500 {
        if output(&s, &run.id, 1).await.contains("daha kısa yaz") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(output(&s, &run.id, 1).await.contains("daha kısa yaz"));
    waiting_at(&s, &r.id, &run.id, 2).await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_call_can_be_posted_as_it_came_and_a_busy_routine_keeps_calls_in_line() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bot = bot_of(&s).await;
    let r = made(&s, &bot, "Look", json!([]), json!({ "hookPost": true })).await;
    let hook = webhook(&s, &r).await;
    let (status, body) = s.http("POST", &hook, Some("Kargo yola çıktı"), &[("Content-Type", "text/plain")]).await;
    assert_eq!(status, 202, "{body}");
    let run: RoutineRun = serde_json::from_str(&body).unwrap();
    let run = ended(&s, &r.id, &run.id).await;
    assert_eq!(run.status, RunStatus::Done);
    let said: Vec<String> = sqlx::query_scalar("SELECT chat FROM messages WHERE text = 'Kargo yola çıktı' AND author_kind = 'bot'").fetch_all(&s.app.hub.read).await.unwrap();
    let turns: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_run_turns WHERE run = ?").bind(&run.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!((said.len(), turns), (1, 0), "posted with no turn");
    // Someone else's words: in the routine's own chat, not the main one the notes review reads, and with hidden text
    // left out.
    assert_eq!(said, std::slice::from_ref(&r.chat));
    let (status, body) = s.http("POST", &hook, Some("Kargo\u{200b} geldi"), &[("Content-Type", "text/plain")]).await;
    assert_eq!(status, 202, "{body}");
    let run: RoutineRun = serde_json::from_str(&body).unwrap();
    ended(&s, &r.id, &run.id).await;
    let cleaned: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE text = 'Kargo geldi' AND chat = ?").bind(&r.chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(cleaned, 1);

    // While a run goes, calls wait in line and each runs after it, in order.
    let r = made(&s, &bot, "slow look", json!([]), json!({})).await;
    let hook = webhook(&s, &r).await;
    // Each call asks for a short answer, which the test engine writes slowly.
    let (status, body) = s.http("POST", &hook, Some("say \"birinci\""), &[("Content-Type", "text/plain")]).await;
    assert_eq!(status, 202, "{body}");
    for word in ["say \"ikinci\"", "say \"üçüncü\""] {
        let (status, body) = s.http("POST", &hook, Some(word), &[("Content-Type", "text/plain")]).await;
        assert_eq!((status, serde_json::from_str::<Value>(&body).unwrap()["queued"].clone()), (202, json!(true)), "{body}");
    }
    let mut all = runs(&s, &r.id).await;
    for _ in 0..1000 {
        if all.len() == 3 && all.iter().all(|x| x.status == RunStatus::Done) {
            break;
        }
        s.app.routines_changed.notify_one();
        tokio::time::sleep(Duration::from_millis(20)).await;
        all = runs(&s, &r.id).await;
    }
    assert_eq!(all.len(), 3, "{all:?}");
    let given: Vec<String> = sqlx::query_scalar("SELECT given FROM routine_runs WHERE routine = ? ORDER BY started_at").bind(&r.id).fetch_all(&s.app.hub.read).await.unwrap();
    assert_eq!(given, ["say \"birinci\"", "say \"ikinci\"", "say \"üçüncü\""]);
    s.shutdown().await;
}

#[tokio::test]
async fn a_copy_is_off_with_its_own_name_and_no_address() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bot = bot_of(&s).await;
    let r = made(&s, &bot, "Look", json!([{ "id": "a", "kind": "notify", "text": "bir" }]), json!({ "reportOnly": true })).await;
    webhook(&s, &r).await;
    let (status, body) = s.http("POST", &format!("/api/routines/{}/copy", r.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let copy: Routine = serde_json::from_str(&body).unwrap();
    assert_ne!(copy.id, r.id);
    assert!(copy.name.starts_with("Akış") && copy.name != r.name, "{}", copy.name);
    assert_eq!((copy.enabled, copy.webhook.as_deref(), copy.steps.len(), copy.settings.report_only), (false, None, 1, true));
    s.shutdown().await;
}

#[tokio::test]
async fn a_check_holds_a_time_back_with_the_note_said_instead_until_it_holds() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bot = bot_of(&s).await;
    let body = json!({ "name": "Rapor", "prompt": "Raporu özetle.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
                       "settings": { "checks": [{ "kind": "file", "path": "rapor.txt" }], "otherwise": "Bugün rapor yok." } });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    let look = async || {
        let now = server::now_ms();
        use sqlx::Connection;
        let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
        sqlx::query("UPDATE routines SET next_run_at = ? WHERE id = ?").bind(now - 1000).bind(&r.id).execute(&mut conn).await.unwrap();
        server::routines::tick(&s.app, now).await.unwrap();
        runs(&s, &r.id).await.into_iter().next().unwrap()
    };
    let held = look().await;
    assert_eq!(held.status, RunStatus::Skipped, "{held:?}");
    let note: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE text = 'Bugün rapor yok.'").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(note, 1, "the note is said, with no AI");
    let folder = server::project_dir::bot_dir(&s.app.config.data_dir, &bot);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("rapor.txt"), "satışlar arttı").unwrap();
    let ran = look().await;
    assert_ne!(ran.status, RunStatus::Skipped, "{ran:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn the_bot_builds_a_whole_routine_from_its_chat() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let call = async |tool: &str, args: Value| {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
        let auth = format!("Bearer {key}");
        let (_, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
        let r: Value = serde_json::from_str(&text).unwrap();
        (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
    };
    let (failed, said) = call(
        "routine_create",
        json!({
            "name": "Sipariş", "prompt": "Siparişi özetle.", "schedule": { "type": "weeks", "weeks": 2, "days": [5], "time": "10:00", "from": "2026-11-06" },
            "steps": [{ "id": "w", "kind": "wait", "on": "webhook", "days": 2 }, { "id": "n", "kind": "notify", "text": "Geldi", "withBefore": true }],
            "settings": { "gate": true, "otherwise": "Yok." }, "webhook": true
        }),
    )
    .await;
    assert!(!failed, "{said}");
    assert!(said.contains("/api/hooks/routines/"), "{said}");
    let id = said.split("(id ").nth(1).unwrap().split(')').next().unwrap().to_owned();
    let (_, r) = server::routines::get(&s.app, &id).await.unwrap().unwrap();
    assert_eq!((r.steps.len(), r.settings.gate, r.webhook.is_some()), (2, true, true));
    assert!(matches!(r.schedule, protocol::Schedule::Weeks { weeks: 2, .. }));
    // A wait on the address keeps the address: it is not taken away under it.
    let (failed, said) = call("routine_update", json!({ "id": id, "webhook": false })).await;
    assert!(failed && said.contains("waits for a call"), "{said}");
    // Refused with another change, it saves none of it.
    let (failed, said) = call("routine_update", json!({ "id": id, "name": "Başka", "webhook": false })).await;
    assert!(failed && said.contains("waits for a call"), "{said}");
    assert_eq!(server::routines::get(&s.app, &id).await.unwrap().unwrap().1.name, "Sipariş");
    let (failed, said) = call("routine_read", json!({ "id": id })).await;
    assert!(!failed && said.contains("\"gate\":true") && !said.contains("hookSecret\":\""), "{said}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_filter_reads_the_event_a_sender_names_in_a_header() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let bot = bot_of(&s).await;
    let r = made(&s, &bot, "say \"tamam\"", json!([]), json!({ "hookFilter": "event=issues\naction=opened" })).await;
    let hook = webhook(&s, &r).await;
    let call = async |event: &str| {
        let (status, body) = s.http("POST", &hook, Some(r#"{"action":"opened"}"#), &[("Content-Type", "application/json"), ("X-GitHub-Event", event)]).await;
        (status, serde_json::from_str::<Value>(&body).unwrap())
    };
    let (status, body) = call("push").await;
    assert_eq!((status, body["filtered"].clone()), (200, json!(true)));
    let (status, body) = call("issues").await;
    assert_eq!(status, 202, "{body}");
    s.shutdown().await;
}
