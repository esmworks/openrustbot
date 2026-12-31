//! A bot's work on a task goes to review only when the commands its owner set pass; a failure sends the bot back a set
//! number of times and then waits for the person, whose own choice to move on is kept as one. The commands are the
//! project's code, so they reach none of the server's data and leave nothing running.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![cfg(target_os = "linux")]

mod common;

use common::*;
use protocol::{CheckState, CheckedBy, Task, TaskCheckRun, TaskCheckRuns, TaskChecksPage, TaskStatus, Tasks};
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

async fn call(s: &Server, method: &str, path: &str, body: Option<Value>) -> (u16, String) {
    s.http(method, path, body.map(|b| b.to_string()).as_deref(), &[]).await
}

/// The bot of a new chat, working in `project` with `rule` for its checks.
async fn worker(s: &Server, project: &Path, rule: Value) -> String {
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let (status, body) = call(s, "PATCH", &format!("/api/bots/{bot}"), Some(json!({ "projectDir": project.display().to_string() }))).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = call(s, "PUT", &format!("/api/bots/{bot}/checks"), Some(rule)).await;
    assert_eq!(status, 200, "{body}");
    bot
}

fn checks(commands: &[&str], fixes: u32) -> Value {
    json!({ "checks": commands.iter().map(|c| json!({ "command": c, "seconds": 20 })).collect::<Vec<_>>(), "totalSeconds": 60, "fixes": fixes })
}

