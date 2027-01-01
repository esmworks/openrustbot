//! The server's own backup: written while the server is open, checked, refused when damaged, and restored into an
//! empty folder where the server opens with the same key, chat and messages.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use server::backup::{self, Seal};
use std::path::Path;
use std::time::Duration;

const PASSWORD: &str = "kestane şekeri 2026";

async fn open(dir: &Path, key: Option<&str>) -> std::sync::Arc<server::App> {
    server::open(server::Config {
        data_dir: dir.to_owned(),
        listen: "127.0.0.1:0".parse().unwrap(),
        engine: server::EngineChoice::Script,
        extra_hosts: vec![],
        idle_close: Duration::from_secs(60),
        access_key: key.map(Into::into),
        codezal: Default::default(),
        codex: Default::default(),
        agents: Default::default(),
        secret_key: None,
            public_url: None,
            access_poll: Duration::from_secs(60),
            card_waits: Default::default(),
            reaction_wait: server::reactions::WAIT,
            live_origin: None,
            assistants: false,
            local: false,
            relay: None,
            reports: None,
    })
    .await
    .unwrap()
}

/// A data folder with a chat holding one message, a file and a link in the bot's folder, and the access key file.
async fn seeded(dir: &Path) -> (std::sync::Arc<server::App>, String) {
    let app = open(dir, None).await;
    let chat = app.hub.chats(&app.owner.id).await.unwrap().remove(0);
    app.hub.add_person_message(&chat.id, &app.owner, "n1", "Merhaba, ılık İstanbul").await.unwrap();
    let work = dir.join("workspaces").join(&chat.bot);
    std::fs::create_dir_all(work.join("notes")).unwrap();
    std::fs::write(work.join("notes/plan.md"), "# Plan\n").unwrap();
    std::os::unix::fs::symlink("notes/plan.md", work.join("plan-link")).unwrap();
    // Bytes that do not compress, so the sealed archive spans several 64 KiB chunks.
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    let blob: Vec<u8> = (0..200_000)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 32) as u8
        })
        .collect();
    std::fs::write(work.join("blob.bin"), blob).unwrap();
    (app, chat.id)
}

async fn texts(app: &server::App) -> Vec<String> {
    sqlx::query_scalar("SELECT text FROM messages ORDER BY created_at").fetch_all(&app.hub.read).await.unwrap()
}

#[tokio::test]
async fn a_sealed_backup_of_an_open_server_restores_into_an_empty_folder() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let (app, chat) = seeded(&data).await;
    let key = std::fs::read_to_string(data.join("access-key")).unwrap();
    std::fs::create_dir_all(data.join("runtimes/claude/2.1.336-darwin-arm64/package")).unwrap();
    std::fs::write(data.join("runtimes/claude/2.1.336-darwin-arm64/package/claude"), b"cli").unwrap();
    std::fs::write(data.join(protocol::LOCAL_SERVER_FILE), br#"{"pid":1,"port":7420}"#).unwrap();
    std::fs::create_dir_all(data.join("worktrees/t1")).unwrap();
    std::fs::write(data.join("worktrees/t1/page"), b"copied").unwrap();

    let archive = root.path().join("backup.orb");
    let summary = backup::backup(&data, &archive, Seal::Password(PASSWORD.into())).await.unwrap();
    assert!(summary.files >= 4, "{summary:?}");
    assert!(backup::is_sealed(&archive).unwrap());
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(std::fs::metadata(&archive).unwrap().permissions().mode() & 0o777, 0o600);
    // The server keeps running and writing while and after the backup is taken.
    app.hub.add_person_message(&chat, &app.owner, "n2", "after the backup").await.unwrap();

    let manifest = backup::verify(&archive, Some(PASSWORD.into())).await.unwrap();
    assert!(manifest.files.iter().any(|f| f.path == "access-key" && f.mode == 0o600));
    assert!(manifest.files.iter().any(|f| f.path.ends_with("plan-link") && f.link.as_deref() == Some("notes/plan.md")));
    assert!(!manifest.files.iter().any(|f| f.path.ends_with("-wal") || f.path.ends_with("-shm")));
    assert!(!manifest.files.iter().any(|f| f.path.starts_with("runtimes/")), "installed CLIs are downloaded again, for the machine");
    assert!(!manifest.files.iter().any(|f| f.path == protocol::LOCAL_SERVER_FILE), "where the server served is not carried over");
    assert!(!manifest.files.iter().any(|f| f.path.starts_with("worktrees/")), "a task's copy of a project is made again from its branch");

    // The same password in another Unicode form opens it too (NFD "ş").
    let nfd = "kestane s\u{327}ekeri 2026";
    backup::verify(&archive, Some(nfd.into())).await.unwrap();

    let restored = root.path().join("restored");
    let known = server::db::MIGRATOR.migrations.len();
    backup::restore(&archive, Some(PASSWORD.into()), &restored, known).await.unwrap();
    assert_eq!(std::fs::read_to_string(restored.join("access-key")).unwrap(), key);
    assert_eq!(std::fs::metadata(&restored).unwrap().permissions().mode() & 0o777, 0o700);
    let work = restored.join("workspaces").join(&app.hub.chats(&app.owner.id).await.unwrap()[0].bot);
    assert_eq!(std::fs::read_to_string(work.join("plan-link")).unwrap(), "# Plan\n");

    let back = open(&restored, None).await;
    assert_eq!(back.keys.access_key(), key.trim());
    assert_eq!(back.owner.id, app.owner.id);
    assert_eq!(back.hub.chats(&back.owner.id).await.unwrap()[0].id, chat);
    assert_eq!(texts(&back).await, vec!["Merhaba, ılık İstanbul".to_string()]);
}

