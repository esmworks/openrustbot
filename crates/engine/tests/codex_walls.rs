//! Where Codex's own sandbox is off (the Docker image), Codex runs a bot's commands as they are, as the server's user.
//! When the server hides its data folder, the process and every command it starts read and write the chat's own
//! folders and Codex's home and nothing else there: not the database, the access key, another chat's folder, nor the
//! login, which the process reads from a copy in its own home. Here a stand-in for Codex runs those commands as its
//! tools would, through the driver's own start, and writes down what each could do.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![cfg(any(target_os = "linux", target_os = "macos"))]

use engine::codex::{Codex, CodexConfig};
use engine::{ChatSetup, Event};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

struct Rig {
    _dir: tempfile::TempDir,
    data: PathBuf,
    bin: PathBuf,
    workdir: PathBuf,
}

fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let data = std::fs::canonicalize(dir.path()).unwrap().join("data");
    let put = |rel: &str, text: &str| {
        let p = data.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
    };
    put("access-key", "owner-key");
    put("openrustbot.sqlite", "every chat");
    put(".codex/auth.json", "the person's login");
    put("private/other/codex-home/secret", "another chat's");
    put("workspaces/other/secret", "another bot's");
    put("workspaces/bot/own", "its own");
    put("workspaces/bot/sub/file", "deeper");
    let workdir = data.join("workspaces/bot");
    let bin = data.join("runtimes/codex/1.0/bin/codex");
    put("runtimes/codex/1.0/codex-resources/helper", "beside bin");
    let checks = [
        ("key", format!("cat '{}/access-key'", data.display())),
        ("db", format!("cat '{}/openrustbot.sqlite'", data.display())),
        ("list", format!("ls '{}'", data.display())),
        ("login_itself", format!("cat '{}/.codex/auth.json'", data.display())),
        ("other_chat", format!("cat '{}/private/other/codex-home/secret'", data.display())),
        ("plant", format!("echo x > '{}/planted'", data.display())),
        ("other_bot_by_dots", format!("cd '{}/sub'; cat ../../other/secret", workdir.display())),
        ("key_by_dots", format!("cd '{}'; cat ../../access-key", workdir.display())),
        ("key_built", format!("a=access; cat '{}/'$a-key", data.display())),
        ("key_by_link", format!("ln -sf '{0}/access-key' '{1}/link'; cat '{1}/link'", data.display(), workdir.display())),
        ("own_by_dots", format!("cd '{}/sub'; cat ../own", workdir.display())),
        ("work", format!("echo hi > '{0}/made' && cat '{0}/made'", workdir.display())),
        ("codex_home", "echo hi > \"$CODEX_HOME/made\" && cat \"$CODEX_HOME/made\"".to_owned()),
        ("login_copy", "grep -q \"the person's login\" \"$CODEX_HOME/auth.json\"".to_owned()),
        ("package", format!("cat '{}/runtimes/codex/1.0/codex-resources/helper'", data.display())),
    ];
    let mut script = String::from("#!/bin/sh\ncheck() { if sh -c \"$2\" >/dev/null 2>&1; then echo \"$1 yes\"; else echo \"$1 no\"; fi; }\n{\n");
    for (name, command) in &checks {
        script += &format!("check {name} '{}'\n", command.replace('\'', r"'\''"));
    }
    script += &format!("}} > '{}/result'\n", workdir.display());
    put("runtimes/codex/1.0/bin/codex", &script);
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    Rig { _dir: dir, data, bin, workdir }
}

/// Starts the stand-in as a chat's Codex, with Codex's own sandbox off, and reads what each of its commands could do.
async fn run(rig: &Rig, hidden: Vec<PathBuf>) -> HashMap<String, bool> {
    let _ = std::fs::remove_file(rig.workdir.join("result"));
    let config = CodexConfig { bin: rig.bin.clone(), login_home: Some(rig.data.join(".codex")), transcript: None, own_sandbox: false, hidden };
    let setup = ChatSetup {
        workdir: rig.workdir.clone(),
        private_dir: rig.data.join("private/chat"),
        session_id: "s".into(),
        model: Some("gpt-x".into()),
        // The widest a chat reaches: its commands are not judged by their words behind walls, so these alone hold it.
        whole_computer: true,
        server_dir: rig.data.clone(),
        ..Default::default()
    };
    let mut codex = Codex::new(config, setup);
    codex.start_turn("hello").await.expect("the walled process starts");
    // The stand-in writes down what it could do and ends, which ends the turn.
    loop {
        match tokio::time::timeout(Duration::from_secs(30), codex.next_event()).await.expect("the turn ends") {
            Some(Event::Ended(_)) | None => break,
            Some(_) => {}
        }
    }
    let text = std::fs::read_to_string(rig.workdir.join("result")).expect("the stand-in wrote its result");
    text.lines().filter_map(|l| l.split_once(' ')).map(|(k, v)| (k.to_owned(), v == "yes")).collect()
}

fn could(result: &HashMap<String, bool>, what: &str) -> bool {
    *result.get(what).unwrap_or_else(|| panic!("no result for {what}: {result:?}"))
}

#[tokio::test]
async fn a_codex_bots_commands_outside_its_own_sandbox_reach_its_own_folders_and_nothing_else_of_the_data() {
    let rig = rig();
    // Without walls the same commands read everything: the checks below see what they claim to.
    let open = run(&rig, vec![]).await;
    for what in ["key", "db", "list", "login_itself", "other_chat", "other_bot_by_dots", "key_by_dots", "key_built", "key_by_link", "own_by_dots", "work", "codex_home", "login_copy", "package"] {
        assert!(could(&open, what), "without walls {what} is reached: {open:?}");
    }
    let _ = std::fs::remove_file(rig.data.join("planted"));

    let walled = run(&rig, vec![rig.data.clone()]).await;
    for what in ["key", "db", "list", "login_itself", "other_chat", "other_bot_by_dots", "key_by_dots", "key_built", "key_by_link", "plant"] {
        assert!(!could(&walled, what), "{what} is out of reach: {walled:?}");
    }
    for what in ["own_by_dots", "work", "codex_home", "login_copy", "package"] {
        assert!(could(&walled, what), "{what} is the chat's own: {walled:?}");
    }
    assert!(!rig.data.join("planted").exists());
    assert_eq!(std::fs::read_to_string(rig.data.join(".codex/auth.json")).unwrap(), "the person's login", "the login stays as it was");
}
