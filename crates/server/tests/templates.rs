//! A whole team made from a file: what the file names and nothing else, once however often it is asked, and made of
//! ordinary bots, tasks and routines that wait for the person.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{ExportedTemplate, TaskStatus, TemplateEntry, TemplateMade, Templates};
use serde_json::{Value, json};
use sqlx::Connection;
use std::time::Duration;

async fn ask(s: &Server, method: &str, path: &str, body: Value) -> (u16, String) {
    let body = (!body.is_null()).then(|| body.to_string());
    s.http(method, path, body.as_deref(), &[]).await
}

async fn count(s: &Server, table: &str) -> i64 {
    sqlx::query_scalar(&format!("SELECT COUNT(*) FROM {table}")).fetch_one(&s.app.hub.read).await.unwrap()
}

/// How many bots, tasks, routines, groups and turns there are.
async fn counts(s: &Server) -> [i64; 5] {
    [count(s, "bots").await, count(s, "tasks").await, count(s, "routines").await, count(s, "groups").await, count(s, "turns").await]
}

fn software(run: &str) -> Value {
    json!({ "run": run, "params": [{ "key": "project", "value": "Mavi" }, { "key": "goal", "value": "a sign-in page" }], "timezone": "Europe/Istanbul" })
}

#[tokio::test]
async fn a_team_is_made_once_and_nothing_of_it_starts_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let before = counts(&s).await;
    let at = "/api/templates/software/instantiate";

    // Both answers of a request sent twice at once are the one team.
    let (one, two) = tokio::join!(ask(&s, "POST", at, software("first-run")), ask(&s, "POST", at, software("first-run")));
    assert_eq!((one.0, two.0), (200, 200), "{} {}", one.1, two.1);
    let made: TemplateMade = serde_json::from_str(&one.1).unwrap();
    let again: TemplateMade = serde_json::from_str(&two.1).unwrap();
    assert_eq!(made.bots.iter().map(|b| &b.id).collect::<Vec<_>>(), again.bots.iter().map(|b| &b.id).collect::<Vec<_>>());
    let after = counts(&s).await;
    assert_eq!([after[0] - before[0], after[1] - before[1], after[2] - before[2], after[3] - before[3], after[4] - before[4]], [4, 5, 1, 1, 0]);

    // Ordinary parts, with the answers in their words.
    let dev = made.bots.iter().find(|b| b.name == "Developer").unwrap();
    assert!(dev.group.is_some() && made.bots.iter().all(|b| b.group == dev.group));
    assert!(dev.instructions.as_deref().unwrap().contains("the project Mavi"));
    assert_eq!(dev.ask_rules, ["Bash(git push *)", "Bash(gh *)"]);
    assert!(dev.allow_rules.is_empty());
    let (_, skills) = ask(&s, "GET", &format!("/api/bots/{}/skills", dev.id), Value::Null).await;
    assert!(skills.contains("bug-hunt"), "{skills}");
    let (_, rule) = ask(&s, "GET", &format!("/api/bots/{}/delegation", dev.id), Value::Null).await;
    let rule: protocol::DelegationPage = serde_json::from_str(&rule).unwrap();
    let lead = made.bots.iter().find(|b| b.name == "Team Lead").unwrap();
    assert_eq!(rule.rule.escalate.unwrap().bot, lead.id);
    let routine = &made.routines[0];
    assert!(!routine.enabled && routine.timezone == "Europe/Istanbul" && routine.bot == lead.id && routine.prompt.contains("Mavi"));

    // The board shows the first thing first, and the tasks follow one another once the person begins it.
    let task = |list: &[protocol::Task], start: &str| list.iter().find(|t| t.title.starts_with(start)).unwrap().clone();
    let mut shown = made.tasks.clone();
    shown.sort_by(|a, b| a.position.total_cmp(&b.position));
    assert_eq!(shown.iter().map(|t| t.title.split(':').next().unwrap()).collect::<Vec<_>>(), ["a sign-in page", "Plan", "Build", "Review", "Try"]);
    let (plan, build) = (task(&made.tasks, "Plan"), task(&made.tasks, "Build"));
    assert_eq!((build.needs.clone(), build.parent.clone()), (vec![plan.id.clone()], plan.parent.clone()));
    assert!(made.tasks.iter().all(|t| t.status == TaskStatus::Todo && t.chat.is_none()));
    let (status, text) = ask(&s, "PATCH", &format!("/api/tasks/{}", plan.id), json!({ "status": "done" })).await;
    assert_eq!(status, 200, "{text}");
    for n in 0.. {
        let (_, all) = ask(&s, "GET", "/api/tasks", Value::Null).await;
        let all: protocol::Tasks = serde_json::from_str(&all).unwrap();
        if task(&all.tasks, "Build").chat.is_some() {
            assert!(task(&all.tasks, "Try").chat.is_none());
            break;
        }
        assert!(n < 500, "the next task did not begin");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // Another start of the same team is another team, in the group of that name.
    let (status, text) = ask(&s, "POST", at, software("second-run")).await;
    assert_eq!(status, 200, "{text}");
    let more = counts(&s).await;
    assert_eq!([more[0] - after[0], more[1] - after[1], more[3] - after[3]], [4, 5, 0]);
    // The same start cannot be turned to another team.
    assert_eq!(ask(&s, "POST", "/api/templates/household/instantiate", software("second-run")).await.0, 409);
    s.shutdown().await;
}

