//! A file a bot names in its reply is handed to the person whose chat it is, from that chat's folders only.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use sha2::Digest;

/// A second person, signed in with a device session of their own.
async fn another_person(s: &Server, data: &std::path::Path) -> String {
    s.app.hub.add_imported_person("p-ada", "Ada", 0, None).await.unwrap();
    let hash: String = sha2::Sha256::digest(b"ada-secret").iter().map(|b| format!("{b:02x}")).collect();
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("INSERT INTO device_sessions (id, person, secret_hash, device, created_at, last_seen_at) VALUES ('d-ada', 'p-ada', ?, 'Mac', 0, 0)")
        .bind(hash)
        .execute(&mut conn)
        .await
        .unwrap();
    "d-ada.ada-secret".into()
}

#[tokio::test]
async fn a_file_named_in_a_reply_comes_from_the_chats_own_folders_only() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let (bot, owner) = (row.bot.id.clone(), row.owner.clone());
    let ada = another_person(&s, &data).await;
    let share = r#"{"shares":[{"person":"p-ada","level":"talk"}]}"#;
    assert_eq!(s.http("PUT", &format!("/api/bots/{bot}/shares"), Some(share), &[]).await.0, 200);
    s.app.hub.add_chat("p-ada", protocol::Chat { id: "c-ada".into(), title: "Ada".into(), bot: bot.clone(), ..Default::default() }).await.unwrap();

    let put = |path: std::path::PathBuf, body: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
        path.display().to_string()
    };
    let folder = data.join("workspaces").join(&bot);
    let shared = data.join("shared").join(&owner);
    let poster = put(folder.join(format!("threads/{chat}/kapak.png")), "png");
    let video = put(shared.join("sosyal/video.mp4"), "mp4");
    let made = put(folder.join(format!("attachments/{owner}/made/picture.png")), "made");
    let escaped = put(shared.join("Teklif%20Formu.txt"), "saved from an address");
    let hers = put(folder.join("threads/c-ada/onun.png"), "hers");
    let her_shared = put(data.join("shared/p-ada/x.png"), "her shared");
    let hidden = put(shared.join(".secret/k.png"), "hidden");
    put(data.join("outside.png"), "outside");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&hers, shared.join("link.png")).unwrap();

    let get = |path: String, auth: Vec<(&'static str, String)>| {
        let s = &s;
        let chat = chat.clone();
        async move {
            let auth: Vec<(&str, &str)> = auth.iter().map(|(k, v)| (*k, v.as_str())).collect();
            let q: String = path.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
            s.http("GET", &format!("/api/chats/{chat}/file?path={q}"), None, &auth).await
        }
    };
    let ada_auth = vec![("Authorization", format!("Bearer {ada}"))];
    assert_eq!(get(poster.clone(), vec![]).await, (200, "png".to_owned()), "the bot's folder, by its full path");
    assert_eq!(get(format!("threads/{chat}/kapak.png"), vec![]).await, (200, "png".to_owned()), "relative to the working folder");
    assert_eq!(get(format!("file://{video}"), vec![]).await, (200, "mp4".to_owned()), "the owner's shared folder");
    assert_eq!(get(made, vec![]).await, (200, "made".to_owned()), "a file made for the person");
    assert_eq!(get(escaped.replace("%20", " "), vec![]).await, (200, "saved from an address".to_owned()), "a name that holds the escape a link's target is read without");
    for (path, auth, why) in [
        (hers, vec![], "another person's chat in the bot's folder"),
        (her_shared, vec![], "another person's shared folder"),
        (hidden, vec![], "a hidden folder"),
        (data.join("outside.png").display().to_string(), vec![], "the data folder outside the chat's folders"),
        (data.join("openrustbot.sqlite").display().to_string(), vec![], "the database"),
        (shared.join("link.png").display().to_string(), vec![], "a link into another person's chat"),
        (format!("{}/sosyal/../sosyal/video.mp4", shared.display()), vec![], "a way up"),
        (video.clone(), ada_auth.clone(), "the owner's chat, to Ada"),
    ] {
        assert_eq!(get(path, auth).await.0, 404, "{why}");
    }
    s.shutdown().await;
}