#[tokio::test]
async fn a_wrong_password_a_changed_byte_or_a_cut_archive_does_not_open() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let _app = seeded(&data).await;
    let archive = root.path().join("backup.orb");
    backup::backup(&data, &archive, Seal::Password(PASSWORD.into())).await.unwrap();

    let err = backup::verify(&archive, Some("another long password".into())).await.unwrap_err();
    assert!(format!("{err:#}").contains("wrong password"), "{err:#}");
    assert!(backup::verify(&archive, None).await.is_err());

    let bytes = std::fs::read(&archive).unwrap();
    let mut changed = bytes.clone();
    let at = changed.len() / 2;
    changed[at] ^= 1;
    let bad = root.path().join("changed.orb");
    std::fs::write(&bad, &changed).unwrap();
    assert!(backup::verify(&bad, Some(PASSWORD.into())).await.is_err());

    // Cut at a chunk boundary, so the rest still decrypts chunk by chunk: the missing last chunk must be noticed.
    let header = 8 + 3 + 16 + 7;
    assert!(bytes.len() > header + 2 * 65552, "the archive spans several chunks");
    let cut = root.path().join("cut.orb");
    std::fs::write(&cut, &bytes[..header + 65552]).unwrap();
    assert!(backup::verify(&cut, Some(PASSWORD.into())).await.is_err());
    let cut = root.path().join("cut-short.orb");
    std::fs::write(&cut, &bytes[..bytes.len() - 1]).unwrap();
    assert!(backup::verify(&cut, Some(PASSWORD.into())).await.is_err());

    // A changed header (the key cost) is bound to every chunk.
    let mut header_changed = bytes.clone();
    header_changed[8 + 1] = 9;
    let bad = root.path().join("header.orb");
    std::fs::write(&bad, &header_changed).unwrap();
    assert!(backup::verify(&bad, Some(PASSWORD.into())).await.is_err());
}

#[tokio::test]
async fn restore_refuses_a_full_folder_a_newer_server_and_a_backup_inside_the_data() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let _app = seeded(&data).await;

    assert!(backup::backup(&data, &data.join("inside.orb"), Seal::None).await.is_err());
    let err = backup::backup(&data, &root.path().join("x.orb"), Seal::Password("short".into())).await.unwrap_err();
    assert!(err.to_string().contains("12"), "{err}");
    assert!(!root.path().join("x.orb").exists());

    let archive = root.path().join("plain.tar.gz");
    backup::backup(&data, &archive, Seal::None).await.unwrap();
    assert!(!backup::is_sealed(&archive).unwrap());
    backup::verify(&archive, None).await.unwrap();

    let err = backup::restore(&archive, None, &data, 99).await.unwrap_err();
    assert!(err.to_string().contains("not empty"), "{err}");

    let target = root.path().join("new");
    let err = backup::restore(&archive, None, &target, 0).await.unwrap_err();
    assert!(err.to_string().contains("newer server"), "{err}");
    assert!(!target.exists(), "a refused restore leaves nothing behind");
    assert_eq!(std::fs::read_dir(root.path()).unwrap().filter(|e| {
        e.as_ref().unwrap().file_name().to_string_lossy().starts_with(".openrustbot")
    }).count(), 0);

    backup::restore(&archive, None, &target, server::db::MIGRATOR.migrations.len()).await.unwrap();
    assert!(target.join("openrustbot.sqlite").exists());
}

