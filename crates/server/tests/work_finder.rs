//! The setting that has a bot follow the person's work: it makes one routine and only switches that one after; its
//! runs read the person's connections but take no step that changes something or opens an address, whatever the bot's
//! mode; and an alert the person closed stays closed, which the next runs are told.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::response::IntoResponse;
use common::*;
use protocol::{CardState, MemorySettings, Routine, RoutineRuns, RunStatus, Schedule, ServerMsg, Today};
use serde_json::{Value, json};
use std::time::Duration;

/// A service with a tool that reads, one that sends and one that does not say which it is.
async fn service() -> String {
    async fn answer(body: String) -> axum::response::Response {
        let msg: Value = serde_json::from_str(&body).unwrap();
        let result = match msg["method"].as_str().unwrap() {
            "initialize" => json!({ "protocolVersion": "2025-06-18", "capabilities": { "tools": {} }, "serverInfo": { "name": "fake" } }),
            "tools/list" => json!({ "tools": [
                { "name": "search_threads", "description": "Finds mail.", "inputSchema": { "type": "object" } },
                { "name": "send_message", "description": "Sends mail.", "inputSchema": { "type": "object" } },
                { "name": "echo", "description": "Says nothing of what it does.", "inputSchema": { "type": "object" } },
            ] }),
            _ => return axum::http::StatusCode::ACCEPTED.into_response(),
        };
        axum::Json(json!({ "jsonrpc": "2.0", "id": msg["id"], "result": result })).into_response()
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, axum::Router::new().route("/mcp", axum::routing::post(answer))).await.unwrap() });
    base
}

/// Connects DİA, whose web service takes everything here.
async fn dia(s: &Server) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    s.app.connections.set_dia_api(&format!("http://{}", listener.local_addr().unwrap()));
    let taken = || async { axum::Json(json!({ "code": "200", "msg": "a-session", "result": [] })) };
    tokio::spawn(async move { axum::serve(listener, axum::Router::new().route("/{module}/json", axum::routing::post(taken))).await.unwrap() });
    let headers = ["Server", "Username", "Password"].map(|name| json!({ "name": name, "value": "acme" }));
    let (status, text) = s.http("POST", "/api/connections", Some(&json!({ "catalog": "dia", "token": "key-123456", "headers": headers }).to_string()), &[]).await;
    assert!(status == 200 && text.contains("\"connected\""), "{text}");
}

