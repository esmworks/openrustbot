//! `team`, `ask` and `task` as a script calls them on a running server: what they print, and the exit code that says
//! whether the work is done, waits for the person, failed or still goes on.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_openrustbot-server");
const SCRIPT: &[&str] = &["--engine", "script"];

struct Ran {
    code: i32,
    out: String,
    err: String,
}

impl Ran {
    /// The one JSON object printed, once the code is the one expected.
    fn json(&self, code: i32) -> Value {
        assert_eq!(self.code, code, "{} {}", self.out, self.err);
        serde_json::from_str(&self.out).unwrap()
    }
}

struct Local {
    _dir: tempfile::TempDir,
    data: PathBuf,
    pid: u32,
    bot: String,
}

impl Local {
    async fn start() -> Local {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let local = client::local::join_or_start(&data, BIN.as_ref(), SCRIPT).await.unwrap();
        let bot = client::Api::new(local.endpoint).state().await.unwrap().bots[0].id.clone();
        Local { _dir: dir, data, pid: local.stop_on_quit.unwrap(), bot }
    }

    fn run(&self, args: &[&str], stdin: &str) -> Ran {
        run(&self.data, args, stdin)
    }

    fn json(&self, code: i32, args: &[&str]) -> Value {
        self.run(&[args, &["--json"]].concat(), "").json(code)
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        client::local::stop(self.pid);
    }
}

