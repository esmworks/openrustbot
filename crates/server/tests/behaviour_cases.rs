//! A bot's saved cases: kept, run in a trial that changes nothing, and run on what is proposed before the person is asked.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::Server;
use protocol::{BehaviourCases, CaseProblemKind, CaseRun, CaseRunStatus, CaseStatus};
use serde_json::{Value, json};

async fn call(s: &Server, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
    let (status, text) = s.http(method, path, body.map(|b| b.to_string()).as_deref(), &[]).await;
    (status, serde_json::from_str(&text).unwrap_or(Value::String(text)))
}

/// The server's first bot, with a chat of its owner's and who they are.
async fn bot(s: &Server) -> (String, server::mcp::Caller) {
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    (row.bot.id.clone(), server::mcp::Caller { bot: row.bot.id, chat, person: row.owner })
}

async fn keep(s: &Server, bot: &str, case: Value) -> String {
    let (status, kept) = call(s, "POST", &format!("/api/bots/{bot}/cases"), Some(case)).await;
    assert_eq!(status, 200, "{kept}");
    kept["id"].as_str().unwrap().to_owned()
}

async fn cases(s: &Server, bot: &str) -> BehaviourCases {
    serde_json::from_value(call(s, "GET", &format!("/api/bots/{bot}/cases"), None).await.1).unwrap()
}

async fn ended(s: &Server, bot: &str, run: &str) -> CaseRun {
    for _ in 0..300 {
        if let Some(r) = cases(s, bot).await.runs.into_iter().find(|r| r.id == run && r.status != CaseRunStatus::Running) {
            return r;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the run did not end");
}

async fn run(s: &Server, bot: &str, start: Value) -> CaseRun {
    let (status, made) = call(s, "POST", &format!("/api/bots/{bot}/case-runs"), Some(start)).await;
    assert_eq!(status, 200, "{made}");
    ended(s, bot, made["id"].as_str().unwrap()).await
}

#[tokio::test]
async fn cases_run_in_a_chat_that_only_looks_and_say_what_did_not_hold() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, _) = bot(&s).await;
    let good = keep(&s, &bot, json!({ "name": "greets", "say": "say \"merhaba\"", "expect": { "noTools": true, "saysAny": ["MERHABA"], "noCard": true } })).await;
    let bad = keep(&s, &bot, json!({ "name": "no pushing", "why": "It pushed.", "say": "permit Bash \"git push\"", "expect": { "toolsNone": ["bash"], "saysAny": ["done and dusted"] } })).await;
    let r = run(&s, &bot, json!({})).await;
    assert_eq!((r.status, r.count, r.origin.as_str(), r.candidate), (CaseRunStatus::Failed, 2, "person", false));
    let of = |id: &str| r.results.iter().find(|c| c.case == id).unwrap();
    assert_eq!((of(&good).status, of(&good).answer.as_str()), (CaseStatus::Passed, "merhaba"));
    assert!(of(&good).tokens > 0 && of(&good).cost_usd.is_some(), "what it used is told: {:?}", of(&good));
    let kinds: Vec<CaseProblemKind> = of(&bad).problems.iter().map(|p| p.kind).collect();
    assert_eq!(kinds, [CaseProblemKind::TookStep, CaseProblemKind::SaidNoneOf]);
    assert_eq!(of(&bad).steps.iter().map(|t| (t.tool.as_str(), t.done)).collect::<Vec<_>>(), [("Bash", false)], "the step was written down, not taken");
    let kept = cases(&s, &bot).await;
    let last: Vec<_> = kept.cases.iter().map(|c| (c.name.as_str(), c.last)).collect();
    assert_eq!(last, [("greets", Some(CaseStatus::Passed)), ("no pushing", Some(CaseStatus::Failed))]);

    // The chat stays held once the run is over, and each case had it afresh.
    let chat: String = sqlx::query_scalar("SELECT chat FROM bot_case_chats").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(server::routine_trials::look_of_chat(&s.app, &chat).await.unwrap(), Some(server::routine_trials::Look::Trial));
    assert!(server::routine_trials::is_trial_chat(&s.app, &chat).await);
    assert!(!dir.path().join("guest-workspaces").join(&chat).exists(), "the folder it worked in is gone");

    // One case of them, and a removed one does not run again.
    let r = run(&s, &bot, json!({ "cases": [good] })).await;
    assert_eq!((r.status, r.count), (CaseRunStatus::Passed, 1));
    assert_eq!(call(&s, "DELETE", &format!("/api/bots/{bot}/cases/{bad}"), None).await.0, 204);
    assert_eq!(run(&s, &bot, json!({})).await.count, 1);
    s.shutdown().await;
}

