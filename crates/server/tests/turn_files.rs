//! Rewinding a chat puts back the files its turns changed in the bot's folder: a changed file gets its earlier
//! content, a new one goes, and one changed again since the turn is kept. The script engine answers slowly, so the
//! test changes the folder while the turn runs, as an agent would.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{Rewound, ServerMsg};

#[tokio::test]
async fn a_rewind_puts_back_what_its_turns_changed_and_keeps_what_changed_since() {
    if std::process::Command::new("git").arg("--version").output().is_err() {
        eprintln!("git is not installed: nothing to test");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let folder = server::project_dir::bot_dir(dir.path(), &bot);
    std::fs::create_dir_all(folder.join("notes")).unwrap();
    std::fs::write(folder.join("notes/a.txt"), "one").unwrap();
    std::fs::write(folder.join("keep.txt"), "before").unwrap();
    std::fs::write(folder.join("*"), "star before").unwrap();
    let mut feed = s.connect(None).await;

    let asked = s.send(&chat, "t1", "slow change the files please").await.message;
    loop {
        if let ServerMsg::TurnStarted { .. } = feed.next().await {
            break;
        }
    }
    // What the bot does during its turn.
    std::fs::write(folder.join("notes/a.txt"), "two").unwrap();
    std::fs::write(folder.join("new.txt"), "fresh").unwrap();
    std::fs::write(folder.join("keep.txt"), "by the bot").unwrap();
    std::fs::write(folder.join("*"), "star by the bot").unwrap();
    // Mail the server takes in meanwhile is not the turn's.
    std::fs::create_dir_all(folder.join("mail/m1")).unwrap();
    std::fs::write(folder.join("mail/m1/1.pdf"), "%PDF").unwrap();
    feed.until_bot_message().await;
    // And what someone does after it.
    std::fs::write(folder.join("keep.txt"), "by hand").unwrap();

    let (status, body) = s.http("POST", &format!("/api/messages/{}/rewind", asked.id), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let back: Rewound = serde_json::from_str(&body).unwrap();
    let said: Vec<(&str, &str)> = back.files.iter().map(|f| (f.path.as_str(), f.how.as_str())).collect();
    assert_eq!(said, [("*", "restored"), ("keep.txt", "kept"), ("new.txt", "removed"), ("notes/a.txt", "restored")]);
    assert_eq!(std::fs::read_to_string(folder.join("*")).unwrap(), "star before");
    assert!(folder.join("mail/m1/1.pdf").exists(), "the server's own files stay");
    assert_eq!(std::fs::read_to_string(folder.join("notes/a.txt")).unwrap(), "one");
    assert!(!folder.join("new.txt").exists());
    assert_eq!(std::fs::read_to_string(folder.join("keep.txt")).unwrap(), "by hand");

    // A turn that changed nothing puts nothing back.
    let asked = s.send(&chat, "t2", "hello").await.message;
    feed.until_bot_message().await;
    let (_, body) = s.http("POST", &format!("/api/messages/{}/rewind", asked.id), None, &[]).await;
    assert!(serde_json::from_str::<Rewound>(&body).unwrap().files.is_empty(), "{body}");
    s.shutdown().await;
}

fn git_here() -> bool {
    std::process::Command::new("git").arg("--version").output().is_ok()
}

/// Waits for the turn the message starts, writes `change` into the folder as the bot would, and waits for its answer.
async fn a_turn_that(s: &Server, feed: &mut Feed, chat: &str, nonce: &str, change: impl FnOnce()) -> String {
    let asked = s.send(chat, nonce, "slow change the files please").await.message;
    loop {
        if let ServerMsg::TurnStarted { .. } = feed.next().await {
            break;
        }
    }
    change();
    feed.until_bot_message().await;
    asked.id
}

#[tokio::test]
async fn a_rewind_that_reaches_its_most_files_says_the_rest_are_kept_and_leaves_them() {
    if !git_here() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let bot = s.app.hub.chat(&chat).await.unwrap().unwrap().bot.id;
    let folder = server::project_dir::bot_dir(dir.path(), &bot);
    std::fs::create_dir_all(&folder).unwrap();
    let mut feed = s.connect(None).await;
    let asked = a_turn_that(&s, &mut feed, &chat, "t1", || {
        for i in 0..505 {
            std::fs::write(folder.join(format!("f{i:03}.txt")), "made").unwrap();
        }
    })
    .await;

    let (status, body) = s.http("POST", &format!("/api/messages/{asked}/rewind"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let back: Rewound = serde_json::from_str(&body).unwrap();
    assert_eq!(back.files.len(), 505, "every file the turn made is said");
    let kept: Vec<&str> = back.files.iter().filter(|f| f.how == "kept").map(|f| f.path.as_str()).collect();
    assert_eq!(kept.len(), 5);
    assert!(kept.iter().all(|p| folder.join(p).exists()), "what is said kept is still there");
    assert_eq!(std::fs::read_dir(&folder).unwrap().filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "txt")).count(), 5);
    s.shutdown().await;
}

#[tokio::test]
async fn a_rewind_keeps_what_another_bot_working_in_the_same_folder_may_have_changed() {
    if !git_here() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let work = dir.path().join("proje");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("main.rs"), "before").unwrap();
    let other = s.app.hub.create_bot(&row.owner, &protocol::CreateBot { name: "Bora".into(), ..Default::default() }, "script").await.unwrap();
    let folder = protocol::UpdateBot { project_dir: Some(work.display().to_string()), ..Default::default() };
    for bot in [&row.bot.id, &other.bot.id] {
        s.app.hub.update_bot(bot, &folder).await.unwrap();
    }
    let mut feed = s.connect(None).await;
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(s.app.config.data_dir.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    let asked = a_turn_that(&s, &mut feed, &chat, "t1", || std::fs::write(work.join("main.rs"), "by the other bot").unwrap()).await;
    // The other bot's turn ran while this one did.
    let now = server::now_ms();
    sqlx::query("INSERT INTO turns (id, chat, bot, status, started_at, ended_at) VALUES ('beside', ?, ?, 'done', ?, ?)")
        .bind(&other.chat.id)
        .bind(&other.bot.id)
        .bind(now - 3_600_000)
        .bind(now + 3_600_000)
        .execute(&mut conn)
        .await
        .unwrap();

    let (status, body) = s.http("POST", &format!("/api/messages/{asked}/rewind"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    let back: Rewound = serde_json::from_str(&body).unwrap();
    let said: Vec<(&str, &str)> = back.files.iter().map(|f| (f.path.as_str(), f.how.as_str())).collect();
    assert_eq!(said, [("main.rs", "kept")]);
    assert_eq!(std::fs::read_to_string(work.join("main.rs")).unwrap(), "by the other bot");
    s.shutdown().await;
}

