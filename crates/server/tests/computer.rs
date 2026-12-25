//! A bot's own computer: the tools exist only while its owner has turned it on, the container is made once with
//! limits and nothing of the host in it, commands are killed when they overrun, files go in and out, and the
//! container is stopped when idle or when the server stops and removed when the computer is taken away. Docker is
//! never run: a script that plays it stands in, and writes down what it was asked.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

async fn rpc(s: &Server, key: &str, method: &str, params: Value) -> Value {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let auth = format!("Bearer {key}");
    let (status, text) = s
        .http(
            "POST",
            "/mcp",
            Some(&body.to_string()),
            &[("Authorization", &auth)],
        )
        .await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

async fn call(s: &Server, key: &str, tool: &str, args: Value) -> (bool, String) {
    let r = rpc(
        s,
        key,
        "tools/call",
        json!({ "name": tool, "arguments": args }),
    )
    .await;
    (
        r["result"]["isError"] == true,
        r["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    )
}

async fn tool_names(s: &Server, key: &str) -> Vec<String> {
    let r = rpc(s, key, "tools/list", json!({})).await;
    r["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_owned())
        .collect()
}

async fn caller(s: &Server) -> (String, String, String, String) {
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller {
        chat: chat.clone(),
        bot: row.bot.id.clone(),
        person: row.owner.clone(),
    });
    (key, chat, row.bot.id.clone(), row.owner.clone())
}

async fn patch(s: &Server, bot: &str, change: Value) -> (u16, String) {
    s.http(
        "PATCH",
        &format!("/api/bots/{bot}"),
        Some(&change.to_string()),
        &[],
    )
    .await
}

#[tokio::test]
async fn on_the_desktop_apps_server_a_bot_has_a_computer_only_when_its_owner_gives_it_one() {
    let dir = tempfile::tempdir().unwrap();
    let fake_dir = dir.path().join("fake");
    std::fs::create_dir_all(&fake_dir).unwrap();
    let fake = Fake::new(&fake_dir);
    let s = Server::start_with(&dir.path().join("data"), |c| c.local = true).await;
    s.app.computers.use_docker(fake.program());
    let (key, _, bot, _) = caller(&s).await;
    let computer_tools = |names: Vec<String>| names.into_iter().filter(|n| n.starts_with("computer_")).count();

    assert_eq!(s.app.hub.bot(&bot).await.unwrap().unwrap().1.computer, None, "the bots work on this computer itself");
    assert_eq!(computer_tools(tool_names(&s, &key).await), 0);

    assert_eq!(turn_computer(&s, &bot, true).await.computer, Some(true));
    let names = tool_names(&s, &key).await;
    assert!(names.contains(&"computer_run".to_owned()), "{names:?}");
    let (failed, said) = call(&s, &key, "computer_run", json!({ "command": "echo hi" })).await;
    assert!(!failed, "{said}");

    assert_eq!(turn_computer(&s, &bot, false).await.computer, None);
    assert_eq!(computer_tools(tool_names(&s, &key).await), 0);
    assert!(!fake.log().iter().any(|l| l.starts_with("volume rm")), "its files stay: {:?}", fake.log());
    s.shutdown().await;
}

async fn turn_computer(s: &Server, bot: &str, on: bool) -> protocol::Bot {
    let (status, body) = patch(s, bot, json!({ "computer": on })).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

/// A docker that keeps its state in the folder it lives in: which container exists and whether it runs, the files
/// written into it, and a `log` of every command line it was given.
struct Fake {
    dir: PathBuf,
}

const SCRIPT: &str = r#"#!/bin/sh
D="$(dirname "$0")"
echo "$*" | tr '\n' ' ' >> "$D/log"; echo >> "$D/log"
cmd="$1"; shift
case "$cmd" in
  version)
    if [ -f "$D/down" ]; then echo "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?" >&2; exit 1; fi
    echo 27.0.0 ;;
  inspect)
    if [ -f "$D/container" ]; then echo "$(cat "$D/running") $(cat "$D/image")"; else echo "Error response from daemon: No such container: x" >&2; exit 1; fi ;;
  run)
    if [ -f "$D/pullfail" ]; then echo "Unable to find image 'nope:latest' locally" >&2; echo "docker: Error response from daemon: pull access denied for nope" >&2; exit 125; fi
    # The image is the word before `sleep infinity`, or the last one for an image that runs its own command.
    prev=""; img=""; for a in "$@"; do if [ "$a" = sleep ] && [ -z "$img" ]; then img="$prev"; fi; prev="$a"; done
    if [ -z "$img" ]; then img="$prev"; fi
    echo "$img" > "$D/image"
    touch "$D/container"; echo true > "$D/running"; echo 0123456789abcdef ;;
  image) echo sha256:0123456789abcdef ;;
  start) echo true > "$D/running" ;;
  stop) echo false > "$D/running" ;;
  rm) rm -f "$D/container"; echo gone ;;
  volume) touch "$D/volume_removed" ;;
  cp)
    src="${1#*:}"; cp "$D/fs$src" "$2" ;;
  exec)
    while :; do case "$1" in -i) shift ;; -w|-e) shift 2 ;; *) break ;; esac; done
    shift # the container
    if [ "$(cat "$D/running")" != true ]; then echo "Error response from daemon: Container x is not running" >&2; exit 1; fi
    case "$1" in
      orb-shot) cat "$D/shot.png"; exit 0 ;;
      orb-job)
        if [ "$2" = start ]; then mkdir -p "$D/home/.orb-jobs"; touch "$D/home/.orb-jobs/$3.start"; echo "$3" > "$D/job"; fi
        if [ "$2" = status ]; then if [ -f "$D/job_done" ]; then echo "exit 0"; else echo "running 5"; fi; fi; exit 0 ;;
      xdotool) exit 0 ;;
    esac
    if [ "$1" = cat ]; then
      if [ -f "$D/fs$3" ]; then cat "$D/fs$3"; else echo "cat: $3: No such file or directory" >&2; exit 1; fi
    else
      case "$3" in *'d=/root/.orb-jobs'*|*'f=/root/.orb-jobs'*) s=$(printf '%s' "$3" | sed "s#/root/#$D/home/#g"); shift 3; exec sh -c "$s" "$@" ;; esac
      case "$3" in
        *orb-uploads*) mkdir -p "$D/fs$(dirname "$5")"; if [ -f "$D/cutoff" ]; then head -c 3 > "$D/fs$5"; else cat > "$D/fs$5"; fi; wc -c < "$D/fs$5" ;;
        '[ -f "$1" ]'*) [ -f "$D/fs$5" ] || exit 3 ;;
        *mkdir*) mkdir -p "$D/fs$(dirname "$5")"; cat > "$D/fs$5" ;;
        *"wc -c"*) if [ -f "$D/fs$5" ]; then wc -c < "$D/fs$5"; else exit 3; fi ;;
        */proc/*) touch "$D/killed" ;;
        *.err*) tail -c 4000 "$D/home/.orb-jobs/$5.err" 2>/dev/null ;;
      esac
    fi ;;
esac
"#;

impl Fake {
    fn new(dir: &Path) -> Fake {
        use std::os::unix::fs::PermissionsExt;
        let script = dir.join("docker");
        std::fs::write(&script, SCRIPT).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        Fake {
            dir: dir.to_owned(),
        }
    }

    fn program(&self) -> PathBuf {
        self.dir.join("docker")
    }

    fn log(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("log"))
            .map(|l| l.lines().map(|l| l.trim_end().to_owned()).collect())
            .unwrap_or_default()
    }

    fn count(&self, start: &str) -> usize {
        self.log().iter().filter(|l| l.starts_with(start)).count()
    }

    fn exists(&self, what: &str) -> bool {
        self.dir.join(what).exists()
    }

    fn set(&self, what: &str, value: &str) {
        std::fs::write(self.dir.join(what), value).unwrap();
    }
}

async fn setup(dir: &Path) -> (Server, Fake, String, String, String, String) {
    let fake_dir = dir.join("fake");
    std::fs::create_dir_all(&fake_dir).unwrap();
    let fake = Fake::new(&fake_dir);
    let s = Server::start(&dir.join("data")).await;
    s.app.computers.use_docker(fake.program());
    let (key, chat, bot, owner) = caller(&s).await;
    (s, fake, key, chat, bot, owner)
}

#[tokio::test]
async fn every_bot_has_the_tools_where_docker_answers_and_none_where_it_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let (s, fake, key, _, bot, _) = setup(dir.path()).await;

    let names = tool_names(&s, &key).await;
    for n in [
        "memory_search",
        "computer_run",
        "computer_write_file",
        "computer_read_file",
        "computer_send_file",
    ] {
        assert!(names.contains(&n.to_owned()), "{n} in {names:?}");
    }
    assert_eq!(fake.count("run "), 0, "offering them makes nothing: {:?}", fake.log());
    assert_eq!(s.app.hub.bot(&bot).await.unwrap().unwrap().1.computer, Some(true));

    // Without docker the bot is offered none, and browses with the server's own browser.
    s.app.computers.use_docker("/nonexistent/docker".into());
    assert!(
        !tool_names(&s, &key)
            .await
            .iter()
            .any(|n| n.starts_with("computer_"))
    );
    s.shutdown().await;
}

#[tokio::test]
async fn the_container_is_made_once_with_limits_and_nothing_of_the_host_and_commands_report_what_happened()
 {
    let dir = tempfile::tempdir().unwrap();
    let (s, fake, key, _, bot, _) = setup(dir.path()).await;
    turn_computer(&s, &bot, true).await;

    let (failed, said) = call(&s, &key, "computer_run", json!({ "command": "echo hi" })).await;
    assert!(!failed, "{said}");
    assert_eq!(said, "exit code: 0\nstdout:\nhi\nstderr:\n(empty)");
    let made: Vec<String> = fake
        .log()
        .into_iter()
        .filter(|l| l.starts_with("run "))
        .collect();
    assert_eq!(made.len(), 1, "{:?}", fake.log());
    // On a server elsewhere the computer's browser may leave through its owner's computer: the folder holding only that
    // socket comes in read-only. Where the socket cannot be made, as under macOS's long temporary folders, there is none.
    let exit = format!(
        " -v {}:/run/orb-exit:ro -e ORB_EXIT_SOCKET=/run/orb-exit/sock",
        dir.path().join("data").join("computer-exits").join(&bot).display()
    );
    let made = [made[0].replacen(&exit, "", 1)];
    // The server's own image is a desktop: it runs its own session, with room for a browser.
    let start = format!(
        "run -d --name openrustbot-{bot} --label openrustbot.bot={bot} --init --network bridge -v openrustbot-{bot}-home:/root --hostname computer --memory 4g --cpus 2 --pids-limit 4096 --shm-size 1g -e LANG="
    );
    assert!(made[0].starts_with(&start), "{}", made[0]);
    assert!(made[0].ends_with(&format!(" {}", server::computer::image::TAG.as_str())), "{}", made[0]);
    for never in [
        "--privileged",
        "docker.sock",
        "--cap-add",
        "--pid=",
        "--net=host",
        "--network host",
        "--device",
    ] {
        assert!(!made[0].contains(never), "{never}");
    }
    assert_eq!(
        made[0].matches(" -v ").count(),
        1,
        "the bot's own volume is the only mount beside the way out"
    );

    // Later calls only exec: no other container is made and docker is not asked what exists. The first start also
    // asked once whether the screen listens.
    let (_, again) = call(&s, &key, "computer_run", json!({ "command": "echo again" })).await;
    assert!(again.contains("again"));
    assert_eq!(
        (
            fake.count("run "),
            fake.count("inspect "),
            fake.count("exec ")
        ),
        (1, 1, 3),
        "{:?}",
        fake.log()
    );
    assert!(
        fake.log()
            .last()
            .unwrap()
            .starts_with(&"exec -w /root -e ORB_RUN=".to_string()),
        "{:?}",
        fake.log()
    );
    assert!(
        fake.log()
            .last()
            .unwrap()
            .ends_with(" 120 echo again")
    );

    // A failing command is an answer, with what it said on both streams.
    let (failed, said) = call(
        &s,
        &key,
        "computer_run",
        json!({ "command": "echo out; echo err >&2; exit 3" }),
    )
    .await;
    assert!(!failed);
    assert_eq!(said, "exit code: 3\nstdout:\nout\nstderr:\nerr");

    // Long output keeps its end and says what is missing.
    let (_, long) = call(
        &s,
        &key,
        "computer_run",
        json!({ "command": "yes abcdefghij | head -c 50000; echo THE-END" }),
    )
    .await;
    assert!(
        long.contains("THE-END")
            && long.contains("stdout: the first ")
            && long.contains("bytes are not shown"),
        "{}",
        &long[long.len().saturating_sub(300)..]
    );
    assert!(long.len() < 13_000, "{}", long.len());

    // The timeout is the agent's to give, up to a limit.
    let (failed, _) = call(&s, &key, "computer_run", json!({})).await;
    assert!(failed);
    s.shutdown().await;
}

#[tokio::test]
async fn a_command_that_overruns_goes_on_in_the_background_with_its_output_kept() {
    let dir = tempfile::tempdir().unwrap();
    let (s, fake, key, _, bot, _) = setup(dir.path()).await;
    turn_computer(&s, &bot, true).await;
    let started = std::time::Instant::now();
    let long = json!({ "command": "echo started; echo careful >&2; sleep 3; echo finished; exit 4", "timeout_s": 1 });
    let (failed, said) = call(&s, &key, "computer_run", long).await;
    assert!(!failed, "{said}");
    assert!(started.elapsed() < std::time::Duration::from_secs(3), "{:?}", started.elapsed());
    assert!(said.starts_with("The command did not finish in 1 seconds, so it goes on in the background as job "), "{said}");
    assert!(said.contains("started") && said.contains("careful") && !said.contains(" left"), "{said}");
    assert!(!fake.exists("killed"), "{:?}", fake.log());

    // The computer works meanwhile, and a command that ends in time leaves no files behind.
    let (_, ok) = call(&s, &key, "computer_run", json!({ "command": "echo fine; exit 3" })).await;
    assert!(ok.starts_with("exit code: 3") && ok.contains("fine"), "{ok}");
    let id = said.split("as job ").nth(1).unwrap().split(';').next().unwrap().to_owned();
    let jobs = fake.dir.join("home/.orb-jobs");
    let names = || std::fs::read_dir(&jobs).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>();
    assert!(names().iter().all(|n| n.starts_with(&id)), "{:?}", names());

    // It ends by itself, with all it wrote and its exit code where `orb-job` looks for them.
    for _ in 0..100 {
        if jobs.join(format!("{id}.exit")).exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let read = |end: &str| std::fs::read_to_string(jobs.join(format!("{id}.{end}"))).unwrap();
    assert_eq!((read("exit").trim(), read("log").as_str(), read("err").as_str()), ("4", "started\nfinished\n", "careful\n"));
    fake.set("job_done", "");
    let (_, told) = call(&s, &key, "computer_job", json!({ "id": id })).await;
    assert!(told.starts_with("exit code: 0") && told.contains("careful"), "{told}");

    // One nobody asks about again lets the computer sleep once it ended, without the desktop's `orb-job`.
    let (_, said) = call(&s, &key, "computer_run", json!({ "command": "sleep 2", "timeout_s": 1 })).await;
    let id = said.split("as job ").nth(1).unwrap().split(';').next().unwrap().to_owned();
    s.app.computers.stop_idle(&s.app, std::time::Duration::ZERO).await;
    assert_eq!(fake.count("stop "), 0, "it still runs: {:?}", fake.log());
    for _ in 0..100 {
        if jobs.join(format!("{id}.exit")).exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    s.app.computers.stop_idle(&s.app, std::time::Duration::ZERO).await;
    assert_eq!(fake.count("stop "), 1, "{:?}", fake.log());
    s.shutdown().await;
}

#[tokio::test]
async fn files_are_written_read_and_sent_to_the_chat() {
    let dir = tempfile::tempdir().unwrap();
    let (s, fake, key, chat, bot, owner) = setup(dir.path()).await;
    turn_computer(&s, &bot, true).await;

    let (failed, said) = call(
        &s,
        &key,
        "computer_write_file",
        json!({ "path": "notes/a.txt", "content": "line one\nçok güzel\n" }),
    )
    .await;
    assert!(!failed, "{said}");
    assert!(said.contains("/root/notes/a.txt"), "{said}");
    let (failed, read) = call(
        &s,
        &key,
        "computer_read_file",
        json!({ "path": "/root/notes/a.txt" }),
    )
    .await;
    assert!(!failed && read == "line one\nçok güzel\n", "{read:?}");
    let (failed, missing) = call(
        &s,
        &key,
        "computer_read_file",
        json!({ "path": "nope.txt" }),
    )
    .await;
    assert!(failed && missing.contains("No such file"), "{missing}");
    for bad in ["a\u{0}b"] {
        let (failed, said) = call(
            &s,
            &key,
            "computer_write_file",
            json!({ "path": bad, "content": "x" }),
        )
        .await;
        assert!(failed && said.contains("NUL"), "{said}");
        let (failed, _) = call(&s, &key, "computer_read_file", json!({ "path": bad })).await;
        assert!(failed);
    }
    let (_, big) = call(
        &s,
        &key,
        "computer_write_file",
        json!({ "path": "big.txt", "content": "x".repeat(250_000) }),
    )
    .await;
    let (_, cut) = call(&s, &key, "computer_read_file", json!({ "path": "big.txt" })).await;
    assert!(
        big.contains("250000") && cut.contains("[cut: only the first 200000 bytes"),
        "{big} / {}",
        &cut[cut.len() - 80..]
    );

    let (failed, sent) = call(
        &s,
        &key,
        "computer_send_file",
        json!({ "path": "notes/a.txt" }),
    )
    .await;
    assert!(
        !failed && sent.contains("a.txt") && sent.contains("to the chat"),
        "{sent}"
    );
    // Read by the container's own `cat`: `docker cp` would bring a link out as a link onto the server's disk.
    assert_eq!(fake.count("cp "), 0, "no file is copied out onto the server's disk");
    let parts: Vec<String> =
        sqlx::query_scalar("SELECT parts FROM messages WHERE chat = ? AND author_id = ?")
            .bind(&chat)
            .bind(&bot)
            .fetch_all(&s.app.hub.read)
            .await
            .unwrap();
    let file: Value = parts
        .iter()
        .filter_map(|p| serde_json::from_str::<Vec<Value>>(p).ok())
        .flatten()
        .find(|p| p["kind"] == "file")
        .expect("a file part");
    assert_eq!(file["name"], "a.txt");
    let (_, path) = server::files::get(&s.app, &owner, file["id"].as_str().unwrap())
        .await
        .unwrap()
        .expect("the file is the person's");
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        "line one\nçok güzel\n"
    );
    let (failed, said) = call(
        &s,
        &key,
        "computer_send_file",
        json!({ "path": "absent.bin" }),
    )
    .await;
    assert!(failed && said.contains("not a file"), "{said}");
    s.shutdown().await;
}

/// The browser on the computer reads the computer's disk: a path of the server's, given as it is, would be an empty
/// file to the page.
#[tokio::test]
async fn files_for_a_page_in_the_computers_browser_are_brought_to_the_computer() {
    let dir = tempfile::tempdir().unwrap();
    let (s, fake, _, chat, bot, owner) = setup(dir.path()).await;
    turn_computer(&s, &bot, true).await;
    let caller = server::mcp::Caller { chat, bot: bot.clone(), person: owner };
    let own = s.app.config.data_dir.join("workspaces").join(&bot);
    for folder in ["a", "b"] {
        std::fs::create_dir_all(own.join(folder)).unwrap();
        std::fs::write(own.join(folder).join("yıl sonu.png"), [b"\x89PNG\0\xff", folder.as_bytes()].concat()).unwrap();
    }
    let elsewhere = s.app.config.data_dir.join("elsewhere.txt");
    std::fs::write(&elsewhere, "not yours").unwrap();
    std::fs::create_dir_all(fake.dir.join("fs/root/Downloads")).unwrap();
    std::fs::write(fake.dir.join("fs/root/Downloads/there.pdf"), "pdf").unwrap();
    let files = async |paths: &[&str]| {
        let paths: Vec<String> = paths.iter().map(|p| (*p).to_owned()).collect();
        server::browser_steps::computer_files(&s.app, &caller, &paths).await.map_err(|e| e.to_string())
    };

    let full = own.join("b/yıl sonu.png");
    let given = files(&["a/yıl sonu.png", full.to_str().unwrap(), "/root/Downloads/there.pdf"]).await.unwrap();
    assert_eq!(given[2], "/root/Downloads/there.pdf", "a file already there is given as it is");
    assert_ne!(given[0], given[1]);
    for (path, folder) in given.iter().zip(["a", "b"]) {
        assert!(path.starts_with("/root/") && path.ends_with("/yıl sonu.png"), "{path}");
        let there = std::fs::read(format!("{}/fs{path}", fake.dir.display())).unwrap();
        assert_eq!(there, std::fs::read(own.join(folder).join("yıl sonu.png")).unwrap());
    }

    // A path that is nowhere, or another's on the server, is refused in words, and nothing is copied.
    let copies = || fake.log().iter().filter(|l| l.contains("orb-uploads")).count();
    let before = copies();
    for bad in ["/root/Downloads/nope.png", elsewhere.to_str().unwrap()] {
        let said = files(&["a/yıl sonu.png", bad]).await.unwrap_err();
        assert!(said.contains("neither in your folders nor on your computer"), "{said}");
    }
    let said = files(&["nope.png"]).await.unwrap_err();
    assert!(said.contains("There is no file"), "{said}");
    assert_eq!(copies(), before);

    // A copy cut short is not given to the page.
    fake.set("cutoff", "");
    let said = files(&["a/yıl sonu.png"]).await.unwrap_err();
    assert!(said.contains("whole"), "{said}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_stopped_container_starts_again_and_the_computer_is_stopped_when_idle_and_when_the_server_stops()
 {
    let dir = tempfile::tempdir().unwrap();
    let (s, fake, key, _, bot, _) = setup(dir.path()).await;
    turn_computer(&s, &bot, true).await;
    call(&s, &key, "computer_run", json!({ "command": "echo 1" })).await;

    // Stopped behind our back: docker says it is not running, and the call starts it and goes on.
    fake.set("running", "false");
    let (failed, said) = call(&s, &key, "computer_run", json!({ "command": "echo two" })).await;
    assert!(!failed && said.contains("two"), "{said}");
    assert_eq!(
        (fake.count("start "), fake.count("run ")),
        (1, 1),
        "{:?}",
        fake.log()
    );

    // Nobody used it for a while: it is stopped, not removed, and the next call starts it.
    s.app
        .computers
        .stop_idle(&s.app, std::time::Duration::from_secs(3600))
        .await;
    assert_eq!(fake.count("stop "), 0, "not idle yet");
    s.app.computers.stop_idle(&s.app, std::time::Duration::ZERO).await;
    assert_eq!(fake.count("stop "), 1);
    assert!(fake.exists("container") && fake.count("rm ") == 0);
    let (_, said) = call(&s, &key, "computer_run", json!({ "command": "echo three" })).await;
    assert!(said.contains("three"));
    assert_eq!(
        (fake.count("start "), fake.count("run ")),
        (2, 1),
        "{:?}",
        fake.log()
    );

    s.shutdown().await;
    let stops: Vec<String> = fake
        .log()
        .into_iter()
        .filter(|l| l.starts_with("stop "))
        .collect();
    assert_eq!(stops.len(), 2, "the server stopping stops it: {stops:?}");
    assert!(stops[1].ends_with(&format!("openrustbot-{bot}")));
    assert_eq!(
        std::fs::read_to_string(fake.dir.join("running"))
            .unwrap()
            .trim(),
        "false"
    );
    assert!(fake.exists("container") && !fake.exists("volume_removed"));
}

#[tokio::test]
async fn a_computer_left_running_by_a_killed_server_is_taken_on_and_put_to_sleep_when_idle() {
    let dir = tempfile::tempdir().unwrap();
    let (s, fake, key, _, bot, _) = setup(dir.path()).await;
    turn_computer(&s, &bot, true).await;
    call(&s, &key, "computer_run", json!({ "command": "echo 1" })).await;
    s.shutdown().await;
    // A killed server stops nothing: the container still runs.
    fake.set("running", "true");

    let s = Server::start(&dir.path().join("data")).await;
    s.app.computers.use_docker(fake.program());
    let state = || s.app.computers.state(&bot);
    assert_eq!(state().status, protocol::ComputerPhase::Off, "a new server does not know it yet");
    s.app.computers.take_on_leftovers(&s.app).await;
    assert_eq!(state().status, protocol::ComputerPhase::Running, "{:?}", fake.log());

    let stops = fake.count("stop ");
    s.app.computers.stop_idle(&s.app, std::time::Duration::from_secs(3600)).await;
    assert_eq!(fake.count("stop "), stops, "the quiet time counts from when it was found");
    s.app.computers.stop_idle(&s.app, std::time::Duration::ZERO).await;
    assert_eq!(fake.count("stop "), stops + 1, "{:?}", fake.log());
    assert_eq!(state().status, protocol::ComputerPhase::Off);
    s.shutdown().await;
}

#[tokio::test]
async fn a_background_command_keeps_the_computer_awake_only_while_it_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (s, fake, key, _, bot, _) = setup(dir.path()).await;
    turn_computer(&s, &bot, true).await;
    let (failed, said) = call(&s, &key, "computer_run", json!({ "command": "sleep 100", "background": true })).await;
    assert!(!failed, "{said}");

    s.app.computers.stop_idle(&s.app, std::time::Duration::ZERO).await;
    assert_eq!(fake.count("stop "), 0, "the command still runs: {:?}", fake.log());

    // It ended and the bot never asked about it again: the computer is asked, and goes to sleep.
    let job = std::fs::read_to_string(fake.dir.join("job")).unwrap();
    fake.set(&format!("home/.orb-jobs/{}.exit", job.trim()), "0");
    s.app.computers.stop_idle(&s.app, std::time::Duration::ZERO).await;
    assert_eq!(fake.count("stop "), 1, "{:?}", fake.log());
    s.shutdown().await;
}

#[tokio::test]
async fn an_older_apps_switch_turned_off_keeps_the_computer_and_a_reset_removes_the_files() {
    let dir = tempfile::tempdir().unwrap();
    let (s, fake, key, _, bot, _) = setup(dir.path()).await;
    call(&s, &key, "computer_run", json!({ "command": "echo 1" })).await;
    assert!(fake.exists("container"));

    assert_eq!(turn_computer(&s, &bot, false).await.computer, Some(true));
    assert!(
        fake.exists("container") && !fake.log().iter().any(|l| l.starts_with("rm ")),
        "{:?}",
        fake.log()
    );

    let (status, body) = s
        .http(
            "POST",
            &format!("/api/bots/{bot}/computer/reset"),
            None,
            &[],
        )
        .await;
    assert_eq!(status, 204, "{body}");
    assert!(!fake.exists("container") && fake.exists("volume_removed"));
    assert!(
        fake.log()
            .iter()
            .any(|l| l == &format!("volume rm --force openrustbot-{bot}-home")),
        "{:?}",
        fake.log()
    );
    // The next use makes a fresh one.
    let (failed, _) = call(&s, &key, "computer_run", json!({ "command": "echo 2" })).await;
    assert!(!failed);
    assert_eq!(fake.count("run "), 2);
    s.shutdown().await;
}

#[tokio::test]
async fn the_image_is_the_owners_choice_and_nothing_that_docker_would_read_as_an_option() {
    let dir = tempfile::tempdir().unwrap();
    let (s, fake, key, _, bot, _) = setup(dir.path()).await;
    for bad in ["--privileged", "-v /:/host", "a b", "x;y"] {
        let (status, body) = patch(&s, &bot, json!({ "computerImage": bad })).await;
        assert_eq!(status, 400, "{bad}: {body}");
    }
    let (status, body) = patch(
        &s,
        &bot,
        json!({ "computer": true, "computerImage": "alpine:3.20" }),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let bot_now: protocol::Bot = serde_json::from_str(&body).unwrap();
    assert_eq!(bot_now.computer_image.as_deref(), Some("alpine:3.20"));
    call(&s, &key, "computer_run", json!({ "command": "echo 1" })).await;
    assert!(
        fake.log()
            .iter()
            .any(|l| l.starts_with("run ") && l.contains(" alpine:3.20 sleep infinity"))
    );

    // Another image: the container is made again from it, the volume (the files) is not touched.
    let (_, body) = patch(&s, &bot, json!({ "computerImage": "ubuntu:24.04" })).await;
    assert_eq!(
        serde_json::from_str::<protocol::Bot>(&body)
            .unwrap()
            .computer_image
            .as_deref(),
        Some("ubuntu:24.04")
    );
    s.app.computers.stop(&s.app, &bot).await;
    let (failed, said) = call(&s, &key, "computer_run", json!({ "command": "echo 2" })).await;
    assert!(!failed, "{said}");
    assert_eq!(fake.count("rm "), 1);
    assert!(
        fake.log()
            .iter()
            .rfind(|l| l.starts_with("run "))
            .unwrap()
            .contains(" ubuntu:24.04 sleep infinity")
    );
    assert!(!fake.exists("volume_removed"));

    // Empty goes back to the server's default.
    let (_, body) = patch(&s, &bot, json!({ "computerImage": "" })).await;
    assert_eq!(
        serde_json::from_str::<protocol::Bot>(&body)
            .unwrap()
            .computer_image,
        None
    );
    s.shutdown().await;
}

#[tokio::test]
async fn a_missing_stopped_or_unable_docker_gives_a_clear_message_and_the_status_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let (s, fake, key, _, bot, _) = setup(dir.path()).await;
    turn_computer(&s, &bot, true).await;

    let status = || async {
        let (code, body) = s.http("GET", "/api/computer", None, &[]).await;
        assert_eq!(code, 200, "{body}");
        serde_json::from_str::<protocol::ComputerStatus>(&body).unwrap()
    };
    let st = status().await;
    assert!(
        st.available
            && st.reason.is_none()
            && st.binary.as_deref() == Some(fake.program().to_str().unwrap()),
        "{st:?}"
    );
    assert_eq!(st.default_image, server::computer::image::TAG.as_str());

    // The daemon is not running.
    fake.set("down", "");
    fake.set("running", "false");
    std::fs::remove_file(fake.dir.join("container")).ok();
    let st = status().await;
    assert!(
        !st.available
            && st
                .reason
                .as_deref()
                .unwrap()
                .contains("Cannot connect to the Docker daemon"),
        "{st:?}"
    );

    // The image cannot be pulled: the reason is told, nothing panics, and the next try is a fresh one.
    fake.set("pullfail", "");
    let (failed, said) = call(&s, &key, "computer_run", json!({ "command": "echo hi" })).await;
    assert!(
        failed
            && said.contains(&format!("could not be made from {}", server::computer::image::TAG.as_str()))
            && said.contains("pull access denied"),
        "{said}"
    );
    std::fs::remove_file(fake.dir.join("pullfail")).unwrap();
    std::fs::remove_file(fake.dir.join("down")).unwrap();
    let (failed, said) = call(&s, &key, "computer_run", json!({ "command": "echo hi" })).await;
    assert!(!failed && said.contains("hi"), "{said}");

    // No docker program at all.
    s.app.computers.use_docker("/nonexistent/docker".into());
    s.app.computers.stop_all(&s.app).await;
    let (failed, said) = call(&s, &key, "computer_run", json!({ "command": "echo hi" })).await;
    assert!(
        failed
            && said
                .contains("OPENRUSTBOT_DOCKER points at /nonexistent/docker, which is not a file"),
        "{said}"
    );
    let (failed, said) = call(
        &s,
        &key,
        "computer_write_file",
        json!({ "path": "a", "content": "b" }),
    )
    .await;
    assert!(failed && said.contains("not a file"), "{said}");
    let st = status().await;
    assert!(!st.available && st.binary.is_none() && st.reason.unwrap().contains("not a file"));
    // Turning the setting off without docker is no failure.
    turn_computer(&s, &bot, false).await;
    s.shutdown().await;
}

/// A grey picture of the screen, as `orb-shot` gives one.
fn screen_png(width: u32, height: u32) -> Vec<u8> {
    let mut out = vec![];
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Grayscale);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&vec![128; (width * height) as usize]).unwrap();
    drop(writer);
    out
}

#[tokio::test]
async fn the_screen_reaches_the_bot_as_a_picture_and_its_steps_wait_while_the_person_has_control() {
    let dir = tempfile::tempdir().unwrap();
    let (s, fake, key, _, bot, _) = setup(dir.path()).await;
    turn_computer(&s, &bot, true).await;
    std::fs::write(fake.dir.join("shot.png"), screen_png(320, 200)).unwrap();
    let names = tool_names(&s, &key).await;
    for n in ["computer_screenshot", "computer_click", "computer_type", "computer_key", "computer_job"] {
        assert!(names.contains(&n.to_owned()), "{n} in {names:?}");
    }

    // The engine is given the picture itself, beside the words.
    let r = rpc(&s, &key, "tools/call", json!({ "name": "computer_screenshot", "arguments": {} })).await;
    let content = &r["result"]["content"];
    assert_eq!(content[1]["type"], "image", "{r}");
    assert_eq!(content[1]["mimeType"], "image/png");
    use base64::Engine;
    let picture = base64::engine::general_purpose::STANDARD.decode(content[1]["data"].as_str().unwrap()).unwrap();
    assert!(picture.starts_with(b"\x89PNG"));

    let (failed, said) = call(&s, &key, "computer_click", json!({ "x": 10, "y": 20, "button": "right" })).await;
    assert!(!failed, "{said}");
    let clicks = || fake.log().iter().filter(|l| l.contains(" xdotool ")).cloned().collect::<Vec<_>>();
    assert!(clicks()[0].ends_with("xdotool mousemove 10 20 click --repeat 1 3"), "{:?}", clicks());

    let (code, body) = s.http("GET", &format!("/api/bots/{bot}/computer"), None, &[]).await;
    assert_eq!(code, 200, "{body}");
    let state: protocol::ComputerState = serde_json::from_str(&body).unwrap();
    assert!(state.status == protocol::ComputerPhase::Running && state.desktop && state.controller.is_none(), "{state:?}");

    // Control is taken from an open screen, since closing that screen is what hands it back.
    let control = json!({ "viewer": "viewer-one", "on": true }).to_string();
    let (code, body) = s.http("POST", &format!("/api/bots/{bot}/computer/control"), Some(&control), &[("Content-Type", "application/json")]).await;
    assert!(code == 400 && body.contains("Open the computer's screen first"), "{code} {body}");

    // While the person has it the bot's step waits; it is not taken afterwards, since it was aimed at the screen before.
    s.app.computers.screen_opened(&bot, "viewer-one");
    let (code, body) = s.http("POST", &format!("/api/bots/{bot}/computer/control"), Some(&control), &[("Content-Type", "application/json")]).await;
    assert_eq!(code, 200, "{body}");
    let release = async {
        for _ in 0..200 {
            if s.app.computers.state(&bot).waiting {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(s.app.computers.state(&bot).waiting, "the step waits for the person");
        s.app.computers.screen_closed(&s.app, &bot, "viewer-one");
    };
    let ((failed, said), ()) = tokio::join!(call(&s, &key, "computer_click", json!({ "x": 1, "y": 2 })), release);
    assert!(!failed && said.contains("not done"), "{said}");
    assert_eq!(clicks().len(), 1, "{:?}", clicks());
    let state = s.app.computers.state(&bot);
    assert!(!state.waiting && state.controller.is_none(), "{state:?}");
    s.shutdown().await;
}

async fn sleep_status(s: &Server) -> protocol::ComputerStatus {
    let (code, body) = s.http("GET", "/api/computer", None, &[]).await;
    assert_eq!(code, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn choose_sleep(s: &Server, minutes: i64) -> (u16, String) {
    s.http("PATCH", "/api/computer", Some(&json!({ "sleepMinutes": minutes }).to_string()), &[]).await
}

#[tokio::test]
async fn on_the_desktop_apps_server_computers_sleep_after_ten_minutes_or_the_time_a_manager_chose() {
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start_with(dir.path(), |c| c.local = true).await;
    s.app.computers.use_docker("/nonexistent/docker".into());
    assert_eq!(sleep_status(&s).await.sleep_minutes, Some(protocol::COMPUTER_SLEEP_DEFAULT));
    assert_eq!(server::computer::sleep::after(&s.app).await, Duration::from_secs(10 * 60));

    let (code, body) = choose_sleep(&s, 60).await;
    assert_eq!(code, 200, "{body}");
    assert_eq!(serde_json::from_str::<protocol::ComputerStatus>(&body).unwrap().sleep_minutes, Some(60));
    for wrong in [0, 4, 1441] {
        assert_eq!(choose_sleep(&s, wrong).await.0, 400, "{wrong} minutes");
    }
    assert_eq!(server::computer::sleep::after(&s.app).await, Duration::from_secs(60 * 60));
    s.shutdown().await;

    let s = Server::start_with(dir.path(), |c| c.local = true).await;
    s.app.computers.use_docker("/nonexistent/docker".into());
    assert_eq!(sleep_status(&s).await.sleep_minutes, Some(60), "the choice outlives a restart");
    s.shutdown().await;

    let s = Server::start(dir.path()).await;
    s.app.computers.use_docker("/nonexistent/docker".into());
    assert_eq!(sleep_status(&s).await.sleep_minutes, None, "a server elsewhere keeps its own time");
    assert_eq!(server::computer::sleep::after(&s.app).await, server::computer::IDLE);
    assert_ne!(choose_sleep(&s, 15).await.0, 200);
    s.shutdown().await;
}

#[tokio::test]
async fn a_screen_opened_on_a_computer_docker_stopped_behind_the_servers_back_starts_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let (s, fake, key, _, bot, _) = setup(dir.path()).await;
    turn_computer(&s, &bot, true).await;
    call(&s, &key, "computer_run", json!({ "command": "echo 1" })).await;
    let state = || s.app.computers.state(&bot);
    assert_eq!(state().status, protocol::ComputerPhase::Running);

    // Docker restarted: the container stopped and nobody told the server.
    fake.set("running", "false");
    let starts = fake.count("start ");
    let api = client::Api::new(client::Endpoint { base: format!("http://{}", s.addr), key: KEY.into() });
    let refused = api.open_screen(&bot, "viewer-one").await;
    assert!(refused.is_err(), "a stopped computer has no screen to show");

    let woke = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        while state().status != protocol::ComputerPhase::Running || fake.count("start ") == starts {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(woke.is_ok(), "{:?} {:?}", state(), fake.log());
    assert_eq!(std::fs::read_to_string(fake.dir.join("running")).unwrap().trim(), "true");
    s.shutdown().await;
}