fn run(data: &Path, args: &[&str], stdin: &str) -> Ran {
    let mut child = Command::new(BIN)
        .args(args)
        .env("OPENRUSTBOT_DATA_DIR", data)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // One refused at once does not read it.
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    let out = child.wait_with_output().unwrap();
    Ran { code: out.status.code().unwrap(), out: String::from_utf8(out.stdout).unwrap(), err: String::from_utf8(out.stderr).unwrap() }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ask_prints_the_answer_and_its_exit_code_says_how_the_turn_ended() {
    let s = Local::start().await;
    let plain = s.run(&["ask", &s.bot], "say \"all is well\"");
    assert_eq!((plain.code, plain.out.trim()), (0, "all is well"), "{}", plain.err);

    let first = s.json(0, &["ask", &s.bot, "say \"once\"", "--nonce", "n1"]);
    assert_eq!((first["outcome"].as_str(), first["answer"].as_str()), (Some("done"), Some("once")));
    let again = s.json(0, &["ask", &s.bot, "say \"once\"", "--nonce", "n1"]);
    assert_eq!(again["message"], first["message"], "sent again, it is the same ask");

    assert_eq!(s.json(3, &["ask", &s.bot, "fail"])["outcome"], "failed");
    assert_eq!(s.json(4, &["ask", &s.bot, "slowest answer", "--wait", "1"])["outcome"], "timed_out");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_card_the_bot_waits_on_is_told_and_left_to_the_person() {
    let s = Local::start().await;
    let api = client::Api::new(client::local::running(&s.data).await.unwrap());
    api.update_bot(&s.bot, &serde_json::from_value(json!({ "approval": "ask" })).unwrap()).await.unwrap();
    let asked = s.json(2, &["ask", &s.bot, "permit Bash \"rm x\"", "--wait", "60"]);
    assert_eq!((asked["outcome"].as_str(), asked["answer"].as_str()), (Some("blocked"), None));
    assert!(!asked["cards"][0]["question"].as_str().unwrap().is_empty(), "{asked}");

    // In a task's chat too, and it waits there however often a script looks.
    let made = s.json(0, &["task", "create", "--bot", &s.bot, "--title", "Tidy up", "--wait"]);
    api.send(made["task"]["chat"].as_str().unwrap(), "n1", "permit Bash \"rm y\"").await.unwrap();
    for _ in 0..2 {
        let waited = s.json(2, &["task", "wait", "#1"]);
        assert!(waited["outcome"] == "blocked" && waited["cards"].as_array().unwrap().len() == 1, "{waited}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_is_made_waited_for_reviewed_and_its_files_brought_out() {
    let s = Local::start().await;
    let made = s.json(0, &["task", "create", "--bot", &s.bot, "--title", "Write the report", "--label", "ci", "--wait"]);
    assert_eq!((made["outcome"].as_str(), made["task"]["status"].as_str()), (Some("done"), Some("in_review")));
    assert!(made["report"].as_str().unwrap().contains("Write the report"), "the bot's last words on it: {made}");
    let chat = made["task"]["chat"].as_str().unwrap();

    // One that needs it does not begin before it is closed, which nothing but `done` does.
    let next = s.json(0, &["task", "create", "--bot", &s.bot, "--title", "Then this", "--needs", "#1"]);
    assert_eq!((next["outcome"].as_str(), next["task"]["status"].as_str()), (Some("accepted"), Some("todo")));
    assert_eq!(s.json(4, &["task", "wait", "2", "--timeout", "1"])["task"]["status"], "todo");

    let folder = s.data.join("workspaces").join(&s.bot).join("threads").join(chat).join("out");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("report.txt"), "text").unwrap();
    let into = s.data.parent().unwrap().join("artifacts");
    let waited = s.json(0, &["task", "wait", "1", "--export", into.to_str().unwrap()]);
    let written = into.join("out").join("report.txt");
    assert_eq!(waited["files"], json!([written]), "{waited}");
    assert_eq!(std::fs::read_to_string(written).unwrap(), "text");

    let more = s.json(0, &["task", "comment", "1", "Make it shorter", "--wait"]);
    assert!(more["report"].as_str().unwrap().contains("Make it shorter"), "{more}");
    assert_eq!(s.json(0, &["task", "done", "1"])["task"]["status"], "done");
    assert!(s.json(0, &["task", "wait", "2"])["report"].as_str().unwrap().contains("Then this"));

    let failed = s.json(3, &["task", "create", "--bot", &s.bot, "--title", "fail", "--wait"]);
    assert_eq!((failed["outcome"].as_str(), failed["task"]["status"].as_str()), (Some("failed"), Some("blocked")));
    let api = client::Api::new(client::local::running(&s.data).await.unwrap());
    let blocked = protocol::EditTask { status: Some(protocol::TaskStatus::Blocked), ..Default::default() };
    api.edit_task(next["task"]["id"].as_str().unwrap(), &blocked).await.unwrap();
    assert_eq!(s.json(2, &["task", "wait", "2"])["outcome"], "blocked", "its turn ended well, so somebody said it is blocked");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_team_file_makes_one_team_however_often_the_command_runs() {
    let s = Local::start().await;
    let file = s.data.parent().unwrap().join("team.json");
    let team = json!({
        "version": 1, "name": "Pair", "params": [{ "key": "topic", "label": "Topic", "default": "tea" }],
        "agents": [{ "key": "writer", "name": "Writer", "instructions": "You write about <<topic>>." }],
        "tasks": [{ "key": "draft", "title": "Draft about <<topic>>", "agent": "writer" }],
    });
    std::fs::write(&file, team.to_string()).unwrap();
    let apply = ["team", "apply", file.to_str().unwrap(), "--param", "topic=coffee"];
    let made = s.json(0, &apply);
    assert_eq!(made["bots"][0]["name"], "Writer");
    assert_eq!(s.json(0, &apply), made, "the same command, the same team");
    assert_ne!(s.json(0, &[&apply[..], &["--run", "a-second-team"]].concat())["bots"], made["bots"]);

    let task = made["tasks"][0]["id"].as_str().unwrap();
    assert_eq!(s.json(2, &["task", "wait", task])["task"]["status"], "todo", "nothing starts it but a word");
    s.json(0, &["task", "start", task]);
    assert!(s.json(0, &["task", "wait", task])["report"].as_str().unwrap().contains("Draft about coffee"));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_cannot_be_asked_at_all_ends_with_one_and_leaves_the_output_empty() {
    let s = Local::start().await;
    for args in [
        &["ask", "Nobody", "hello"][..],
        &["task", "wait", "77"],
        &["task", "wait"],
        &["ask", "x", "y", "--wait", "0"],
        &["team", "apply", "/nowhere/team.json"],
    ] {
        let ran = s.run(&[args, &["--json"]].concat(), "");
        assert!(ran.code == 1 && ran.out.is_empty() && !ran.err.is_empty(), "{args:?}: {} {} {}", ran.code, ran.out, ran.err);
    }
    let nowhere = run(&s.data.join("none"), &["ask", "x", "y", "--json"], "");
    assert_eq!(nowhere.code, 1);
    let why: Value = serde_json::from_str(nowhere.err.trim()).unwrap();
    assert!(why["outcome"] == "error" && why["error"].as_str().unwrap().contains("no server answers"), "{why}");
}
