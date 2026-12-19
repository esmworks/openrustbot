//! Local mode with the real server program: the app starts it once, joins it after that, and stops it; a
//! second server never starts on the same folder.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_openrustbot-server");
// The script engine installs no agent CLIs.
const SCRIPT: &[&str] = &["--engine", "script"];

async fn stopped(pid: u32) -> bool {
    let deadline = Instant::now() + Duration::from_secs(15);
    while client::local::alive(pid) && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    !client::local::alive(pid)
}

/// Whether `pid` has left the process table, a zombie included.
#[cfg(unix)]
async fn reaped(pid: u32) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let out = std::process::Command::new("ps").args(["-o", "stat=", "-p", &pid.to_string()]).output().unwrap();
        if String::from_utf8_lossy(&out.stdout).trim().is_empty() {
            return true;
        }
        if Instant::now() > deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
async fn the_app_starts_one_server_joins_it_and_stops_it() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = client::local::join_or_start(&data, BIN.as_ref(), SCRIPT).await.unwrap();
    let pid = first.stop_on_quit.expect("the app started it");
    assert!(client::local::alive(pid));
    let state = client::Api::new(first.endpoint.clone()).state().await.unwrap();
    assert_eq!(state.chats.len(), 1);

    // Reopened, the app finds it, starts nothing, and still stops it on quit.
    let second = client::local::join_or_start(&data, BIN.as_ref(), SCRIPT).await.unwrap();
    assert_eq!((second.stop_on_quit, second.endpoint.base.as_str()), (Some(pid), first.endpoint.base.as_str()));

    // A second server on the same folder refuses to start, and the first goes on.
    let out = std::process::Command::new(BIN).arg("--data-dir").arg(&data).args(["--listen", "127.0.0.1:0"]).args(SCRIPT).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("another server already works on"), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(client::local::running(&data).await.is_some());

    client::local::stop(pid);
    assert!(stopped(pid).await, "the server stops on TERM");
    assert!(!data.join(protocol::LOCAL_SERVER_FILE).exists(), "a stopped server takes its file away");
    assert!(client::local::running(&data).await.is_none());

    // A file left by a server that died without cleaning up is not taken for a running one.
    std::fs::write(data.join(protocol::LOCAL_SERVER_FILE), format!(r#"{{"pid":{pid},"port":1,"desktop":true}}"#)).unwrap();
    let third = client::local::join_or_start(&data, BIN.as_ref(), SCRIPT).await.unwrap();
    let again = third.stop_on_quit.expect("a new server");
    assert_ne!(again, pid);
    client::local::stop(again);
    assert!(stopped(again).await);
}

/// A server that runs but is slow to answer is neither taken for stopped nor doubled: the app waits for it.
#[cfg(unix)]
#[tokio::test]
async fn a_slow_server_is_waited_for_not_doubled() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = client::local::join_or_start(&data, BIN.as_ref(), SCRIPT).await.unwrap();
    let pid = first.stop_on_quit.unwrap();
    let signal = |name: &str| assert!(std::process::Command::new("kill").arg(name).arg(pid.to_string()).status().unwrap().success());

    // Held still, it does not answer: the watchdog sees it silent, and opening the app or finding it again waits.
    signal("-STOP");
    assert_eq!(client::local::health(&data, Duration::from_secs(1)).await, client::local::Health::Silent(pid));
    let opening = tokio::spawn({
        let data = data.clone();
        async move { client::local::join_or_start(&data, BIN.as_ref(), SCRIPT).await }
    });
    let finding = tokio::spawn({
        let data = data.clone();
        async move { client::local::find_or_restart(&data, BIN.as_ref(), SCRIPT).await }
    });
    tokio::time::sleep(Duration::from_secs(5)).await;
    signal("-CONT");

    let opened = opening.await.unwrap().unwrap();
    assert_eq!((opened.stop_on_quit, opened.endpoint.base.as_str()), (Some(pid), first.endpoint.base.as_str()));
    let found = finding.await.unwrap().unwrap();
    assert!(matches!(found, client::local::Found::Running(ref local) if local.stop_on_quit == Some(pid)), "{found:?}");
    assert_eq!(client::local::health(&data, Duration::from_secs(5)).await, client::local::Health::Answers);

    client::local::stop(pid);
    assert!(stopped(pid).await);
}

#[tokio::test]
async fn a_server_started_by_hand_goes_on_when_the_app_quits() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let mut by_hand = std::process::Command::new(BIN)
        .arg("--data-dir")
        .arg(&data)
        .args(["--listen", "127.0.0.1:0"])
        .args(SCRIPT)
        .env_remove("OPENRUSTBOT_STARTED_BY_DESKTOP")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let joined = loop {
        if let Some(local) = client::local::joined(&data).await {
            break local;
        }
        assert!(Instant::now() < deadline, "the server answers");
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    assert_eq!(joined.stop_on_quit, None);
    client::local::stop(by_hand.id());
    by_hand.wait().unwrap();
}

#[tokio::test]
async fn a_server_that_cannot_start_says_where_to_look() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let err = client::local::join_or_start(&data, BIN.as_ref(), &["--engine", "nope"]).await.unwrap_err();
    assert!(format!("{err:#}").contains("server.log"), "{err:#}");
}

/// The feed's next report other than an event.
async fn next(feed: &mut tokio::sync::mpsc::UnboundedReceiver<client::Update>) -> client::Update {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match tokio::time::timeout(left, feed.recv()).await.expect("the feed reports in time").unwrap() {
            client::Update::Event(_) => {}
            update => return update,
        }
    }
}

