//! Files sent with messages: kept once by content, given back only to their sender, handed to the agent as a path.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use protocol::{FileInfo, Part};
use sha2::Digest;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nnot really an image";

async fn upload(s: &Server, key: &str, name: &str, mime: &str, body: Vec<u8>) -> (u16, String) {
    let name: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    let url = format!("http://127.0.0.1:{}/api/files?name={name}", s.addr.port());
    let res = reqwest::Client::new()
        .post(url)
        .bearer_auth(key)
        .header("Content-Type", mime)
        .body(body)
        .send()
        .await
        .unwrap();
    (res.status().as_u16(), res.text().await.unwrap())
}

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
async fn a_file_goes_with_a_message_to_the_agent_and_back_to_its_sender_only() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let chat = s.chat().await;

    let (status, body) = upload(&s, KEY, " çizim.png ", "image/png", PNG.to_vec()).await;
    assert_eq!(status, 200, "{body}");
    let file: FileInfo = serde_json::from_str(&body).unwrap();
    assert_eq!((file.name.as_str(), file.mime.as_str(), file.size), ("çizim.png", "image/png", PNG.len() as u64));
    let (_, again) = upload(&s, KEY, "kopya.png", "image/png", PNG.to_vec()).await;
    let again: FileInfo = serde_json::from_str(&again).unwrap();
    assert_ne!(again.id, file.id);
    let kept: Vec<_> = std::fs::read_dir(data.join("files")).unwrap().flatten().map(|e| e.file_name()).collect();
    let sha: String = sha2::Sha256::digest(PNG).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(kept, [std::ffi::OsString::from(&sha)], "the same bytes are kept once, by their digest");

    let url = format!("http://127.0.0.1:{}/api/files/{}", s.addr.port(), file.id);
    let res = reqwest::Client::new().get(&url).bearer_auth(KEY).send().await.unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.headers()["content-type"], "image/png");
    assert_eq!(res.headers()["content-disposition"], "attachment; filename*=UTF-8''%C3%A7izim.png");
    assert_eq!(res.headers()["x-content-type-options"], "nosniff");
    assert_eq!(res.headers()["accept-ranges"], "bytes");
    assert_eq!(res.headers()["etag"], format!("\"{sha}\""));
    assert_eq!(res.bytes().await.unwrap(), PNG);
    // An app that has it already is told so, with no body.
    let res = reqwest::Client::new().get(&url).bearer_auth(KEY).header("If-None-Match", format!("\"{sha}\"")).send().await.unwrap();
    assert_eq!(res.status(), 304);
    assert!(res.bytes().await.unwrap().is_empty());
    // A small copy of what cannot be read as a picture is the file itself.
    let res = reqwest::Client::new().get(format!("{url}?width=64")).bearer_auth(KEY).send().await.unwrap();
    assert_eq!((res.status().as_u16(), res.headers()["content-type"].to_str().unwrap().to_owned()), (200, "image/png".to_owned()));
    assert_eq!(res.bytes().await.unwrap(), PNG);
    // A video player seeks: it asks for a part.
    let res = reqwest::Client::new().get(&url).bearer_auth(KEY).header("Range", "bytes=4-7").send().await.unwrap();
    assert_eq!(res.status(), 206);
    assert_eq!(res.headers()["content-range"], format!("bytes 4-7/{}", PNG.len()));
    assert_eq!(res.bytes().await.unwrap(), &PNG[4..8]);
    let res = reqwest::Client::new().get(&url).bearer_auth(KEY).header("Range", "bytes=999-").send().await.unwrap();
    assert_eq!(res.status(), 416);
    assert_eq!(res.headers()["content-range"], format!("bytes */{}", PNG.len()));

    // The agent reads the file from its folder; the script engine writes back the prompt it got.
    let mut feed = s.connect(None).await;
    let send = format!(r#"{{"clientNonce":"n1","text":"Bak","files":["{}"]}}"#, file.id);
    let (status, body) = s.http("POST", &format!("/api/chats/{chat}/messages"), Some(&send), &[]).await;
    assert_eq!(status, 200, "{body}");
    let sent: protocol::Sent = serde_json::from_str(&body).unwrap();
    assert_eq!(sent.message.parts.len(), 2);
    assert!(matches!(&sent.message.parts[1], Part::File { id, name, .. } if *id == file.id && name == "çizim.png"));
    let (_, answer) = feed.until_bot_message().await;
    let owner = s.app.owner.id.clone();
    let rel = format!("attachments/{owner}/{}/çizim.png", file.id);
    assert!(text_of(&answer).contains(&format!("- {rel} (image/png, {} bytes)", PNG.len())), "{}", text_of(&answer));
    let bot: String = sqlx::query_scalar("SELECT bot FROM chats WHERE id = ?").bind(&chat).fetch_one(&s.app.hub.read).await.unwrap();
    assert_eq!(std::fs::read(data.join("workspaces").join(&bot).join(&rel)).unwrap(), PNG);

    // A file alone is a message too.
    let send = format!(r#"{{"clientNonce":"n2","text":"","files":["{}"]}}"#, again.id);
    let (status, body) = s.http("POST", &format!("/api/chats/{chat}/messages"), Some(&send), &[]).await;
    assert_eq!(status, 200, "{body}");
    let sent: protocol::Sent = serde_json::from_str(&body).unwrap();
    assert!(matches!(sent.message.parts.as_slice(), [Part::File { .. }]));
    feed.until_bot_message().await;

    // Someone else neither downloads it nor sends it.
    let ada = another_person(&s, &data).await;
    let res = reqwest::Client::new().get(&url).bearer_auth(&ada).send().await.unwrap();
    assert_eq!(res.status(), 404);
    let (status, body) = upload(&s, &ada, "onun.txt", "text/plain", b"hers".to_vec()).await;
    assert_eq!(status, 200, "{body}");
    let hers: FileInfo = serde_json::from_str(&body).unwrap();
    let send = format!(r#"{{"clientNonce":"n3","text":"x","files":["{}"]}}"#, hers.id);
    assert_eq!(s.http("POST", &format!("/api/chats/{chat}/messages"), Some(&send), &[]).await.0, 404, "only the sender's own files go");
    s.shutdown().await;
}

#[tokio::test]
async fn a_picture_a_chat_shows_comes_as_a_small_copy() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(&dir.path().join("data")).await;
    let mut big = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(800, 400, image::Rgb([200, 100, 50]))).write_to(&mut big, image::ImageFormat::Png).unwrap();
    let (status, body) = upload(&s, KEY, "foto.png", "image/png", big.into_inner()).await;
    assert_eq!(status, 200, "{body}");
    let file: FileInfo = serde_json::from_str(&body).unwrap();
    let url = format!("http://127.0.0.1:{}/api/files/{}?width=200", s.addr.port(), file.id);
    for _ in 0..2 {
        // Made the first time, kept for the second.
        let res = reqwest::Client::new().get(&url).bearer_auth(KEY).send().await.unwrap();
        assert_eq!(res.status(), 200);
        assert_eq!(res.headers()["content-type"], "image/jpeg");
        let tag = res.headers()["etag"].to_str().unwrap().to_owned();
        assert!(tag.ends_with("-200\""), "{tag}");
        let small = image::load_from_memory(&res.bytes().await.unwrap()).unwrap();
        assert_eq!((small.width(), small.height()), (200, 100));
        let res = reqwest::Client::new().get(&url).bearer_auth(KEY).header("If-None-Match", &tag).send().await.unwrap();
        assert_eq!(res.status(), 304);
    }
    s.shutdown().await;
}