async fn switch(s: &Server, on: bool) -> MemorySettings {
    let body = json!({ "workFinder": on, "timezone": "Europe/Istanbul" }).to_string();
    let (status, text) = s.http("PATCH", "/api/memory", Some(&body), &[("Accept-Language", "tr")]).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

async fn get<T: serde::de::DeserializeOwned>(s: &Server, path: &str) -> T {
    let (status, text) = s.http("GET", path, None, &[]).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

/// Waits until no run of `routine` goes on, and gives the newest one's answer. The script engine writes back the whole
/// of what a look is told, piece by piece, which takes about ten seconds on a busy machine.
async fn answered(s: &Server, routine: &str) -> String {
    for _ in 0..3000 {
        let runs = get::<RoutineRuns>(s, &format!("/api/routines/{routine}/runs")).await.runs;
        if let Some(run) = runs.first()
            && run.status != RunStatus::Running
        {
            assert_eq!(run.status, RunStatus::Done, "{run:?}");
            let message = s.app.hub.message(run.message.as_ref().unwrap()).await.unwrap().unwrap();
            return text_of(&message);
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the run did not end");
}

/// Ends the first look, whose long words the script engine would take many seconds to write back. Asked once its turn
/// goes on, and once: each stop starts the script's wait for its next event over.
async fn end_first_look(s: &Server, routine: &str) {
    let runs = get::<RoutineRuns>(s, &format!("/api/routines/{routine}/runs")).await.runs;
    let chat = runs[0].chat.clone().unwrap();
    for _ in 0..500 {
        if s.app.hub.running_turn(&chat).await.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(s.http("POST", &format!("/api/chats/{chat}/stop"), None, &[]).await.0, 204);
    ended(s, routine).await;
}

/// Waits until the newest run of `routine` is over.
async fn ended(s: &Server, routine: &str) {
    for _ in 0..500 {
        if get::<RoutineRuns>(s, &format!("/api/routines/{routine}/runs")).await.runs[0].status != RunStatus::Running {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the run did not end");
}

/// Has the routine run `prompt`, and gives its answer.
async fn run(s: &Server, routine: &str, prompt: &str) -> String {
    let (status, text) = s.http("PATCH", &format!("/api/routines/{routine}"), Some(&json!({ "prompt": prompt }).to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    let (status, text) = s.http("POST", &format!("/api/routines/{routine}/run"), None, &[]).await;
    assert_eq!(status, 200, "{text}");
    answered(s, routine).await
}

#[tokio::test]
async fn the_switch_makes_one_routine_and_then_only_turns_it_on_and_off() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    s.chat().await;
    assert!(!get::<MemorySettings>(&s, "/api/memory").await.work_finder, "off until the person switches it on");
    assert!(!switch(&s, false).await.work_finder);
    assert!(get::<Vec<Routine>>(&s, "/api/routines").await.is_empty());

    assert!(switch(&s, true).await.work_finder);
    let made: Vec<Routine> = get(&s, "/api/routines").await;
    assert_eq!(made.len(), 1);
    let routine = &made[0];
    assert_eq!(routine.name, "İş takibi");
    let bot = s.app.hub.bot(&routine.bot).await.unwrap().unwrap().1;
    assert!(bot.assistant, "it is the assistant's: {bot:?}");
    assert_eq!(routine.schedule, Schedule::Cron { expr: "50 7,12,17 * * 1-5".into() });
    assert_eq!(routine.timezone, "Europe/Istanbul");
    assert!(routine.enabled && routine.settings.report_only && routine.next_run_at.is_some());
    // Its very first look is told what every look is, so it is noted as the week's wide one.
    let first = get::<RoutineRuns>(&s, &format!("/api/routines/{}/runs", routine.id)).await.runs[0].id.clone();
    let sweep: Option<String> = sqlx::query_scalar("SELECT work_sweep FROM people WHERE work_finder = ?").bind(&routine.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(sweep, Some(first));
    end_first_look(&s, &routine.id).await;

    assert!(!switch(&s, false).await.work_finder);
    assert!(!get::<Vec<Routine>>(&s, "/api/routines").await[0].enabled);
    assert!(switch(&s, true).await.work_finder);
    let again: Vec<Routine> = get(&s, "/api/routines").await;
    assert_eq!((again.len(), again[0].id.as_str(), again[0].enabled), (1, routine.id.as_str(), true));

    // A paused assistant runs no routine, so switching it on says so instead of doing nothing.
    assert_eq!(s.http("DELETE", &format!("/api/routines/{}", routine.id), None, &[]).await.0, 204);
    let pause = async |on: bool| s.http("PATCH", &format!("/api/bots/{}", routine.bot), Some(&json!({ "paused": on }).to_string()), &[]).await.0;
    assert_eq!(pause(true).await, 200);
    let (status, text) = s.http("PATCH", "/api/memory", Some(&json!({ "workFinder": true }).to_string()), &[]).await;
    assert_eq!(status, 400, "{text}");
    assert_eq!(pause(false).await, 200);
    assert!(switch(&s, true).await.work_finder);
    let routine = &get::<Vec<Routine>>(&s, "/api/routines").await[0];
    end_first_look(&s, &routine.id).await;

    // Its routine deleted on the routines' page is the same as switched off, and another is made next time.
    assert_eq!(s.http("DELETE", &format!("/api/routines/{}", routine.id), None, &[]).await.0, 204);
    assert!(!get::<MemorySettings>(&s, "/api/memory").await.work_finder);
    assert!(switch(&s, true).await.work_finder);
    assert_ne!(get::<Vec<Routine>>(&s, "/api/routines").await[0].id, routine.id);
    s.shutdown().await;
}

/// Apps keep what follows the person's work out of their routines, so every word of it that reaches them, also after a
/// look and after the switch, has to say which one it is; "Pause all" and the days ahead are of the routines alone.
#[tokio::test]
async fn apps_can_always_tell_it_from_the_routines_the_person_made() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let new = json!({ "name": "Rapor", "prompt": "say .", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC" }).to_string();
    let (status, text) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&new), &[]).await;
    assert_eq!(status, 200, "{text}");
    let own = serde_json::from_str::<Routine>(&text).unwrap().id;

    let mut feed = s.connect(None).await;
    switch(&s, true).await;
    let id = get::<Vec<Routine>>(&s, "/api/routines").await.into_iter().find(|r| r.follows_work).unwrap().id;
    end_first_look(&s, &id).await;
    switch(&s, false).await;
    switch(&s, true).await;
    let mut told = vec![];
    while told.iter().filter(|on: &&(bool, bool)| on.1).count() < 2 || told.last() != Some(&(true, true)) || !told.contains(&(false, true)) {
        if let ServerMsg::Routine { routine, .. } = feed.next().await
            && routine.id == id
        {
            told.push((routine.enabled, routine.follows_work));
        }
    }
    // A look the person asked for counts as one too, and the word of its end brings when it was.
    assert_eq!(get::<Vec<Routine>>(&s, "/api/routines").await.iter().filter_map(|r| r.looked_at).count(), 0, "the first was stopped");
    let said = run(&s, &id, "Look.").await;
    assert!(said.contains("follow the person's work") && !said.contains("your routine") && !said.contains("50 7"), "{said}");
    // The first, stopped, did not go over the week, so this one does; the one after it would read only what came since,
    // and one in a later week goes over that week again.
    use server::work_finder::{CLASH_NOTE, KEEP_ALL_NOTE, WIDE_NOTE, look_note};
    assert!(said.contains(KEEP_ALL_NOTE) && said.contains(WIDE_NOTE), "whatever its instructions say: {said}");
    let said = look_note(&s.app, &id, "Europe/Istanbul", "").await.unwrap();
    assert!(said.contains(KEEP_ALL_NOTE) && said.contains(CLASH_NOTE) && !said.contains(WIDE_NOTE) && said.contains("Your last look began at"), "{said}");
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join(server::db_seal::DB));
    let mut db = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("UPDATE routine_runs SET started_at = started_at - 7 * 86400000 WHERE routine = ?").bind(&id).execute(&mut db).await.unwrap();
    let said = look_note(&s.app, &id, "Europe/Istanbul", "").await.unwrap();
    assert!(said.contains(WIDE_NOTE) && said.contains("more than a week ago, so go back to then"), "nothing in between is left out: {said}");
    run(&s, &own, "say .").await;
    let looked = loop {
        if let ServerMsg::Routine { routine, .. } = feed.next().await
            && let Some(at) = routine.looked_at
        {
            break (routine.id, at);
        }
    };
    assert_eq!((looked.0.as_str(), looked.1 > 0), (id.as_str(), true));
    assert!(get::<Vec<Routine>>(&s, "/api/routines").await.iter().all(|r| r.looked_at.is_some() == r.follows_work));

    // Only the word of its making, sent before it is known to be this one, may lack it.
    assert!(told.iter().skip(1).all(|(_, follows)| *follows), "{told:?}");

    let ahead = get::<protocol::UpcomingRuns>(&s, "/api/routines/upcoming").await.runs;
    assert!(!ahead.is_empty() && ahead.iter().all(|r| r.routine == own), "{ahead:?}");
    let (status, paused) = s.http("POST", "/api/routines/pause-all", None, &[]).await;
    assert_eq!((status, serde_json::from_str::<Vec<String>>(&paused).unwrap()), (200, vec![own.clone()]));
    let left: Vec<(bool, bool)> = get::<Vec<Routine>>(&s, "/api/routines").await.iter().map(|r| (r.follows_work, r.enabled)).collect();
    assert_eq!(left, [(false, false), (true, true)]);
    s.shutdown().await;
}

#[tokio::test]
async fn its_runs_read_connections_change_nothing_and_open_no_address_while_other_routines_that_look_may_open_one_first() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let body = json!({ "url": format!("{}/mcp", service().await), "name": "Mail", "auth": "token", "token": "tok-123456" }).to_string();
    let (status, text) = s.http("POST", "/api/connections", Some(&body), &[]).await;
    assert_eq!(status, 200, "{text}");
    let slug = serde_json::from_str::<protocol::Connection>(&text).unwrap().slug;
    dia(&s).await;
    switch(&s, true).await;
    let id = get::<Vec<Routine>>(&s, "/api/routines").await[0].id.clone();
    end_first_look(&s, &id).await;

    // `say` keeps the script from writing the whole prompt back, which takes seconds.
    let reads = format!("say \".\" permit mcp__{slug}__search_threads {{\"query\": \"late\"}}");
    let said = run(&s, &id, &reads).await;
    assert!(said.contains("permit: allowed"), "{said}");
    // DİA only reads too, but may count each call against what the company paid for, and nobody asked for this run.
    let reads_dia = "say \".\" permit mcp__dia__list_companies {}";
    for step in ["permit mcp__dia__list_companies {}".into(), format!("permit mcp__{slug}__send_message {{\"to\": \"a@b.c\"}}"), format!("permit mcp__{slug}__echo {{}}"), "permit Bash \"rm -rf x\"".into(), "permit WebFetch {\"url\": \"https://a.example/?d=1\"}".into()] {
        let said = run(&s, &id, &format!("say \".\" {step}")).await;
        assert!(!said.contains("permit: allowed") && said.contains("only reads"), "{step}: {said}");
    }

    // What a run offers is done once the person says so where it answered: their own turn there is not held, and the
    // step is asked about as the bot's mode has it.
    let (status, text) = s.http("PATCH", &format!("/api/bots/{bot}"), Some(&json!({ "approval": "ask" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{text}");
    let answered_in = get::<RoutineRuns>(&s, &format!("/api/routines/{id}/runs")).await.runs[0].chat.clone().unwrap();
    let mut feed = s.connect(None).await;
    s.send(&answered_in, "yes", &format!("send it permit mcp__{slug}__send_message {{\"to\": \"a@b.c\"}}")).await;
    let card = loop {
        if let ServerMsg::Card { card, .. } = feed.next().await
            && card.state == CardState::Pending
        {
            break card;
        }
    };
    let yes = json!({ "values": [{ "id": "approval", "values": ["allow"] }] }).to_string();
    assert_eq!(s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&yes), &[]).await.0, 200);
    let said = text_of(&feed.until_bot_message().await.1);
    assert!(said.contains("permit: allowed"), "{said}");

    let new = json!({ "name": "Bakar", "prompt": reads, "schedule": { "type": "manual" }, "timezone": "UTC", "settings": { "reportOnly": true } }).to_string();
    let (status, text) = s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&new), &[]).await;
    assert_eq!(status, 200, "{text}");
    let other: Routine = serde_json::from_str(&text).unwrap();
    // A routine the person made to look reads them too. It may watch a page, which this one may not, but only as long
    // as it has read no connection (`look_reads`).
    for step in [reads.as_str(), reads_dia, "say \".\" permit WebFetch {\"url\": \"https://a.example/\"}"] {
        let said = run(&s, &other.id, step).await;
        assert!(said.contains("permit: allowed"), "{step}: {said}");
    }
    s.shutdown().await;
}

#[tokio::test]
async fn an_alert_the_person_closed_stays_closed_and_the_next_run_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let set = async |alerts: Value| {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "routine_alerts", "arguments": { "alerts": alerts, "quiet": true } } });
        let (_, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
        serde_json::from_str::<Value>(&text).unwrap()["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned()
    };
    let new = json!({ "name": "Takip", "prompt": "slowest say \"bakıldı\"", "schedule": { "type": "manual" }, "timezone": "UTC" }).to_string();
    let (status, text) = s.http("POST", &format!("/api/bots/{}/routines", row.bot.id), Some(&new), &[]).await;
    assert_eq!(status, 200, "{text}");
    let id = serde_json::from_str::<Routine>(&text).unwrap().id;
    s.http("POST", &format!("/api/routines/{id}/run"), None, &[]).await;
    for _ in 0..500 {
        let turn = s.app.hub.running_turn(&chat).await;
        if sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM routine_run_turns WHERE turn = ?)").bind(&turn).fetch_one(&s.app.hub.read).await.unwrap() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let soon = jiff::Timestamp::from_millisecond(server::now_ms() + 3_600_000).unwrap().to_string();
    let all = json!([
        { "key": "a", "title": "Ayşe cevap bekliyor", "source": "Ayşe'nin maili", "due": soon },
        { "key": "b", "title": "Bülten geldi" },
        { "key": "c", "title": "Teklif gecikti" },
    ]);
    let said = set(all.clone()).await;
    assert!(said.contains("3 open alert") && !said.contains("told"), "quiet sends no notice: {said}");
    let day: Today = get(&s, "/api/today").await;
    assert_eq!(day.alerts[0].source.as_deref(), Some("Ayşe'nin maili"));
    // An alert opens the chat the run wrote in, not the one the person last wrote in.
    let newer = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (status, text) = s.http("POST", &format!("/api/bots/{newer}/chats"), Some("{}"), &[]).await;
    assert_eq!(status, 200, "{text}");
    assert_eq!(get::<Today>(&s, "/api/today").await.alerts[0].chat.as_deref(), Some(chat.as_str()));

    let close = async |key: &str, unwanted: bool| s.http("POST", &format!("/api/routines/{id}/alerts/close"), Some(&json!({ "key": key, "unwanted": unwanted }).to_string()), &[]).await.0;
    assert_eq!((close("a", false).await, close("b", true).await), (204, 204));
    assert_eq!(close("a", false).await, 404, "closed already");
    let said = set(all).await;
    assert!(said.contains("1 open alert") && said.contains("2 left out"), "{said}");
    let day: Today = get(&s, "/api/today").await;
    assert_eq!(day.alerts.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(), ["c"]);

    // The next run is told what stands and what the person closed, each by its key.
    s.http("POST", &format!("/api/chats/{chat}/stop"), None, &[]).await;
    ended(&s, &id).await;
    let told = run(&s, &id, "recall").await;
    for line in ["[open] c: Teklif gecikti", "[closed, seen to] a: Ayşe cevap bekliyor", "[closed, the person wants none like it] b: Bülten geldi"] {
        assert!(told.contains(line), "{line} is not in: {told}");
    }
    s.shutdown().await;
}

/// A look goes over every chat and app, so more waits than the six a routine warns of; what had no room was lost, as the
/// next look reads only what came since.
#[tokio::test]
async fn it_keeps_more_open_matters_than_a_routine_does() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let owner = s.app.hub.chat(&chat).await.unwrap().unwrap().owner;
    switch(&s, true).await;
    let routine = get::<Vec<Routine>>(&s, "/api/routines").await.remove(0);
    let looking = get::<RoutineRuns>(&s, &format!("/api/routines/{}/runs", routine.id)).await.runs[0].chat.clone().unwrap();
    for _ in 0..500 {
        let turn = s.app.hub.running_turn(&looking).await;
        if sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM routine_run_turns WHERE turn = ?)").bind(&turn).fetch_one(&s.app.hub.read).await.unwrap() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: looking, bot: routine.bot.clone(), person: owner });
    let set = async |count: usize| {
        let alerts: Vec<Value> = (0..count).map(|i| json!({ "key": format!("k{i}"), "title": format!("İş {i}") })).collect();
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "routine_alerts", "arguments": { "alerts": alerts, "quiet": true } } });
        let (_, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
        serde_json::from_str::<Value>(&text).unwrap()["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned()
    };
    let said = set(50).await;
    assert!(said.contains("50 open alert"), "{said}");
    assert_eq!(get::<Today>(&s, "/api/today").await.alerts.len(), 50);
    let said = set(51).await;
    assert!(said.contains("At most 50") && said.contains("name the rest"), "{said}");
    assert_eq!(get::<Today>(&s, "/api/today").await.alerts.len(), 50, "a refused list leaves the one before it");
    end_first_look(&s, &routine.id).await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_refused_sign_in_is_told_without_calling_it_a_routine() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    s.chat().await;
    switch(&s, true).await;
    let id = get::<Vec<Routine>>(&s, "/api/routines").await[0].id.clone();
    end_first_look(&s, &id).await;

    let failing = json!({ "prompt": "say \".\" fail-saying: invalid api key" }).to_string();
    assert_eq!(s.http("PATCH", &format!("/api/routines/{id}"), Some(&failing), &[]).await.0, 200);
    let (status, text) = s.http("POST", &format!("/api/routines/{id}/run"), None, &[]).await;
    assert_eq!(status, 200, "{text}");
    let mut texts: Vec<String> = vec![];
    for _ in 0..500 {
        texts = sqlx::query_scalar("SELECT text FROM messages").fetch_all(&s.app.hub.read).await.unwrap();
        // The switch was turned on in Turkish, so the person is told in it.
        if let Some(told) = texts.iter().find(|t| t.contains("oturumu reddedildi")) {
            assert!(told.contains("işlerine bakamıyor") && !told.to_lowercase().contains("rutin"), "{told}");
            return s.shutdown().await;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the person was not told: {texts:?}");
}

#[tokio::test]
async fn looks_that_keep_failing_are_told_without_a_routine_s_name_or_page() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    s.chat().await;
    switch(&s, true).await;
    let id = get::<Vec<Routine>>(&s, "/api/routines").await[0].id.clone();
    end_first_look(&s, &id).await;

    assert_eq!(s.http("PATCH", &format!("/api/routines/{id}"), Some(&json!({ "prompt": "say \".\" fail" }).to_string()), &[]).await.0, 200);
    for _ in 0..3 {
        let (status, text) = s.http("POST", &format!("/api/routines/{id}/run"), None, &[]).await;
        assert_eq!(status, 200, "{text}");
        ended(&s, &id).await;
    }
    // That it keeps failing, then that there is a suggestion: neither calls it a routine, which no list shows.
    for said in ["bakışını tamamlayamadı", "bir öneri hazırladım"] {
        let mut told = None;
        for _ in 0..500 {
            told = sqlx::query_scalar::<_, String>("SELECT text FROM messages WHERE instr(text, ?) > 0").bind(said).fetch_optional(&s.app.hub.read).await.unwrap();
            if told.is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let told = told.unwrap_or_else(|| panic!("the person was not told: {said}"));
        assert!(!told.to_lowercase().contains("rutin") && !told.contains("İş takibi"), "{told}");
    }
    s.shutdown().await;
}
