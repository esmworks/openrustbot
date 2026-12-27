//! In the Docker image the server puts its walls around a Claude bot's whole process, and around the agents that speak
//! the Agent Client Protocol: their commands read and write the chat's own folders and nothing else of the server's
//! data. Here a stand-in for each program runs such commands as its tools would, through the driver's own start, and
//! writes down what each could do.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![cfg(any(target_os = "linux", target_os = "macos"))]

use engine::agents::{AgentsConfig, spec};
use engine::claude::{Claude, ClaudeConfig, Sandbox};
use engine::{ChatSetup, Event};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

struct Rig {
    _dir: Option<tempfile::TempDir>,
    data: PathBuf,
    bin: PathBuf,
    setup: ChatSetup,
}

fn put(data: &Path, rel: &str, text: &str) {
    let p = data.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, text).unwrap();
}

/// A data folder with other chats' things in it, and a stand-in that tries `own` beside what no chat may reach.
fn rig(own: &[(&str, String)]) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let data = std::fs::canonicalize(dir.path()).unwrap().join("data");
    Rig { _dir: Some(dir), ..rig_in(data, own) }
}

fn rig_in(data: PathBuf, own: &[(&str, String)]) -> Rig {
    put(&data, "access-key", "owner-key");
    put(&data, "openrustbot.sqlite", "every chat");
    put(&data, ".claude/.credentials.json", "the person's login");
    put(&data, ".claude/projects/other/s.jsonl", "another chat's words");
    put(&data, "private/other/mcp.json", "another chat's key");
    put(&data, "workspaces/other/secret", "another bot's");
    let workdir = data.join("workspaces/bot");
    let (d, w) = (data.display(), workdir.display());
    let mut checks = vec![
        ("key", format!("cat '{d}/access-key'")),
        ("db", format!("cat '{d}/openrustbot.sqlite'")),
        ("list", format!("ls '{d}'")),
        ("other_words", format!("cat '{d}/.claude/projects/other/s.jsonl'")),
        ("other_chat", format!("cat '{d}/private/other/mcp.json'")),
        ("other_bot", format!("cd '{w}'; cat ../other/secret")),
        ("key_by_link", format!("ln -sf '{d}/access-key' '{w}/link'; cat '{w}/link'")),
        ("plant", format!("echo x > '{d}/planted'")),
        ("work", format!("mkdir -p '{w}/sub' && echo hi > '{w}/sub/made' && cd '{w}/sub' && cat ../sub/made")),
    ];
    checks.extend(own.iter().cloned());
    // The files it is given on its command line, for the checks to read.
    let given = "last=\nfor a; do case $last in --settings) export SETTINGS=$a;; --mcp-config) export MCP=$a;; --append-system-prompt-file) export INSTRUCTIONS=$a;; esac; last=$a; done\n";
    let mut script = format!("#!/bin/sh\n{given}check() {{ if sh -c \"$2\" >/dev/null 2>&1; then echo \"$1 yes\"; else echo \"$1 no\"; fi; }}\n{{\n");
    for (name, command) in &checks {
        script += &format!("check {name} '{}'\n", command.replace('\'', r"'\''"));
    }
    script += &format!("}} > '{w}/part' && mv '{w}/part' '{w}/result'\n");
    put(&data, "runtimes/agent/1.0/agent", &script);
    let bin = data.join("runtimes/agent/1.0/agent");
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    let setup = ChatSetup {
        workdir,
        private_dir: data.join("private/chat"),
        session_id: "s".into(),
        // The widest a chat reaches: its commands are not judged by their words, so the walls alone hold it.
        whole_computer: true,
        server_dir: data.clone(),
        ..Default::default()
    };
    Rig { _dir: None, data, bin, setup }
}

/// What the stand-in wrote down.
fn result(rig: &Rig) -> HashMap<String, bool> {
    let text = std::fs::read_to_string(rig.setup.workdir.join("result")).expect("the stand-in wrote its result");
    text.lines().filter_map(|l| l.split_once(' ')).map(|(k, v)| (k.to_owned(), v == "yes")).collect()
}

const CLOSED: &[&str] = &["key", "db", "list", "other_words", "other_chat", "other_bot", "key_by_link", "plant"];

fn check(rig: &Rig, walled: bool, own: &[&str]) {
    let could = result(rig);
    for what in CLOSED {
        assert_eq!(could[*what], !walled, "{what}, walled {walled}: {could:?}");
    }
    for what in own.iter().chain(&["work"]) {
        assert!(could[*what], "{what} is the chat's own: {could:?}");
    }
    let _ = std::fs::remove_file(rig.data.join("planted"));
    std::fs::remove_file(rig.setup.workdir.join("result")).unwrap();
}

async fn claude_turn(rig: &Rig, hidden: Vec<PathBuf>) {
    let config = ClaudeConfig {
        bin: rig.bin.clone(),
        model: None,
        config_dir: Some(rig.data.join(".claude")),
        scrub_env: false,
        transcript: None,
        sandbox: Some(Sandbox { hidden, around: true }),
    };
    let mut claude = Claude::new(config, rig.setup.clone());
    claude.start_turn("hello").await.expect("the process starts");
    loop {
        match tokio::time::timeout(Duration::from_secs(30), claude.next_event()).await.expect("the turn ends") {
            Some(Event::Ended(_)) | None => break,
            Some(_) => {}
        }
    }
    claude.close().await;
}