#[tokio::test]
async fn files_too_large_badly_named_or_too_many_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    // What a server that stopped during an upload left.
    std::fs::create_dir_all(data.join("files")).unwrap();
    std::fs::write(data.join("files/.upload-old"), b"half").unwrap();
    let s = Server::start(&data).await;
    let chat = s.chat().await;
    assert!(!data.join("files/.upload-old").exists(), "cleared at start");

    let (status, body) = upload(&s, KEY, "big.bin", "application/octet-stream", vec![0u8; (25 << 20) + 1]).await;
    assert_eq!(status, 413, "{body}");
    let (status, _) = upload(&s, KEY, "../x", "text/plain", b"x".to_vec()).await;
    assert_eq!(status, 400);
    let (status, _) = upload(&s, KEY, "", "text/plain", b"x".to_vec()).await;
    assert_eq!(status, 400);
    let (status, body) = upload(&s, KEY, "bos.txt", "text/plain", vec![]).await;
    assert_eq!(status, 400, "an empty file is refused: {body}");
    let left: Vec<_> = std::fs::read_dir(data.join("files")).unwrap().flatten().collect();
    assert!(left.is_empty(), "a refused upload leaves nothing");

    let (_, body) = upload(&s, KEY, "a.txt", "text/plain; charset=utf-8", b"a".to_vec()).await;
    let file: FileInfo = serde_json::from_str(&body).unwrap();
    assert_eq!(file.mime, "text/plain");
    let ids = vec![format!("\"{}\"", file.id); 11].join(",");
    let send = format!(r#"{{"clientNonce":"n1","text":"x","files":[{ids}]}}"#);
    let (status, body) = s.http("POST", &format!("/api/chats/{chat}/messages"), Some(&send), &[]).await;
    assert_eq!(status, 400, "{body}");
    let send = r#"{"clientNonce":"n2","text":"x","files":["nope"]}"#;
    assert_eq!(s.http("POST", &format!("/api/chats/{chat}/messages"), Some(send), &[]).await.0, 404);
    s.shutdown().await;
}

