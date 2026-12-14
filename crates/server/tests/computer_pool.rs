//! At most so many computers are awake: the one left alone longest sleeps to make room, one in use never does, and a
//! computer service that refuses one too many is answered the same way. Docker is never run: a script that plays it
//! keeps each container's state apart and writes down what it was asked.
#![cfg(unix)]
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::ComputerPhase;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const SCRIPT: &str = r#"#!/bin/sh
D="$(dirname "$0")"
echo "$*" >> "$D/log"
cmd="$1"; shift
for a in "$@"; do last="$a"; done
case "$cmd" in
  version) echo 27.0.0 ;;
  inspect)
    if [ -f "$D/c/$last/image" ]; then echo "$(cat "$D/c/$last/running") $(cat "$D/c/$last/image")"; else echo "Error response from daemon: No such container: $last" >&2; exit 1; fi ;;
  run|start)
    if [ -f "$D/most" ] && [ "$(cat "$D"/c/*/running 2>/dev/null | grep -c true)" -ge "$(cat "$D/most")" ]; then
      echo "Error response from daemon: this server runs at most $(cat "$D/most") computers at once; another goes to sleep when it is left unused, then this one can start" >&2; exit 125
    fi
    if [ "$cmd" = run ]; then
      name=""; prev=""; img=""
      for a in "$@"; do [ "$prev" = --name ] && name="$a"; [ "$a" = sleep ] && [ -z "$img" ] && img="$prev"; prev="$a"; done
      mkdir -p "$D/c/$name"; echo "$img" > "$D/c/$name/image"; echo true > "$D/c/$name/running"; echo 0123456789abcdef
    else
      echo true > "$D/c/$last/running"
    fi ;;
  stop) echo false > "$D/c/$last/running" ;;
  image) echo "" ;;
  *) exit 0 ;;
esac
"#;

struct Fake {
    dir: PathBuf,
}

impl Fake {
    fn new(dir: &Path) -> Fake {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(dir).unwrap();
        let script = dir.join("docker");
        std::fs::write(&script, SCRIPT).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        Fake { dir: dir.to_owned() }
    }

    fn program(&self) -> PathBuf {
        self.dir.join("docker")
    }

    fn stopped(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.join("log"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.strip_prefix("stop --time 3 ").map(str::to_owned))
            .collect()
    }
}

async fn bot(s: &Server, name: &str) -> String {
    let (status, body) = s.http("POST", "/api/bots", Some(&json!({ "name": name, "engine": "claude" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let id = serde_json::from_str::<protocol::Created>(&body).unwrap().bot.id;
    let (status, body) = s.http("PATCH", &format!("/api/bots/{id}"), Some(&json!({ "computerImage": "alpine:3.20" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    id
}

fn container(bot: &str) -> String {
    format!("openrustbot-{bot}")
}

/// Wakes the bot's computer and waits until it is on, or off with the reason.
async fn wake(s: &Server, bot: &str) -> (ComputerPhase, Option<String>) {
    server::computer::Computers::wake(&s.app, bot);
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let state = s.app.computers.state(bot);
        if state.status == ComputerPhase::Running || (state.status == ComputerPhase::Off && state.error.is_some()) {
            return (state.status, state.error);
        }
        assert!(Instant::now() < end, "the computer neither woke nor said why: {state:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn phase(s: &Server, bot: &str) -> ComputerPhase {
    s.app.computers.state(bot).status
}

#[tokio::test]
async fn the_computer_left_alone_longest_sleeps_to_make_room_and_one_in_use_never_does() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(&dir.path().join("fake"));
    let s = Server::start_with(&dir.path().join("data"), |c| c.local = true).await;
    s.app.computers.use_docker(fake.program());
    s.app.computers.set_most(Some(2));
    let (a, b, c) = (bot(&s, "A").await, bot(&s, "B").await, bot(&s, "C").await);

    assert_eq!(wake(&s, &a).await.0, ComputerPhase::Running);
    assert_eq!(wake(&s, &b).await.0, ComputerPhase::Running);
    assert!(fake.stopped().is_empty(), "two fit");

    assert_eq!(wake(&s, &c).await.0, ComputerPhase::Running);
    assert_eq!(fake.stopped(), [container(&a)], "A was left alone longest");
    assert_eq!((phase(&s, &a), phase(&s, &b)), (ComputerPhase::Off, ComputerPhase::Running));

    s.app.computers.screen_opened(&b, "viewer-1");
    assert_eq!(wake(&s, &a).await.0, ComputerPhase::Running);
    assert_eq!(fake.stopped(), [container(&a), container(&c)], "B is watched, so C sleeps though B is older");

    s.app.computers.screen_opened(&a, "viewer-2");
    let (status, why) = wake(&s, &c).await;
    assert_eq!(status, ComputerPhase::Off);
    assert!(why.unwrap().contains("in use"), "every computer awake is watched");
    assert_eq!(fake.stopped().len(), 2, "none in use was put to sleep");
    s.shutdown().await;
}

#[tokio::test]
async fn a_computer_service_that_runs_as_many_as_it_may_gets_room_the_same_way() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(&dir.path().join("fake"));
    std::fs::write(fake.dir.join("most"), "2").unwrap();
    let s = Server::start(&dir.path().join("data")).await;
    s.app.computers.use_docker(fake.program());
    let (a, b, c) = (bot(&s, "A").await, bot(&s, "B").await, bot(&s, "C").await);

    assert_eq!(wake(&s, &a).await.0, ComputerPhase::Running);
    assert_eq!(wake(&s, &b).await.0, ComputerPhase::Running);
    assert_eq!(wake(&s, &c).await.0, ComputerPhase::Running, "the service refused, A slept, C started");
    assert_eq!(fake.stopped(), [container(&a)]);
    s.shutdown().await;
}
