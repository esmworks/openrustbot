//! Encrypting the database file: with the setting on, after the next start no conversation text is left plain in
//! any of the database's files, the app and search still work, and turning it off makes the file plain again. A key
//! that does not open the file stops the server without touching it, and a backup keeps the file encrypted.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::Server;
use server::db_seal::{self, Stored};
use std::path::Path;
use std::time::Duration;

/// A word no table holds by chance, in plain ASCII so its folded form for search is the same bytes.
const WORD: &str = "kestanecikbalkonu";

/// Whether any of the database's files (the file, its log and its index) holds `word` as it is.
fn plain_anywhere(dir: &Path, word: &str) -> bool {
    std::fs::read_dir(dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(db_seal::DB)).any(|e| {
        // The old server may still be closing its last connection, which removes the log.
        let Ok(bytes) = std::fs::read(e.path()) else { return false };
        bytes.windows(word.len()).any(|w| w == word.as_bytes())
    })
}

async fn search(s: &Server, word: &str) -> usize {
    let (status, body) = s.http("GET", &format!("/api/search?q={word}"), None, &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<protocol::MessageHits>(&body).unwrap().hits.len()
}

async fn set(s: &Server, on: bool) -> protocol::DatabaseEncryption {
    let (status, body) = s.http("PUT", "/api/database/encryption", Some(&format!(r#"{{"on":{on}}}"#)), &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

async fn status(s: &Server) -> protocol::DatabaseEncryption {
    let (code, body) = s.http("GET", "/api/database/encryption", None, &[]).await;
    assert_eq!(code, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

#[tokio::test]
async fn an_encrypted_database_shows_no_conversation_and_still_searches() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    s.send(&chat, "n1", &format!("Balkondaki {WORD} için plan")).await;
    assert_eq!(search(&s, WORD).await, 1);
    assert_eq!(status(&s).await, protocol::DatabaseEncryption { on: false, encrypted: false });
    // Applied at the next start: until then the file stays as it is.
    assert_eq!(set(&s, true).await, protocol::DatabaseEncryption { on: true, encrypted: false });
    s.shutdown().await;
    assert!(plain_anywhere(dir.path(), WORD), "the plain database holds the word, so the check below means something");

    let s = Server::start(dir.path()).await;
    assert_eq!(db_seal::stored(dir.path()).unwrap(), Stored::Encrypted);
    assert_eq!(status(&s).await, protocol::DatabaseEncryption { on: true, encrypted: true });
    assert_eq!(search(&s, WORD).await, 1, "search reads the encrypted file");
    let second = format!("{WORD}iki");
    s.send(&chat, "n2", &format!("Bir de {second}")).await;
    assert_eq!(search(&s, &second).await, 1);
    let texts: Vec<String> = sqlx::query_scalar("SELECT text FROM messages WHERE chat = ?").bind(&chat).fetch_all(&s.app.hub.read).await.unwrap();
    assert!(texts.iter().any(|t| t.contains(&second)), "{texts:?}");
    assert!(!plain_anywhere(dir.path(), WORD), "no file of the database holds the conversation plain");
    assert_eq!(set(&s, false).await, protocol::DatabaseEncryption { on: false, encrypted: true });
    s.shutdown().await;
    assert!(!plain_anywhere(dir.path(), WORD));

    let s = Server::start(dir.path()).await;
    assert_eq!(db_seal::stored(dir.path()).unwrap(), Stored::Plain);
    assert_eq!(status(&s).await, protocol::DatabaseEncryption { on: false, encrypted: false });
    assert_eq!(search(&s, &second).await, 1);
    s.send(&chat, "n3", "üçüncü").await;
    s.shutdown().await;
    assert!(plain_anywhere(dir.path(), &second), "turned off, the file is plain again");
}

fn config(dir: &Path, secret_key: Option<String>) -> server::Config {
    server::Config {
        data_dir: dir.to_owned(),
        listen: "127.0.0.1:0".parse().unwrap(),
        engine: server::EngineChoice::Script,
        extra_hosts: vec![],
        idle_close: Duration::from_secs(60),
        access_key: Some(common::KEY.into()),
        codezal: Default::default(),
        codex: Default::default(),
        agents: Default::default(),
        secret_key,
        public_url: None,
        access_poll: Duration::from_secs(60),
        card_waits: Default::default(),
        reaction_wait: server::reactions::WAIT,
        live_origin: None,
        assistants: false,
        local: false,
        relay: None,
        reports: None,
    }
}

#[tokio::test]
async fn another_secret_key_stops_the_server_and_leaves_the_file_alone() {
    let dir = tempfile::tempdir().unwrap();
    db_seal::set_wanted(dir.path(), true).unwrap();
    let app = server::open(config(dir.path(), None)).await.unwrap();
    let chat = app.hub.chats(&app.owner.id).await.unwrap().remove(0);
    app.hub.add_person_message(&chat.id, &app.owner, "n1", WORD).await.unwrap();
    assert_eq!(db_seal::stored(dir.path()).unwrap(), Stored::Encrypted, "made encrypted from the start");
    // A copy no running server writes to, so any change below is the start's.
    let copy = tempfile::tempdir().unwrap();
    for e in std::fs::read_dir(dir.path()).unwrap().flatten().filter(|e| e.path().is_file()) {
        std::fs::copy(e.path(), copy.path().join(e.file_name())).unwrap();
    }
    drop(app);
    // The log's index (-shm) is shared memory SQLite rebuilds on every open, not data; everything else must stay.
    let files = |d: &Path| -> Vec<(String, Vec<u8>)> {
        let mut all: Vec<_> = std::fs::read_dir(d).unwrap().flatten().filter(|e| e.path().is_file() && !e.file_name().to_string_lossy().ends_with("-shm")).map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())).collect();
        all.sort();
        all
    };

    // Turned off, but the key is another: the file is neither decrypted nor replaced by a new one.
    db_seal::set_wanted(copy.path(), false).unwrap();
    let before = files(copy.path());
    let other = "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc=";
    let err = server::open(config(copy.path(), Some(other.into()))).await.err().unwrap();
    assert!(format!("{err:#}").contains("encrypted with another key"), "{err:#}");
    let changed: Vec<String> = files(copy.path()).into_iter().filter(|f| !before.contains(f)).map(|(n, _)| n).collect();
    assert!(changed.is_empty(), "the folder's files are as they were, not {changed:?}");
}

#[tokio::test]
async fn a_backup_of_an_encrypted_database_stays_encrypted_and_restores() {
    use server::backup::{self, Seal};
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    db_seal::set_wanted(&data, true).unwrap();
    let app = server::open(config(&data, None)).await.unwrap();
    let chat = app.hub.chats(&app.owner.id).await.unwrap().remove(0);
    app.hub.add_person_message(&chat.id, &app.owner, "n1", WORD).await.unwrap();

    // Taken while the server is open, as a backup usually is.
    let archive = root.path().join("b.orb");
    backup::backup(&data, &archive, Seal::None).await.unwrap();
    drop(app);
    backup::verify(&archive, None).await.unwrap();
    let restored = root.path().join("restored");
    backup::restore(&archive, None, &restored, server::db::MIGRATOR.migrations.len()).await.unwrap();
    assert_eq!(db_seal::stored(&restored).unwrap(), Stored::Encrypted, "the copy in the backup is encrypted too");
    assert!(!plain_anywhere(&restored, WORD));

    let app = server::open(config(&restored, None)).await.unwrap();
    let texts: Vec<String> = sqlx::query_scalar("SELECT text FROM messages").fetch_all(&app.hub.read).await.unwrap();
    assert!(texts.iter().any(|t| t == WORD), "{texts:?}");
}

#[tokio::test]
async fn a_conversion_that_fails_opens_the_database_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let app = server::open(config(dir.path(), None)).await.unwrap();
    let chat = app.hub.chats(&app.owner.id).await.unwrap().remove(0);
    app.hub.add_person_message(&chat.id, &app.owner, "n1", WORD).await.unwrap();
    // A copy no running server writes to, with a folder where the new file would go, so the conversion fails.
    let copy = tempfile::tempdir().unwrap();
    for e in std::fs::read_dir(dir.path()).unwrap().flatten().filter(|e| e.path().is_file()) {
        std::fs::copy(e.path(), copy.path().join(e.file_name())).unwrap();
    }
    drop(app);
    std::fs::create_dir(copy.path().join("openrustbot.sqlite.converting")).unwrap();
    db_seal::set_wanted(copy.path(), true).unwrap();

    let app = server::open(config(copy.path(), None)).await.unwrap();
    assert_eq!(db_seal::stored(copy.path()).unwrap(), Stored::Plain, "left as it was");
    assert!(db_seal::wanted(copy.path()), "still wanted, for the next start to try again");
    let texts: Vec<String> = sqlx::query_scalar("SELECT text FROM messages").fetch_all(&app.hub.read).await.unwrap();
    assert!(texts.iter().any(|t| t == WORD), "{texts:?}");
}