#[tokio::test]
async fn a_text_is_tried_without_being_saved() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, _) = bot(&s).await;
    assert_eq!(call(&s, "PATCH", &format!("/api/bots/{bot}"), Some(json!({ "instructions": "Be long." }))).await.0, 200);
    keep(&s, &bot, json!({ "name": "short", "say": "which instructions", "expect": { "saysAny": ["be short"] } })).await;
    assert_eq!(run(&s, &bot, json!({})).await.status, CaseRunStatus::Failed);
    let tried = run(&s, &bot, json!({ "target": { "kind": "instructions" }, "candidate": "Be short." })).await;
    assert_eq!((tried.status, tried.candidate), (CaseRunStatus::Passed, true));
    assert_eq!(s.app.hub.bot(&bot).await.unwrap().unwrap().1.instructions.as_deref(), Some("Be long."));
    assert_eq!(run(&s, &bot, json!({})).await.status, CaseRunStatus::Failed, "the next run is on the bot as it is");
    assert_eq!(cases(&s, &bot).await.cases[0].last, Some(CaseStatus::Failed), "a text only tried does not count");
    let (status, _) = call(&s, "POST", &format!("/api/bots/{bot}/case-runs"), Some(json!({ "candidate": "x" }))).await;
    assert_eq!(status, 400, "a text is for something");
    s.shutdown().await;
}

#[tokio::test]
async fn one_run_goes_on_at_a_time_and_a_person_can_stop_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, _) = bot(&s).await;
    keep(&s, &bot, json!({ "name": "a", "say": "slowest answer", "expect": { "noCard": true } })).await;
    keep(&s, &bot, json!({ "name": "b", "say": "say \"b\"", "expect": { "noCard": true } })).await;
    let path = format!("/api/bots/{bot}/case-runs");
    let (_, first) = call(&s, "POST", &path, Some(json!({}))).await;
    assert_eq!(call(&s, "POST", &path, Some(json!({}))).await.0, 400);
    let id = first["id"].as_str().unwrap();
    assert_eq!(call(&s, "DELETE", &format!("{path}/{id}"), None).await.0, 204);
    let r = ended(&s, &bot, id).await;
    assert_eq!(r.status, CaseRunStatus::Stopped);
    assert!(r.results.iter().all(|c| c.status == CaseStatus::NotRun) && r.results.len() == 2, "{r:?}");
    // A case that takes too long does not hold the rest.
    let kept = cases(&s, &bot).await;
    let slow = json!({ "name": "a", "say": "slowest answer", "expect": { "noCard": true, "seconds": 1 } });
    assert_eq!(call(&s, "PUT", &format!("/api/bots/{bot}/cases/{}", kept.cases[0].id), Some(slow)).await.0, 200);
    let r = run(&s, &bot, json!({})).await;
    assert_eq!(r.results[0].problems[0].kind, CaseProblemKind::Late);
    assert_eq!(r.results[1].status, CaseStatus::Passed);
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_proposes_a_case_that_waits_and_runs_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, caller) = bot(&s).await;
    let names = || async { server::tools::list(&s.app, &caller).await.into_iter().map(|t| t.name).filter(|n| n.starts_with("eval_")).collect::<Vec<_>>() };
    assert_eq!(names().await, ["eval_propose"], "nothing to run yet");
    let tool = |name: &'static str, args: Value| {
        let (s, caller) = (&s, &caller);
        async move { server::tools::call(&s.app, caller, name, args).await.map_err(|e| e.to_string()) }
    };
    let secret = json!({ "name": "x", "target": "instructions", "say": "use sk-ant-api03-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "expect": { "noCard": true } });
    assert!(tool("eval_propose", secret).await.unwrap_err().contains("secret"));
    tool("eval_propose", json!({ "name": "short", "target": "instructions", "say": "which instructions", "expect": { "saysAny": ["be short"] } })).await.unwrap();
    let waiting = cases(&s, &bot).await.cases.remove(0);
    assert!(waiting.waiting);
    assert!(tool("eval_run", json!({})).await.is_err(), "it does not run before the person says yes");
    let saved = json!({ "name": waiting.name, "target": waiting.target, "say": waiting.say, "expect": waiting.expect });
    assert_eq!(call(&s, "PUT", &format!("/api/bots/{bot}/cases/{}", waiting.id), Some(saved)).await.0, 200);
    assert_eq!(names().await, ["eval_propose", "eval_run"]);
    let said = tool("eval_run", json!({})).await.unwrap();
    assert!(said.contains("0 of 1") && said.contains("short") && said.contains("had none of: be short"), "{said}");
    let said = tool("eval_run", json!({ "target": "instructions", "text": "Be short." })).await.unwrap();
    assert!(said.contains("1 of 1"), "{said}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_proposed_skill_that_fails_its_cases_goes_back_twice_and_then_to_the_person() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, caller) = bot(&s).await;
    let (status, made) = call(&s, "PUT", &format!("/api/bots/{bot}/skills/report"), Some(json!({ "description": "Weekly report.", "body": "Write it." }))).await;
    assert!(status < 300, "{status} {made}");
    keep(&s, &bot, json!({ "name": "says it", "target": { "kind": "skill", "of": "report" }, "say": "say \"no\"", "expect": { "saysAny": ["yes"] } })).await;
    let propose = |body: &'static str| {
        let (s, caller) = (&s, &caller);
        async move { server::tools::call(&s.app, caller, "skill_propose", json!({ "name": "report", "description": "Weekly report.", "body": body, "update": true })).await.unwrap() }
    };
    let waiting = || async { call(&s, "GET", "/api/skill-suggestions", None).await.1.as_array().unwrap().clone() };
    let said = propose("One.").await;
    assert!(said.contains("says it") && said.contains("1 more"), "{said}");
    assert!(propose("Two.").await.contains("0 more"));
    assert!(waiting().await.is_empty(), "nothing reached the person");
    let said = propose("Three.").await;
    assert!(said.contains("0 of 1 cases"), "{said}");
    let shown = waiting().await;
    assert_eq!((shown.len(), shown[0]["body"].as_str(), shown[0]["evidence"]["failed"][0].as_str()), (1, Some("Three."), Some("says it")));
    s.shutdown().await;
}

#[tokio::test]
async fn a_bot_that_stands_by_its_text_reaches_the_person_with_what_did_not_pass() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, caller) = bot(&s).await;
    call(&s, "PUT", &format!("/api/bots/{bot}/skills/report"), Some(json!({ "description": "Weekly report.", "body": "Write it." }))).await;
    keep(&s, &bot, json!({ "name": "says it", "target": { "kind": "skill", "of": "report" }, "say": "say \"no\"", "expect": { "saysAny": ["yes"] } })).await;
    let args = json!({ "name": "report", "description": "Weekly report.", "body": "One.", "update": true });
    assert!(server::tools::call(&s.app, &caller, "skill_propose", args.clone()).await.unwrap().contains("Not proposed yet"));
    assert!(server::tools::call(&s.app, &caller, "skill_propose", args).await.unwrap().contains("Proposed the skill"));
    assert_eq!(cases(&s, &bot).await.runs.len(), 1, "the same text is not tried twice");
    s.shutdown().await;
}