#[tokio::test]
async fn the_api_answers_gzipped_to_an_app_that_asks_and_a_file_stays_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(&dir.path().join("data")).await;
    let base = format!("http://127.0.0.1:{}", s.addr.port());
    // Bytes as they come: a client that unpacks them itself takes the header away.
    let raw = reqwest::Client::builder().no_gzip().build().unwrap();
    let instructions = "Kısa ve net yaz; her cevabın sonunda ne yaptığını söyle.\n".repeat(200);
    let body = serde_json::json!({ "name": "Yazıcı", "engine": "claude", "instructions": instructions }).to_string();
    let (status, body) = s.http("POST", "/api/bots", Some(&body), &[]).await;
    assert_eq!(status, 200, "{body}");
    let state = format!("{base}/api/state");
    let res = raw.get(&state).bearer_auth(KEY).header("Accept-Encoding", "gzip").send().await.unwrap();
    assert_eq!(res.headers()["content-encoding"], "gzip");
    let packed = res.bytes().await.unwrap();
    let mut unpacked = String::new();
    std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(&packed[..]), &mut unpacked).unwrap();
    assert!(packed.len() < unpacked.len() / 3, "{} of {} bytes", packed.len(), unpacked.len());
    let _: serde_json::Value = serde_json::from_str(&unpacked).unwrap();
    let res = raw.get(&state).bearer_auth(KEY).send().await.unwrap();
    assert!(res.headers().get("content-encoding").is_none(), "an app that does not ask gets it plain");
    // A sent file carries a strong tag for its bytes, so it keeps them, whole or in part.
    let words = "satır\n".repeat(400);
    let (_, body) = upload(&s, KEY, "notlar.txt", "text/plain", words.clone().into_bytes()).await;
    let file: FileInfo = serde_json::from_str(&body).unwrap();
    let url = format!("{base}/api/files/{}", file.id);
    let res = raw.get(&url).bearer_auth(KEY).header("Accept-Encoding", "gzip").send().await.unwrap();
    assert!(res.headers().get("content-encoding").is_none(), "a tagged file stays its bytes");
    assert_eq!(res.bytes().await.unwrap(), words.as_bytes());
    let res = raw.get(&url).bearer_auth(KEY).header("Accept-Encoding", "gzip").header("Range", "bytes=0-1999").send().await.unwrap();
    assert_eq!(res.status(), 206);
    assert!(res.headers().get("content-encoding").is_none(), "a part stays the bytes asked for");
    assert_eq!(res.bytes().await.unwrap().len(), 2000);
    s.shutdown().await;
}

