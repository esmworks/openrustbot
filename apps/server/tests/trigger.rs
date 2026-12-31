//! The `trigger` command as a script calls it: it writes the event down while no server runs, and gives it to one
//! that does, saying what became of it in a line, in JSON and by its exit code.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_openrustbot-server");
const SCRIPT: &[&str] = &["--engine", "script"];

/// The command's exit code, what it printed and what it complained of.
fn trigger(data: &Path, args: &[&str], payload: &str) -> (i32, String, String) {
    let mut child = Command::new(BIN)
        .arg("trigger")
        .args(args)
        .arg("--data-dir")
        .arg(data)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // One refused at once does not read it.
    let _ = child.stdin.take().unwrap().write_all(payload.as_bytes());
    let out = child.wait_with_output().unwrap();
    (out.status.code().unwrap(), String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap())
}

fn outcome(said: &str) -> String {
    serde_json::from_str::<serde_json::Value>(said).unwrap()["outcome"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_script_starts_a_routine_whether_or_not_the_server_runs() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let (code, said, why) = trigger(&data, &["0190", "--key", "k"], "");
    assert!(code == 1 && said.is_empty() && why.contains("--data-dir"), "a mistyped folder is not made: {said}{why}");
    assert!(!data.exists());

    let local = client::local::join_or_start(&data, BIN.as_ref(), SCRIPT).await.unwrap();
    let api = client::Api::new(local.endpoint.clone());
    let bot = api.state().await.unwrap().bots[0].id.clone();
    let http = reqwest::Client::new();
    let new = serde_json::json!({ "name": "Build", "prompt": "Look.", "schedule": { "type": "manual" }, "timezone": "UTC" });
    let made = http.post(format!("{}/api/bots/{bot}/routines", local.endpoint.base)).bearer_auth(&local.endpoint.key).json(&new).send().await.unwrap();
    let routine = made.json::<protocol::Routine>().await.unwrap().id;

    let (code, said, why) = trigger(&data, &[&routine, "--key", "one", "--json"], "{\"ref\":\"main\"}");
    assert_eq!((code, outcome(&said).as_str()), (0, "started"), "{said}{why}");
    let (code, said, _) = trigger(&data, &[&routine, "--key", "one", "--json"], "");
    assert_eq!((code, outcome(&said).as_str()), (0, "duplicate"), "a script that tries again is not told of a failure");
    let (code, said, why) = trigger(&data, &["0190", "--key", "k", "--json"], "");
    assert!(code == 1 && said.is_empty() && !why.is_empty(), "{said}{why}");
    let (code, _, why) = trigger(&data, &["My routine", "--key", "k"], "");
    assert!(code == 1 && why.contains("id"), "{why}");

    let pid = local.stop_on_quit.unwrap();
    client::local::stop(pid);
    while client::local::alive(pid) {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let (code, said, why) = trigger(&data, &[&routine, "--key", "two", "--json"], "later");
    assert_eq!((code, outcome(&said).as_str()), (0, "spooled"), "{said}{why}");
    assert_eq!(server::trigger_spool::waiting(&data), 1);
}
