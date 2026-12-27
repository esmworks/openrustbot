//! What the server logs as wrong is kept by kind for its owner, with secrets hidden, and the owner is told of a new
//! kind once.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{ProblemApp, ProblemLevel, Problems};
use serde_json::json;
use sha2::Digest;
use sqlx::Connection;
use tracing_subscriber::layer::SubscriberExt;

const DAY: i64 = 86_400_000;

/// Logs what `say` logs and writes it down.
async fn logged(s: &Server, say: impl FnOnce()) {
    let (watch, heard) = server::problems::watch();
    tracing::subscriber::with_default(tracing_subscriber::registry().with(watch), say);
    server::problems::keep(s.app.clone(), heard).finish().await;
}

async fn ask(s: &Server, method: &str, path: &str, body: Option<serde_json::Value>) -> Problems {
    let (status, text) = s.http(method, path, body.map(|b| b.to_string()).as_deref(), &[]).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

async fn database(dir: &std::path::Path) -> sqlx::SqliteConnection {
    sqlx::SqliteConnection::connect_with(&sqlx::sqlite::SqliteConnectOptions::new().filename(dir.join("openrustbot.sqlite"))).await.unwrap()
}

#[tokio::test]
async fn problems_are_kept_by_kind_with_secrets_hidden_until_the_owner_clears_them() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    logged(&s, || {
        for id in ["0199a", "0199b", "0199c"] {
            tracing::error!(target: "server::chats", chat = id, "cannot open chat {id}: refused with Bearer s3cr3t-{id}");
        }
        tracing::warn!(target: "webrtc::driver", "Failed to write packet to [::1]:5: unreachable");
    })
    .await;
    // Those of the next write are added to the same line.
    logged(&s, || tracing::error!(target: "server::chats", chat = "0199d", api_key = "k3y", "cannot open chat 0199d: gone")).await;

    let all = ask(&s, "GET", "/api/problems", None).await;
    assert!(all.tells);
    let seen: Vec<_> = all.problems.iter().map(|p| (p.level, p.source.as_str(), p.kind.as_str(), p.count, p.outside)).collect();
    assert_eq!(seen, [
        (ProblemLevel::Error, "server::chats", "cannot open chat …", 4, false),
        (ProblemLevel::Warning, "webrtc::driver", "Failed to write packet to …", 1, true),
    ]);
    assert_eq!(all.problems[0].sample, "cannot open chat 0199d: gone (chat=0199d, api_key=•••)");
    let kept: Vec<String> = sqlx::query_scalar("SELECT sample || kind FROM problems").fetch_all(&s.app.hub.read).await.unwrap();
    assert!(!kept.concat().contains("s3cr3t"), "{kept:?}");

    // One silenced outlives clearing the rest.
    let quiet = all.problems[1].id;
    assert!(ask(&s, "PUT", &format!("/api/problems/{quiet}/muted"), Some(json!({ "on": true }))).await.problems[1].muted);
    let left = ask(&s, "DELETE", "/api/problems", None).await;
    assert_eq!(left.problems.iter().map(|p| p.id).collect::<Vec<_>>(), [quiet]);
    assert!(ask(&s, "DELETE", &format!("/api/problems/{quiet}"), None).await.problems.is_empty());
    s.shutdown().await;
}