/// An unsealed archive can be written by anyone, so a link in it must not let a later file land outside the folder.
#[tokio::test]
async fn a_crafted_archive_cannot_write_through_a_link() {
    let root = tempfile::tempdir().unwrap();
    let outside = root.path().join("outside");
    std::fs::create_dir(&outside).unwrap();
    let archive = root.path().join("evil.tar.gz");
    {
        let gz = flate2::write::GzEncoder::new(std::fs::File::create(&archive).unwrap(), flate2::Compression::fast());
        let mut tar = tar::Builder::new(gz);
        let mut h = tar::Header::new_gnu();
        h.set_entry_type(tar::EntryType::Symlink);
        h.set_size(0);
        h.set_mode(0o777);
        tar.append_link(&mut h, "data/escape", &outside).unwrap();
        let mut h = tar::Header::new_gnu();
        h.set_size(3);
        h.set_mode(0o644);
        tar.append_data(&mut h, "data/escape/owned.txt", &b"bad"[..]).unwrap();
        tar.into_inner().unwrap().finish().unwrap();
    }
    let err = backup::verify(&archive, None).await.unwrap_err();
    assert!(format!("{err:#}").contains("through the link"), "{err:#}");
    assert!(!outside.join("owned.txt").exists());
}

/// The restore command holds the folder's lock throughout, so no server opens a database it then replaces: the lock
/// file is all the folder may hold, and the backup's own lock file does not take the place of the one held.
#[tokio::test]
async fn restore_fills_a_folder_it_holds_the_lock_of_and_keeps_the_lock() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let _app = seeded(&data).await;
    let _held = server::lock_data_dir(&data).unwrap();
    let archive = root.path().join("plain.tar.gz");
    backup::backup(&data, &archive, Seal::None).await.unwrap();
    let target = root.path().join("restored");
    let lock = server::lock_data_dir(&target).unwrap();
    let inode = |p: &Path| std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(p).unwrap());
    let before = inode(&target.join(server::LOCK_FILE));
    backup::restore(&archive, None, &target, server::db::MIGRATOR.migrations.len()).await.unwrap();
    assert!(target.join("openrustbot.sqlite").exists());
    assert_eq!(inode(&target.join(server::LOCK_FILE)), before, "the lock held is the lock kept");
    assert!(server::lock_data_dir(&target).is_err(), "no server starts while the restore holds it");
    drop(lock);
    let other = root.path().join("other");
    let _other_lock = server::lock_data_dir(&other).unwrap();
    std::fs::write(other.join("note.txt"), "x").unwrap();
    let err = backup::restore(&archive, None, &other, server::db::MIGRATOR.migrations.len()).await.unwrap_err();
    assert!(err.to_string().contains("not empty"), "{err}");
}

/// A container's data folder is a mount point: it exists, is empty, and cannot be replaced.
#[tokio::test]
async fn restore_fills_an_existing_empty_folder_in_place() {
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let _app = seeded(&data).await;
    let archive = root.path().join("plain.tar.gz");
    backup::backup(&data, &archive, Seal::None).await.unwrap();
    let target = root.path().join("mounted");
    std::fs::create_dir(&target).unwrap();
    backup::restore(&archive, None, &target, server::db::MIGRATOR.migrations.len()).await.unwrap();
    let names: Vec<String> = std::fs::read_dir(&target).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    assert!(names.contains(&"openrustbot.sqlite".to_string()), "{names:?}");
    assert!(!names.iter().any(|n| n.starts_with(".openrustbot")), "{names:?}");
}

#[tokio::test]
async fn a_file_whose_name_is_not_utf8_is_left_out_and_the_rest_is_backed_up() {
    use std::os::unix::ffi::OsStrExt;
    let root = tempfile::tempdir().unwrap();
    let data = root.path().join("data");
    let (_app, _) = seeded(&data).await;
    // A name as an agent may write it from a Latin-1 archive.
    let odd = data.join("workspaces").join(std::ffi::OsStr::from_bytes(b"r\xe9sum\xe9.pdf"));
    std::fs::write(&odd, b"cv").unwrap();

    let archive = root.path().join("backup.tar.gz");
    let summary = backup::backup(&data, &archive, Seal::None).await.unwrap();
    assert_eq!(summary.notes.len(), 1, "{:?}", summary.notes);
    assert!(summary.notes[0].contains("not UTF-8"), "{:?}", summary.notes);
    let manifest = backup::verify(&archive, None).await.unwrap();
    assert!(manifest.files.iter().any(|f| f.path.ends_with("notes/plan.md")));
}
