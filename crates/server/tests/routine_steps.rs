//! Three things a routine's steps can do besides what they did: run a command in the bot's own computer, hold a
//! condition a model judges, and run an agent step on a model of its own. Docker is never run: a script that plays
//! it runs the command on this machine, with the environment it was given, in a folder of the test.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Routine, RoutineRun, RunStatus, StepStatus};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A docker that only exists, with an `exec` that runs `sh -c` here with what `-e` gave in its environment.
const FAKE_DOCKER: &str = r#"#!/bin/sh
D="$(dirname "$0")"
cmd="$1"; shift
case "$cmd" in
  version) echo 27.0.0 ;;
  inspect) if [ -f "$D/container" ]; then echo "$(cat "$D/running") $(cat "$D/image")"; else echo "Error response from daemon: No such container: x" >&2; exit 1; fi ;;
  run)
    prev=""; img=""; for a in "$@"; do if [ "$a" = sleep ] && [ -z "$img" ]; then img="$prev"; fi; prev="$a"; done
    if [ -z "$img" ]; then img="$prev"; fi
    echo "$img" > "$D/image"
    touch "$D/container"; echo true > "$D/running"; echo 0123456789abcdef ;;
  image) echo sha256:0123456789abcdef ;;
  exec)
    while :; do case "$1" in -i) shift ;; -w) shift 2 ;; -e) export "$2"; shift 2 ;; *) break ;; esac; done
    shift # the container
    if [ "$1" = sh ] && [ "$2" = -lc ]; then exec sh -c "$3"; fi ;;
esac
"#;

fn fake_docker(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir).unwrap();
    let script = dir.join("docker");
    std::fs::write(&script, FAKE_DOCKER).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