#[tokio::test]
async fn only_the_owner_reads_or_clears_them() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let mut db = database(dir.path()).await;
    let hash: String = sha2::Sha256::digest(b"secret").iter().map(|b| format!("{b:02x}")).collect();
    for (id, role) in [("ada", "admin"), ("bo", "member")] {
        s.app.hub.add_imported_person(id, id, 0, None).await.unwrap();
        sqlx::query("UPDATE people SET role = ? WHERE id = ?").bind(role).bind(id).execute(&mut db).await.unwrap();
        sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES (?, ?, ?, 'Mac', 0, 0)")
            .bind(format!("d-{id}"))
            .bind(id)
            .bind(&hash)
            .execute(&mut db)
            .await
            .unwrap();
        let auth = format!("Bearer d-{id}.secret");
        for (method, path, body) in [
            ("GET", "/api/problems", None),
            ("DELETE", "/api/problems", None),
            ("DELETE", "/api/problems/1", None),
            ("PUT", "/api/problems/1/muted", Some(r#"{"on":true}"#)),
            ("PUT", "/api/problems/tells", Some(r#"{"on":false}"#)),
            ("POST", "/api/problems/report", Some(r#"{"text":"x"}"#)),
            ("GET", "/api/messages/x/report", None),
        ] {
            assert_eq!(s.http(method, path, body, &[("Authorization", &auth)]).await.0, 403, "{id}: {method} {path}");
        }
        assert_eq!(s.http("GET", "/api/state", None, &[("Authorization", &auth)]).await.0, 200, "{id} is signed in");
    }
    s.shutdown().await;
}

#[tokio::test]
async fn the_owner_is_told_once_of_a_new_kind_and_again_when_it_comes_far_more_often() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let mut db = database(dir.path()).await;
    let now = server::now_ms();
    // The first day's are taken as known.
    logged(&s, || tracing::error!(target: "server::a", "always so")).await;
    assert_eq!(server::problems::tell(&s.app, now).await.unwrap(), 0);
    sqlx::query("UPDATE settings SET value = ? WHERE key = 'problems_since'").bind((now - 2 * DAY).to_string()).execute(&mut db).await.unwrap();
    assert_eq!(server::problems::tell(&s.app, now).await.unwrap(), 0);

    // Kept without telling, as the keeper tells by itself: a library's, a warning, and two kinds of the server's own.
    let add = "INSERT INTO problems (source, kind, level, sample, version, count, first_at, last_at, hour, hour_count) VALUES (?, 'x', ?, 'x', '1', 1, ?, ?, ?, 1)";
    for (source, level) in [("webrtc::driver", "error"), ("server::b", "warning"), ("server::c", "error"), ("engine::d", "error")] {
        sqlx::query(add).bind(source).bind(level).bind(now).bind(now).bind(now / 3_600_000).execute(&mut db).await.unwrap();
    }
    assert_eq!(server::problems::tell(&s.app, now).await.unwrap(), 2);
    assert_eq!(server::problems::tell(&s.app, now + DAY).await.unwrap(), 0, "each is told once");

    // A known kind that comes far more often than it used to.
    let later = now + 5 * DAY;
    let often = "UPDATE problems SET count = 200, hour = ?, hour_count = ? WHERE source = 'server::c'";
    sqlx::query(often).bind(later / 3_600_000).bind(40).execute(&mut db).await.unwrap();
    assert_eq!(server::problems::tell(&s.app, later).await.unwrap(), 0, "forty in an hour are not many");
    sqlx::query(often).bind(later / 3_600_000).bind(150).execute(&mut db).await.unwrap();
    assert_eq!(server::problems::tell(&s.app, later).await.unwrap(), 1);
    // The next new kind waits until the last notice is some hours old.
    sqlx::query(add).bind("server::e").bind("crash").bind(later).bind(later).bind(later / 3_600_000).execute(&mut db).await.unwrap();
    // So does an increase meanwhile, though it is long over by then.
    sqlx::query("UPDATE problems SET count = 200, hour = ?, hour_count = 150 WHERE source = 'engine::d'").bind((later + 3_600_000) / 3_600_000).execute(&mut db).await.unwrap();
    assert_eq!(server::problems::tell(&s.app, later + 3_600_000).await.unwrap(), 0);
    assert_eq!(server::problems::tell(&s.app, later + 4 * 3_600_000).await.unwrap(), 2);

    // With notices off nothing is told, nor all at once when they come back on.
    assert!(!ask(&s, "PUT", "/api/problems/tells", Some(json!({ "on": false }))).await.tells);
    sqlx::query(add).bind("server::f").bind("error").bind(later).bind(later).bind(later / 3_600_000).execute(&mut db).await.unwrap();
    assert_eq!(server::problems::tell(&s.app, later + 2 * DAY).await.unwrap(), 0);
    assert!(ask(&s, "PUT", "/api/problems/tells", Some(json!({ "on": true }))).await.tells);
    assert_eq!(server::problems::tell(&s.app, later + 2 * DAY).await.unwrap(), 0);
    s.shutdown().await;
}

#[tokio::test]
async fn a_part_that_crashes_is_kept_with_the_place_it_stopped_at() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    server::problems::keep_crashes(dir.path());
    let ended = std::thread::spawn(|| panic!("no step 3 of 2 with TOKEN=s3cr3t")).join();
    assert!(ended.is_err());
    let file = std::fs::read_to_string(dir.path().join("crashes.jsonl")).unwrap();
    assert!(file.contains("no step 3") && !file.contains("s3cr3t"), "{file}");
    logged(&s, || {}).await;
    let all = ask(&s, "GET", "/api/problems", None).await.problems;
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!((all[0].level, all[0].outside), (ProblemLevel::Crash, false));
    assert!(all[0].source.ends_with("tests/problems.rs") && all[0].sample.contains("no step 3 of 2 with TOKEN=•••"), "{all:?}");
    // The file is gone, so the next look does not count it again.
    logged(&s, || {}).await;
    assert_eq!(ask(&s, "GET", "/api/problems", None).await.problems[0].count, 1);
    s.shutdown().await;
}

const ADD: &str = "INSERT INTO problems (source, kind, level, sample, version, count, first_at, last_at, hour, hour_count) VALUES (?1, 'x', ?2, 'x', '1', 1, ?3, ?3, ?3 / 3600000, 1)";

#[tokio::test]
async fn crashes_of_the_first_day_too_are_told_at_most_every_three_hours() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let mut db = database(dir.path()).await;
    let now = server::now_ms();
    for (source, after, told) in [("a.rs", 0, 1), ("b.rs", 60_000, 0), ("c.rs", 120_000, 0)] {
        sqlx::query(ADD).bind(source).bind("crash").bind(now + after).execute(&mut db).await.unwrap();
        assert_eq!(server::problems::tell(&s.app, now + after).await.unwrap(), told, "{source}");
    }
    assert_eq!(server::problems::tell(&s.app, now + 3 * 3_600_000).await.unwrap(), 2);
    s.shutdown().await;
}

#[tokio::test]
async fn a_notice_that_did_not_go_is_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let mut db = database(dir.path()).await;
    let now = server::now_ms();
    // A phone of the owner's, on a server without the link its notices go through.
    sqlx::query("INSERT INTO push_devices (id, person, seal, created_at) SELECT 'p', id, x'00', 0 FROM people WHERE role = 'owner'").execute(&mut db).await.unwrap();
    sqlx::query(ADD).bind("a.rs").bind("crash").bind(now).execute(&mut db).await.unwrap();
    assert_eq!(server::problems::tell(&s.app, now).await.unwrap(), 0);
    sqlx::query("DELETE FROM push_devices").execute(&mut db).await.unwrap();
    assert_eq!(server::problems::tell(&s.app, now + 60_000).await.unwrap(), 0, "not at once");
    assert_eq!(server::problems::tell(&s.app, now + 10 * 60_000).await.unwrap(), 1);
    s.shutdown().await;
}

#[tokio::test]
async fn one_dealt_with_does_not_come_back_from_what_was_heard_before() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    logged(&s, || tracing::error!(target: "server::a", "cannot do this: x")).await;
    let seen = ask(&s, "GET", "/api/problems", None).await.problems;
    let (watch, heard) = server::problems::watch();
    let keeper = server::problems::keep(s.app.clone(), heard);
    // Past the keeper's first write, so what comes now waits for the next.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    tracing::subscriber::with_default(tracing_subscriber::registry().with(watch), || {
        tracing::error!(target: "server::a", "cannot do this: x");
        tracing::error!(target: "server::a", "cannot do that: y");
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(ask(&s, "GET", "/api/problems", None).await.problems, seen, "nothing was written meanwhile");
    // The one the owner has not seen yet stays, whichever way the other is cleared.
    let kinds = |p: Problems| p.problems.into_iter().map(|p| p.kind).collect::<Vec<_>>();
    assert_eq!(kinds(ask(&s, "DELETE", "/api/problems", None).await), ["cannot do that"]);
    keeper.finish().await;
    assert_eq!(kinds(ask(&s, "GET", "/api/problems", None).await), ["cannot do that"]);
    s.shutdown().await;
}