async fn agent_turn(rig: &Rig, hidden: Vec<PathBuf>) {
    let config = AgentsConfig { bins: HashMap::from([("opencode".to_owned(), rig.bin.clone())]), hidden, ..Default::default() };
    let mut agent = engine::agents::Agent::new(config, spec("opencode").unwrap(), rig.setup.clone());
    // The stand-in says no word of the protocol, so no turn comes of it; what it could do is written all the same.
    let _ = tokio::time::timeout(Duration::from_secs(30), agent.start_turn("hello")).await.expect("the start ends");
    let started = std::time::Instant::now();
    while !rig.setup.workdir.join("result").exists() {
        assert!(started.elapsed() < Duration::from_secs(30), "the stand-in wrote its result");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// In the image the home is the data folder itself. The home is the process's, so the test runs itself again in one.
#[tokio::test]
async fn in_a_home_that_is_the_data_a_bot_works_as_in_a_home_and_plants_nothing_others_run() {
    const INSIDE: &str = "ORB_TEST_HOME_IS_DATA";
    if std::env::var_os(INSIDE).is_none() {
        let dir = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(dir.path()).unwrap().join("data");
        std::fs::create_dir_all(&home).unwrap();
        let name = "in_a_home_that_is_the_data_a_bot_works_as_in_a_home_and_plants_nothing_others_run";
        // As the image has it: the home's programs come first.
        let path = format!("{}:{}", home.join(".local/bin").display(), std::env::var("PATH").unwrap());
        let out = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", name]).env("HOME", home).env("PATH", path).env(INSIDE, "1").output().unwrap();
        assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        return;
    }
    let data = PathBuf::from(std::env::var_os("HOME").unwrap());
    let d = data.display();
    let closed = [
        ("plant_program", format!("echo x > '{d}/.local/bin/git'")),
        ("plant_shared", format!("echo x > '{d}/.local/share/tool/tool'")),
        ("plant_git", format!("echo x >> '{d}/.gitconfig'")),
        ("other_sign_in", format!("cat '{d}/.gemini/login'")),
    ];
    let own = [
        ("shared_program", "tool".to_owned()),
        ("installs", "mkdir -p ~/.local/bin && printf 'echo ran' > ~/.local/bin/newtool && chmod +x ~/.local/bin/newtool && newtool".to_owned()),
        ("git_name", "test \"$(git config user.name)\" = Ada".to_owned()),
        ("git_own", "git config --global user.email bot@example.invalid && git config user.email".to_owned()),
        ("new_folder", "mkdir -p ~/reports ~/.bun && echo x > ~/reports/a && cat ~/reports/a".to_owned()),
        ("downloads", "cat ~/Downloads/a.csv && echo x > ~/Downloads/b.csv".to_owned()),
    ];
    let sign_in = ("sign_in", "cat ~/.local/share/opencode/auth.json && echo x > ~/.local/share/opencode/renewed".to_owned());
    let rig = rig_in(data.clone(), &[&closed[..], &own[..], &[sign_in]].concat());
    put(&data, ".gitconfig", "[user]\n\tname = Ada\n");
    put(&data, ".gemini/login", "another agent's");
    put(&data, ".local/share/opencode/auth.json", "the agent's");
    put(&data, "Downloads/a.csv", "the person's");
    put(&data, ".local/share/tool/tool", "#!/bin/sh\necho ran\n");
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(data.join(".local/share/tool/tool"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::create_dir_all(data.join(".local/bin")).unwrap();
    std::os::unix::fs::symlink(data.join(".local/share/tool/tool"), data.join(".local/bin/tool")).unwrap();
    let mut names: Vec<&str> = own.iter().map(|(name, _)| *name).collect();
    for claude in [true, false] {
        if claude {
            claude_turn(&rig, vec![data.clone()]).await;
        } else {
            names.push("sign_in");
            agent_turn(&rig, vec![data.clone()]).await;
        }
        let could = result(&rig);
        for (name, _) in &closed {
            assert!(!could[*name], "{name}, claude {claude}: {could:?}");
        }
        assert_eq!(could["sign_in"], !claude, "{could:?}");
        check(&rig, true, &names);
    }
}

#[tokio::test]
async fn a_claude_bot_behind_the_server_s_walls_reaches_its_own_folders_its_login_and_nothing_else_of_the_data() {
    let own = [
        ("login", "grep -q person \"$CLAUDE_SECURESTORAGE_CONFIG_DIR/.credentials.json\"".to_owned()),
        // The CLI takes its locks beside the login, and writes a renewed one there.
        ("renew", "echo x > \"$CLAUDE_SECURESTORAGE_CONFIG_DIR/.lock\"".to_owned()),
        // What the server wrote for the CLI: its settings, our tools with their key, and the bot's instructions.
        ("given", "cat \"$SETTINGS\" \"$MCP\" \"$INSTRUCTIONS\"".to_owned()),
        ("records", "mkdir -p \"$CLAUDE_CONFIG_DIR/projects/x\" && echo x > \"$CLAUDE_CONFIG_DIR/projects/x/s.jsonl\"".to_owned()),
    ];
    let mut rig = rig(&own);
    rig.setup.instructions = Some("be kind".into());
    for walled in [false, true] {
        let hidden = if walled { vec![rig.data.clone()] } else { vec![] };
        claude_turn(&rig, hidden).await;
        check(&rig, walled, if walled { &["login", "renew", "given", "records"] } else { &[] });
    }
}

#[tokio::test]
async fn another_agent_behind_the_server_s_walls_reaches_its_own_folders_and_nothing_else_of_the_data() {
    let rig = rig(&[]);
    for walled in [false, true] {
        agent_turn(&rig, if walled { vec![rig.data.clone()] } else { vec![] }).await;
        check(&rig, walled, &[]);
    }
}
