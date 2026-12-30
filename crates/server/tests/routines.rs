//! Routines: saved with a checked schedule, run at their time or by hand in a chat of their own, skipped rather
//! than piled up, and set up by an agent from its chat.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Routine, RoutineRun, RunStatus};
use serde_json::{Value, json};
use std::time::Duration;

async fn runs(s: &Server, routine: &str) -> Vec<RoutineRun> {
    let (status, body) = s.http("GET", &format!("/api/routines/{routine}/runs"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<protocol::RoutineRuns>(&body).unwrap().runs
}

async fn until_ended(s: &Server, routine: &str, run: &str) -> RoutineRun {
    // A loaded test machine can take a while.
    for _ in 0..3000 {
        if let Some(r) = runs(s, routine).await.into_iter().find(|r| r.id == run && r.status != RunStatus::Running) {
            return r;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the run did not end");
}

async fn routine(s: &Server, id: &str) -> Routine {
    s.app.routines_changed.notify_one();
    server::routines::get(&s.app, id).await.unwrap().unwrap().1
}

/// Moves a routine's next run, as a server that was off finds it; through a connection of its own.
async fn set_next(dir: &std::path::Path, id: &str, at: i64) {
    use sqlx::Connection;
    let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.join("openrustbot.sqlite").display())).await.unwrap();
    sqlx::query("UPDATE routines SET next_run_at = ? WHERE id = ?").bind(at).bind(id).execute(&mut conn).await.unwrap();
}

#[tokio::test]
async fn routines_are_checked_switched_and_run_by_hand() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let path = format!("/api/bots/{bot}/routines");
    let make = |schedule: Value, tz: &str| json!({ "name": "Sabah özeti", "prompt": "Günün özetini yaz.", "schedule": schedule, "timezone": tz }).to_string();

    for (schedule, tz, why) in [
        (json!({ "type": "daily", "time": "9:00" }), "Europe/Istanbul", "HH:MM"),
        (json!({ "type": "interval", "minutes": 1 }), "Europe/Istanbul", "5 minutes"),
        (json!({ "type": "cron", "expr": "* * * * *" }), "Europe/Istanbul", "at most every 5"),
        (json!({ "type": "daily", "time": "09:00" }), "Mars/Base", "not a time zone"),
        (json!({ "type": "yearly" }), "UTC", "cannot run on this server"),
    ] {
        let (status, body) = s.http("POST", &path, Some(&make(schedule, tz)), &[]).await;
        assert_eq!(status, 400, "{body}");
        assert!(body.contains(why), "{body}");
    }
    assert_eq!(s.http("POST", "/api/bots/nope/routines", Some(&make(json!({ "type": "daily", "time": "09:00" }), "UTC")), &[]).await.0, 404);

    let (status, body) = s.http("POST", &path, Some(&make(json!({ "type": "daily", "time": "09:00" }), "Europe/Istanbul")), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    let next = r.next_run_at.unwrap();
    assert!(next > server::now_ms() && next - server::now_ms() <= 24 * 3_600_000);
    // 09:00 in Istanbul is 06:00 UTC.
    assert_eq!(next % 86_400_000, 6 * 3_600_000);
    let (_, body) = s.http("GET", "/api/state", None, &[]).await;
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    assert_eq!(state.routines, vec![r.clone()]);
    let own_chat = state.chats.iter().find(|c| c.id == r.chat).unwrap();
    assert_eq!((own_chat.title.as_str(), own_chat.routine.as_deref()), ("Sabah özeti", Some(r.id.as_str())));

    let (_, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"enabled":false}"#), &[]).await;
    let off: Routine = serde_json::from_str(&body).unwrap();
    assert_eq!((off.enabled, off.next_run_at), (false, None));
    let (_, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"enabled":true,"schedule":{"type":"weekly","days":[1],"time":"08:30"}}"#), &[]).await;
    let on: Routine = serde_json::from_str(&body).unwrap();
    assert!(on.enabled && on.next_run_at.is_some(), "{body}");
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"timezone":"Nowhere"}"#), &[]).await;
    assert_eq!(status, 400, "{body}");

    // Run now: the prompt shows in the bot's main chat, the bot answers, the run records how it ended.
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let run: RoutineRun = serde_json::from_str(&body).unwrap();
    assert_eq!((run.status, run.slot), (RunStatus::Running, None));
    let ended = until_ended(&s, &r.id, &run.id).await;
    assert_eq!(ended.status, RunStatus::Done, "{ended:?}");
    assert_eq!(ended.chat.as_deref(), Some(chat.as_str()));
    let texts: Vec<(String, String)> = sqlx::query_as("SELECT author_kind, text FROM messages WHERE chat = ? ORDER BY created_at")
        .bind(&chat)
        .fetch_all(&s.app.hub.read)
        .await
        .unwrap();
    assert_eq!(texts[0], ("person".into(), "Günün özetini yaz.".into()));
    assert!(texts[1].1.contains("This is a run of your routine \"Sabah özeti\"") && texts[1].1.contains("Günün özetini yaz."), "{texts:?}");
    let message: String = sqlx::query_scalar("SELECT id FROM messages WHERE chat = ? AND author_kind = 'bot'").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(ended.message.as_deref(), Some(message.as_str()));

    assert_eq!(s.http("DELETE", &format!("/api/routines/{}", r.id), None, &[]).await.0, 204);
    assert_eq!(s.http("GET", &format!("/api/routines/{}/runs", r.id), None, &[]).await.0, 404);
    s.shutdown().await;
}

#[tokio::test]
async fn the_scheduler_runs_each_slot_once_and_skips_rather_than_piles_up() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let body = json!({ "name": "Nöbet", "prompt": "slow check", "schedule": { "type": "interval", "minutes": 30 }, "timezone": "UTC", "settings": { "missed": "skip" } });
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    let r: Routine = serde_json::from_str(&body).unwrap();
    let slot = r.next_run_at.unwrap();

    // Nothing is due before its time.
    server::routines::tick(&s.app, slot - 1).await.unwrap();
    assert!(runs(&s, &r.id).await.is_empty());
    // At its time it runs, once, and the next slot is one interval on.
    server::routines::tick(&s.app, slot).await.unwrap();
    server::routines::tick(&s.app, slot).await.unwrap();
    let first = runs(&s, &r.id).await;
    assert_eq!(first.len(), 1);
    assert_eq!((first[0].slot, first[0].status), (Some(slot), RunStatus::Running));
    let after = routine(&s, &r.id).await;
    assert_eq!((after.last_run_at, after.next_run_at), (Some(slot), Some(slot + 30 * 60_000)));

    // The next slot comes while that run still goes: skipped, not queued.
    server::routines::tick(&s.app, slot + 30 * 60_000).await.unwrap();
    let list = runs(&s, &r.id).await;
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].status, RunStatus::Skipped);
    assert!(list[0].reason.as_deref().unwrap().contains("still going"));
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
    assert!(status == 400 && body.contains("still going"), "{body}");
    // Stopping the chat stops the run.
    s.http("POST", &format!("/api/chats/{}/stop", first[0].chat.as_deref().unwrap()), None, &[]).await;
    assert_eq!(until_ended(&s, &r.id, &first[0].id).await.status, RunStatus::Stopped);

    // The server was off for hours: the missed slot is recorded as skipped and the schedule goes on from now.
    let now = server::now_ms();
    set_next(dir.path(), &r.id, now - 3 * 3_600_000).await;
    server::routines::tick(&s.app, now).await.unwrap();
    let list = runs(&s, &r.id).await;
    assert!(list[0].status == RunStatus::Skipped && list[0].reason.as_deref().unwrap().contains("server was off"), "{list:?}");
    // The times it missed after that one are counted, and the next run is told of the skipped times.
    assert!(list[0].reason.as_deref().unwrap().contains("more of its times after it"), "{list:?}");
    let next = routine(&s, &r.id).await.next_run_at.unwrap();
    assert!(next > now && next <= now + 30 * 60_000);
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let by_hand = runs(&s, &r.id).await.remove(0);
    until_ended(&s, &r.id, &by_hand.id).await;
    let said = chat_texts(&s, by_hand.chat.as_deref().unwrap()).await;
    assert!(said.iter().any(|t| t.contains("Since it last ran, it skipped 1 of its times") && t.contains("still going")), "{said:?}");

    // A schedule this version does not know (brought over from elsewhere) is listed and never runs.
    {
        use sqlx::Connection;
        let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
        sqlx::query(r#"UPDATE routines SET schedule = '{"type":"once","date":"2027-01-01","time":"09:00"}' WHERE id = ?"#)
            .bind(&r.id)
            .execute(&mut conn)
            .await
            .unwrap();
    }
    let (status, body) = s.http("GET", "/api/state", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let state: protocol::ServerState = serde_json::from_str(&body).unwrap();
    assert_eq!(state.routines[0].schedule, protocol::Schedule::Unknown);
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"enabled":false}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"enabled":true}"#), &[]).await;
    assert!(status == 400 && body.contains("cannot run on this server"), "{body}");

    // A run the server left running when it stopped is closed at the next start.
    let (_, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
    let left: RoutineRun = serde_json::from_str(&body).unwrap();
    assert_eq!(server::routines::close_leftover_runs(&s.app.hub).await.unwrap(), 1);
    let closed = runs(&s, &r.id).await.into_iter().find(|x| x.id == left.id).unwrap();
    assert_eq!(closed.status, RunStatus::Failed);
    s.shutdown().await;
}

