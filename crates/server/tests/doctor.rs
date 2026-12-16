//! The server's check of its own data finds a turn left running that no runner holds and a card waiting outside any
//! running turn, ends both as a restart would, and leaves a running turn alone; only a manager may ask.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{DoctorReport, DoctorStatus, MessageStatus, ServerMsg};

fn count(r: &DoctorReport, id: &str) -> u64 {
    r.checks.iter().find(|c| c.id == id).map(|c| c.count).expect(id)
}

#[tokio::test]
async fn a_turn_left_running_is_found_and_ended() {
    use sha2::Digest;
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    // A turn a runner holds is not left behind.
    let held = s.app.hub.start_turn(&row, &[]).await.unwrap();

    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(dir.path().join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO turns (id, chat, bot, status, started_at) VALUES ('t-left', ?, ?, 'running', 0)").bind(&chat).bind(&row.bot.id).execute(&mut conn).await.unwrap();
    for (id, turn) in [("c-left", "t-left"), ("c-held", held.as_str())] {
        sqlx::query("INSERT INTO cards (id, chat, turn, bot, spec, state, created_at) VALUES (?, ?, ?, ?, '{\"kind\":\"confirm\",\"title\":\"x\"}', 'pending', 0)")
            .bind(id)
            .bind(&chat)
            .bind(turn)
            .bind(&row.bot.id)
            .execute(&mut conn)
            .await
            .unwrap();
    }

    let (status, body) = s.http("GET", "/api/doctor", None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let report: DoctorReport = serde_json::from_str(&body).unwrap();
    assert_eq!((count(&report, "stuck_turns"), count(&report, "stale_cards")), (1, 1));
    // A desktop that is open sees the turn end.
    let mut feed = s.connect(None).await;
    assert!(report.checks.iter().any(|c| c.id == "database" && c.status == DoctorStatus::Ok));

    let (status, body) = s.http("POST", "/api/doctor/repair", Some(r#"{"checks":["stuck_turns","stale_cards"]}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    let report: DoctorReport = serde_json::from_str(&body).unwrap();
    assert_eq!((count(&report, "stuck_turns"), count(&report, "stale_cards")), (0, 0));
    loop {
        if let ServerMsg::Message { message, .. } = feed.next().await
            && message.turn.as_deref() == Some("t-left")
        {
            assert_eq!(message.status, MessageStatus::Interrupted);
            break;
        }
    }
    let state = |id: &'static str| {
        let read = s.app.hub.read.clone();
        async move { sqlx::query_scalar::<_, String>("SELECT state FROM cards WHERE id = ?").bind(id).fetch_one(&read).await.unwrap() }
    };
    assert_eq!(state("c-left").await, "expired");
    assert_eq!(state("c-held").await, "pending");
    let left: String = sqlx::query_scalar("SELECT status FROM turns WHERE id = 't-left'").fetch_one(&s.app.hub.read).await.unwrap();
    assert_ne!(left, "running");
    let still: String = sqlx::query_scalar("SELECT status FROM turns WHERE id = ?").bind(&held).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(still, "running");

    // Someone who does not run the server is turned away.
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
        .bind(hash)
        .execute(&mut conn)
        .await
        .unwrap();
    let member = [("Authorization", "Bearer d-ada.ada-secret")];
    assert_eq!(s.http("GET", "/api/doctor", None, &member).await.0, 403);
    assert_eq!(s.http("POST", "/api/doctor/repair", Some(r#"{"checks":["stray_folders"]}"#), &member).await.0, 403);
    s.shutdown().await;
}

#[tokio::test]
async fn a_folder_of_a_gone_bot_is_moved_aside_not_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let gone = uuid::Uuid::now_v7().to_string();
    let workspaces = dir.path().join("workspaces");
    for id in [&gone, &bot] {
        std::fs::create_dir_all(workspaces.join(id)).unwrap();
        std::fs::write(workspaces.join(id).join("notes.txt"), "kept").unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 3600);
        std::fs::File::open(workspaces.join(id)).unwrap().set_modified(old).unwrap();
    }
    let (_, body) = s.http("GET", "/api/doctor", None, &[]).await;
    let report: DoctorReport = serde_json::from_str(&body).unwrap();
    assert_eq!(count(&report, "stray_folders"), 1);

    let (status, body) = s.http("POST", "/api/doctor/repair", Some(r#"{"checks":["stray_folders"]}"#), &[]).await;
    assert_eq!(status, 200, "{body}");
    let report: DoctorReport = serde_json::from_str(&body).unwrap();
    assert_eq!(count(&report, "stray_folders"), 0);
    let moved = dir.path().join(report.moved_to.expect("where they went")).join("workspaces").join(&gone).join("notes.txt");
    assert_eq!(std::fs::read_to_string(moved).unwrap(), "kept");
    assert!(!workspaces.join(&gone).exists());
    assert!(workspaces.join(&bot).join("notes.txt").exists());
    // Nothing left to move: no place is named.
    let (_, body) = s.http("POST", "/api/doctor/repair", Some(r#"{"checks":["stray_folders"]}"#), &[]).await;
    assert!(serde_json::from_str::<DoctorReport>(&body).unwrap().moved_to.is_none());
    s.shutdown().await;
}
