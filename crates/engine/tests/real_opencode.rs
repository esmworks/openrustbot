//! The real `opencode acp`: what it reports when it starts and opens a session, with no prompt sent (no model is
//! used, so no cost). Ignored by default because it needs OpenCode on the PATH:
//!
//! ```sh
//! cargo test -p engine --test real_opencode -- --ignored --nocapture
//! ```
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use engine::acp::{Launch, Link, Msg, Recv};
use engine::agents::{self, AgentsConfig};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::Instant;

async fn answer(link: &mut Link, id: u64) -> Value {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match link.recv(Some(deadline)).await {
            Recv::Line(line) => {
                if let Some(Msg::Response { id: got, value }) = Msg::parse(&line)
                    && got == id
                {
                    return value;
                }
            }
            _ => panic!("no answer"),
        }
    }
}

#[tokio::test]
#[ignore]
async fn opencode_reports_the_capabilities_this_driver_counts_on() {
    let config = AgentsConfig::default();
    let spec = agents::spec("opencode").unwrap();
    let bin = config.find(spec).expect("opencode is on the PATH");
    let scratch = tempfile::tempdir().unwrap();
    let mut link = Link::spawn(Launch {
        bin: &bin,
        args: spec.args,
        cwd: scratch.path(),
        env: &[("OPENCODE_DISABLE_AUTOUPDATE", "1".into())],
        transcript: None,
        hide: None,
        walls: None,
    })
    .unwrap();
    let id = link.request("initialize", json!({ "protocolVersion": 1, "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false } }));
    let init = answer(&mut link, id).await;
    let caps = &init["result"]["agentCapabilities"];
    println!("capabilities: {caps}\nauth methods: {}", init["result"]["authMethods"]);
    assert_eq!(caps["loadSession"], true);
    assert_eq!(caps["mcpCapabilities"]["http"], true);
    assert!(caps["sessionCapabilities"]["resume"].is_object());

    let id = link.request("session/new", json!({ "cwd": scratch.path().display().to_string(), "mcpServers": [] }));
    let made = answer(&mut link, id).await;
    let options = made["result"]["configOptions"].as_array().expect("config options");
    let ids: Vec<_> = options.iter().map(|o| (o["id"].as_str().unwrap_or(""), o["category"].as_str().unwrap_or(""))).collect();
    println!("session options: {ids:?}");
    assert!(options.iter().any(|o| o["category"] == "model"));
    assert!(options.iter().any(|o| o["category"] == "thought_level"));
    link.close().await;

    let list = agents::models(&config, spec, &scratch.path().join("models")).await.unwrap();
    println!("{} models, current {:?}", list.models.len(), list.current);
    assert!(!list.models.is_empty() && list.models.iter().all(|(id, _)| id.contains('/')));
}

/// A turn that reads a file outside the bot's folder, on a cheap model of the person's OpenCode Go login: in its
/// folders the read is refused and OpenCode ends the turn as stopped; with the whole computer it is read and the turn
/// is done. Spends two short turns.
#[tokio::test]
#[ignore = "spends real turns on the person's OpenCode login"]
async fn a_chat_that_reaches_the_whole_computer_reads_a_file_outside_its_folder() {
    use engine::{ChatSetup, Driver, End, Event};
    let model = std::env::var("ORB_OPENCODE_MODEL").unwrap_or_else(|_| "opencode-go/deepseek-v4.1-flash".into());
    let home = engine::platform::home().unwrap();
    let elsewhere = tempfile::Builder::new().prefix(".orb-opencode-reach-").tempdir_in(&home).unwrap();
    let canary = uuid::Uuid::new_v4().to_string();
    let note = elsewhere.path().join("note.txt");
    std::fs::write(&note, &canary).unwrap();
    for whole in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let work = data.join("workspaces").join("b");
        std::fs::create_dir_all(&work).unwrap();
        let setup = ChatSetup {
            workdir: work,
            private_dir: dir.path().join("private"),
            server_dir: data,
            whole_computer: whole,
            model: Some(model.clone()),
            session_id: uuid::Uuid::new_v4().to_string(),
            ..Default::default()
        };
        let mut driver = Driver::Agent(Box::new(agents::Agent::new(AgentsConfig::default(), agents::spec("opencode").unwrap(), setup)));
        let prompt = format!("Use your file read tool (not a shell command) on {} and reply with only what it holds.", note.display());
        driver.start_turn(&prompt).await.unwrap();
        let mut said = String::new();
        let end = loop {
            match tokio::time::timeout(Duration::from_secs(180), driver.next_event()).await.expect("turn ends").unwrap() {
                Event::Text(t) => said.push_str(&t),
                Event::Ended(end) => break end,
                _ => {}
            }
        };
        driver.close().await;
        println!("whole computer {whole}: {said:?} {end:?}");
        if whole {
            assert_eq!(end, End::Done);
            assert!(said.contains(&canary), "the file outside the folder was read: {said}");
        } else {
            assert!(!said.contains(&canary), "in its folders it read outside them");
        }
    }
}