#[tokio::test]
async fn an_agent_sets_up_lists_and_deletes_its_routines() {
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

    // A bot with no routine yet takes the server's zone, not UTC.
    assert_eq!(s.http("PATCH", "/api/settings", Some(r#"{"timezone":"Europe/Istanbul"}"#), &[]).await.0, 200);
    let (failed, said) = call("routine_create", json!({ "name": "Rapor", "prompt": "Haftalık raporu yaz.", "schedule": { "type": "weekdays", "time": "09:00" } })).await;
    assert!(!failed, "{said}");
    assert!(said.contains("Monday to Friday at 09:00 in Europe/Istanbul"), "{said}");
    let (failed, said) = call("routine_create", json!({ "name": "x", "prompt": "y", "schedule": { "type": "daily", "time": "25:00" } })).await;
    assert!(failed && said.contains("not a time"), "{said}");
    let (failed, said) = call("routine_create", json!({ "name": "x", "prompt": "y", "schedule": "every day" })).await;
    assert!(failed && said.contains("not one of the kinds"), "{said}");
    let (_, list) = call("routines_list", json!({})).await;
    assert!(list.contains("Rapor (id") && list.contains("next "), "{list}");
    let id = list.split("(id ").nth(1).unwrap().split(')').next().unwrap().to_owned();
    let (failed, said) = call("routine_delete", json!({ "id": id })).await;
    assert!(!failed, "{said}");
    assert_eq!(call("routines_list", json!({})).await.1, "You have no routines.");
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_changes_and_runs_its_routine_from_the_chat_and_the_run_comes_after_its_answer() {
    use protocol::{ChatEvent, RoutineChange};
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
    let messages = async || -> Vec<protocol::ChatMessage> {
        s.app.hub.group_messages_after(&chat, 0, 200).await.unwrap().into_iter().map(|(_, m)| m).collect()
    };

    let (failed, said) = call("routine_create", json!({ "name": "Kontrol", "prompt": "Kontrol et.", "schedule": { "type": "daily", "time": "09:00" } })).await;
    assert!(!failed, "{said}");
    let id = said.split("(id ").nth(1).unwrap().split(')').next().unwrap().to_owned();
    let (failed, said) = call("routine_update", json!({ "id": id, "name": "Bot kontrolü", "prompt": "say \"rapor hazır\"" })).await;
    assert!(!failed, "{said}");
    let (failed, said) = call("routine_update", json!({ "id": id })).await;
    assert!(failed && said.contains("Nothing to change"), "{said}");
    let changes: Vec<(String, RoutineChange)> = messages()
        .await
        .into_iter()
        .filter_map(|m| match m.event {
            Some(ChatEvent::Routine { name, change, .. }) => Some((name, change)),
            _ => None,
        })
        .collect();
    assert_eq!(changes, [("Kontrol".to_owned(), RoutineChange::Created), ("Bot kontrolü".to_owned(), RoutineChange::Updated)]);

    // Asked while the bot answers in the chat its runs write in, the run waits for that answer to end.
    s.send(&chat, "ask", "slow say \"şimdi çalıştırıyorum\"").await;
    for _ in 0..500 {
        if s.app.hub.running_turn(&chat).await.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (failed, said) = call("routine_run", json!({ "id": id })).await;
    assert!(!failed && said.contains("starts in this chat"), "{said}");
    let mut started = None;
    for _ in 0..1000 {
        started = runs(&s, &id).await.into_iter().next();
        if started.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let started = started.expect("the run started");
    let ended = until_ended(&s, &id, &started.id).await;
    assert_eq!(ended.status, RunStatus::Done, "{ended:?}");
    let all = messages().await;
    let said: Vec<String> = all.iter().filter(|m| m.event.is_none()).map(server::runner::answer_text).collect();
    let at = |words: &str| said.iter().position(|t| t == words).unwrap_or_else(|| panic!("{words} is not in {said:?}"));
    assert!(at("şimdi çalıştırıyorum") < at("rapor hazır"), "{said:?}");
    let runs_marked: Vec<&protocol::ChatMessage> = all.iter().filter(|m| matches!(m.event, Some(ChatEvent::RoutineRun { .. }))).collect();
    assert_eq!(runs_marked.len(), 1);
    let answer_at = all.iter().position(|m| m.event.is_none() && server::runner::answer_text(m) == "şimdi çalıştırıyorum").unwrap();
    let run_at = all.iter().position(|m| matches!(m.event, Some(ChatEvent::RoutineRun { .. }))).unwrap();
    assert!(answer_at < run_at, "the run's line is under the answer that started it");
    // The apps are told whose turn each answer ended, which the chat's order of messages does not say.
    let mut feed = s.connect(Some(0)).await;
    let mut news = std::collections::HashMap::new();
    while news.len() < 2 {
        if let protocol::ServerMsg::Message { message, about: Some(about), .. } = feed.next().await {
            news.insert(server::runner::answer_text(&message), about);
        }
    }
    assert_eq!((news["şimdi çalıştırıyorum"], news["rapor hazır"]), (protocol::NoticeKind::Reply, protocol::NoticeKind::Routine));

    // A run's own turn cannot start a run, so two routines cannot keep starting each other.
    let (_, body) = s.http("POST", &format!("/api/routines/{id}/run"), None, &[]).await;
    let going: RoutineRun = serde_json::from_str(&body).unwrap();
    for _ in 0..500 {
        let turn = s.app.hub.running_turn(&chat).await;
        let taken: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM routine_run_turns WHERE turn = ?)").bind(&turn).fetch_one(&s.app.hub.read).await.unwrap();
        if taken {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let (failed, said) = call("routine_run", json!({ "id": id })).await;
    assert!(failed && said.contains("a run does not start another routine"), "{said}");
    until_ended(&s, &id, &going.id).await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_fixes_another_bots_routines_and_waits_for_a_yes_when_the_person_is_away() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let me = row.bot.clone();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: me.id.clone(), person: row.owner.clone() });
    let pasa = new_bot(&s, "Paşa").await;
    let senkron = json!({ "name": "Senkron", "prompt": "DEVAM", "schedule": { "type": "daily", "time": "08:00" }, "timezone": "Europe/Istanbul" });
    let (status, body) = s.http("POST", &format!("/api/bots/{}/routines", pasa.id), Some(&senkron.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let id = serde_json::from_str::<Routine>(&body).unwrap().id;

    // Without naming the bot, a routine is its own.
    let (failed, said) = mcp_call(&s, &key, "routine_update", json!({ "id": id, "enabled": false })).await;
    assert!(failed && said.contains("You have no routine"), "{said}");
    // Naming itself is its own routines.
    assert_eq!(mcp_call(&s, &key, "routines_list", json!({ "bot": me.name })).await.1, "You have no routines.");

    // With the person away, another bot's routine changes only after a yes, whatever the bot's mode; with no turn to
    // show the card in, nothing changes.
    let (failed, said) = mcp_call(&s, &key, "routine_update", json!({ "bot": "Paşa", "id": id, "prompt": "Başka bir şey yap." })).await;
    assert!(failed && said.contains("a card cannot show"), "{said}");
    assert_eq!(routine(&s, &id).await.prompt, "DEVAM");
    // Reading needs no yes.
    let (failed, list) = mcp_call(&s, &key, "routines_list", json!({ "bot": "Paşa" })).await;
    assert!(!failed && list.contains(&format!("Senkron (id {id})")), "{list}");

    // In the person's own turn it lists, fixes, makes, runs and deletes them, with no card to wait for.
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let (failed, list) = mcp_call(&s, &key, "routines_list", json!({ "bot": "paşa" })).await;
    assert!(!failed && list.contains(&format!("Senkron (id {id})")), "{list}");
    let (failed, said) = mcp_call(&s, &key, "routine_update", json!({ "bot": "Paşa", "id": id, "prompt": "Siparişleri eşitle." })).await;
    assert!(!failed && said.starts_with("Changed the routine Senkron"), "{said}");
    assert_eq!(routine(&s, &id).await.prompt, "Siparişleri eşitle.");
    assert_eq!(routine(&s, &id).await.bot, pasa.id);
    assert!(chat_texts(&s, &chat).await.iter().any(|t| t == "Routine changed: Senkron (Paşa)"));
    let (failed, said) = mcp_call(&s, &key, "routine_create", json!({ "bot": "Paşa", "name": "Rapor", "prompt": "Raporu yaz.", "schedule": { "type": "manual" } })).await;
    assert!(!failed && said.contains("Rapor for Paşa") && said.contains("Europe/Istanbul"), "{said}");
    let (failed, list) = mcp_call(&s, &key, "routines_list", json!({ "bot": pasa.id })).await;
    assert!(!failed && list.contains("Rapor (id"), "{list}");
    // Its own routines stay apart.
    assert_eq!(mcp_call(&s, &key, "routines_list", json!({})).await.1, "You have no routines.");
    let (failed, said) = mcp_call(&s, &key, "routine_delete", json!({ "bot": "Paşa", "id": id })).await;
    assert!(!failed, "{said}");
    let (failed, said) = mcp_call(&s, &key, "routine_update", json!({ "bot": "Paşa", "id": id, "enabled": true })).await;
    assert!(failed && said.contains("Paşa has no routine"), "{said}");
    let (failed, said) = mcp_call(&s, &key, "routines_list", json!({ "bot": "Kimse" })).await;
    assert!(failed && said.contains("There is no bot"), "{said}");

    // The whole prompt comes with routine_read, before the bot replaces it.
    let long = "Siparişleri eşitle.\nSonra termin listesini güncelle.";
    let (_, made) = mcp_call(&s, &key, "routine_create", json!({ "bot": "Paşa", "name": "Uzun", "prompt": long, "schedule": { "type": "manual" } })).await;
    let uzun = made.split("(id ").nth(1).unwrap().split(')').next().unwrap().to_owned();
    let (_, list) = mcp_call(&s, &key, "routines_list", json!({ "bot": "Paşa" })).await;
    assert!(!list.contains("termin listesi"), "{list}");
    let (failed, one) = mcp_call(&s, &key, "routine_read", json!({ "bot": "Paşa", "id": uzun })).await;
    assert!(!failed && one.contains(long) && one.contains("It has not run yet."), "{one}");
    s.shutdown().await;
}

/// A new bot of the person's, by name.
async fn new_bot(s: &Server, name: &str) -> protocol::Bot {
    let (status, body) = s.http("POST", "/api/bots", Some(&json!({ "name": name }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<protocol::Created>(&body).unwrap().bot
}

/// Makes a routine of `bot` that runs `prompt` and then `steps`, runs it by hand and waits for the run to end.
async fn run_with(s: &Server, bot: &str, prompt: &str, steps: Value) -> (Routine, RoutineRun) {
    let body = json!({ "name": "Akış", "prompt": prompt, "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "steps": steps });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let run: RoutineRun = serde_json::from_str(&body).unwrap();
    let ended = until_ended(s, &r.id, &run.id).await;
    (r, ended)
}

fn statuses(run: &RoutineRun) -> Vec<(u32, protocol::StepStatus)> {
    run.steps.iter().map(|s| (s.position, s.status)).collect()
}

#[tokio::test]
async fn deleting_a_routine_stops_its_run() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let body = json!({ "name": "Uzun", "prompt": "slowest check", "schedule": { "type": "interval", "minutes": 30 }, "timezone": "UTC" });
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    let r: Routine = serde_json::from_str(&body).unwrap();
    server::routines::tick(&s.app, r.next_run_at.unwrap()).await.unwrap();
    let run = runs(&s, &r.id).await.remove(0);
    let run_chat = run.chat.clone().unwrap();
    let answer = async || -> Option<String> {
        sqlx::query_scalar("SELECT status FROM turns WHERE chat = ? ORDER BY started_at DESC LIMIT 1")
            .bind(&run_chat)
            .fetch_optional(&s.app.hub.read)
            .await
            .unwrap()
    };
    for _ in 0..100 {
        if answer().await.as_deref() == Some("running") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(answer().await.as_deref(), Some("running"));

    assert_eq!(s.http("DELETE", &format!("/api/routines/{}", r.id), None, &[]).await.0, 204);
    let mut status = answer().await;
    for _ in 0..100 {
        if status.as_deref() != Some("running") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        status = answer().await;
    }
    assert!(status.is_some_and(|s| s != "running"), "the run's turn goes on after its routine was deleted");
    s.shutdown().await;
}

#[tokio::test]
async fn an_edit_made_while_the_scheduler_looks_at_a_routine_keeps_its_next_time() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (base, _) = site().await;
    let body = json!({ "name": "Göz", "prompt": "Ne değişti?", "schedule": { "type": "interval", "minutes": 30 }, "timezone": "UTC",
                       "settings": { "watchUrl": format!("{base}/slow") } });
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    let r: Routine = serde_json::from_str(&body).unwrap();
    let now = server::now_ms();
    set_next(dir.path(), &r.id, now - 1000).await;
    // The tick reads the routine, then waits on its slow page; the person changes the schedule meanwhile.
    let app = s.app.clone();
    let ticking = tokio::spawn(async move { server::routines::tick(&app, now).await.unwrap() });
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"schedule":{"type":"daily","time":"09:00"}}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    let edited: Routine = serde_json::from_str(&body).unwrap();
    ticking.await.unwrap();
    let after = server::routines::get(&s.app, &r.id).await.unwrap().unwrap().1;
    assert_eq!(after.next_run_at, edited.next_run_at, "the tick wrote back the next time of the schedule it read");
    s.shutdown().await;
}

async fn chat_texts(s: &Server, chat: &str) -> Vec<String> {
    sqlx::query_scalar("SELECT text FROM messages WHERE chat = ? ORDER BY created_at, id").bind(chat).fetch_all(&s.app.hub.read).await.unwrap()
}

#[tokio::test]
async fn a_runs_steps_follow_each_other_and_each_reads_what_the_bot_step_before_gave() {
    use protocol::{RunOutcome, StepStatus::*};
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let helper = new_bot(&s, "Yardımcı").await;

    let (r, run) = run_with(
        &s,
        &bot,
        "elma topla",
        json!([
            { "id": "own", "kind": "agent", "prompt": "armut ekle" },
            { "id": "ask", "kind": "agent", "prompt": "kiraz ekle", "bot": helper.id },
            { "id": "skip", "kind": "notify", "text": "görünmez", "when": { "contains": "muz" } },
            { "id": "tell", "kind": "notify", "text": "Bitti", "withBefore": true },
        ]),
    )
    .await;
    assert_eq!((run.status, run.outcome), (RunStatus::Done, Some(RunOutcome::Ok)), "{run:?}");
    assert_eq!(statuses(&run), vec![(0, Done), (1, Done), (2, Done), (3, Skipped), (4, Done)]);
    assert_eq!(run.steps[1].step.as_deref(), Some("own"));
    // Each bot step was given the answer of the one before it.
    let output = async |position: i64| -> String {
        sqlx::query_scalar("SELECT output FROM routine_step_runs WHERE run = ? AND position = ?").bind(&run.id).bind(position).fetch_one(&s.app.hub.read).await.unwrap()
    };
    let own = output(1).await;
    assert!(own.contains("armut ekle") && own.contains("elma topla"), "{own}");
    // Each bot step is told how a run's answer reads: written once at the end, as a message to the person.
    assert!(own.contains("[report note]"), "{own}");
    // The list shows the start of it.
    assert!(run.steps[1].output.as_deref().unwrap().ends_with('…'));
    let told = output(4).await;
    assert!(told.starts_with("Bitti\n\n") && told.contains("A message from the bot") && told.contains("kiraz ekle"), "{told}");
    assert!(run.steps[3].reason.as_deref().unwrap().contains("muz"), "{:?}", run.steps[3]);
    // The chat shows the run: its prompts, both bots' answers and the notice.
    assert_eq!(run.chat.as_deref(), Some(chat.as_str()));
    let texts = chat_texts(&s, &chat).await;
    assert_eq!(texts.len(), 6, "{texts:?}");
    assert_eq!((texts[0].as_str(), texts[2].as_str()), ("elma topla", "armut ekle"));
    assert!(texts[4].contains("kiraz ekle"), "{texts:?}");
    assert_eq!(texts[5], told);

    let (status, body) = s.http("GET", &format!("/api/routines/{}/health", r.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let h: protocol::RoutineHealth = serde_json::from_str(&body).unwrap();
    assert_eq!((h.total, h.ok, h.quiet, h.failed), (1, 1, 0, 0));
    assert!(h.avg_ms.is_some() && h.since == Some(run.started_at));
    s.shutdown().await;
}

#[tokio::test]
async fn a_failed_step_goes_its_other_way_and_a_quiet_bot_ends_the_run_without_a_trace() {
    use protocol::{RunOutcome, StepStatus::*};
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let helper = new_bot(&s, "Uyuyan").await;
    let (status, _) = s.http("PATCH", &format!("/api/bots/{}", helper.id), Some(r#"{"paused":true}"#), &[]).await;
    assert_eq!(status, 200);

    // The paused bot cannot answer: the run goes to the step its failure names, past the one between.
    let (_, run) = run_with(
        &s,
        &bot,
        "başla",
        json!([
            { "id": "ask", "kind": "agent", "prompt": "yardım et", "bot": helper.id, "onError": "sorry" },
            { "id": "between", "kind": "notify", "text": "atlanır" },
            { "id": "sorry", "kind": "notify", "text": "Olmadı", "withBefore": true },
        ]),
    )
    .await;
    assert_eq!((run.status, run.outcome), (RunStatus::Done, Some(RunOutcome::Ok)), "{run:?}");
    assert_eq!(statuses(&run), vec![(0, Done), (1, Failed), (2, Skipped), (3, Done)]);
    assert!(run.steps[1].reason.as_deref().unwrap().contains("paused"), "{:?}", run.steps[1]);
    assert!(run.steps[3].output.as_deref().unwrap().contains("Step 1 failed"), "{:?}", run.steps[3]);

    // Without a way on failure the run fails there.
    let (failed_r, run) = run_with(&s, &bot, "başla", json!([{ "id": "ask", "kind": "agent", "prompt": "yardım et", "bot": helper.id }, { "id": "x", "kind": "notify", "text": "y" }])).await;
    assert_eq!((run.status, run.outcome), (RunStatus::Failed, Some(RunOutcome::Failed)), "{run:?}");
    assert_eq!(statuses(&run), vec![(0, Done), (1, Failed)]);

    // Taken up again once the helper is back, it goes on at the step that failed; its own prompt is not run again.
    let retry = format!("/api/routines/{}/runs/{}/retry", failed_r.id, run.id);
    let (status, _) = s.http("PATCH", &format!("/api/bots/{}", helper.id), Some(r#"{"paused":false}"#), &[]).await;
    assert_eq!(status, 200);
    let first_step_started = run.steps[0].started_at;
    // A time skipped since (a backoff, say) is a line of its own after the run, not a run: the failed run is still
    // the latest one to take up.
    sqlx::query("INSERT INTO routine_runs (id, routine, slot, started_at, ended_at, status, reason) VALUES ('skip-1', ?, 1, ?, ?, 'skipped', 'backoff')")
        .bind(&failed_r.id)
        .bind(server::now_ms() + 1)
        .bind(server::now_ms() + 1)
        .execute(&mut <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"))).await.unwrap())
        .await
        .unwrap();
    let (status, body) = s.http("POST", &retry, None, &[]).await;
    assert_eq!(status, 200, "{body}");
    until_ended(&s, &failed_r.id, &run.id).await;
    let again: Vec<RoutineRun> = runs(&s, &failed_r.id).await.into_iter().filter(|r| r.status != RunStatus::Skipped).collect();
    assert_eq!(again.len(), 1, "no new run: {again:?}");
    assert_eq!((again[0].status, again[0].outcome), (RunStatus::Done, Some(RunOutcome::Ok)), "{again:?}");
    assert_eq!(statuses(&again[0]), vec![(0, Done), (1, Done), (2, Done)]);
    assert_eq!(again[0].steps[0].started_at, first_step_started, "its own prompt ran once");
    // A run that went well is not taken up again.
    assert_eq!(s.http("POST", &retry, None, &[]).await.0, 409);
    let (status, _) = s.http("PATCH", &format!("/api/bots/{}", helper.id), Some(r#"{"paused":true}"#), &[]).await;
    assert_eq!(status, 200);

    // A bot with nothing to report ends the run quietly; the steps after it do not run and the chat keeps nothing
    // of it, while what was there before stays.
    let before = chat_texts(&s, &chat).await;
    assert!(!before.is_empty());
    let mut feed = s.connect(None).await;
    let (r, run) = run_with(&s, &bot, "hush", json!([{ "id": "x", "kind": "notify", "text": "y" }])).await;
    assert_eq!((run.status, run.outcome), (RunStatus::Done, Some(RunOutcome::Quiet)), "{run:?}");
    // Its quiet word was not shown as it came in.
    let (seen, _) = feed.until_bot_message().await;
    assert!(!seen.iter().any(|m| matches!(m, protocol::ServerMsg::Delta { .. })), "{seen:?}");
    assert_eq!(statuses(&run), vec![(0, Done)]);
    assert_eq!(chat_texts(&s, &chat).await, before);
    let (_, body) = s.http("GET", &format!("/api/routines/{}/health", r.id), None, &[]).await;
    let h: protocol::RoutineHealth = serde_json::from_str(&body).unwrap();
    assert_eq!((h.total, h.ok, h.quiet), (1, 0, 1));
    // As quiet with a note on the way, before a step.
    let (_, run) = run_with(&s, &bot, "tool, say \"Bakıyor.NO_REPLY\"", json!([{ "id": "x", "kind": "notify", "text": "y" }])).await;
    assert_eq!((run.status, run.outcome), (RunStatus::Done, Some(RunOutcome::Quiet)), "{run:?}");
    assert_eq!(chat_texts(&s, &chat).await, before);

    // Quiet at a later step, the run takes its earlier steps' prompts and answers with it: they were what one step
    // handed the next, and left alone they read as a report the run never made.
    let (_, run) = run_with(&s, &bot, "adayları listele", json!([{ "id": "sum", "kind": "agent", "prompt": "hush" }])).await;
    assert_eq!((run.status, run.outcome), (RunStatus::Done, Some(RunOutcome::Quiet)), "{run:?}");
    assert_eq!(statuses(&run), vec![(0, Done), (1, Done)]);
    assert_eq!(chat_texts(&s, &chat).await, before);
    s.shutdown().await;
}

#[tokio::test]
async fn steps_that_cannot_run_are_not_saved() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let path = format!("/api/bots/{bot}/routines");
    let make = |steps: Value| json!({ "name": "A", "prompt": "B", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "steps": steps }).to_string();
    for (steps, why) in [
        (json!([{ "id": "a b", "kind": "agent", "prompt": "x" }]), "id of its own"),
        (json!([{ "id": "a", "kind": "agent", "prompt": "x" }, { "id": "a", "kind": "notify", "text": "y" }]), "id of its own"),
        (json!([{ "id": "end", "kind": "notify", "text": "y" }]), "id of its own"),
        (json!([{ "id": "a", "kind": "agent", "prompt": " " }]), "Step 1 has nothing"),
        (json!([{ "id": "a", "kind": "notify", "text": "" }]), "Step 1 has nothing"),
        (json!([{ "id": "a", "kind": "agent", "prompt": "x", "bot": "nope" }]), "not one of yours"),
        (json!([{ "id": "a", "kind": "notify", "text": "x" }, { "id": "b", "kind": "notify", "text": "y", "next": "zz" }]), "Step 2 goes on to a step"),
        (json!([{ "id": "a", "kind": "agent", "prompt": "x", "onError": "end" }]), "Step 1 goes on to a step"),
        (json!([{ "id": "a", "kind": "teleport" }]), "Step 1 is of a kind"),
        (json!([{ "id": "a", "kind": "notify", "text": "x", "when": { "contains": " " } }]), "condition has neither words"),
    ] {
        let (status, body) = s.http("POST", &path, Some(&make(steps)), &[]).await;
        assert!(status == 400 && body.contains(why), "{why}: {status} {body}");
    }
    let many: Vec<Value> = (0..11).map(|i| json!({ "id": format!("s{i}"), "kind": "notify", "text": "x" })).collect();
    let (status, body) = s.http("POST", &path, Some(&make(Value::Array(many))), &[]).await;
    assert!(status == 400 && body.contains("at most 10"), "{body}");

    // Saved as checked: trimmed, the routine's own bot named as none, and a step change kept by itself.
    let (status, body) = s.http("POST", &path, Some(&make(json!([{ "id": " a ", "kind": "agent", "prompt": " x ", "bot": bot, "next": "end" }]))), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    assert_eq!(r.steps, vec![protocol::RoutineStep { id: "a".into(), kind: protocol::StepKind::Agent, prompt: "x".into(), next: Some("end".into()), ..Default::default() }]);
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"steps":[]}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert!(serde_json::from_str::<Routine>(&body).unwrap().steps.is_empty());
    assert_eq!(routine(&s, &r.id).await.prompt, "B");
    s.shutdown().await;
}

/// The full output a run's step at `position` gave, as the table keeps it.
async fn output(s: &Server, run: &str, position: u32) -> String {
    sqlx::query_scalar("SELECT output FROM routine_step_runs WHERE run = ? AND position = ?")
        .bind(run)
        .bind(position as i64)
        .fetch_one(&s.app.hub.read)
        .await
        .unwrap()
}

#[tokio::test]
async fn inputs_fill_a_run_and_a_run_by_hand_or_by_call_brings_its_own_words() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let path = format!("/api/bots/{bot}/routines");
    let make = |settings: Value| {
        json!({ "name": "Hava", "prompt": "Hava durumu {{sehir}} için, {{yok}} kalsın.", "schedule": { "type": "daily", "time": "09:00" },
                "timezone": "UTC", "settings": settings, "steps": [{ "id": "s1", "kind": "notify", "text": "Rapor: {{sehir}}" }] })
        .to_string()
    };
    for bad in [json!({ "inputs": [{ "name": "1a", "value": "x" }] }), json!({ "inputs": [{ "name": "a" }, { "name": "a" }] }), json!({ "endsOn": "31.12.2026" })] {
        let (status, body) = s.http("POST", &path, Some(&make(bad)), &[]).await;
        assert_eq!(status, 400, "{body}");
    }
    let (status, body) = s.http("POST", &path, Some(&make(json!({ "inputs": [{ "name": "sehir", "value": "Ankara" }], "carryReport": true }))), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    assert_eq!(r.settings.missed, protocol::Missed::Run, "a new routine runs a time the server was off for");

    // Its own value, and in a step's words too; a name with no input stays as written.
    let (_, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
    let first: RoutineRun = serde_json::from_str(&body).unwrap();
    until_ended(&s, &r.id, &first.id).await;
    let said = output(&s, &first.id, 0).await;
    assert!(said.contains("Hava durumu Ankara için, {{yok}} kalsın."), "{said}");
    assert!(!said.contains("<last-report>"), "the first run has no report to build on: {said}");
    assert_eq!(output(&s, &first.id, 1).await, "Rapor: Ankara");

    // A run by hand with another value for it; a name the routine does not have is dropped. It builds on the last report.
    let ask = json!({ "inputs": [{ "name": "sehir", "value": "İzmir" }, { "name": "yok", "value": "sızdı" }] }).to_string();
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), Some(&ask), &[]).await;
    assert_eq!(status, 200, "{body}");
    let second: RoutineRun = serde_json::from_str(&body).unwrap();
    until_ended(&s, &r.id, &second.id).await;
    let said = output(&s, &second.id, 0).await;
    assert!(said.contains("Hava durumu İzmir için, {{yok}} kalsın.") && !said.contains("sızdı"), "{said}");
    assert!(said.contains("<last-report>") && said.contains("Rapor: Ankara"), "{said}");

    // The outside address: none until made, the wrong token is not found, a call's words reach the run as data.
    let hook = |token: &str| format!("/api/hooks/routines/{}/{token}", r.id);
    assert_eq!(s.http("POST", &hook("nope"), Some("x"), &[("Authorization", "")]).await.0, 404);
    let (status, body) = s.http("POST", &format!("/api/routines/{}/webhook", r.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let token = serde_json::from_str::<Routine>(&body).unwrap().webhook.unwrap();
    assert_eq!(s.http("POST", &hook("nope"), Some("x"), &[("Authorization", "")]).await.0, 404);
    let (status, body) = s.http("POST", &hook(&token), Some("Sipariş 42 geldi"), &[("Authorization", ""), ("Content-Type", "text/plain")]).await;
    assert_eq!(status, 202, "{body}");
    let called: RoutineRun = serde_json::from_str(&body).unwrap();
    until_ended(&s, &r.id, &called.id).await;
    let said = output(&s, &called.id, 0).await;
    assert!(said.contains("<given>\nSipariş 42 geldi\n</given>"), "{said}");
    // Given its sender's secret, a call must be signed with it, and a delivery sent again runs once.
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"settings":{"hookSecret":"s3cret"}}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    let unsigned = s.http("POST", &hook(&token), Some("imzasız"), &[("Authorization", "")]).await;
    assert_eq!(unsigned.0, 401, "{}", unsigned.1);
    let signed = |body: &str| {
        use hmac::Mac;
        let mut m = hmac::Hmac::<sha2::Sha256>::new_from_slice(b"s3cret").unwrap();
        m.update(body.as_bytes());
        format!("sha256={}", m.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>())
    };
    let sig = signed("imzalı");
    let headers = [("Authorization", ""), ("X-Hub-Signature-256", sig.as_str()), ("X-GitHub-Delivery", "d-1")];
    let (status, body) = s.http("POST", &hook(&token), Some("imzalı"), &headers).await;
    assert_eq!(status, 202, "{body}");
    until_ended(&s, &r.id, &serde_json::from_str::<RoutineRun>(&body).unwrap().id).await;
    let before = runs(&s, &r.id).await.len();
    let (status, body) = s.http("POST", &hook(&token), Some("imzalı"), &headers).await;
    assert!(status == 200 && body.contains("repeated"), "{status} {body}");
    assert_eq!(runs(&s, &r.id).await.len(), before, "a delivery sent again is not run twice");
    // A delivery the server turned away (its bot paused) is not one it took: sent again, it runs.
    let bot_path = format!("/api/bots/{}", r.bot);
    assert_eq!(s.http("PATCH", &bot_path, Some(r#"{"paused":true}"#), &[]).await.0, 200);
    let sig = signed("tekrar");
    let headers = [("Authorization", ""), ("X-Hub-Signature-256", sig.as_str()), ("X-GitHub-Delivery", "d-2")];
    let (status, body) = s.http("POST", &hook(&token), Some("tekrar"), &headers).await;
    assert_eq!(status, 429, "{body}");
    assert_eq!(s.http("PATCH", &bot_path, Some(r#"{"paused":false}"#), &[]).await.0, 200);
    let (status, body) = s.http("POST", &hook(&token), Some("tekrar"), &headers).await;
    assert_eq!(status, 202, "{body}");
    until_ended(&s, &r.id, &serde_json::from_str::<RoutineRun>(&body).unwrap().id).await;
    let before = runs(&s, &r.id).await.len();
    // A filter over the body's fields turns away the calls that do not match, and a wrong one is refused.
    let (status, _) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"settings":{"hookSecret":"s3cret","hookFilter":"=opened"}}"#), &[]).await;
    assert_eq!(status, 400);
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"settings":{"hookSecret":"s3cret","hookFilter":"action=opened"}}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    let closed = r#"{"action":"closed"}"#;
    let sig = signed(closed);
    let (status, body) = s.http("POST", &hook(&token), Some(closed), &[("Authorization", ""), ("X-Hub-Signature-256", sig.as_str())]).await;
    assert!(status == 200 && body.contains("filtered"), "{status} {body}");
    assert_eq!(runs(&s, &r.id).await.len(), before, "a call the filter turns away runs nothing");
    // Switched off, the routine takes no run from outside either.
    let (status, _) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"enabled":false}"#), &[]).await;
    assert_eq!(status, 200);
    assert_eq!(s.http("POST", &hook(&token), Some("x"), &[("Authorization", "")]).await.0, 409);
    // Taken away, the address stops working.
    let (status, body) = s.http("DELETE", &format!("/api/routines/{}/webhook", r.id), None, &[]).await;
    assert!(status == 200 && serde_json::from_str::<Routine>(&body).unwrap().webhook.is_none(), "{body}");
    assert_eq!(s.http("POST", &hook(&token), Some("x"), &[("Authorization", "")]).await.0, 404);
    // Making the address and taking it away are both in the managers' record, by name and never with the token.
    let (_, body) = s.http("GET", "/api/access-log", None, &[]).await;
    let log: protocol::AccessChanges = serde_json::from_str(&body).unwrap();
    let hooks = log.changes.iter().filter(|c| c.target == r.id && c.action == "routine.changed" && c.fields == ["webhook"]).count();
    assert!(hooks == 2 && !body.contains(&token), "{body}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_time_the_server_was_off_runs_once_and_no_time_comes_after_the_last_day() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let body = json!({ "name": "Nöbet", "prompt": "Kontrol et.", "schedule": { "type": "interval", "minutes": 30 }, "timezone": "UTC" });
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    let r: Routine = serde_json::from_str(&body).unwrap();
    let now = server::now_ms();
    set_next(dir.path(), &r.id, now - 3 * 3_600_000).await;
    server::routines::tick(&s.app, now).await.unwrap();
    let list = runs(&s, &r.id).await;
    assert_eq!(list.len(), 1, "{list:?}");
    assert_ne!(list[0].status, RunStatus::Skipped, "{list:?}");
    until_ended(&s, &r.id, &list[0].id).await;

    // A last day already past: nothing more is planned, though it stays on.
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"settings":{"endsOn":"2020-01-01"}}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    let ended: Routine = serde_json::from_str(&body).unwrap();
    assert!(ended.enabled && ended.next_run_at.is_none(), "{ended:?}");
    let (_, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"settings":{"endsOn":"2099-01-01"}}"#), &[]).await;
    assert!(serde_json::from_str::<Routine>(&body).unwrap().next_run_at.is_some(), "{body}");
    s.shutdown().await;
}

#[tokio::test]
async fn each_change_of_what_a_routine_does_is_kept_as_a_version() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let body = json!({ "name": "Özet", "prompt": "Birinci.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC" });
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    let r: Routine = serde_json::from_str(&body).unwrap();
    let at = format!("/api/routines/{}", r.id);
    for change in [r#"{"name":"Yeni ad"}"#, r#"{"prompt":"İkinci."}"#, r#"{"settings":{"model":"haiku"}}"#] {
        assert_eq!(s.http("PATCH", &at, Some(change), &[]).await.0, 200);
    }
    let (status, body) = s.http("GET", &format!("/api/routines/{}/versions", r.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let v = serde_json::from_str::<protocol::RoutineVersions>(&body).unwrap().versions;
    // A new name is not a change of what it does.
    let seen: Vec<(&str, Option<&str>)> = v.iter().map(|v| (v.prompt.as_str(), v.model.as_deref())).collect();
    assert_eq!(seen, [("İkinci.", Some("haiku")), ("İkinci.", None), ("Birinci.", None)]);
    // Its chat's agent starts on the routine's model.
    assert_eq!(server::routine_model::model_of_chat(&s.app, &r.chat).await.as_deref(), Some("haiku"));
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_that_asks_for_it_runs_once_as_the_server_starts() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let mut ids = Vec::new();
    for on_startup in [true, false] {
        let body = json!({ "name": "Açılış", "prompt": "Kontrol et.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
                           "settings": { "onStartup": on_startup } });
        let (_, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
        ids.push(serde_json::from_str::<Routine>(&body).unwrap().id);
    }
    s.shutdown().await;
    let s = Server::start(dir.path()).await;
    for _ in 0..500 {
        if !runs(&s, &ids[0]).await.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(runs(&s, &ids[0]).await.len(), 1);
    assert!(runs(&s, &ids[1]).await.is_empty());
    s.shutdown().await;
}

/// A small site for the steps that read addresses: JSON, a redirect to it, and a page whose words `version` sets.
async fn site() -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    use axum::{Router, response::Redirect, routing::get};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let version = std::sync::Arc::new(AtomicUsize::new(1));
    let v = version.clone();
    let app = Router::new()
        .route("/data.json", get(|| async { ([("content-type", "application/json")], r#"{"items":[{"price":42.5}],"city":"İzmir"}"#) }))
        .route("/moved", get(|| async { Redirect::to("/data.json") }))
        .route("/missing", get(|| async { (axum::http::StatusCode::NOT_FOUND, "no") }))
        .route(
            "/slow",
            get(|| async {
                tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                ([("content-type", "text/html")], "<html><body><p>Yavaş</p></body></html>")
            }),
        )
        .route(
            "/page",
            get(move || {
                let v = v.clone();
                async move { ([("content-type", "text/html")], format!("<html><body><p>Sürüm {}</p><script>x()</script></body></html>", v.load(Ordering::SeqCst))) }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), version)
}

#[tokio::test]
async fn a_fetch_step_reads_an_address_and_an_extract_step_names_its_values_for_the_steps_after() {
    use protocol::StepStatus::*;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (base, _) = site().await;

    let steps = json!([
        { "id": "read", "kind": "fetch", "url": format!("{base}/moved") },
        { "id": "take", "kind": "extract", "fields": "price=items.0.price\ncity=city" },
        { "id": "say", "kind": "notify", "text": "{{city}}: {{price}} TL" },
    ]);
    let (_, run) = run_with(&s, &bot, "Başla.", steps).await;
    assert_eq!(statuses(&run), [(0, Done), (1, Done), (2, Done), (3, Done)], "{run:?}");
    assert!(output(&s, &run.id, 1).await.contains("42.5"));
    assert_eq!(output(&s, &run.id, 3).await, "İzmir: 42.5 TL");

    // An address that fails, or JSON without the value, goes the step's other way.
    let steps = json!([
        { "id": "read", "kind": "fetch", "url": format!("{base}/missing"), "onError": "said" },
        { "id": "take", "kind": "extract", "fields": "x=nope" },
        { "id": "said", "kind": "notify", "text": "olmadı", "withBefore": true },
    ]);
    let (_, run) = run_with(&s, &bot, "Başla.", steps).await;
    assert_eq!(statuses(&run), [(0, Done), (1, Failed), (2, Skipped), (3, Done)], "{run:?}");
    assert!(output(&s, &run.id, 3).await.contains("404"));

    for (bad, why) in [
        (json!({ "id": "a", "kind": "fetch", "url": "https://{{host}}/x" }), "address"),
        (json!({ "id": "a", "kind": "extract", "fields": "1=a" }), "name=path"),
        (json!({ "id": "a", "kind": "wait", "minutes": 0 }), "waits 1 minute"),
        (json!({ "id": "a", "kind": "approval", "question": "" }), "nothing to do"),
    ] {
        let body = json!({ "name": "x", "prompt": "y", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "steps": [bad] });
        let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
        assert!(status == 400 && body.contains(why), "{body}");
    }
    s.shutdown().await;
}

/// Puts a waiting run's end in the past, as time that went by does; through a connection of its own.
async fn wait_over(dir: &std::path::Path, run: &str) {
    use sqlx::Connection;
    let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.join("openrustbot.sqlite").display())).await.unwrap();
    sqlx::query("UPDATE routine_runs SET resume_at = 1 WHERE id = ?").bind(run).execute(&mut conn).await.unwrap();
}

async fn until_status(s: &Server, routine: &str, run: &str, status: RunStatus) -> RoutineRun {
    for _ in 0..1000 {
        if let Some(r) = runs(s, routine).await.into_iter().find(|r| r.id == run && r.status == status) {
            return r;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the run did not come to {status:?}: {:?}", runs(s, routine).await);
}

#[tokio::test]
async fn a_run_waits_for_its_time_or_the_persons_answer_and_holds_back_the_next_one() {
    use protocol::StepStatus::*;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;

    // A wait: it holds the run, a second run is refused meanwhile, and the scheduler goes on once it is over.
    let (r, run) = run_with(&s, &bot, "Başla.", json!([{ "id": "w", "kind": "wait", "minutes": 30 }, { "id": "n", "kind": "notify", "text": "bitti" }])).await;
    assert_eq!(run.status, RunStatus::Waiting, "{run:?}");
    assert!(run.resume_at.unwrap() > server::now_ms() + 29 * 60_000);
    assert_eq!(statuses(&run), [(0, Done), (1, Waiting)]);
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
    assert!(status == 400 && body.contains("still going"), "{body}");
    wait_over(dir.path(), &run.id).await;
    server::routines::tick(&s.app, server::now_ms()).await.unwrap();
    let done = until_status(&s, &r.id, &run.id, RunStatus::Done).await;
    assert_eq!(statuses(&done), [(0, Done), (1, Done), (2, Done)], "{done:?}");

    // An approval: the question shows in the chat; a "no" goes the way it names, and a "yes" goes on.
    let steps = json!([
        { "id": "ask", "kind": "approval", "question": "Gönderilsin mi?", "days": 2, "onReject": "no" },
        { "id": "yes", "kind": "notify", "text": "gönderildi", "next": "end" },
        { "id": "no", "kind": "notify", "text": "vazgeçildi" },
    ]);
    let (r, run) = run_with(&s, &bot, "Taslak yaz.", steps).await;
    assert_eq!(run.status, RunStatus::Waiting, "{run:?}");
    assert_eq!(run.steps[1].reason.as_deref(), Some("Gönderilsin mi?"));
    assert!(chat_texts(&s, run.chat.as_deref().unwrap()).await.iter().any(|t| t.starts_with("Gönderilsin mi?") && t.contains("You wrote")));
    let (status, _) = s.http("POST", &format!("/api/routines/{}/waiting", r.id), Some(r#"{"yes":false}"#), &[]).await;
    assert_eq!(status, 204);
    let done = until_status(&s, &r.id, &run.id, RunStatus::Done).await;
    assert_eq!(statuses(&done), [(0, Done), (1, Stopped), (2, Skipped), (3, Done)], "{done:?}");
    assert_eq!(s.http("POST", &format!("/api/routines/{}/waiting", r.id), Some(r#"{"yes":true}"#), &[]).await.0, 400);

    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let again: RoutineRun = serde_json::from_str(&body).unwrap();
    until_status(&s, &r.id, &again.id, RunStatus::Waiting).await;
    assert_eq!(s.http("POST", &format!("/api/routines/{}/waiting", r.id), Some(r#"{"yes":true}"#), &[]).await.0, 204);
    let done = until_status(&s, &r.id, &again.id, RunStatus::Done).await;
    assert_eq!(statuses(&done), [(0, Done), (1, Done), (2, Done), (3, Skipped)], "{done:?}");

    // Nobody answers: the run stops when its days are over.
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let left: RoutineRun = serde_json::from_str(&body).unwrap();
    until_status(&s, &r.id, &left.id, RunStatus::Waiting).await;
    wait_over(dir.path(), &left.id).await;
    server::routines::tick(&s.app, server::now_ms()).await.unwrap();
    let stopped = until_status(&s, &r.id, &left.id, RunStatus::Stopped).await;
    assert!(stopped.reason.as_deref().unwrap().contains("within 2 days"), "{stopped:?}");
    s.shutdown().await;
}

/// A question asked for a day by a daily routine runs out moments after the next day's time. The next run is due then,
/// and was left out for it, every other day.
#[tokio::test]
async fn a_question_that_runs_out_before_the_time_after_makes_way_for_the_run_that_is_due() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let due = async |routine: &str, run: &str, left: i64| {
        use sqlx::Connection;
        let now = server::now_ms();
        let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
        sqlx::query("UPDATE routine_runs SET resume_at = ? WHERE id = ?").bind(now + left).bind(run).execute(&mut conn).await.unwrap();
        sqlx::query("UPDATE routines SET next_run_at = ? WHERE id = ?").bind(now - 1000).bind(routine).execute(&mut conn).await.unwrap();
        server::routines::tick(&s.app, now).await.unwrap();
    };
    let ask = json!([{ "id": "ask", "kind": "approval", "question": "Güncellendi mi?", "days": 1 }]);
    let (r, first) = run_with(&s, &bot, "Bak.", ask.clone()).await;
    assert_eq!(first.status, RunStatus::Waiting, "{first:?}");
    due(&r.id, &first.id, 60_000).await;
    let stopped = until_status(&s, &r.id, &first.id, RunStatus::Stopped).await;
    assert!(stopped.reason.as_deref().unwrap().starts_with("No answer came within"), "{stopped:?}");
    let all = runs(&s, &r.id).await;
    let next = all.iter().find(|x| x.id != first.id).unwrap_or_else(|| panic!("{all:?}"));
    until_status(&s, &r.id, &next.id, RunStatus::Waiting).await;

    // One that may be answered for days yet keeps its place, and so does a wait for a time.
    let wait = json!([{ "id": "w", "kind": "wait", "minutes": 30 }]);
    for (steps, left) in [(ask, 7 * 86_400_000), (wait, 60_000)] {
        let (r, held) = run_with(&s, &bot, "Bak.", steps).await;
        due(&r.id, &held.id, left).await;
        let all = runs(&s, &r.id).await;
        assert!(all.iter().any(|x| x.id == held.id && x.status == RunStatus::Waiting), "{all:?}");
        assert!(all.iter().any(|x| x.status == RunStatus::Skipped), "{all:?}");
    }
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_that_watches_a_page_runs_at_its_time_only_when_the_page_changed() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (base, version) = site().await;
    let body = json!({ "name": "Göz", "prompt": "Ne değişti?", "schedule": { "type": "interval", "minutes": 30 }, "timezone": "UTC",
                       "settings": { "watchUrl": format!("{base}/page") } });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();

    let look = async |ago: i64| {
        let now = server::now_ms();
        set_next(dir.path(), &r.id, now - ago).await;
        server::routines::tick(&s.app, now).await.unwrap();
        runs(&s, &r.id).await.into_iter().next().unwrap()
    };
    let first = look(3000).await;
    assert!(first.status == RunStatus::Skipped && first.reason.as_deref().unwrap().contains("first time"), "{first:?}");
    let same = look(2000).await;
    assert!(same.status == RunStatus::Skipped && same.reason.as_deref().unwrap().contains("did not change"), "{same:?}");
    // A fingerprint made before the page was read the way it is now is a first look again, not a change.
    {
        use sqlx::Connection;
        let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
        sqlx::query("UPDATE routines SET watch_hash = ? WHERE id = ?").bind("0".repeat(64)).bind(&r.id).execute(&mut conn).await.unwrap();
    }
    let read_before = look(1800).await;
    assert!(read_before.status == RunStatus::Skipped && read_before.reason.as_deref().unwrap().contains("first time"), "{read_before:?}");
    version.store(2, Ordering::SeqCst);
    // A change seen while a run still waits is not used up: the next time that can run is told of it.
    let held = async |status: Option<&str>| {
        use sqlx::Connection;
        let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
        match status {
            Some(st) => sqlx::query("INSERT INTO routine_runs (id, routine, started_at, status, steps) VALUES ('held', ?, 0, ?, '[]')").bind(&r.id).bind(st),
            None => sqlx::query("DELETE FROM routine_runs WHERE id = 'held'"),
        }
        .execute(&mut conn)
        .await
        .unwrap();
    };
    held(Some("waiting")).await;
    let busy = look(1500).await;
    assert!(busy.status == RunStatus::Skipped && busy.reason.as_deref().unwrap().contains("still going"), "{busy:?}");
    held(None).await;
    let ran = look(1000).await;
    assert_ne!(ran.status, RunStatus::Skipped, "{ran:?}");
    let ended = until_ended(&s, &r.id, &ran.id).await;
    let said = output(&s, &ended.id, 0).await;
    assert!(said.contains("changed since the last look") && said.contains("Sürüm 2") && !said.contains("x()"), "{said}");
    // It is told what was taken out and added, not only the page as it reads now.
    assert!(said.contains("- Sürüm 1") && said.contains("+ Sürüm 2"), "{said}");
    s.shutdown().await;
}

/// What the routine's own prompt gave in a run.
fn first_output(run: &RoutineRun) -> String {
    run.steps.iter().find(|s| s.position == 0).and_then(|s| s.output.clone()).unwrap_or_default()
}

async fn run_now(s: &Server, routine: &str) -> RoutineRun {
    let (status, body) = s.http("POST", &format!("/api/routines/{routine}/run"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let run: RoutineRun = serde_json::from_str(&body).unwrap();
    until_ended(s, routine, &run.id).await
}

async fn mcp_call(s: &Server, key: &str, tool: &str, args: Value) -> (bool, String) {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    let auth = format!("Bearer {key}");
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &auth)]).await;
    assert_eq!(status, 200, "{text}");
    let r: Value = serde_json::from_str(&text).unwrap();
    (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
}

#[tokio::test]
async fn a_routine_that_only_reports_is_refused_every_step_that_would_change_something() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let bot = row.bot.clone();
    assert_ne!(bot.approval.as_deref(), Some("ask"), "the bot has full access, so only the routine holds it");
    let path = format!("/api/bots/{}/routines", bot.id);
    let make = |prompt: &str, settings: Value, steps: Value| {
        json!({ "name": "Bakış", "prompt": prompt, "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "settings": settings, "steps": steps })
            .to_string()
    };
    let (status, body) = s.http("POST", &path, Some(&make("Look permit Edit \"src/a.rs\"", json!({}), json!([]))), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    // Before it is held, the edit goes through; held since, the same agent (it ran already) is refused it.
    let free = first_output(&run_now(&s, &r.id).await);
    assert!(free.contains("permit: allowed"), "{free}");
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(&json!({ "settings": { "reportOnly": true } }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let held_run = run_now(&s, &r.id).await;
    assert_eq!(held_run.chat.as_deref(), Some(chat.as_str()), "it runs in the main chat, held there while it goes on");
    let held = first_output(&held_run);
    assert!(held.contains("permit: refused: This routine only looks and reports"), "{held}");
    // Once the run is over the main chat is the person's again: their bot changes what they ask.
    assert_eq!(server::routine_trials::look_of_chat(&s.app, &chat).await.unwrap(), None);
    let main_key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: bot.id.clone(), person: row.owner.clone() });
    let (failed, text) = mcp_call(&s, &main_key, "task_create", json!({ "title": "Do it" })).await;
    assert!(!failed, "{text}");
    // What only reads still runs.
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(&json!({ "prompt": "Look permit Read \"notes.txt\"" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let read = first_output(&run_now(&s, &r.id).await);
    assert!(read.contains("permit: allowed"), "{read}");
    // The server's own tools are held as well, whatever engine calls them.
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: r.chat.clone(), bot: bot.id.clone(), person: row.owner.clone() });
    let (failed, text) = mcp_call(&s, &key, "task_create", json!({ "title": "Do it" })).await;
    assert!(failed && text.contains("only looks"), "{text}");
    let (failed, text) = mcp_call(&s, &key, "tasks_list", json!({})).await;
    assert!(!failed, "{text}");
    // A step that asks another bot would not be held, so it is not saved.
    let other = new_bot(&s, "Öteki").await;
    let steps = json!([{ "id": "s1", "kind": "agent", "prompt": "Bak", "bot": other.id }]);
    let (status, body) = s.http("POST", &path, Some(&make("Bak", json!({ "reportOnly": true }), steps)), &[]).await;
    assert_eq!(status, 400, "{body}");
}

async fn health(s: &Server, routine: &str) -> protocol::RoutineHealth {
    let (status, body) = s.http("GET", &format!("/api/routines/{routine}/health"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn trial_ended(s: &Server, routine: &str, id: &str) -> protocol::RoutineTrial {
    for _ in 0..1000 {
        let (status, body) = s.http("GET", &format!("/api/routines/{routine}/trials"), None, &[]).await;
        assert_eq!(status, 200, "{body}");
        let list: protocol::RoutineTrials = serde_json::from_str(&body).unwrap();
        if let Some(t) = list.trials.into_iter().find(|t| t.id == id && t.status != protocol::TrialStatus::Running) {
            return t;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the trial did not end");
}

async fn start_trial(s: &Server, routine: &str, body: Value) -> protocol::RoutineTrial {
    let (status, text) = s.http("POST", &format!("/api/routines/{routine}/trials"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    let t: protocol::RoutineTrial = serde_json::from_str(&text).unwrap();
    trial_ended(s, routine, &t.id).await
}

#[tokio::test]
async fn a_rehearsal_writes_down_what_it_would_change_and_advice_comes_from_the_runs_without_a_run_or_a_cost() {
    use protocol::{TrialStatus, TrialStep};
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (r, run) = run_with(&s, &bot, "Look spend 2.5 permit Edit \"src/a.rs\"", json!([])).await;
    assert!(first_output(&run).contains("permit: allowed"));
    let h = health(&s, &r.id).await;
    assert!((h.cost_usd - 2.5).abs() < 1e-9 && !h.cost_unknown, "{h:?}");

    // The rehearsal takes nothing that changes something, writes it down, and runs in a chat of its own.
    let t = start_trial(&s, &r.id, json!({ "kind": "rehearsal" })).await;
    assert_eq!(t.status, TrialStatus::Done, "{t:?}");
    assert_ne!(t.chat, r.chat);
    assert_eq!(t.steps, [TrialStep { tool: "Edit".into(), summary: t.steps[0].summary.clone(), done: false }]);
    assert!(t.answer.as_deref().unwrap_or_default().contains("permit: refused: This is a rehearsal"), "{t:?}");
    // Words not yet saved are tried instead of the routine's own, by a bot that starts afresh in the same chat.
    let session = async |chat: &str| s.app.hub.chat(chat).await.unwrap().unwrap().session_id;
    let before = session(&t.chat).await;
    let t = start_trial(&s, &r.id, json!({ "kind": "rehearsal", "prompt": "say \"taslak\"" })).await;
    assert_eq!(t.answer.as_deref(), Some("taslak"), "{t:?}");
    assert_ne!(session(&t.chat).await, before, "each trial has a session of its own");
    let news = common::told_as_no_news(&s, &t.chat).await;
    assert!(!news.is_empty() && news.iter().all(|(_, hushed)| *hushed), "a trial's answers are read on the routine's page: {news:?}");
    // Advice reads the runs and proposes the whole of new instructions. (Another routine: the script would act on
    // the `permit` in the first one's runs, which it reads.)
    let (plain, _) = run_with(&s, &bot, "Look", json!([])).await;
    let mut feed = s.connect(None).await;
    let t = start_trial(&s, &plain.id, json!({ "kind": "advice" })).await;
    let advice = t.advice.clone().unwrap_or_else(|| panic!("{t:?}"));
    assert_eq!(advice.prompt, "Report only what changed since the last run.");
    assert!(!advice.why.is_empty());
    // Its chat, which the person can open, tells the advice in words: the JSON the server reads is not shown there,
    // not even while the bot writes it.
    let mut written = String::new();
    let said = loop {
        match feed.next().await {
            protocol::ServerMsg::Delta { chat, text, .. } if chat == t.chat => written.push_str(&text),
            protocol::ServerMsg::Message { message, .. } if message.chat == t.chat && matches!(message.author, protocol::Author::Bot { .. }) => break common::text_of(&message),
            _ => {}
        }
    };
    assert!(said.starts_with(&advice.why) && said.contains("**New instructions**\n\nReport only what changed since the last run.\n\n"), "{said}");
    assert!(!said.contains('{') && !written.contains('{'), "{written}");

    // None of it is a run of the routine or counts in what its runs cost.
    assert_eq!(runs(&s, &r.id).await.len(), 1);
    assert!((health(&s, &r.id).await.cost_usd - 2.5).abs() < 1e-9);
    let (status, body) = s.http("POST", &format!("/api/routines/{}/trials", r.id), Some(r#"{"kind":"teleport"}"#), &[]).await;
    assert_eq!(status, 400, "{body}");
}

#[tokio::test]
async fn of_two_trials_started_at_once_one_runs_whole_and_the_other_is_refused_without_touching_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (r, _) = run_with(&s, &bot, "say \"tamam\"", json!([])).await;
    let (owner, routine) = server::routines::get(&s.app, &r.id).await.unwrap().unwrap();
    let start = protocol::StartTrial { kind: protocol::TrialKind::Rehearsal, ..Default::default() };
    // Neither has a trial chat yet: both may make one, and only the one kept as the routine's runs a trial.
    let (a, b) = tokio::join!(
        server::routine_trials::start_trial(&s.app, &owner, &routine, &start),
        server::routine_trials::start_trial(&s.app, &owner, &routine, &start)
    );
    let started = match (a, b) {
        (Ok(t), Err(server::notes::Error::Refused(_))) | (Err(server::notes::Error::Refused(_)), Ok(t)) => t,
        other => panic!("one trial runs and the other is refused: {other:?}"),
    };
    let ended = trial_ended(&s, &r.id, &started.id).await;
    assert_eq!((ended.status, ended.answer.as_deref()), (protocol::TrialStatus::Done, Some("tamam")), "{ended:?}");
    assert_eq!(server::routine_trials::look_of_chat(&s.app, &ended.chat).await.unwrap(), Some(server::routine_trials::Look::Trial));
}

#[tokio::test]
async fn a_rehearsal_can_try_another_model_a_past_runs_words_or_one_step_alone() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;

    // Another model, to compare: the trial runs on it and says so, and the next one is back on the routine's.
    let (r, _) = run_with(&s, &bot, "which model", json!([])).await;
    let t = start_trial(&s, &r.id, json!({ "kind": "rehearsal", "model": "claude-other-1" })).await;
    assert_eq!((t.answer.as_deref(), t.model.as_deref()), (Some("model: claude-other-1"), Some("claude-other-1")), "{t:?}");
    let t = start_trial(&s, &r.id, json!({ "kind": "rehearsal" })).await;
    assert!(!t.answer.as_deref().unwrap_or_default().contains("claude-other-1"), "{t:?}");

    // One step alone.
    let (r, _) = run_with(&s, &bot, "Look", json!([{ "id": "draft", "kind": "agent", "prompt": "say \"adım\"" }])).await;
    let t = start_trial(&s, &r.id, json!({ "kind": "rehearsal", "step": "draft" })).await;
    assert_eq!((t.answer.as_deref(), t.step.as_deref()), (Some("adım"), Some("draft")), "{t:?}");
    let (status, _) = s.http("POST", &format!("/api/routines/{}/trials", r.id), Some(r#"{"kind":"rehearsal","step":"nope"}"#), &[]).await;
    assert_eq!(status, 400);

    // The words a call gave a past run, tried with the instructions as they are now.
    let (r, _) = run_with(&s, &bot, "recall", json!([])).await;
    let (_, body) = s.http("POST", &format!("/api/routines/{}/webhook", r.id), None, &[]).await;
    let token = serde_json::from_str::<Routine>(&body).unwrap().webhook.unwrap();
    let (status, body) = s.http("POST", &format!("/api/hooks/routines/{}/{token}", r.id), Some("kahve siparişi"), &[]).await;
    assert_eq!(status, 202, "{body}");
    let called: RoutineRun = serde_json::from_str(&body).unwrap();
    until_ended(&s, &r.id, &called.id).await;
    let t = start_trial(&s, &r.id, json!({ "kind": "rehearsal", "replay": called.id })).await;
    assert!(t.answer.as_deref().unwrap_or_default().contains("kahve siparişi"), "{t:?}");
    assert_eq!(t.replay.as_deref(), Some(called.id.as_str()));
    let (status, _) = s.http("POST", &format!("/api/routines/{}/trials", r.id), Some(r#"{"kind":"rehearsal","replay":"nope"}"#), &[]).await;
    assert_eq!(status, 400);

    // Several past runs' words, one rehearsal after another, each with its own.
    let (status, body) = s.http("POST", &format!("/api/hooks/routines/{}/{token}", r.id), Some("çay siparişi"), &[]).await;
    assert_eq!(status, 202, "{body}");
    let second: RoutineRun = serde_json::from_str(&body).unwrap();
    until_ended(&s, &r.id, &second.id).await;
    let first = start_trial(&s, &r.id, json!({ "kind": "rehearsal", "replays": [second.id, called.id] })).await;
    assert!(first.answer.as_deref().unwrap_or_default().contains("çay siparişi"), "{first:?}");
    let mut next = None;
    for _ in 0..1000 {
        let (_, body) = s.http("GET", &format!("/api/routines/{}/trials", r.id), None, &[]).await;
        let list: protocol::RoutineTrials = serde_json::from_str(&body).unwrap();
        next = list.trials.into_iter().find(|t| t.replay.as_deref() == Some(called.id.as_str()) && t.started_at >= first.started_at && t.id != first.id);
        if next.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let next = trial_ended(&s, &r.id, &next.expect("the next rehearsal started").id).await;
    assert!(next.answer.as_deref().unwrap_or_default().contains("kahve siparişi"), "{next:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_flow_views_boxes_and_notes_are_kept_and_checked() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let body = json!({ "name": "Düzen", "prompt": "Bak", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
                       "layout": { "start": { "x": 10, "y": 20 } } });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    assert_eq!(r.layout["start"], protocol::FlowPoint { x: 10, y: 20 });
    let note = json!({ "id": "n1", "x": 40, "y": 400, "w": 240, "h": 160, "text": "Sabah raporu", "color": "teal" });
    let change = json!({ "layout": { "prompt": { "x": 400, "y": 20 } }, "notes": [note] });
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(&change.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r = routine(&s, &r.id).await;
    assert_eq!(r.layout.len(), 1, "the layout is given whole");
    assert_eq!(r.notes[0].text, "Sabah raporu");
    assert_eq!(r.notes[0].color, protocol::NoteColor::Yellow, "an unknown colour is kept as the one shown");
    for bad in [
        json!({ "notes": [{ "id": "n1", "x": 0, "y": 0, "w": 20, "h": 160 }] }),
        json!({ "notes": [{ "id": "n1", "x": 0, "y": 0, "w": 200, "h": 160 }, { "id": "n1", "x": 0, "y": 0, "w": 200, "h": 160 }] }),
        json!({ "layout": { "start": { "x": -5, "y": 0 } } }),
    ] {
        let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(&bad.to_string()), &[]).await;
        assert_eq!(status, 400, "{body}");
    }
}

#[tokio::test]
async fn a_run_writes_in_the_bots_main_chat_whatever_its_routine_asks() {
    use protocol::StepStatus::*;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let make = |name: &str, settings: Value| {
        json!({ "name": name, "prompt": format!("{name} yaz"), "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "settings": settings })
            .to_string()
    };
    let run = async |settings: Value, name: &str| -> (Routine, RoutineRun) {
        let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&make(name, settings)), &[]).await;
        assert_eq!(status, 200, "{body}");
        let r: Routine = serde_json::from_str(&body).unwrap();
        let ended = run_now(&s, &r.id).await;
        (r, ended)
    };

    // Asked by an older app to keep its runs apart, or with a model of its own or only looking, a routine still writes
    // in the main chat, and its own chat stays empty; its model and hold are its run's session's, not the chat's.
    for (settings, name) in [
        (json!({ "runIn": "own" }), "Ayrı"),
        (json!({ "runIn": "each" }), "Tek tek"),
        (json!({ "model": "haiku" }), "Modelli"),
        (json!({ "reportOnly": true }), "Bakan"),
    ] {
        let (r, ended) = run(settings, name).await;
        assert_eq!(r.settings.run_in, protocol::RunPlace::Chat, "{name}");
        assert_eq!(ended.chat.as_deref(), Some(chat.as_str()), "{name}");
        assert!(chat_texts(&s, &r.chat).await.is_empty(), "{name}");
        assert!(chat_texts(&s, &chat).await.iter().any(|t| *t == format!("{name} yaz")), "{name}");
    }
    assert_eq!(server::routine_model::model_of_chat(&s.app, &chat).await, None, "the main chat is on the bot's model again");

    // A run that waits goes on in the main chat after the routine is asked to keep its runs apart. It runs on its model
    // in a session of its own, and the person is answered on the bot's own meanwhile.
    let body = json!({ "name": "Bekleyen", "prompt": "which model, run", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
        "settings": { "model": "haiku" },
        "steps": [{ "id": "w", "kind": "wait", "minutes": 30 }, { "id": "n", "kind": "notify", "text": "bitti" }] });
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    let r: Routine = serde_json::from_str(&body).unwrap();
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let started: RoutineRun = serde_json::from_str(&body).unwrap();
    let waiting = until_status(&s, &r.id, &started.id, RunStatus::Waiting).await;
    assert_eq!(waiting.chat.as_deref(), Some(chat.as_str()));
    assert_eq!(first_output(&waiting), "model: haiku", "{waiting:?}");
    assert_eq!(server::routine_model::model_of_chat(&s.app, &chat).await, None);
    s.send(&chat, "w-1", "which model, me").await;
    let mut said = vec![];
    for _ in 0..500 {
        said = chat_texts(&s, &chat).await;
        if said.last().is_some_and(|t| t.starts_with("model: ") && said.len() > 1 && said[said.len() - 2] == "which model, me") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(said.last().map(String::as_str), Some("model: none"), "{said:?}");
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", r.id), Some(r#"{"settings":{"runIn":"own"}}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    wait_over(dir.path(), &started.id).await;
    server::routines::tick(&s.app, server::now_ms()).await.unwrap();
    let done = until_status(&s, &r.id, &started.id, RunStatus::Done).await;
    assert_eq!(statuses(&done), [(0, Done), (1, Done), (2, Done)], "{done:?}");
    assert_eq!(chat_texts(&s, &chat).await.last().map(String::as_str), Some("bitti"));
    assert!(chat_texts(&s, &r.chat).await.is_empty());
    s.shutdown().await;
}

#[tokio::test]
async fn runs_going_on_in_the_main_chat_are_held_in_their_own_sessions_and_leave_the_chat_as_it_is() {
    use sqlx::Connection;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let mut made = vec![];
    for (name, settings) in [("Düz", json!({ "model": "m-plain" })), ("Bakan", json!({ "reportOnly": true, "model": "m-looks" }))] {
        let body = json!({ "name": name, "prompt": "x", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "settings": settings });
        let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
        assert_eq!(status, 200, "{body}");
        made.push(serde_json::from_str::<Routine>(&body).unwrap());
    }
    let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
    for (n, r) in made.iter().enumerate() {
        sqlx::query("INSERT INTO routine_runs (id, routine, started_at, status, chat) VALUES (?, ?, ?, 'running', ?)")
            .bind(format!("run-{n}"))
            .bind(&r.id)
            .bind(1_000 + n as i64)
            .bind(&chat)
            .execute(&mut conn)
            .await
            .unwrap();
    }
    // The run that only looks is held in its session; the chat's own agent is neither held nor moved to a model.
    assert_eq!(server::routine_trials::look_of_run(&s.app, "run-1").await.unwrap(), Some(server::routine_trials::Look::Report));
    assert_eq!(server::routine_trials::look_of_run(&s.app, "run-0").await.unwrap(), None);
    assert_eq!(server::routine_trials::look_of_chat(&s.app, &chat).await.unwrap(), None);
    assert_eq!(server::routine_model::model_of_chat(&s.app, &chat).await, None);
    assert!(server::routine_session::apart(&s.app, "run-0").await, "a run in the main chat goes on apart");
    // A run in the routine's own chat is that chat's own turn.
    sqlx::query("UPDATE routine_runs SET chat = ? WHERE id = 'run-0'").bind(&made[0].chat).execute(&mut conn).await.unwrap();
    assert!(!server::routine_session::apart(&s.app, "run-0").await);
    s.shutdown().await;
}

#[tokio::test]
async fn a_run_in_the_main_chat_goes_on_in_a_session_of_its_own_and_the_chats_session_is_told_what_it_reported() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    // What the bot answers ends with the words, as the script echoes them, or is the words it was asked to say.
    let answer = async |id: &str, words: &str| -> String {
        s.send(&chat, id, words).await;
        let said_back = words.strip_prefix("say \"").map(|w| w.trim_end_matches('"').to_owned());
        for _ in 0..500 {
            let found = chat_texts(&s, &chat).await.into_iter().find(|t| {
                (t != words && t.trim_end().ends_with(words)) || said_back.as_deref() == Some(t.as_str())
            });
            if let Some(found) = found {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("no answer to {words}: {:?}", chat_texts(&s, &chat).await);
    };
    answer("m-1", "say \"kahve makinesi bozuk\"").await;
    let body = json!({ "name": "Sabah", "prompt": "recall", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
        "steps": [{ "id": "next", "kind": "agent", "prompt": "recall the step" }] });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();

    // The run's session is told the newest of the conversation, and the next run what the earlier one reported.
    let said = async |run: RoutineRun| -> String {
        sqlx::query_scalar("SELECT text FROM messages WHERE id = ?").bind(run.message.unwrap()).fetch_one(&s.app.hub.read).await.unwrap()
    };
    let first_run = run_now(&s, &r.id).await;
    assert_eq!(first_run.status, RunStatus::Done, "{first_run:?}");
    let first = said(first_run.clone()).await;
    assert!(first.contains("Newest messages of the conversation") && first.contains("kahve makinesi bozuk"), "{first}");
    assert!(!first.contains("Earlier runs of this routine") && !first.contains("Person: recall"), "{first}");
    // Its next step goes on in the same session, so it is sent its words alone.
    let step = first_run.steps[1].output.clone().unwrap_or_default();
    assert!(step.contains("recall the step") && !step.contains("Newest messages"), "{step}");
    let second = said(run_now(&s, &r.id).await).await;
    assert!(second.contains("Earlier runs of this routine") && !second.contains("Person: recall"), "{second}");

    // The chat's own session saw neither run: it keeps what they reported for its next turn, which is told it once.
    let kept = async || -> Option<Vec<String>> {
        let kept: Option<String> = sqlx::query_scalar("SELECT run_digests FROM chats WHERE id = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
        kept.map(|k| serde_json::from_str(&k).unwrap())
    };
    let reports = kept().await.unwrap();
    assert!(reports.len() == 4 && reports.iter().all(|r| r.starts_with("[Sabah] ") && r.chars().count() <= 1_510), "{reports:?}");
    let note = server::routine_session::reports_note(&s.app, &chat).await.unwrap();
    assert!(note.starts_with("Routine runs went on in this chat") && note.matches("[Sabah] ").count() == 4, "{note}");
    assert_eq!(answer("m-2", "say \"tamam\"").await, "tamam");
    assert_eq!(kept().await, None);
    s.shutdown().await;
}

#[tokio::test]
async fn a_run_in_the_main_chat_and_the_persons_own_message_each_get_their_turn_in_either_order() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let body = json!({ "name": "Yavaş", "prompt": "slow check", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC" });
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    let r: Routine = serde_json::from_str(&body).unwrap();
    let answered = async |words: &str| {
        for _ in 0..500 {
            if chat_texts(&s, &chat).await.iter().any(|t| t == words) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the person's message got no answer: {:?}", chat_texts(&s, &chat).await);
    };

    // The person writes while the run's turn goes, then a run starts while the person's turn goes.
    for (first_run, words) in [(true, "merhaba"), (false, "selam")] {
        let asked = format!("slow say \"{words}\"");
        let start = async || {
            let (status, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
            assert_eq!(status, 200, "{body}");
            serde_json::from_str::<RoutineRun>(&body).unwrap()
        };
        let started = if first_run {
            let started = start().await;
            s.send(&chat, words, &asked).await;
            started
        } else {
            s.send(&chat, words, &asked).await;
            start().await
        };
        let ended = until_ended(&s, &r.id, &started.id).await;
        assert_eq!(ended.status, RunStatus::Done, "{ended:?}");
        answered(words).await;
        let theirs: String = sqlx::query_scalar("SELECT id FROM messages WHERE chat = ? AND author_kind = 'bot' AND text = ?")
            .bind(&chat)
            .bind(words)
            .fetch_one(&s.app.hub.read)
            .await
            .unwrap();
        assert_ne!(ended.message.as_deref(), Some(theirs.as_str()), "the run took the person's answer as its own");
    }
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_that_keeps_failing_stays_on_and_runs_its_times_less_often() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let helper = new_bot(&s, "Uyuyan").await;
    let (status, _) = s.http("PATCH", &format!("/api/bots/{}", helper.id), Some(r#"{"paused":true}"#), &[]).await;
    assert_eq!(status, 200);

    // Each run asks the paused bot, so each fails.
    let (r, run) = run_with(&s, &bot, "başla", json!([{ "id": "ask", "kind": "agent", "prompt": "yardım et", "bot": helper.id }])).await;
    assert_eq!(run.status, RunStatus::Failed, "{run:?}");
    // The first is made one the server's restart cut off, as the restart marks it: that says nothing of the
    // routine and does not count, so it takes one more failure.
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("UPDATE routine_runs SET reason = 'The server stopped during the run.' WHERE id = ?").bind(&run.id).execute(&mut conn).await.unwrap();
    let by_hand = async || {
        let (status, body) = s.http("POST", &format!("/api/routines/{}/run", r.id), None, &[]).await;
        assert_eq!(status, 200, "a run by hand is never held: {body}");
        let run: RoutineRun = serde_json::from_str(&body).unwrap();
        assert_eq!(until_ended(&s, &r.id, &run.id).await.status, RunStatus::Failed);
    };
    let at_its_time = async |at: i64| {
        set_next(dir.path(), &r.id, at).await;
        server::routines::tick(&s.app, at).await.unwrap();
        runs(&s, &r.id).await.into_iter().next().unwrap()
    };
    for _ in 0..3 {
        by_hand().await;
    }
    let now = server::now_ms();
    let held = at_its_time(now).await;
    assert_eq!(held.status, RunStatus::Skipped, "{held:?}");
    assert!(held.reason.as_deref().is_some_and(|r| r.contains("It failed 3 times in a row") && r.contains("once an hour")), "{held:?}");

    // An hour after the last failure its time runs again.
    let ran = at_its_time(now + 2 * 3_600_000).await;
    assert_ne!(ran.status, RunStatus::Skipped, "{ran:?}");
    assert_eq!(until_ended(&s, &r.id, &ran.id).await.status, RunStatus::Failed);

    // After six in a row it waits four hours, and it stays on all the while.
    for _ in 0..2 {
        by_hand().await;
    }
    let held = at_its_time(server::now_ms() + 3 * 3_600_000).await;
    assert!(held.status == RunStatus::Skipped && held.reason.as_deref().is_some_and(|r| r.contains("once every four hours")), "{held:?}");
    let on = routine(&s, &r.id).await;
    assert!(on.enabled && on.next_run_at.is_some(), "{on:?}");
    let marks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM messages WHERE chat = ? AND text LIKE 'Routine turned off%'")
        .bind(&r.chat)
        .fetch_one(&s.app.hub.read)
        .await
        .unwrap();
    assert_eq!(marks, 0);
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_runs_once_at_its_time_or_only_when_started() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let path = format!("/api/bots/{bot}/routines");
    let make = |schedule: Value| json!({ "name": "Bir kez", "prompt": "say \"bitti\"", "schedule": schedule, "timezone": "UTC" }).to_string();

    let (status, body) = s.http("POST", &path, Some(&make(json!({ "type": "once", "at": "2020-01-01T09:00" }))), &[]).await;
    assert!(status == 400 && body.contains("has passed"), "{status} {body}");
    let (status, body) = s.http("POST", &path, Some(&make(json!({ "type": "once", "at": "next friday" }))), &[]).await;
    assert!(status == 400 && body.contains("not a date and time"), "{status} {body}");

    // One whose last day is before its time would never run, whether made so or changed to it.
    let mut ending: Value = serde_json::from_str(&make(json!({ "type": "once", "at": "2099-01-01T09:00" }))).unwrap();
    ending["settings"] = json!({ "endsOn": "2098-12-31" });
    let (status, body) = s.http("POST", &path, Some(&ending.to_string()), &[]).await;
    assert!(status == 400 && body.contains("2098-12-31"), "{status} {body}");
    ending["settings"] = json!({ "endsOn": "2099-01-01" });
    let (status, body) = s.http("POST", &path, Some(&ending.to_string()), &[]).await;
    assert_eq!(status, 200, "on its last day it still runs: {body}");
    let last_day: Routine = serde_json::from_str(&body).unwrap();
    let (status, body) = s.http("PATCH", &format!("/api/routines/{}", last_day.id), Some(&json!({ "settings": { "endsOn": "2098-12-31" } }).to_string()), &[]).await;
    assert!(status == 400 && body.contains("2098-12-31"), "{status} {body}");

    // Moved earlier, as a run started before its time, it runs then and still at its time (after which it never
    // runs again; see `schedule`).
    let (status, body) = s.http("POST", &path, Some(&make(json!({ "type": "once", "at": "2099-01-01T09:00" }))), &[]).await;
    assert_eq!(status, 200, "{body}");
    let once: Routine = serde_json::from_str(&body).unwrap();
    assert!(once.next_run_at.is_some());
    set_next(dir.path(), &once.id, server::now_ms() - 1_000).await;
    let mut ran = None;
    for _ in 0..500 {
        let r = routine(&s, &once.id).await;
        if r.last_run_at.is_some() {
            ran = Some(r);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let ran = ran.expect("the one-time run came");
    assert_eq!(ran.next_run_at, once.next_run_at);

    // One that runs only when started has no next run, and is started by hand.
    let (status, body) = s.http("POST", &path, Some(&make(json!({ "type": "manual" }))), &[]).await;
    assert_eq!(status, 200, "{body}");
    let manual: Routine = serde_json::from_str(&body).unwrap();
    assert!(manual.enabled && manual.next_run_at.is_none());
    let (status, body) = s.http("POST", &format!("/api/routines/{}/run", manual.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_checks_a_page_with_no_ai_before_it_runs_at_its_time() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (base, version) = site().await;
    let path = format!("/api/bots/{bot}/routines");
    let bad = json!({ "name": "Ön", "prompt": "Rapor yaz.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
                      "settings": { "checkUrl": "file:///etc/passwd" } });
    let (status, body) = s.http("POST", &path, Some(&bad.to_string()), &[]).await;
    assert!(status == 400 && body.contains("checked before a run"), "{status} {body}");
    let body = json!({ "name": "Ön", "prompt": "Rapor yaz.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
                       "settings": { "checkUrl": format!("{base}/page"), "checkHolds": "sürüm 2" } });
    let (status, body) = s.http("POST", &path, Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    assert_eq!(r.settings.check_holds.as_deref(), Some("sürüm 2"));

    let look = async |ago: i64| {
        let now = server::now_ms();
        set_next(dir.path(), &r.id, now - ago).await;
        server::routines::tick(&s.app, now).await.unwrap();
        runs(&s, &r.id).await.into_iter().next().unwrap()
    };
    let lacks = look(2000).await;
    assert!(lacks.status == RunStatus::Skipped && lacks.reason.as_deref().unwrap().contains("does not hold \"sürüm 2\""), "{lacks:?}");
    version.store(2, Ordering::SeqCst);
    let holds = look(1000).await;
    assert_ne!(holds.status, RunStatus::Skipped, "{holds:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_held_back_by_its_page_looks_again_a_little_later() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (base, version) = site().await;
    let body = json!({ "name": "Ön", "prompt": "Rapor yaz.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
                       "settings": { "checkUrl": format!("{base}/page"), "checkHolds": "sürüm 2", "checkAgainMinutes": 2 } });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    assert_eq!(r.settings.check_again_minutes, Some(5), "held to five minutes at least");

    // Tomorrow at 03:00 UTC, far from the routine's own 09:00: run near nine, the next regular time came before a look
    // again, and the test failed by the clock.
    const DAY: i64 = 86_400_000;
    let now = (server::now_ms() / DAY + 1) * DAY + 3 * 3_600_000;
    set_next(dir.path(), &r.id, now - 1000).await;
    server::routines::tick(&s.app, now).await.unwrap();
    let first = runs(&s, &r.id).await.into_iter().next().unwrap();
    assert!(first.status == RunStatus::Skipped && first.reason.as_deref().unwrap().contains("It looks again at"), "{first:?}");
    let again = routine(&s, &r.id).await.next_run_at.unwrap();
    assert_eq!(again, now + 5 * 60_000);
    // A second look that still finds the page lacking tells on the same line.
    server::routines::tick(&s.app, again).await.unwrap();
    let lines = runs(&s, &r.id).await;
    assert_eq!(lines.len(), 1, "{lines:?}");
    let again = routine(&s, &r.id).await.next_run_at.unwrap();
    assert_eq!(again, now + 10 * 60_000);

    // The page holds by the second look: the time runs then, and the schedule goes on to its next day.
    version.store(2, Ordering::SeqCst);
    server::routines::tick(&s.app, again).await.unwrap();
    let ran = runs(&s, &r.id).await.into_iter().find(|x| x.slot == Some(again)).unwrap();
    assert_ne!(ran.status, RunStatus::Skipped, "{ran:?}");
    let next = routine(&s, &r.id).await.next_run_at.unwrap();
    assert_eq!(next % 86_400_000, 9 * 3_600_000);
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_may_skip_a_time_when_its_bot_is_at_its_limit() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let owner = s.app.hub.chat(&s.chat().await).await.unwrap().unwrap().owner;
    let made = s.app.hub.create_bot(&owner, &protocol::CreateBot { name: "Ada".into(), ..Default::default() }, "claude").await.unwrap();
    let path = format!("/api/bots/{}/routines", made.bot.id);
    let body = json!({ "name": "Sınır", "prompt": "Rapor yaz.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
                       "settings": { "skipAtLimit": true } });
    let (status, body) = s.http("POST", &path, Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    assert!(r.settings.skip_at_limit);

    s.app.runners.resting.rest("default", server::now_ms() + 60_000);
    let now = server::now_ms();
    set_next(dir.path(), &r.id, now - 1000).await;
    server::routines::tick(&s.app, now).await.unwrap();
    let run = runs(&s, &r.id).await.into_iter().next().unwrap();
    assert!(run.status == RunStatus::Skipped && run.reason.as_deref().unwrap().contains("at its limit"), "{run:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_calendar_app_reads_the_coming_runs_by_its_own_secret_address() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let body = json!({ "name": "Sabah, özeti; kısa", "prompt": "Özetle.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "Europe/Istanbul" });
    let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let off = json!({ "name": "Kapalı", "prompt": "x", "schedule": { "type": "daily", "time": "10:00" }, "timezone": "UTC" });
    let (_, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&off.to_string()), &[]).await;
    let off: Routine = serde_json::from_str(&body).unwrap();
    s.http("PATCH", &format!("/api/routines/{}", off.id), Some(r#"{"enabled":false}"#), &[]).await;

    // None until made; made, it is read without the access key, and shows only the switched-on routine's times.
    let (_, body) = s.http("GET", "/api/routine-feed", None, &[]).await;
    assert_eq!(serde_json::from_str::<protocol::RoutineFeed>(&body).unwrap().path, None);
    let (status, body) = s.http("POST", "/api/routine-feed", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let path = serde_json::from_str::<protocol::RoutineFeed>(&body).unwrap().path.unwrap();
    let (status, ics) = s.http("GET", &path, None, &[("Authorization", "")]).await;
    assert_eq!(status, 200, "{ics}");
    assert!(ics.starts_with("BEGIN:VCALENDAR\r\n") && ics.contains(r"SUMMARY:Sabah\, özeti\; kısa"), "{ics}");
    assert_eq!(ics.matches("BEGIN:VEVENT").count(), 14, "a daily routine shows two weeks of times: {ics}");
    assert!(ics.contains("T060000Z"), "09:00 in Istanbul is 06:00 UTC: {ics}");
    assert!(!ics.contains("Kapalı"), "{ics}");

    // A wrong secret finds nothing; a new address stops the old one, and so does taking it away.
    assert_eq!(s.http("GET", "/api/feeds/routines/nope.ics", None, &[("Authorization", "")]).await.0, 404);
    let (_, body) = s.http("POST", "/api/routine-feed", None, &[]).await;
    let renewed = serde_json::from_str::<protocol::RoutineFeed>(&body).unwrap().path.unwrap();
    assert_eq!(s.http("GET", &path, None, &[("Authorization", "")]).await.0, 404);
    assert_eq!(s.http("GET", &renewed, None, &[("Authorization", "")]).await.0, 200);
    s.http("DELETE", "/api/routine-feed", None, &[]).await;
    assert_eq!(s.http("GET", &renewed, None, &[("Authorization", "")]).await.0, 404);
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_reads_its_routine_and_says_its_run_failed_so_the_run_ends_failed_with_its_reason() {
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

    let (failed, said) = call("routine_create", json!({ "name": "Fiyat", "prompt": "slowest say \"fiyat yok\"", "schedule": { "type": "manual" } })).await;
    assert!(!failed, "{said}");
    let id = said.split("(id ").nth(1).unwrap().split(')').next().unwrap().to_owned();
    let (failed, said) = call("routine_read", json!({ "id": id })).await;
    assert!(!failed && said.contains("slowest say") && said.contains("It has not run yet."), "{said}");
    let (failed, said) = call("routine_failed", json!({ "reason": "Sayfa açılmadı." })).await;
    assert!(failed && said.contains("not answering a routine's run"), "{said}");
    let (failed, said) = call("routine_stop", json!({ "id": id })).await;
    assert!(failed && said.contains("no run going"), "{said}");

    let (_, body) = s.http("POST", &format!("/api/routines/{id}/run"), None, &[]).await;
    let going: RoutineRun = serde_json::from_str(&body).unwrap();
    for _ in 0..500 {
        let turn = s.app.hub.running_turn(&chat).await;
        let taken: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM routine_run_turns WHERE turn = ?)").bind(&turn).fetch_one(&s.app.hub.read).await.unwrap();
        if taken {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    // The run's own answer cannot stop itself; it says why it failed instead.
    let (failed, said) = call("routine_stop", json!({ "id": id })).await;
    assert!(failed && said.contains("This answer is that run"), "{said}");
    let (failed, said) = call("routine_failed", json!({ "reason": "Sayfa açılmadı." })).await;
    assert!(!failed, "{said}");
    let ended = until_ended(&s, &id, &going.id).await;
    assert_eq!(ended.status, RunStatus::Failed, "{ended:?}");
    assert_eq!(ended.reason.as_deref(), Some("Sayfa açılmadı."));
    let (_, said) = call("routine_read", json!({ "id": id })).await;
    assert!(said.contains("failed: Sayfa açılmadı."), "{said}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_runs_at_its_time_only_when_its_file_is_there_and_mail_came() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let path = format!("/api/bots/{bot}/routines");
    for (settings, why) in [(json!({ "checkFile": "../elsewhere" }), "inside the bot's folder"), (json!({ "checkArrived": ["sms"] }), "failed or stuck")] {
        let body = json!({ "name": "Ön", "prompt": "Gelenlere bak.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "settings": settings });
        let (status, body) = s.http("POST", &path, Some(&body.to_string()), &[]).await;
        assert!(status == 400 && body.contains(why), "{status} {body}");
    }
    let body = json!({ "name": "Ön", "prompt": "Gelenlere bak.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
                       "settings": { "checkFile": "inbox", "checkArrived": ["mail"] } });
    let (status, body) = s.http("POST", &path, Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    assert_eq!((r.settings.check_file.as_deref(), r.settings.check_arrived.clone()), (Some("inbox"), vec!["mail".to_owned()]));

    let look = async |ago: i64| {
        let now = server::now_ms();
        set_next(dir.path(), &r.id, now - ago).await;
        server::routines::tick(&s.app, now).await.unwrap();
        runs(&s, &r.id).await.into_iter().next().unwrap()
    };
    let missing = look(4000).await;
    assert!(missing.status == RunStatus::Skipped && missing.reason.as_deref().unwrap().contains("inbox, is not there"), "{missing:?}");
    let inbox = server::project_dir::bot_dir(&s.app.config.data_dir, &bot).join("inbox");
    std::fs::create_dir_all(&inbox).unwrap();
    std::fs::write(inbox.join("order.csv"), "1").unwrap();
    let quiet = look(3000).await;
    assert!(quiet.status == RunStatus::Skipped && quiet.reason.as_deref().unwrap().contains("Nothing arrived (mail)"), "{quiet:?}");

    use sqlx::Connection;
    let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
    sqlx::query("INSERT INTO bot_mails (id, bot, to_addr, from_addr, from_name, subject, text, received_at) VALUES ('m1', ?, 'a@x', 'b@y', 'B', 'S', 'T', ?)")
        .bind(&bot)
        .bind(server::now_ms())
        .execute(&mut conn)
        .await
        .unwrap();
    let ran = look(2000).await;
    assert_ne!(ran.status, RunStatus::Skipped, "{ran:?}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_look_after_routine_wakes_only_for_what_crossed_its_mark_since_its_last_run() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let other = s.chat().await;
    let body = json!({ "name": "Göz kulak", "prompt": "Bekleyenlere bak.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC",
                       "settings": { "checkArrived": ["stuck", "failed", "waiting"] } });
    let (status, body) = s.http("POST", &format!("/api/bots/{}/routines", row.bot.id), Some(&body.to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    assert_eq!(r.settings.check_arrived, ["waiting", "failed", "stuck"]);
    use sqlx::Connection;
    let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
    const HOUR: i64 = 3_600_000;
    let now = server::now_ms();
    // Its last run, as far as it knows, was an hour ago.
    sqlx::query("UPDATE routines SET created_at = ? WHERE id = ?").bind(now - HOUR).bind(&r.id).execute(&mut conn).await.unwrap();
    let held = async || server::routine_checks::holds_back(&s.app, &row.owner, &r, &r.settings).await;
    assert!(held().await.is_some_and(|w| w.contains("Nothing arrived")));

    // A task that went stuck within the hour wakes it; one stuck before then woke an earlier run.
    sqlx::query("INSERT INTO tasks (id, owner, number, title, status, created_at, updated_at) VALUES ('t1', ?, 1, 'T', 'in_progress', ?, ?)")
        .bind(&row.owner).bind(now - 24 * HOUR - 1000).bind(now - 24 * HOUR - 1000).execute(&mut conn).await.unwrap();
    assert_eq!(held().await, None);
    sqlx::query("UPDATE tasks SET updated_at = ? WHERE id = 't1'").bind(now - 26 * HOUR).execute(&mut conn).await.unwrap();
    assert!(held().await.is_some());
    // A failed turn in another chat of the person wakes it; one in its own chat does not.
    let failed = |id: &'static str, chat: String| sqlx::query("INSERT INTO turns (id, chat, bot, status, started_at, ended_at) VALUES (?, ?, ?, 'failed', ?, ?)")
        .bind(id).bind(chat).bind(row.bot.id.clone()).bind(now).bind(now);
    failed("u1", r.chat.clone()).execute(&mut conn).await.unwrap();
    assert!(held().await.is_some(), "its own chat's failure");
    failed("u2", other.clone()).execute(&mut conn).await.unwrap();
    assert_eq!(held().await, None);
    // One the chat got past (tried again by itself after an outage) needs no looking after.
    let turn = |id: &'static str, chat: String, status: &'static str| sqlx::query("INSERT INTO turns (id, chat, bot, status, started_at, ended_at) VALUES (?, ?, ?, ?, ?, ?)")
        .bind(id).bind(chat).bind(row.bot.id.clone()).bind(status).bind(now + 1).bind(now + 1);
    turn("u3", other.clone(), "done").execute(&mut conn).await.unwrap();
    assert!(held().await.is_some(), "a failure got past");
    sqlx::query("DELETE FROM turns WHERE id IN ('u2', 'u3')").execute(&mut conn).await.unwrap();
    // A card that has waited twelve hours, in another chat; one in its own chat is its own to see to, and one whose
    // turn is over waits for nobody.
    turn("x0", r.chat.clone(), "running").execute(&mut conn).await.unwrap();
    turn("x1", other.clone(), "running").execute(&mut conn).await.unwrap();
    turn("x2", other.clone(), "done").execute(&mut conn).await.unwrap();
    let card = |id: &'static str, chat: String, turn: &'static str| sqlx::query("INSERT INTO cards (id, chat, turn, bot, spec, state, created_at) VALUES (?, ?, ?, ?, '{}', 'pending', ?)")
        .bind(id).bind(chat).bind(turn).bind(row.bot.id.clone()).bind(now - 12 * HOUR - 1000);
    card("k0", r.chat.clone(), "x0").execute(&mut conn).await.unwrap();
    assert!(held().await.is_some(), "its own chat's card");
    card("k2", other.clone(), "x2").execute(&mut conn).await.unwrap();
    assert!(held().await.is_some(), "a card of a turn that is over");
    card("k1", other.clone(), "x1").execute(&mut conn).await.unwrap();
    assert_eq!(held().await, None);
    s.shutdown().await;
}

#[tokio::test]
async fn pause_all_switches_off_the_routines_that_were_on_and_resume_puts_back_only_those() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let make = |name: &str| json!({ "name": name, "prompt": "Özet yaz.", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC" }).to_string();
    let mut ids = vec![];
    for name in ["Sabah", "Öğle", "Akşam"] {
        let (status, body) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&make(name)), &[]).await;
        assert_eq!(status, 200, "{body}");
        ids.push(serde_json::from_str::<Routine>(&body).unwrap().id);
    }
    // One was off before: the pause leaves it out, so the undo does not switch it on.
    let (status, _) = s.http("PATCH", &format!("/api/routines/{}", ids[2]), Some(&json!({ "enabled": false }).to_string()), &[]).await;
    assert_eq!(status, 200);

    let (status, body) = s.http("POST", "/api/routines/pause-all", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let mut paused: Vec<String> = serde_json::from_str(&body).unwrap();
    paused.sort();
    let mut were_on = vec![ids[0].clone(), ids[1].clone()];
    were_on.sort();
    assert_eq!(paused, were_on);
    for id in &ids {
        let r = routine(&s, id).await;
        assert!(!r.enabled && r.next_run_at.is_none(), "{r:?}");
    }
    let (_, body) = s.http("POST", "/api/routines/pause-all", None, &[]).await;
    assert_eq!(body, "[]", "nothing is on any more");

    // Another person's routine or an unknown id is passed over.
    let (status, body) = s.http("POST", "/api/routines/resume", Some(&json!([paused[0], paused[1], "nope"]).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let resumed: Vec<String> = serde_json::from_str(&body).unwrap();
    assert_eq!(resumed.len(), 2);
    assert!(routine(&s, &ids[0]).await.enabled && routine(&s, &ids[1]).await.enabled);
    assert!(routine(&s, &ids[0]).await.next_run_at.is_some());
    assert!(!routine(&s, &ids[2]).await.enabled, "the one that was off stays off");

    // Days later, with none named, the server puts back those the pause switched off; one switched on by hand in
    // between and off again is no longer held by it.
    let (_, body) = s.http("POST", "/api/routines/pause-all", None, &[]).await;
    assert_eq!(serde_json::from_str::<Vec<String>>(&body).unwrap().len(), 2);
    for on in [true, false] {
        let (status, _) = s.http("PATCH", &format!("/api/routines/{}", ids[1]), Some(&json!({ "enabled": on }).to_string()), &[]).await;
        assert_eq!(status, 200);
    }
    let (_, body) = s.http("GET", "/api/routines/paused", None, &[]).await;
    assert_eq!(serde_json::from_str::<Vec<String>>(&body).unwrap(), vec![ids[0].clone()], "the apps learn which are held");
    let (_, body) = s.http("POST", "/api/routines/resume", Some("[]"), &[]).await;
    assert_eq!(serde_json::from_str::<Vec<String>>(&body).unwrap(), vec![ids[0].clone()]);
    assert!(routine(&s, &ids[0]).await.enabled);
    assert!(!routine(&s, &ids[1]).await.enabled && !routine(&s, &ids[2]).await.enabled);
    let (_, body) = s.http("POST", "/api/routines/resume", Some("[]"), &[]).await;
    assert_eq!(body, "[]", "nothing is held any more");
    s.shutdown().await;
}
