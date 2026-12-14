//! Which install the link names, as versions come, fail to start, and are found broken.
#![cfg(unix)]
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use runtimes::{Artifact, Pinned};
use sha2::{Digest, Sha256};
use std::path::Path;

fn pinned(data: &Path, name: &str, version: &str) -> Pinned {
    Pinned {
        name: name.into(),
        version: version.into(),
        platform: "test".into(),
        artifact: Artifact {
            url: "https://example.invalid/cli.tar.gz".into(),
            sha256: Some("0".repeat(64)),
            sha512: None,
            root: String::new(),
            executable: "bin/cli".into(),
            package: None,
        },
        dir: data.join("runtimes").join(name).join(format!("{version}-test")),
    }
}

/// A whole install of `version` whose CLI prints `says` for its version.
fn installed(data: &Path, name: &str, version: &str, says: &str) -> Pinned {
    use std::os::unix::fs::PermissionsExt;
    let p = pinned(data, name, version);
    let exe = p.executable();
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    let body = format!("#!/bin/sh\necho '{says}'\n");
    std::fs::write(&exe, &body).unwrap();
    std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    let digest: String = Sha256::digest(body.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    std::fs::write(p.dir.join(".installed.json"), serde_json::json!({ "url": p.artifact.url, "executable": digest }).to_string()).unwrap();
    p
}

fn installs(data: &Path, name: &str) -> Vec<String> {
    let mut found: Vec<_> = std::fs::read_dir(data.join("runtimes").join(name))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with("current-"))
        .collect();
    found.sort();
    found
}

fn runs(p: &Pinned) -> String {
    let out = std::process::Command::new(p.current_executable()).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[tokio::test]
async fn an_install_made_before_the_link_is_linked_and_run_at_once() {
    let data = tempfile::tempdir().unwrap();
    let p = installed(data.path(), "before-link", "1.0.0", "1.0.0");
    assert!(p.prepare().unwrap(), "turns need not wait");
    assert_eq!(p.in_use().as_deref(), Some("1.0.0-test"));
    assert_eq!(runs(&p), "1.0.0");
    assert_eq!(std::fs::read_link(p.current()).unwrap(), Path::new("1.0.0-test"), "the link is relative");
}

#[tokio::test]
async fn a_new_version_is_linked_once_it_starts_and_one_earlier_install_is_kept() {
    let data = tempfile::tempdir().unwrap();
    installed(data.path(), "new-version", "0.9.0", "0.9.0");
    let old = installed(data.path(), "new-version", "1.0.0", "1.0.0");
    assert!(old.prepare().unwrap());

    let new = installed(data.path(), "new-version", "1.10.0", "1.10.0 (cli)");
    assert!(!new.prepare().unwrap(), "turns wait for the new version");
    assert_eq!(runs(&new), "1.0.0", "the old one stays linked meanwhile");

    new.take_pinned().await.unwrap();
    assert_eq!(new.in_use().as_deref(), Some("1.10.0-test"));
    assert_eq!(runs(&new), "1.10.0 (cli)");
    assert_eq!(installs(data.path(), "new-version"), ["1.0.0-test", "1.10.0-test"], "the one replaced is kept, older ones go");
    assert!(new.prepare().unwrap(), "the next start need not wait");
}

#[tokio::test]
async fn a_new_version_that_does_not_start_leaves_the_one_before() {
    let data = tempfile::tempdir().unwrap();
    let old = installed(data.path(), "bad-start", "1.0.0", "1.0.0");
    assert!(old.prepare().unwrap());
    let new = installed(data.path(), "bad-start", "2.0.0", "something else");

    let e = new.take_pinned().await.unwrap_err();
    assert!(format!("{e:#}").contains("did not start"), "{e:#}");
    assert_eq!(new.fall_back().unwrap().as_deref(), Some("1.0.0"));
    assert_eq!(runs(&new), "1.0.0");
    assert_eq!(installs(data.path(), "bad-start"), ["1.0.0-test", "2.0.0-test"], "nothing is removed");
}

#[tokio::test]
async fn without_a_link_a_failed_install_falls_back_to_the_newest_earlier_one() {
    let data = tempfile::tempdir().unwrap();
    installed(data.path(), "no-link", "1.0.0", "1.0.0");
    installed(data.path(), "no-link", "1.2.0", "1.2.0");
    let missing = pinned(data.path(), "no-link", "2.0.0");
    assert!(!missing.prepare().unwrap());
    assert_eq!(missing.fall_back().unwrap().as_deref(), Some("1.2.0"));
    assert_eq!(runs(&missing), "1.2.0");

    let alone = tempfile::tempdir().unwrap();
    assert_eq!(pinned(alone.path(), "no-link", "2.0.0").fall_back().unwrap(), None, "nothing to run");
}

async fn publish(body: &'static str) -> String {
    let app = axum::Router::new().route("/blocked.json", axum::routing::get(move || async move { body }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/blocked.json", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

#[tokio::test]
async fn a_version_the_published_list_names_is_left_for_the_earlier_install() {
    let data = tempfile::tempdir().unwrap();
    let old = installed(data.path(), "listed", "1.0.0", "1.0.0");
    assert!(old.prepare().unwrap());
    let new = installed(data.path(), "listed", "1.1.0", "1.1.0");
    new.take_pinned().await.unwrap();
    assert_eq!(new.leave_blocked().unwrap(), None, "nothing is blocked yet");

    let client = reqwest::Client::new();
    let bad = publish(r#"{"schema":1,"blocked":{"listed":["not a version"]}}"#).await;
    assert!(runtimes::remote_blocked::refresh(&client, &bad, data.path()).await.is_err());
    assert!(!runtimes::blocked("listed", "1.1.0"));

    let url = publish(r#"{"schema":1,"blocked":{"listed":["1.1.0"]}}"#).await;
    runtimes::remote_blocked::refresh(&client, &url, data.path()).await.unwrap();
    assert!(runtimes::blocked("listed", "1.1.0"));
    assert_eq!(new.leave_blocked().unwrap().as_deref(), Some("1.0.0"));
    assert_eq!(runs(&new), "1.0.0");
    assert!(!new.prepare().unwrap(), "a blocked pinned version is not run at the next start either");
    assert!(new.take_pinned().await.is_err());
    assert!(data.path().join("runtimes/blocked.json").is_file(), "the list is kept for the next start");
}