#[tokio::test]
async fn files_never_sent_go_after_a_week_and_one_day_keeps_at_most_its_limit() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let chat = s.chat().await;
    let (_, body) = upload(&s, KEY, "sent.txt", "text/plain", b"sent".to_vec()).await;
    let sent: FileInfo = serde_json::from_str(&body).unwrap();
    let (_, body) = upload(&s, KEY, "unsent.txt", "text/plain", b"unsent".to_vec()).await;
    let unsent: FileInfo = serde_json::from_str(&body).unwrap();
    let send = format!(r#"{{"clientNonce":"n1","text":"x","files":["{}"]}}"#, sent.id);
    assert_eq!(s.http("POST", &format!("/api/chats/{chat}/messages"), Some(&send), &[]).await.0, 200);

    let now = server::now_ms();
    assert_eq!(server::files::remove_unsent(&s.app, now).await.unwrap(), 0, "a file uploaded today may still be sent");
    let options = sqlx::sqlite::SqliteConnectOptions::new().filename(data.join("openrustbot.sqlite"));
    let mut conn = <sqlx::SqliteConnection as sqlx::Connection>::connect_with(&options).await.unwrap();
    sqlx::query("UPDATE files SET created_at = ?").bind(now - 8 * 86_400_000).execute(&mut conn).await.unwrap();
    assert_eq!(server::files::remove_unsent(&s.app, now).await.unwrap(), 1);
    let get = |id: String| {
        let url = format!("http://127.0.0.1:{}/api/files/{id}", s.addr.port());
        async move { reqwest::Client::new().get(url).bearer_auth(KEY).send().await.unwrap().status().as_u16() }
    };
    assert_eq!(get(sent.id.clone()).await, 200, "a file a message carries stays");
    assert_eq!(get(unsent.id.clone()).await, 404);
    let sha: String = sha2::Sha256::digest(b"unsent").iter().map(|b| format!("{b:02x}")).collect();
    assert!(!data.join("files").join(sha).exists(), "its bytes go with it");

    // What one person keeps in a day has a limit.
    sqlx::query("INSERT INTO files (id, owner, sha256, name, mime, size, created_at) VALUES ('f-big', ?, 'x', 'big.bin', 'application/octet-stream', ?, ?)")
        .bind(&s.app.owner.id)
        .bind(server::files::DAY_BYTES as i64)
        .bind(now)
        .execute(&mut conn)
        .await
        .unwrap();
    let (status, body) = upload(&s, KEY, "more.txt", "text/plain", b"more".to_vec()).await;
    assert_eq!(status, 429, "{body}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_name_long_in_bytes_is_shortened_so_the_agent_gets_its_copy() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let s = Server::start(&data).await;
    let chat = s.chat().await;
    let long = format!("{}.txt", "ç".repeat(190));
    let (status, body) = upload(&s, KEY, &long, "text/plain", b"x".to_vec()).await;
    assert_eq!(status, 200, "{body}");
    let file: FileInfo = serde_json::from_str(&body).unwrap();
    assert!(file.name.len() <= 240 && file.name.ends_with(".txt") && file.name.starts_with("çç"), "{}", file.name);
    let mut feed = s.connect(None).await;
    let send = format!(r#"{{"clientNonce":"n1","text":"Bak","files":["{}"]}}"#, file.id);
    let (status, body) = s.http("POST", &format!("/api/chats/{chat}/messages"), Some(&send), &[]).await;
    assert_eq!(status, 200, "{body}");
    feed.until_bot_message().await;
    s.shutdown().await;
}