#[tokio::test]
async fn a_making_cut_short_goes_on_where_it_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let at = "/api/templates/software/instantiate";
    let (status, text) = ask(&s, "POST", at, software("cut-short")).await;
    assert_eq!(status, 200, "{text}");
    let made: TemplateMade = serde_json::from_str(&text).unwrap();
    let whole = counts(&s).await;

    // As if the server had stopped before the last bot's rules, its last tasks and its routine.
    let (_, _) = ask(&s, "DELETE", &format!("/api/routines/{}", made.routines[0].id), Value::Null).await;
    let last = made.tasks.last().unwrap();
    let (_, _) = ask(&s, "DELETE", &format!("/api/tasks/{}", last.id), Value::Null).await;
    let noted: String = sqlx::query_scalar("SELECT made FROM template_runs").fetch_one(&s.app.hub.read).await.unwrap();
    let mut noted: serde_json::Map<String, Value> = serde_json::from_str(&noted).unwrap();
    for part in ["done", "routine:status", "task:test", "order:test", "order:goal", "rules:tester", "handover:tester"] {
        assert!(noted.remove(part).is_some(), "{part}");
    }
    let mut db = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.path().join("openrustbot.sqlite").display())).await.unwrap();
    sqlx::query("UPDATE template_runs SET made = ?").bind(Value::Object(noted).to_string()).execute(&mut db).await.unwrap();

    // Asked again, even with other answers, it is the team that was begun.
    let mut other = software("cut-short");
    other["params"][0]["value"] = json!("Yellow");
    let (status, text) = ask(&s, "POST", at, other).await;
    assert_eq!(status, 200, "{text}");
    let again: TemplateMade = serde_json::from_str(&text).unwrap();
    assert_eq!(counts(&s).await, whole);
    assert_eq!(made.bots.iter().map(|b| &b.id).collect::<Vec<_>>(), again.bots.iter().map(|b| &b.id).collect::<Vec<_>>());
    assert!(again.routines[0].prompt.contains("Mavi"));
    assert_eq!(again.tasks.len(), 5);
    let goal = again.tasks.iter().find(|t| t.title == "a sign-in page").unwrap();
    assert_eq!(goal.needs, [again.tasks.iter().find(|t| t.title.starts_with("Try")).unwrap().id.clone()]);
    s.shutdown().await;
}

#[tokio::test]
async fn what_is_refused_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let before = counts(&s).await;
    let at = "/api/templates/software/instantiate";
    let mut unanswered = software("unanswered");
    unanswered["params"][1]["value"] = json!("  ");
    assert_eq!(ask(&s, "POST", at, unanswered).await.0, 400);
    let mut nowhere = software("no-such-zone");
    nowhere["timezone"] = json!("Mars/Base");
    assert_eq!(ask(&s, "POST", at, nowhere).await.0, 400);
    assert_eq!(ask(&s, "POST", at, software("x")).await.0, 400);
    assert_eq!(ask(&s, "POST", "/api/templates/none/instantiate", software("no-such-team")).await.0, 404);
    let rights = json!({ "version": 1, "name": "T", "agents": [{ "key": "a", "name": "A", "serverAdmin": ["repair"] }] });
    let (status, text) = ask(&s, "POST", "/api/templates", rights).await;
    assert!(status == 400 && text.contains("serverAdmin"), "{text}");
    assert_eq!(counts(&s).await, before);
    let (_, list) = ask(&s, "GET", "/api/templates", Value::Null).await;
    assert!(serde_json::from_str::<Templates>(&list).unwrap().templates.iter().all(|t| !t.own));
    s.shutdown().await;
}