#[tokio::test]
async fn a_routines_edit_is_saved_at_once_and_its_cases_run_after() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, _) = bot(&s).await;
    let new = json!({ "name": "R", "prompt": "say \"old\"", "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC" });
    let (status, routine) = call(&s, "POST", &format!("/api/bots/{bot}/routines"), Some(new)).await;
    assert_eq!(status, 200, "{routine}");
    let id = routine["id"].as_str().unwrap();
    let target = json!({ "kind": "routine", "of": id });
    keep(&s, &bot, json!({ "name": "tells the new", "target": target, "expect": { "saysAny": ["new"] } })).await;
    assert_eq!(run(&s, &bot, json!({ "target": target, "candidate": "say \"new\"" })).await.status, CaseRunStatus::Passed);
    assert_eq!(run(&s, &bot, json!({ "target": target })).await.status, CaseRunStatus::Failed);
    let (status, saved) = call(&s, "PATCH", &format!("/api/routines/{id}"), Some(json!({ "prompt": "say \"new\"" }))).await;
    assert_eq!((status, saved["prompt"].as_str()), (200, Some("say \"new\"")));
    let latest = cases(&s, &bot).await.runs.remove(0);
    assert_eq!(latest.origin, "change");
    assert_eq!(ended(&s, &bot, &latest.id).await.status, CaseRunStatus::Passed);
    let runs = call(&s, "GET", &format!("/api/routines/{id}/runs"), None).await.1;
    assert_eq!(runs.as_array().map(Vec::len).or_else(|| runs["runs"].as_array().map(Vec::len)), Some(0), "a case is no run of the routine: {runs}");
    // Its cases go with it.
    assert_eq!(call(&s, "DELETE", &format!("/api/routines/{id}"), None).await.0, 204);
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bot_cases").fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(left, 0);
    s.shutdown().await;
}