#[tokio::test]
async fn the_feed_follows_a_server_started_again_on_another_port() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = client::local::join_or_start(&data, BIN.as_ref(), SCRIPT).await.unwrap();
    let find = {
        let data = data.clone();
        move || {
            let data = data.clone();
            async move { client::local::running(&data).await }
        }
    };
    let mut feed = client::connect_following(first.endpoint.clone(), None, find);
    assert_eq!(next(&mut feed).await, client::Update::Connected);

    // The server is started again; the new one listens on a port of its own.
    let pid = first.stop_on_quit.unwrap();
    client::local::stop(pid);
    assert!(stopped(pid).await);
    let second = client::local::join_or_start(&data, BIN.as_ref(), SCRIPT).await.unwrap();
    assert_ne!(second.endpoint, first.endpoint);

    let moved = loop {
        match next(&mut feed).await {
            client::Update::Disconnected(_) => {}
            update => break update,
        }
    };
    assert_eq!(moved, client::Update::Moved(second.endpoint.clone()));
    assert_eq!(next(&mut feed).await, client::Update::Connected);

    // The app's requests follow, through every clone of its `Api`.
    let api = client::Api::new(first.endpoint.clone());
    let clone = api.clone();
    api.set_endpoint(second.endpoint.clone());
    assert!(clone.state().await.is_ok());

    drop(feed);
    let pid = second.stop_on_quit.unwrap();
    client::local::stop(pid);
    assert!(stopped(pid).await);
}

/// Ends `pid` at once, as a crash would.
fn kill_hard(pid: u32) -> bool {
    let mut command = if cfg!(windows) {
        let mut c = std::process::Command::new("taskkill");
        c.args(["/F", "/PID", &pid.to_string()]);
        c
    } else {
        let mut c = std::process::Command::new("kill");
        c.args(["-KILL", &pid.to_string()]);
        c
    };
    command.status().unwrap().success()
}

#[tokio::test]
async fn a_crashed_server_is_started_again_and_a_stopped_one_is_not() {
    use client::local::Found;
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");

    // Stopped on request: it takes its file away, and nothing starts in its place.
    let first = client::local::join_or_start(&data, BIN.as_ref(), SCRIPT).await.unwrap();
    let pid = first.stop_on_quit.unwrap();
    client::local::stop(pid);
    assert!(stopped(pid).await);
    assert!(!client::local::crashed(&data));
    let found = client::local::find_or_restart(&data, BIN.as_ref(), SCRIPT).await.unwrap();
    assert!(matches!(found, Found::Stopped), "{found:?}");

    // Killed: its file stays, naming a process that is gone, and a new server takes its place.
    let second = client::local::join_or_start(&data, BIN.as_ref(), SCRIPT).await.unwrap();
    let pid = second.stop_on_quit.unwrap();
    assert!(matches!(client::local::find_or_restart(&data, BIN.as_ref(), SCRIPT).await.unwrap(), Found::Running(_)));
    assert!(kill_hard(pid));
    assert!(stopped(pid).await);
    assert!(client::local::crashed(&data));
    let Found::Restarted(third) = client::local::find_or_restart(&data, BIN.as_ref(), SCRIPT).await.unwrap() else {
        panic!("a crashed server is started again");
    };
    let again = third.stop_on_quit.expect("started by the app");
    assert_ne!(again, pid);
    assert!(client::Api::new(third.endpoint).state().await.is_ok());
    assert!(!client::local::crashed(&data));
    client::local::stop(again);
    assert!(stopped(again).await);
}

#[cfg(unix)]
#[tokio::test]
async fn a_server_that_stopped_answering_is_replaced() {
    use client::local::Health;
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = client::local::join_or_start(&data, BIN.as_ref(), SCRIPT).await.unwrap();
    let pid = first.stop_on_quit.unwrap();
    assert_eq!(client::local::health(&data, Duration::from_secs(5)).await, Health::Answers);

    // Frozen: the process is there, its port takes no answer out of it.
    let signal = |name: &str, pid: u32| std::process::Command::new("kill").args([name, &pid.to_string()]).status().unwrap();
    assert!(signal("-STOP", pid).success());
    assert_eq!(client::local::health(&data, Duration::from_secs(1)).await, Health::Silent(pid));

    let second = client::local::replace(&data, pid, BIN.as_ref(), SCRIPT).await.unwrap();
    assert!(!client::local::alive(pid), "the frozen server is ended");
    assert!(reaped(pid).await, "its end is collected, so it does not stay a zombie");
    let again = second.stop_on_quit.expect("started by the app");
    assert_ne!(again, pid);
    assert_eq!(client::local::health(&data, Duration::from_secs(5)).await, Health::Answers);
    client::local::stop(again);
    assert!(stopped(again).await);

    // A file naming a pid that another program has by now: that program is not taken for the server.
    let other = std::process::Command::new("sleep").arg("30").spawn().unwrap();
    std::fs::write(data.join(protocol::LOCAL_SERVER_FILE), format!(r#"{{"pid":{},"port":1,"desktop":true}}"#, other.id())).unwrap();
    assert_eq!(client::local::health(&data, Duration::from_secs(1)).await, Health::Gone);
    let mut other = other;
    other.kill().unwrap();
    other.wait().unwrap();
}