#[tokio::test]
async fn a_team_written_out_is_the_same_team_elsewhere_without_what_belongs_here() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (_, text) = ask(&s, "POST", "/api/templates/software/instantiate", software("to-write-out")).await;
    let made: TemplateMade = serde_json::from_str(&text).unwrap();
    let dev = made.bots.iter().find(|b| b.name == "Developer").unwrap();
    let change = json!({ "allowRules": ["Bash(cargo test *)"], "approval": "ask" });
    assert_eq!(ask(&s, "PATCH", &format!("/api/bots/{}", dev.id), change).await.0, 200);
    let settings = json!({ "settings": { "hookSecret": "a-signing-secret", "carryReport": true } });
    let (status, text) = ask(&s, "PATCH", &format!("/api/routines/{}", made.routines[0].id), settings).await;
    assert_eq!(status, 200, "{text}");
    let bots: Vec<&String> = made.bots.iter().map(|b| &b.id).collect();
    let (status, text) = ask(&s, "POST", "/api/templates/export", json!({ "name": "Ours", "bots": bots, "routines": true, "tasks": true })).await;
    assert_eq!(status, 200, "{text}");
    let out: ExportedTemplate = serde_json::from_str(&text).unwrap();
    assert!(!text.contains("a-signing-secret") && !text.contains("cargo test *") && bots.iter().all(|id| !text.contains(id.as_str())), "{text}");
    assert_eq!(out.left.len(), 2, "{:?}", out.left);
    assert_eq!((out.template.agents.len(), out.template.tasks.len(), out.template.routines.len()), (4, 5, 1));

    // Another server takes the file as it is, and makes the team from it.
    let there_dir = tempfile::tempdir().unwrap();
    let there = Server::start(there_dir.path()).await;
    let (status, text) = ask(&there, "POST", "/api/templates", serde_json::to_value(&out.template).unwrap()).await;
    assert_eq!(status, 200, "{text}");
    let kept: TemplateEntry = serde_json::from_str(&text).unwrap();
    let (_, twice) = ask(&there, "POST", "/api/templates", serde_json::to_value(&out.template).unwrap()).await;
    assert_eq!(serde_json::from_str::<TemplateEntry>(&twice).unwrap().id, kept.id);
    let (status, text) = ask(&there, "POST", &format!("/api/templates/{}/instantiate", kept.id), json!({ "run": "over-there" })).await;
    assert_eq!(status, 200, "{text}");
    let copy: TemplateMade = serde_json::from_str(&text).unwrap();
    let dev = copy.bots.iter().find(|b| b.name == "Developer").unwrap();
    assert_eq!((dev.approval.as_deref(), dev.allow_rules.len(), dev.ask_rules.len()), (Some("ask"), 0, 2));
    assert_eq!(copy.tasks.iter().filter(|t| !t.needs.is_empty()).count(), 4);
    assert_eq!(ask(&there, "DELETE", &format!("/api/templates/{}", kept.id), Value::Null).await.0, 204);
    there.shutdown().await;
    s.shutdown().await;
}

#[tokio::test]
async fn a_second_yes_nobody_could_give_becomes_a_question_to_the_person() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let team = json!({ "version": 1, "name": "Careful", "agents": [{ "key": "payer", "name": "Payer", "gates": { "secondYes": ["Bash(pay *)"] } }] });
    let (status, text) = ask(&s, "POST", "/api/templates", team).await;
    assert_eq!(status, 200, "{text}");
    let kept: TemplateEntry = serde_json::from_str(&text).unwrap();
    let (status, text) = ask(&s, "POST", &format!("/api/templates/{}/instantiate", kept.id), json!({ "run": "careful-1" })).await;
    assert_eq!(status, 200, "{text}");
    let made: TemplateMade = serde_json::from_str(&text).unwrap();
    assert_eq!(made.bots[0].ask_rules, ["Bash(pay *)"]);
    assert!(made.notes.len() == 1 && made.notes[0].contains("Payer"), "{:?}", made.notes);
    s.shutdown().await;
}