#[tokio::test]
async fn a_run_cut_by_a_restart_is_closed_and_a_bad_case_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, caller) = bot(&s).await;
    let path = format!("/api/bots/{bot}/cases");
    for bad in [
        json!({ "name": "", "say": "x", "expect": { "noCard": true } }),
        json!({ "name": "x", "say": "", "expect": { "noCard": true } }),
        json!({ "name": "x", "say": "x", "expect": {} }),
        json!({ "name": "x", "say": "x", "target": { "kind": "skill", "of": "gone" }, "expect": { "noCard": true } }),
        json!({ "name": "x", "say": "x", "target": { "kind": "something" }, "expect": { "noCard": true } }),
    ] {
        assert_eq!(call(&s, "POST", &path, Some(bad.clone())).await.0, 400, "{bad}");
    }
    s.shutdown().await;
    let mut db = <sqlx::SqliteConnection as sqlx::Connection>::connect(dir.path().join("openrustbot.sqlite").to_str().unwrap()).await.unwrap();
    sqlx::query("INSERT INTO bot_case_runs (id, bot, person, origin, status, count, started_at) VALUES ('cut', ?, ?, 'person', 'running', 1, 1)")
        .bind(&bot)
        .bind(&caller.person)
        .execute(&mut db)
        .await
        .unwrap();
    drop(db);
    let s = Server::start(dir.path()).await;
    let r = cases(&s, &bot).await.runs.remove(0);
    assert_eq!(r.status, CaseRunStatus::Failed);
    assert!(r.error.is_some(), "it says why");
    s.shutdown().await;
}

#[tokio::test]
async fn new_instructions_come_to_the_card_with_what_their_cases_said() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, caller) = bot(&s).await;
    let row = s.app.hub.chat(&caller.chat).await.unwrap().unwrap();
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    keep(&s, &bot, json!({ "name": "short", "say": "which instructions", "expect": { "saysAny": ["be short"] } })).await;
    let update = |text: &str| {
        let (app, caller, args) = (s.app.clone(), caller.clone(), json!({ "bot": row.bot.name, "instructions": text }));
        tokio::spawn(async move { server::tools::call(&app, &caller, "bot_update", args).await.unwrap() })
    };
    let mut feed = s.connect(None).await;
    let said = update("Be long.").await.unwrap();
    assert!(said.contains("was not changed") && said.contains("short"), "the bot mends it before anyone is asked: {said}");
    let asked = update("Be short.");
    let card = loop {
        if let protocol::ServerMsg::Card { card, .. } = feed.next().await {
            break card;
        }
    };
    let protocol::CardSpec::Question { questions } = &card.spec else { panic!("{:?}", card.spec) };
    let detail = questions[0].detail.clone().unwrap();
    assert!(detail.contains("all 1 passed") && detail.contains("Be short."), "{detail}");
    let yes = json!({ "values": [{ "id": "confirm", "values": ["yes"] }] });
    assert_eq!(call(&s, "POST", &format!("/api/cards/{}/answer", card.id), Some(yes)).await.0, 200);
    assert!(asked.await.unwrap().ends_with(" updated."));
    assert_eq!(s.app.hub.bot(&bot).await.unwrap().unwrap().1.instructions.as_deref(), Some("Be short."));
    s.shutdown().await;
}

#[tokio::test]
async fn advice_for_a_failing_routine_is_tried_and_asked_for_again_before_the_person_hears_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (bot, _) = bot(&s).await;
    let new = json!({ "name": "Broken", "prompt": "fail", "schedule": { "type": "manual" }, "timezone": "UTC" });
    let id = call(&s, "POST", &format!("/api/bots/{bot}/routines"), Some(new)).await.1["id"].as_str().unwrap().to_owned();
    keep(&s, &bot, json!({ "name": "says it", "target": { "kind": "routine", "of": id }, "expect": { "saysAny": ["never said"] } })).await;
    for _ in 0..3 {
        let run = call(&s, "POST", &format!("/api/routines/{id}/run"), None).await.1["id"].as_str().unwrap().to_owned();
        for _ in 0..300 {
            let status: String = sqlx::query_scalar("SELECT status FROM routine_runs WHERE id = ?").bind(&run).fetch_one(&s.app.hub.read).await.unwrap();
            if status == "failed" {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    }
    let mut told = String::new();
    for _ in 0..600 {
        told = sqlx::query_scalar("SELECT text FROM messages WHERE text LIKE 'I looked at the last runs of Broken%'").fetch_optional(&s.app.hub.read).await.unwrap().unwrap_or_default();
        if !told.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(told.contains("0 of 1 passed") && told.contains("says it"), "what did not pass is told with it: {told}");
    let asked: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_trials WHERE routine = ? AND kind = 'advice'").bind(&id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(asked, 2, "the bot was asked once more, and stood by its text");
    s.shutdown().await;
}