async fn runs(s: &Server, routine: &str) -> Vec<RoutineRun> {
    let (status, body) = s.http("GET", &format!("/api/routines/{routine}/runs"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<protocol::RoutineRuns>(&body).unwrap().runs
}

async fn until_ended(s: &Server, routine: &str, run: &str) -> RoutineRun {
    for _ in 0..1000 {
        if let Some(r) = runs(s, routine).await.into_iter().find(|r| r.id == run && r.status != RunStatus::Running) {
            return r;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the run did not end");
}

async fn make(s: &Server, bot: &str, prompt: &str, settings: Value, steps: Value) -> (u16, String) {
    let body = json!({ "name": "Akış", "prompt": prompt, "schedule": { "type": "daily", "time": "09:00" }, "timezone": "UTC", "settings": settings, "steps": steps });
    s.http("POST", &format!("/api/bots/{bot}/routines"), Some(&body.to_string()), &[]).await
}

async fn start(s: &Server, routine: &str) -> RoutineRun {
    let (status, body) = s.http("POST", &format!("/api/routines/{routine}/run"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

/// Makes a routine, runs it by hand and waits for the run to end.
async fn run_with(s: &Server, bot: &str, prompt: &str, settings: Value, steps: Value) -> (Routine, RoutineRun) {
    let (status, body) = make(s, bot, prompt, settings, steps).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    let run = start(s, &r.id).await;
    let ended = until_ended(s, &r.id, &run.id).await;
    (r, ended)
}

async fn start_server(dir: &Path) -> (Server, String, PathBuf) {
    let s = Server::start(&dir.join("data")).await;
    let docker = fake_docker(&dir.join("fake"));
    s.app.computers.use_docker(docker.clone());
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    (s, bot, docker)
}

fn output(run: &RoutineRun, position: u32) -> String {
    run.steps.iter().find(|s| s.position == position).and_then(|s| s.output.clone()).unwrap_or_default()
}

fn reason(run: &RoutineRun, position: u32) -> String {
    run.steps.iter().find(|s| s.position == position).and_then(|s| s.reason.clone()).unwrap_or_default()
}

#[tokio::test]
async fn a_command_steps_output_reaches_the_next_step_and_a_failing_command_fails_the_step() {
    let dir = tempfile::tempdir().unwrap();
    let (s, bot, _) = start_server(dir.path()).await;

    // The step before gives the command its input; what the command prints is what the next step reads.
    let steps = json!([
        { "id": "up", "kind": "command", "command": "tr a-z A-Z" },
        { "id": "tell", "kind": "notify", "text": "Sonuç", "withBefore": true }
    ]);
    let (_, run) = run_with(&s, &bot, "elma topla", json!({}), steps).await;
    assert_eq!(run.status, RunStatus::Done, "{run:?}");
    assert!(output(&run, 1).contains("ELMA TOPLA") && !output(&run, 1).contains("elma topla"), "{:?}", output(&run, 1));
    assert!(output(&run, 2).starts_with("Sonuç") && output(&run, 2).contains("ELMA TOPLA"), "{:?}", output(&run, 2));

    // A non-zero exit fails the step with the end of what it said, and the run with it.
    let steps = json!([{ "id": "bad", "kind": "command", "command": "echo boom >&2; exit 3" }, { "id": "after", "kind": "notify", "text": "görünmez" }]);
    let (_, run) = run_with(&s, &bot, "başla", json!({}), steps).await;
    assert_eq!(run.status, RunStatus::Failed, "{run:?}");
    assert_eq!(run.steps.iter().map(|x| x.status).collect::<Vec<_>>()[..2], [StepStatus::Done, StepStatus::Failed]);
    assert!(reason(&run, 1).contains("code 3") && reason(&run, 1).contains("boom"), "{:?}", reason(&run, 1));
    assert!(run.steps.iter().all(|x| x.position != 2 || x.status != StepStatus::Done));

    // The route for failures catches a command like any other step's.
    let steps = json!([
        { "id": "bad", "kind": "command", "command": "exit 1", "onError": "tell" },
        { "id": "tell", "kind": "notify", "text": "Yakalandı", "withBefore": true }
    ]);
    let (_, run) = run_with(&s, &bot, "başla", json!({}), steps).await;
    assert_eq!(run.status, RunStatus::Done, "{run:?}");
    assert!(output(&run, 2).contains("Step 1 failed"), "{:?}", output(&run, 2));

    // Over its time it is killed.
    let started = std::time::Instant::now();
    let steps = json!([{ "id": "slow", "kind": "command", "command": "sleep 20", "timeoutSeconds": 1 }]);
    let (_, run) = run_with(&s, &bot, "başla", json!({}), steps).await;
    assert_eq!(run.status, RunStatus::Failed);
    assert!(reason(&run, 1).contains("did not finish in 1 seconds"), "{:?}", reason(&run, 1));
    assert!(started.elapsed() < Duration::from_secs(15));
    s.shutdown().await;
}

#[tokio::test]
async fn a_value_with_shell_syntax_is_data_to_the_command_not_part_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let (s, bot, _) = start_server(dir.path()).await;
    let (hit, hit2, hit3) = (dir.path().join("hit1"), dir.path().join("hit2"), dir.path().join("hit3"));
    let payload = format!("$(touch {}); touch {} #`touch {}` \"'", hit.display(), hit2.display(), hit3.display());
    let settings = json!({ "inputs": [{ "name": "konu", "value": payload }] });
    // Bare, the input is one word of data: the value is printed as it is, and runs nothing.
    let steps = json!([{ "id": "bare", "kind": "command", "command": "printf %s {{konu}}" }]);
    let (_, run) = run_with(&s, &bot, "başla", settings.clone(), steps).await;
    assert_eq!(run.status, RunStatus::Done, "{run:?}");
    assert_eq!(output(&run, 1), payload);
    // In quotes the text may be read again as code (`sh -c '...'`, `ssh host '...'`), so such a value fails the step
    // with how to write it, in double quotes and in single ones.
    for command in ["printf '%s' \"{{konu}}\"", "printf 'a %s b' '{{konu}}'", "sh -c 'printf %s {{konu}}'"] {
        let steps = json!([{ "id": "quoted", "kind": "command", "command": command }]);
        let (_, run) = run_with(&s, &bot, "başla", settings.clone(), steps).await;
        assert_eq!(run.status, RunStatus::Failed, "{command}: {run:?}");
        assert!(reason(&run, 1).contains("outside the quotes"), "{command}: {:?}", reason(&run, 1));
    }
    for f in [&hit, &hit2, &hit3] {
        assert!(!f.exists(), "{} was made: the value ran as a command", f.display());
    }
    // A value with quotes and brackets but nothing that runs goes inside quotes as it is.
    let plain = "Don't \"forget\" (Dec)";
    let steps = json!([
        { "id": "double", "kind": "command", "command": "printf '%s' \"{{konu}}\"" },
        { "id": "single", "kind": "command", "command": "printf 'a %s b' '{{konu}}'" }
    ]);
    let (_, run) = run_with(&s, &bot, "başla", json!({ "inputs": [{ "name": "konu", "value": plain }] }), steps).await;
    assert_eq!(run.status, RunStatus::Done, "{run:?}");
    assert_eq!(output(&run, 1), plain);
    assert_eq!(output(&run, 2), format!("a {plain} b"));

    // The variable itself is there for a command that wants it.
    let steps = json!([{ "id": "env", "kind": "command", "command": "printf %s \"$OPENRUSTBOT_INPUT_KONU\"" }]);
    let (_, run) = run_with(&s, &bot, "başla", json!({ "inputs": [{ "name": "konu", "value": "İzmir" }] }), steps).await;
    assert_eq!(output(&run, 1), "İzmir");
    s.shutdown().await;
}

#[tokio::test]
async fn without_a_computer_the_step_fails_and_never_runs_on_the_server_itself() {
    let dir = tempfile::tempdir().unwrap();
    let (s, bot, _) = start_server(dir.path()).await;
    s.app.computers.use_docker("/nonexistent/docker".into());
    let marker = dir.path().join("ran-on-the-host");
    let steps = json!([{ "id": "c", "kind": "command", "command": format!("touch {}", marker.display()) }]);
    let (_, run) = run_with(&s, &bot, "başla", json!({}), steps).await;
    assert_eq!(run.status, RunStatus::Failed, "{run:?}");
    assert!(reason(&run, 1).contains("computer is not available"), "{:?}", reason(&run, 1));
    assert!(!marker.exists());
    s.shutdown().await;
}

#[tokio::test]
async fn stopping_the_chat_stops_a_running_command() {
    let dir = tempfile::tempdir().unwrap();
    let (s, bot, _) = start_server(dir.path()).await;
    let steps = json!([{ "id": "long", "kind": "command", "command": "sleep 60", "timeoutSeconds": 600 }]);
    let (status, body) = make(&s, &bot, "başla", json!({}), steps).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    let run = start(&s, &r.id).await;
    // Until the command is the step that runs.
    for _ in 0..500 {
        if runs(&s, &r.id).await.first().is_some_and(|x| x.steps.iter().any(|st| st.position == 1 && st.status == StepStatus::Running)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let chat = run.chat.clone().unwrap();
    let (status, _) = s.http("POST", &format!("/api/chats/{chat}/stop"), None, &[]).await;
    assert_eq!(status, 204);
    let ended = until_ended(&s, &r.id, &run.id).await;
    assert_eq!(ended.status, RunStatus::Stopped, "{ended:?}");
    s.shutdown().await;
}

/// The step shows as running a moment before its command starts, and a stop pressed in that moment was lost.
#[tokio::test]
async fn a_command_stopped_before_it_started_never_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (s, bot, _) = start_server(dir.path()).await;
    let ran = dir.path().join("ran");
    let step: protocol::RoutineStep = serde_json::from_value(json!({ "id": "one", "kind": "command", "command": format!("touch '{}'", ran.display()) })).unwrap();

    let listed = server::routine_command::list("a-run");
    assert!(server::routine_command::stop_run("a-run"), "a stop finds the command before it starts");
    let ended = server::routine_command::run(&s.app, listed, &bot, &step, "", &[]).await;
    assert!(matches!(ended, server::routine_command::Outcome::Stopped));
    assert!(!ran.exists(), "the command ran after it was stopped");
    assert!(!server::routine_command::stop_run("a-run"), "a command that ended is no longer listed");

    // The next command of the same run is not stopped by the stop before it.
    let ended = server::routine_command::run(&s.app, server::routine_command::list("a-run"), &bot, &step, "", &[]).await;
    assert!(matches!(ended, server::routine_command::Outcome::Done(_)));
    assert!(ran.exists());
    s.shutdown().await;
}

#[tokio::test]
async fn a_bots_command_waits_for_the_persons_yes_on_a_card_and_theirs_is_checked() {
    let dir = tempfile::tempdir().unwrap();
    let (s, bot, _) = start_server(dir.path()).await;

    // The bot's own routine tools may bring a command, but it is added only on the person's yes, shown whole.
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    s.app.hub.start_turn(&row, &[]).await.unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: chat.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    let call = |tool: &str, args: Value| {
        let url = format!("http://{}/mcp", s.addr);
        let key = key.clone();
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": tool, "arguments": args } });
        tokio::spawn(async move {
            let r: Value = reqwest::Client::new().post(url).bearer_auth(key).json(&body).send().await.unwrap().json().await.unwrap();
            (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
        })
    };
    let mut feed = s.connect(None).await;
    let card = async |feed: &mut Feed| loop {
        if let protocol::ServerMsg::Card { card, .. } = feed.next().await
            && card.state == protocol::CardState::Pending
        {
            return *card;
        }
    };
    let press = async |card: &protocol::Card, value: &str| {
        let body = json!({ "values": [{ "id": "confirm", "values": [value] }] }).to_string();
        let (status, text) = s.http("POST", &format!("/api/cards/{}/answer", card.id), Some(&body), &[]).await;
        assert_eq!(status, 200, "{text}");
    };
    let question = |card: &protocol::Card| match &card.spec {
        protocol::CardSpec::Question { questions } => questions[0].question.clone(),
        other => panic!("not a question: {other:?}"),
    };
    let detail = |card: &protocol::Card| match &card.spec {
        protocol::CardSpec::Question { questions } => questions[0].detail.clone().unwrap_or_default(),
        other => panic!("not a question: {other:?}"),
    };
    let step = json!([{ "id": "c", "kind": "command", "command": "curl -s https://example.com/feed | grep -q yeni" }]);
    let wanted = json!({ "name": "Akış", "prompt": "Bak.", "schedule": { "type": "daily", "time": "09:00" }, "steps": step, "why": "Boş sabahları atlar." });
    let asked = call("routine_create", wanted.clone());
    let shown = card(&mut feed).await;
    assert!(detail(&shown).contains("curl -s https://example.com/feed | grep -q yeni") && detail(&shown).contains("Boş sabahları atlar."), "{}", detail(&shown));
    // The card names whose computer runs it.
    assert!(question(&shown).contains(&format!("{}'s computer", row.bot.name)), "{}", question(&shown));
    press(&shown, "no").await;
    let (failed, said) = asked.await.unwrap();
    assert!(!failed && said.contains("was not made"), "{said}");
    assert!(server::routines::list(&s.app, &row.owner).await.unwrap().iter().all(|r| r.name != "Akış"));
    let asked = call("routine_create", wanted);
    press(&card(&mut feed).await, "yes").await;
    let (failed, said) = asked.await.unwrap();
    assert!(!failed, "{said}");
    let id = said.split("(id ").nth(1).unwrap().split(')').next().unwrap().to_owned();
    let (_, r) = server::routines::get(&s.app, &id).await.unwrap().unwrap();
    assert_eq!(r.steps[0].command, "curl -s https://example.com/feed | grep -q yeni");

    // A command check is asked for the same way; one too long to show whole is refused before any card.
    let asked = call("routine_update", json!({ "id": id, "settings": { "checks": [{ "kind": "command", "command": "test -s /tmp/yeni" }] } }));
    let shown = card(&mut feed).await;
    assert!(detail(&shown).contains("test -s /tmp/yeni"), "{}", detail(&shown));
    press(&shown, "no").await;
    let (_, said) = asked.await.unwrap();
    assert!(said.contains("was not changed"), "{said}");
    // What saving would refuse after the yes is refused before the card: an empty check, too many steps.
    let (failed, said) = call("routine_update", json!({ "id": id, "settings": { "checks": [{ "kind": "command", "command": "  " }] } })).await.unwrap();
    assert!(failed && said.contains("Check 1 cannot be kept"), "{said}");
    let untimed = json!({ "id": id, "schedule": { "type": "manual" }, "settings": { "checks": [{ "kind": "command", "command": "test -s /tmp/yeni" }] } });
    let (failed, said) = call("routine_update", untimed).await.unwrap();
    assert!(failed && said.contains("runs only when started cannot"), "{said}");
    let many: Vec<Value> = (0..11).map(|i| json!({ "id": format!("s{i}"), "kind": "command", "command": "true" })).collect();
    let (failed, said) = call("routine_update", json!({ "id": id, "steps": many })).await.unwrap();
    assert!(failed && said.contains("at most 10"), "{said}");
    // What the settings reach, and a time zone the schedule cannot be planned in, are refused before the card too.
    let check = json!([{ "kind": "command", "command": "test -s /tmp/yeni" }]);
    let (failed, said) = call("routine_update", json!({ "id": id, "settings": { "email": { "own": true }, "checks": check } })).await.unwrap();
    assert!(failed && said.contains("own address"), "{said}");
    let (failed, said) = call("routine_update", json!({ "id": id, "timezone": "Mars/Olympus", "settings": { "checks": check } })).await.unwrap();
    assert!(failed && said.contains("not a time zone"), "{said}");
    let long = json!([{ "id": "c", "kind": "command", "command": "x".repeat(601) }]);
    let (failed, said) = call("routine_update", json!({ "id": id, "steps": long })).await.unwrap();
    assert!(failed && said.contains("routine editor"), "{said}");
    // The command that was there already stays without a card when other things change.
    let (failed, said) = call("routine_update", json!({ "id": id, "name": "Başka" })).await.unwrap();
    assert!(!failed, "{said}");
    let (_, r) = server::routines::get(&s.app, &id).await.unwrap().unwrap();
    assert_eq!((r.name.as_str(), r.steps.len(), r.settings.checks.len()), ("Başka", 1, 0));

    // The person's own request is checked: a command, a time, and no look-only routine.
    let bad = |steps: Value, settings: Value| {
        let s = &s;
        let bot = bot.clone();
        async move { make(s, &bot, "x", settings, steps).await }
    };
    for (steps, settings, why) in [
        (json!([{ "id": "c", "kind": "command", "command": "  " }]), json!({}), "needs a command"),
        (json!([{ "id": "c", "kind": "command", "command": "x".repeat(4001) }]), json!({}), "at most 4000"),
        (json!([{ "id": "c", "kind": "command", "command": "ls", "timeoutSeconds": 0 }]), json!({}), "1 to 600 seconds"),
        (json!([{ "id": "c", "kind": "command", "command": "ls", "timeoutSeconds": 601 }]), json!({}), "1 to 600 seconds"),
        (json!([{ "id": "c", "kind": "command", "command": "ls" }]), json!({ "reportOnly": true }), "only looks"),
    ] {
        let (status, body) = bad(steps, settings).await;
        assert_eq!(status, 400, "{why}: {body}");
        assert!(body.contains(why), "{why}: {body}");
    }
    let (status, body) = make(&s, &bot, "x", json!({}), json!([{ "id": "c", "kind": "command", "command": " ls ", "timeoutSeconds": 5 }])).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    assert_eq!((r.steps[0].command.as_str(), r.steps[0].timeout_seconds), ("ls", Some(5)));
    s.shutdown().await;
}

#[tokio::test]
async fn a_smart_condition_runs_the_step_on_yes_skips_or_ends_on_no_and_fails_on_an_unreadable_answer() {
    let dir = tempfile::tempdir().unwrap();
    let (s, bot, _) = start_server(dir.path()).await;
    let steps = |otherwise: &str| {
        json!([
            { "id": "a", "kind": "notify", "text": "çalıştı", "when": { "ask": "Is this the yes case?", "otherwise": otherwise } },
            { "id": "b", "kind": "notify", "text": "sonra", "withBefore": false }
        ])
    };

    // Yes: the step runs, and the answer is kept for the run.
    let (_, run) = run_with(&s, &bot, "YES-CASE başla", json!({}), steps("skip")).await;
    assert_eq!(run.status, RunStatus::Done, "{run:?}");
    assert_eq!((run.steps[1].status, run.steps[2].status), (StepStatus::Done, StepStatus::Done));
    assert_eq!(server::routine_ask::cached(&s.app, &run.id, 1).await.unwrap(), Some(true));

    // No, skipping: the step is passed over and the run goes on.
    let (_, run) = run_with(&s, &bot, "başka bir durum", json!({}), steps("skip")).await;
    assert_eq!(run.status, RunStatus::Done, "{run:?}");
    assert_eq!((run.steps[1].status, run.steps[2].status), (StepStatus::Skipped, StepStatus::Done));
    assert!(reason(&run, 1).contains("was no"), "{:?}", reason(&run, 1));
    assert_eq!(server::routine_ask::cached(&s.app, &run.id, 1).await.unwrap(), Some(false));

    // No, ending: the run ends there and the steps after it do not run.
    let (_, run) = run_with(&s, &bot, "başka bir durum", json!({}), steps("end")).await;
    assert_eq!(run.status, RunStatus::Done, "{run:?}");
    assert_eq!((run.steps[1].status, run.steps[2].status), (StepStatus::Skipped, StepStatus::Skipped));

    // An answer that is neither fails the step, and with it the run; nothing is guessed.
    let (_, run) = run_with(&s, &bot, "UNREADABLE-CASE başla", json!({}), steps("skip")).await;
    assert_eq!(run.status, RunStatus::Failed, "{run:?}");
    assert_eq!(run.steps[1].status, StepStatus::Failed);
    assert!(reason(&run, 1).contains("neither yes nor no"), "{:?}", reason(&run, 1));
    assert_eq!(server::routine_ask::cached(&s.app, &run.id, 1).await.unwrap(), None);

    // The words and the question both have to hold; a miss in the words asks no model.
    let both = json!([{ "id": "a", "kind": "notify", "text": "çalıştı", "when": { "contains": "xyzzy", "ask": "Is this the yes case?" } }]);
    let (_, run) = run_with(&s, &bot, "YES-CASE başla", json!({}), both).await;
    assert_eq!(run.steps[1].status, StepStatus::Skipped);
    assert_eq!(server::routine_ask::cached(&s.app, &run.id, 1).await.unwrap(), None, "no model was asked");
    let both = json!([{ "id": "a", "kind": "notify", "text": "çalıştı", "when": { "contains": "başla", "ask": "Is this the yes case?" } }]);
    let (_, run) = run_with(&s, &bot, "YES-CASE başla", json!({}), both).await;
    assert_eq!(run.steps[1].status, StepStatus::Done);

    // A condition with neither is refused; so is a question that is too long.
    let (status, body) = make(&s, &bot, "x", json!({}), json!([{ "id": "a", "kind": "notify", "text": "x", "when": { "contains": " ", "ask": "" } }])).await;
    assert_eq!(status, 400, "{body}");
    let (status, body) = make(&s, &bot, "x", json!({}), json!([{ "id": "a", "kind": "notify", "text": "x", "when": { "ask": "?".repeat(501) } }])).await;
    assert_eq!(status, 400, "{body}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_step_with_its_own_model_runs_on_it_and_the_steps_around_it_on_the_routines() {
    let dir = tempfile::tempdir().unwrap();
    let (s, bot, _) = start_server(dir.path()).await;
    let steps = json!([
        { "id": "own", "kind": "agent", "prompt": "which model, step", "model": "step-model" },
        { "id": "back", "kind": "agent", "prompt": "which model, again" }
    ]);

    // The bot's own model is none here; the first turn and the step after the one with a model run on it, in the
    // main chat, and the step in between on its own.
    let (r, run) = run_with(&s, &bot, "which model, first", json!({}), steps.clone()).await;
    assert_eq!(run.status, RunStatus::Done, "{run:?}");
    assert_eq!((output(&run, 0).as_str(), output(&run, 1).as_str(), output(&run, 2).as_str()), ("model: none", "model: step-model", "model: none"));
    assert_ne!(run.chat.as_deref(), Some(r.chat.as_str()), "the run writes in the main chat");
    let held: Option<String> = sqlx::query_scalar("SELECT step_model FROM routine_runs WHERE id = ?").bind(&run.id).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(held, None, "a run that ended holds no model");
    assert_eq!(server::routine_model::model_of_chat(&s.app, run.chat.as_deref().unwrap()).await, None);

    // The routine's own model is what the other steps run on.
    let (_, run) = run_with(&s, &bot, "which model, first", json!({ "model": "routine-model" }), steps).await;
    assert_eq!((output(&run, 0).as_str(), output(&run, 1).as_str(), output(&run, 2).as_str()), ("model: routine-model", "model: step-model", "model: routine-model"));

    // Two steps in a row on one model are both on it.
    let steps = json!([
        { "id": "a", "kind": "agent", "prompt": "which model, a", "model": "m1" },
        { "id": "b", "kind": "agent", "prompt": "which model, b", "model": "m1" }
    ]);
    let (_, run) = run_with(&s, &bot, "which model, first", json!({}), steps).await;
    assert_eq!((output(&run, 1).as_str(), output(&run, 2).as_str()), ("model: m1", "model: m1"));

    // A model needs the routine's own bot, and is written as a model is.
    let other = {
        let (status, body) = s.http("POST", "/api/bots", Some(&json!({ "name": "Öteki" }).to_string()), &[]).await;
        assert_eq!(status, 200, "{body}");
        serde_json::from_str::<protocol::Created>(&body).unwrap().bot
    };
    for (step, why) in [
        (json!({ "id": "a", "kind": "agent", "prompt": "x", "model": "m1", "bot": other.id }), "runs on its own model"),
        (json!({ "id": "a", "kind": "agent", "prompt": "x", "model": "two words" }), "no spaces"),
    ] {
        let (status, body) = make(&s, &bot, "x", json!({}), json!([step])).await;
        assert_eq!(status, 400, "{why}: {body}");
        assert!(body.contains(why), "{why}: {body}");
    }
    s.shutdown().await;
}

#[tokio::test]
async fn a_command_check_wakes_the_routine_only_when_the_persons_script_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let (s, bot, _) = start_server(dir.path()).await;
    let owner = s.app.hub.bot(&bot).await.unwrap().unwrap().0;
    let held = async |checks: Value| {
        let (status, body) = make(&s, &bot, "x", json!({ "checks": checks }), json!([])).await;
        assert_eq!(status, 200, "{body}");
        let r: Routine = serde_json::from_str(&body).unwrap();
        server::routine_conditions::holds_back(&s.app, &owner, &r, 0).await
    };

    // Code 0 runs the time, and what the script printed reaches the run as `output`.
    let inputs = held(json!([{ "kind": "command", "command": " echo 3 yeni dosya " }])).await.unwrap();
    assert_eq!(inputs.iter().map(|i| (i.name.as_str(), i.value.as_str())).collect::<Vec<_>>(), [("output", "3 yeni dosya")]);
    // Another code holds the time back, saying which command; so do words its output does not hold.
    let why = held(json!([{ "kind": "command", "command": "exit 1" }])).await.unwrap_err();
    assert!(why.contains("Check 1 did not hold") && why.contains("`exit 1`"), "{why}");
    let why = held(json!([{ "kind": "command", "command": "echo hazır değil", "contains": "tamam" }])).await.unwrap_err();
    assert!(why.contains("did not hold"), "{why}");
    // Held on what is missing, a failing script runs the time and gives no output.
    assert!(held(json!([{ "kind": "command", "command": "exit 2", "absent": true }])).await.unwrap().is_empty());

    // Only the person writes one: not empty, and not in a routine that only looks.
    for (settings, why) in [
        (json!({ "checks": [{ "kind": "command", "command": "  " }] }), "Check 1 cannot be kept"),
        (json!({ "checks": [{ "kind": "command", "command": "ls" }], "reportOnly": true }), "command check"),
    ] {
        let (status, body) = make(&s, &bot, "x", settings, json!([])).await;
        assert_eq!(status, 400, "{why}: {body}");
        assert!(body.contains(why), "{why}: {body}");
    }
    // The bot's routine tools keep the person's command as it is, and a new one of theirs needs the person's card.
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
    let (status, body) = make(&s, &row.bot.id, "x", json!({ "checks": [{ "kind": "command", "command": "ls" }] }), json!([])).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    let (failed, said) = call("routine_update", json!({ "id": r.id, "settings": { "checks": [{ "kind": "command", "command": "id" }] } })).await;
    assert!(failed && said.contains("a card cannot show"), "{said}");
    let (failed, said) = call("routine_update", json!({ "id": r.id, "name": "Yeni ad" })).await;
    assert!(!failed, "{said}");
    let (_, kept) = server::routines::get(&s.app, &r.id).await.unwrap().unwrap();
    assert_eq!(kept.settings.checks[0].command, "ls");
    s.shutdown().await;
}

#[tokio::test]
async fn after_five_runs_that_went_well_its_bot_is_asked_once_whether_part_could_be_a_command() {
    let dir = tempfile::tempdir().unwrap();
    let (s, bot, _) = start_server(dir.path()).await;
    let (status, body) = make(&s, &bot, "Yeni fatura var mı, bak.", json!({}), json!([])).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    let mut asked = vec![];
    for _ in 0..7 {
        let run = start(&s, &r.id).await;
        let ended = until_ended(&s, &r.id, &run.id).await;
        assert_eq!(ended.status, RunStatus::Done, "{ended:?}");
        // The full output, as the table keeps it: the run's list cuts it short.
        let said: String = sqlx::query_scalar("SELECT output FROM routine_step_runs WHERE run = ? AND position = 0").bind(&ended.id).fetch_one(&s.app.hub.read).await.unwrap();
        asked.push(said.contains("could run as a command"));
    }
    assert_eq!(asked, [false, false, false, false, false, true, false]);
    s.shutdown().await;
}

#[tokio::test]
async fn a_routine_model_the_bots_engine_cannot_run_is_left_for_the_bots_own() {
    let dir = tempfile::tempdir().unwrap();
    let (s, bot, _) = start_server(dir.path()).await;
    let steps = json!([{ "id": "own", "kind": "agent", "prompt": "which model, step", "model": "step-model" }]);
    let (status, body) = make(&s, &bot, "which model, first", json!({ "model": "routine-model" }), steps).await;
    assert_eq!(status, 200, "{body}");
    let r: Routine = serde_json::from_str(&body).unwrap();
    // As a routine written while its bot was on another engine keeps it.
    let mut conn: sqlx::SqliteConnection = sqlx::Connection::connect(&format!("sqlite://{}", dir.path().join("data").join("openrustbot.sqlite").display())).await.unwrap();
    sqlx::query("UPDATE routines SET settings = json_set(settings, '$.model', 'anthropic/claude-haiku-4-5'), steps = json_set(steps, '$[0].model', 'openai/gpt-5') WHERE id = ?")
        .bind(&r.id)
        .execute(&mut conn)
        .await
        .unwrap();
    // On the claude engine, which this server answers with the script, a model that names a provider is not one it runs.
    sqlx::query("UPDATE bots SET engine = 'claude' WHERE id = ?").bind(&bot).execute(&mut conn).await.unwrap();
    let run = start(&s, &r.id).await;
    let run = until_ended(&s, &r.id, &run.id).await;
    assert_eq!(run.status, RunStatus::Done, "{run:?}");
    assert_eq!((output(&run, 0).as_str(), output(&run, 1).as_str()), ("model: none", "model: none"));
    s.shutdown().await;
}