async fn give(s: &Server, bot: &str, title: &str) -> Task {
    let (status, body) = call(s, "POST", "/api/tasks", Some(json!({ "title": title, "bot": bot }))).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn task(s: &Server, id: &str) -> Task {
    let (_, body) = call(s, "GET", "/api/tasks", None).await;
    serde_json::from_str::<Tasks>(&body).unwrap().tasks.into_iter().find(|t| t.id == id).unwrap()
}

async fn until(s: &Server, id: &str, what: &str, so: impl Fn(&Task) -> bool) -> Task {
    let mut last = None;
    for _ in 0..1000 {
        let t = task(s, id).await;
        if so(&t) {
            return t;
        }
        last = Some(t);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never {what}: {last:?}");
}

async fn settled(s: &Server, id: &str) -> Task {
    until(s, id, "settled", |t| t.status != TaskStatus::InProgress).await
}

async fn runs(s: &Server, id: &str) -> Vec<TaskCheckRun> {
    let (status, body) = call(s, "GET", &format!("/api/tasks/{id}/checks"), None).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<TaskCheckRuns>(&body).unwrap().runs
}

/// Passes from its `n`th run on.
fn passes_at(n: u32) -> String {
    format!("n=$(cat tries 2>/dev/null || echo 0); n=$((n+1)); echo $n > tries; echo run $n; [ $n -ge {n} ]")
}

#[tokio::test]
async fn a_failed_check_sends_the_bot_back_with_what_it_printed_until_it_passes() {
    let (dir, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let git = |args: &[&str]| assert!(std::process::Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).current_dir(&project).status().unwrap().success());
    git(&["init", "-q"]);
    std::fs::write(project.path().join(".gitignore"), "tries\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-q", "-m", "start"]);
    let s = Server::start(dir.path()).await;
    let bot = worker(&s, project.path(), checks(&["true", &passes_at(2)], 2)).await;
    let t = give(&s, &bot, "Düzelt").await;
    let done = settled(&s, &t.id).await;
    assert_eq!(done.status, TaskStatus::InReview);
    let runs = runs(&s, &t.id).await;
    assert_eq!(runs.iter().map(|r| (r.state, r.by, r.fix)).collect::<Vec<_>>(), [(CheckState::Passed, CheckedBy::Done, 1), (CheckState::Failed, CheckedBy::Done, 0)]);
    assert_eq!(runs[1].results.iter().map(|r| (r.code, r.output.as_str())).collect::<Vec<_>>(), [(Some(0), ""), (Some(1), "run 1")]);
    assert!(runs[0].base.as_deref().is_some_and(|b| b.len() == 40) && runs[0].changes.is_none(), "nothing was changed since the commit: {:?}", runs[0]);
    assert!(done.check.as_ref().unwrap().results.iter().all(|r| r.output.is_empty()), "what passed is kept with the run alone");
    // The script bot answers with what it was told.
    let told = &done.comments.last().unwrap().text;
    assert!(told.contains("did not pass its checks") && told.contains("run 1") && told.contains("ended with code 1"), "{told}");
    assert!(done.comments[0].text.contains("task_check"), "it knows of the checks from the start: {}", done.comments[0].text);

    // Changes not committed show in the digest, those in a file git does not know yet too.
    std::fs::write(project.path().join("new"), "one").unwrap();
    let digest = async || {
        assert_eq!(call(&s, "POST", &format!("/api/tasks/{}/checks", t.id), None).await.0, 200);
        assert_eq!(settled(&s, &t.id).await.status, TaskStatus::InReview);
        self::runs(&s, &t.id).await[0].changes.clone().unwrap()
    };
    let one = digest().await;
    std::fs::write(project.path().join("new"), "two").unwrap();
    assert_ne!(one, digest().await);
    s.shutdown().await;
}

#[tokio::test]
async fn work_that_never_passes_waits_for_the_person_and_only_they_move_it_on() {
    let (dir, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let s = Server::start(dir.path()).await;
    let bot = worker(&s, project.path(), checks(&["echo broken; exit 3", "touch never"], 1)).await;
    let t = give(&s, &bot, "Dene").await;
    let stuck = settled(&s, &t.id).await;
    assert_eq!(stuck.status, TaskStatus::Blocked);
    let last = stuck.check.clone().unwrap();
    assert_eq!((last.state, last.fix, last.results.len()), (CheckState::Failed, 1, 1), "{last:?}");
    assert_eq!((last.results[0].code, last.results[0].output.as_str()), (Some(3), "broken"), "the task shows what failed");
    assert!(!project.path().join("never").exists(), "what comes after a failure is not run");
    assert_eq!(runs(&s, &t.id).await.len(), 2);

    // A bot cannot talk its way past them.
    let caller = server::mcp::Caller { bot: bot.clone(), chat: stuck.chat.clone().unwrap(), person: s.app.owner.id.clone() };
    for to in ["in_review", "done"] {
        let refused = server::tools::call(&s.app, &caller, "task_update", json!({ "task": "#1", "status": to })).await.unwrap_err().to_string();
        assert!(refused.contains("checks"), "{refused}");
    }
    // Its own look at them says the same as the end of its turn would.
    let said = server::tools::call(&s.app, &caller, "task_check", json!({})).await.unwrap();
    assert!(said.contains("ended with code 3") && said.contains("broken"), "{said}");
    assert_eq!(runs(&s, &t.id).await[0].by, CheckedBy::Bot);
    assert_eq!(task(&s, &t.id).await.status, TaskStatus::Blocked, "asking for them moves no task");

    // The person's word is a new start for the bot's tries.
    let (status, body) = call(&s, "POST", &format!("/api/tasks/{}/comments", t.id), Some(json!({ "text": "bir daha" }))).await;
    assert_eq!(status, 200, "{body}");
    until(&s, &t.id, "tried again", |t| t.status == TaskStatus::Blocked && t.check.as_ref().is_some_and(|c| c.by == CheckedBy::Done && c.fix == 1)).await;
    assert_eq!(runs(&s, &t.id).await.len(), 5);

    let (status, body) = call(&s, "PATCH", &format!("/api/tasks/{}", t.id), Some(json!({ "status": "in_review" }))).await;
    assert_eq!(status, 200, "{body}");
    let moved = task(&s, &t.id).await;
    assert_eq!(moved.status, TaskStatus::InReview);
    assert!(moved.check.unwrap().overridden_at.is_some(), "it is kept that they had not passed");
    s.shutdown().await;
}

#[tokio::test]
async fn a_check_reads_none_of_the_servers_data_and_leaves_nothing_running() {
    let (dir, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let s = Server::start(dir.path()).await;
    let database = dir.path().join("openrustbot.sqlite");
    let peek = format!("env | cut -d= -f1 | sort > env; cat {} > /dev/null 2>&1 && exit 9; echo password=hunter2hunter2; true", database.display());
    let bot = worker(&s, project.path(), checks(&[&peek], 0)).await;
    let t = give(&s, &bot, "Bak").await;
    assert_eq!(settled(&s, &t.id).await.status, TaskStatus::InReview, "{:?}", runs(&s, &t.id).await);
    let kept = &runs(&s, &t.id).await[0].results[0].output;
    assert!(kept.contains("password") && !kept.contains("hunter2"), "{kept}");
    let env = std::fs::read_to_string(project.path().join("env")).unwrap();
    assert!(!env.contains("OPENRUSTBOT") && !env.contains("CARGO") && env.contains("PATH"), "{env}");

    // One that hangs is ended with what it started.
    let rule = json!({ "checks": [{ "command": "(sleep 3; touch late) & sleep 60", "seconds": 1 }], "totalSeconds": 60, "fixes": 0 });
    assert_eq!(call(&s, "PUT", &format!("/api/bots/{bot}/checks"), Some(rule)).await.0, 200);
    let t = give(&s, &bot, "As").await;
    let started = Instant::now();
    assert_eq!(settled(&s, &t.id).await.status, TaskStatus::Blocked);
    assert!(started.elapsed() < Duration::from_secs(10));
    let result = &runs(&s, &t.id).await[0].results[0];
    assert!(result.timed_out && result.code.is_none(), "{result:?}");
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert!(!project.path().join("late").exists());

    // The person stops one.
    let rule = json!({ "checks": [{ "command": "sleep 60", "seconds": 60 }], "totalSeconds": 60, "fixes": 3 });
    assert_eq!(call(&s, "PUT", &format!("/api/bots/{bot}/checks"), Some(rule)).await.0, 200);
    let t = give(&s, &bot, "Dur").await;
    let going = until(&s, &t.id, "checked", |t| t.check.as_ref().is_some_and(|c| c.state == CheckState::Running)).await;
    assert_eq!(call(&s, "POST", &format!("/api/chats/{}/stop", going.chat.unwrap()), None).await.0, 204);
    let stopped = settled(&s, &t.id).await;
    assert_eq!((stopped.status, stopped.check.unwrap().state), (TaskStatus::Blocked, CheckState::Stopped));
    s.shutdown().await;
}

#[tokio::test]
async fn checks_and_work_in_one_folder_take_turns() {
    let (dir, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let s = Server::start(dir.path()).await;
    // Fails when another one is at it.
    let alone = "[ ! -e busy ] || exit 7; touch busy; sleep 0.4; rm busy";
    let first = worker(&s, project.path(), checks(&[alone], 0)).await;
    let second = worker(&s, project.path(), checks(&[alone], 0)).await;
    let mut given = vec![];
    for (i, bot) in [&first, &second, &first, &second].into_iter().enumerate() {
        given.push(give(&s, bot, &format!("İş {i}")).await.id);
    }
    for id in given {
        assert_eq!(settled(&s, &id).await.status, TaskStatus::InReview, "{:?}", runs(&s, &id).await);
    }
    s.shutdown().await;
}

#[tokio::test]
async fn a_check_the_server_stopped_under_passes_nothing_and_runs_again() {
    let (dir, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let s = Server::start(dir.path()).await;
    // Hangs the first time only.
    let bot = worker(&s, project.path(), checks(&["[ -e seen ] || { touch seen; sleep 15; }"], 0)).await;
    let t = give(&s, &bot, "Yarım").await;
    for _ in 0..500 {
        if project.path().join("seen").exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    s.shutdown().await;
    let s = Server::start(dir.path()).await;
    let done = settled(&s, &t.id).await;
    assert_eq!(done.status, TaskStatus::InReview);
    assert_eq!(runs(&s, &t.id).await.iter().map(|r| r.state).collect::<Vec<_>>(), [CheckState::Passed, CheckState::CouldNotRun]);
    s.shutdown().await;
}

#[tokio::test]
async fn checks_need_a_project_folder_and_one_who_runs_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let path = format!("/api/bots/{bot}/checks");
    let (_, body) = call(&s, "GET", &path, None).await;
    let page: TaskChecksPage = serde_json::from_str(&body).unwrap();
    assert!(page.rule.checks.is_empty() && page.rule.fixes == 2 && page.why_not.is_some(), "off, with what is missing: {body}");
    let (status, body) = call(&s, "PUT", &path, Some(checks(&["true"], 0))).await;
    assert_eq!(status, 400, "{body}");
    // Without any, a task goes to review as ever, and there is nothing to run again.
    let t = give(&s, &bot, "Düz").await;
    let done = settled(&s, &t.id).await;
    assert!(done.status == TaskStatus::InReview && done.check.is_none());
    assert_eq!(call(&s, "POST", &format!("/api/tasks/{}/checks", t.id), None).await.0, 400);
    s.shutdown().await;
}