#[tokio::test]
async fn trouble_with_the_crashes_file_does_not_keep_the_rest_from_being_kept() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    // Neither read nor deleted as a file.
    std::fs::create_dir_all(dir.path().join("crashes.jsonl.taken/x")).unwrap();
    logged(&s, || tracing::error!(target: "server::a", "cannot do this: x")).await;
    assert_eq!(ask(&s, "GET", "/api/problems", None).await.problems.len(), 1);
    s.shutdown().await;
}

#[tokio::test]
async fn anyones_app_sends_its_crashes_and_they_stand_apart_from_the_servers() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let mut db = database(dir.path()).await;
    let now = server::now_ms();
    // A part of the code that is in the server and in an app, where both crash the same way.
    sqlx::query("INSERT INTO problems (source, kind, level, sample, version, count, first_at, last_at, hour, hour_count) VALUES ('crates/relay/src/a.rs', 'gone too soon', 'crash', 'x', '1', 1, ?1, ?1, 1, 1)")
        .bind(now)
        .execute(&mut db)
        .await
        .unwrap();
    let crash = json!({ "at": now - 5, "place": "crates/relay/src/a.rs:9", "words": "gone too soon", "version": "0.71.0", "system": "macos aarch64" });
    let sent = json!({ "app": "desktop", "crashes": [crash] }).to_string();
    let hash: String = sha2::Sha256::digest(b"secret").iter().map(|b| format!("{b:02x}")).collect();
    s.app.hub.add_imported_person("bo", "bo", 0, None).await.unwrap();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d', 'bo', ?, 'Mac', 0, 0)").bind(&hash).execute(&mut db).await.unwrap();
    // A member's, and sent again as its answer got lost.
    for _ in 0..2 {
        assert_eq!(s.http("POST", "/api/problems/crashes", Some(&sent), &[("Authorization", "Bearer d.secret")]).await.0, 204);
    }
    // One of a phone from before, and an app this server does not know.
    let phone = json!({ "app": "phone", "crashes": [{ "at": now - 9, "place": "OrbPhone+812", "words": "The phone app stopped on EXC_BREAKPOINT (SIGTRAP): x", "version": "0.71.0" }] });
    assert_eq!(s.http("POST", "/api/problems/crashes", Some(&phone.to_string()), &[]).await.0, 204);
    assert_eq!(s.http("POST", "/api/problems/crashes", Some(&sent.replace("desktop", "watch")), &[]).await.0, 204);
    logged(&s, || {}).await;
    let mut all = ask(&s, "GET", "/api/problems", None).await.problems;
    all.sort_by_key(|p| p.last_at);
    let seen: Vec<_> = all.iter().map(|p| (p.app, p.source.as_str(), p.kind.as_str(), p.version.as_str(), p.count, p.level)).collect();
    assert_eq!(seen, [
        (ProblemApp::Phone, "OrbPhone+812", "The phone app stopped on EXC_BREAKPOINT (SIGTRAP)", "0.71.0", 1, ProblemLevel::Crash),
        (ProblemApp::Desktop, "crates/relay/src/a.rs", "gone too soon", "0.71.0", 1, ProblemLevel::Crash),
        (ProblemApp::Server, "crates/relay/src/a.rs", "gone too soon", "1", 1, ProblemLevel::Crash),
    ]);
    assert_eq!(all[1].sample, "crates/relay/src/a.rs:9: gone too soon (macos aarch64)");
    s.shutdown().await;
}

#[tokio::test]
async fn a_report_is_offered_only_where_it_can_go() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    assert!(!ask(&s, "GET", "/api/problems", None).await.reports, "a server without a link");
    assert_eq!(s.http("POST", "/api/problems/report", Some(r#"{"text":"what went wrong"}"#), &[]).await.0, 400);
    s.shutdown().await;
}
