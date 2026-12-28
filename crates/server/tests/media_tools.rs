//! The tools that make pictures and videos, against a small server playing the provider (offered only with a key, paid
//! with the bot owner's key, capped per turn, shown in the chat as the bot's file), and finding a file shared before.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use common::*;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

/// A one-pixel PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4,
    0x89, 0, 0, 0, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0, 1, 0, 0, 5, 0, 1, 0x0d, 0x0a, 0x2d, 0xb4, 0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44,
    0xae, 0x42, 0x60, 0x82,
];

#[derive(Default)]
struct Fake {
    /// The authorization header and body of each request.
    asked: Vec<(String, Value)>,
    /// Polls of the video job so far.
    polls: u32,
}

type Shared = Arc<Mutex<Fake>>;

fn auth(headers: &HeaderMap) -> String {
    headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned()
}

async fn images(State(fake): State<Shared>, headers: HeaderMap, Json(body): Json<Value>) -> (axum::http::StatusCode, Json<Value>) {
    fake.lock().unwrap().asked.push((auth(&headers), body.clone()));
    if body["prompt"] == "refuse" {
        return (axum::http::StatusCode::BAD_REQUEST, Json(json!({ "error": { "message": "rejected for a-key and more" } })));
    }
    use base64::Engine;
    (axum::http::StatusCode::OK, Json(json!({ "data": [{ "b64_json": base64::engine::general_purpose::STANDARD.encode(PNG) }] })))
}

async fn video_start(State(fake): State<Shared>, headers: HeaderMap, Json(body): Json<Value>) -> Json<Value> {
    fake.lock().unwrap().asked.push((auth(&headers), body));
    Json(json!({ "request_id": "job-1" }))
}

/// The first question about the job fails in the provider itself, as a busy one does; the second finds it still
/// going, the third done.
async fn video_job(State(fake): State<Shared>, headers: HeaderMap) -> (axum::http::StatusCode, Json<Value>) {
    let mut f = fake.lock().unwrap();
    f.asked.push((auth(&headers), Value::Null));
    f.polls += 1;
    if f.polls < 2 {
        return (axum::http::StatusCode::SERVICE_UNAVAILABLE, Json(json!({ "error": { "message": "busy" } })));
    }
    if f.polls < 3 {
        return (axum::http::StatusCode::OK, Json(json!({ "status": "pending" })));
    }
    let base = headers.get("host").and_then(|v| v.to_str().ok()).unwrap_or_default();
    (axum::http::StatusCode::OK, Json(json!({ "status": "done", "video": { "url": format!("http://{base}/files/clip.mp4"), "respect_moderation": true } })))
}

async fn clip() -> Vec<u8> {
    let mut mp4 = vec![0, 0, 0, 0x18];
    mp4.extend_from_slice(b"ftypisom");
    mp4.extend_from_slice(&[0; 32]);
    mp4
}

/// Gemini's own API: a picture as an inline part of `generateContent`'s answer, a video in the answer to an
/// interaction. Its key comes in `x-goog-api-key`.
async fn gemini_generate(State(fake): State<Shared>, headers: HeaderMap, axum::extract::Path(call): axum::extract::Path<String>, Json(body): Json<Value>) -> Json<Value> {
    let goog = headers.get("x-goog-api-key").and_then(|v| v.to_str().ok()).unwrap_or_default();
    fake.lock().unwrap().asked.push((format!("{goog} {call}"), body));
    use base64::Engine;
    Json(json!({ "candidates": [{ "content": { "parts": [{ "text": "Here." }, { "inlineData": { "mimeType": "image/png", "data": base64::engine::general_purpose::STANDARD.encode(PNG) } }] } }] }))
}

async fn gemini_interaction(State(fake): State<Shared>, headers: HeaderMap, Json(body): Json<Value>) -> Json<Value> {
    let goog = headers.get("x-goog-api-key").and_then(|v| v.to_str().ok()).unwrap_or_default();
    fake.lock().unwrap().asked.push((goog.to_owned(), body));
    use base64::Engine;
    let video = base64::engine::general_purpose::STANDARD.encode(clip().await);
    Json(json!({ "steps": [{ "type": "model_output", "content": [{ "type": "video", "mime_type": "video/mp4", "data": video }] }], "status": "completed" }))
}

async fn fake_provider() -> (String, Shared) {
    let fake = Shared::default();
    let router = Router::new()
        .route("/v1/images/generations", post(images))
        .route("/v1/images/edits", post(images))
        .route("/v1/videos/generations", post(video_start))
        .route("/v1/videos/{id}", get(video_job))
        .route("/files/clip.mp4", get(clip))
        .route("/v1/models/{call}", post(gemini_generate))
        .route("/v1beta/interactions", post(gemini_interaction))
        .with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{addr}/v1"), fake)
}

async fn rpc(s: &Server, key: &str, body: Value) -> Value {
    let (status, text) = s.http("POST", "/mcp", Some(&body.to_string()), &[("Authorization", &format!("Bearer {key}"))]).await;
    assert_eq!(status, 200, "{text}");
    serde_json::from_str(&text).unwrap()
}

async fn tool_names(s: &Server, key: &str) -> Vec<String> {
    let r = rpc(s, key, json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })).await;
    r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_owned()).collect()
}

async fn call(s: &Server, key: &str, name: &str, args: Value) -> (bool, String) {
    let r = rpc(s, key, json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": name, "arguments": args } })).await;
    (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
}

async fn give_key(s: &Server, provider: &str, base: &str) {
    let owner = s.app.owner.id.clone();
    let sealed = s.app.secrets.seal("a-key", &server::secrets::provider_bound(&owner, provider));
    s.app.hub.put_provider_key(&owner, provider, &sealed, Some(base)).await.unwrap();
}

/// A process key for the owner's first chat, and the chat and its bot.
async fn caller(s: &Server) -> (String, String, String) {
    let chat = s.chat().await;
    let row = s.app.hub.chat(&chat).await.unwrap().unwrap();
    let key = s.app.mcp_keys.issue(server::mcp::Caller { chat: row.id.clone(), bot: row.bot.id.clone(), person: row.owner.clone() });
    (key, row.id, row.bot.id)
}

/// The files the bot showed in the chat, as their parts.
async fn bot_files(s: &Server, chat: &str, bot: &str) -> Vec<Value> {
    let parts: Vec<String> = sqlx::query_scalar("SELECT parts FROM messages WHERE chat = ? AND author_id = ?").bind(chat).bind(bot).fetch_all(&s.app.hub.read).await.unwrap();
    parts.iter().filter_map(|p| serde_json::from_str::<Vec<Value>>(p).ok()).flatten().filter(|p| p["kind"] == "file").collect()
}

#[tokio::test]
async fn a_picture_is_made_with_the_owners_key_shown_in_the_chat_and_capped_per_turn() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, chat, bot) = caller(&s).await;
    assert!(!tool_names(&s, &key).await.contains(&"image_create".to_owned()), "not offered without a key");

    let (base, fake) = fake_provider().await;
    give_key(&s, "openai", &base).await;
    assert!(tool_names(&s, &key).await.contains(&"image_create".to_owned()));

    let (failed, said) = call(&s, &key, "image_create", json!({ "prompt": "a green leaf", "shape": "landscape" })).await;
    assert!(!failed && said.contains("openai") && said.contains("picture-"), "{said}");
    {
        let f = fake.lock().unwrap();
        let (auth, body) = &f.asked[0];
        assert_eq!(auth, "Bearer a-key");
        assert_eq!((body["prompt"].as_str(), body["size"].as_str()), (Some("a green leaf"), Some("1536x1024")));
    }
    let files = bot_files(&s, &chat, &bot).await;
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["mime"], "image/png");
    let owner = s.app.owner.id.clone();
    let made = dir.path().join("workspaces").join(&bot).join("attachments").join(&owner).join("made").join(files[0]["name"].as_str().unwrap());
    assert_eq!(std::fs::read(&made).unwrap(), PNG, "a copy is in the person's part of the bot's folder");
    assert!(said.contains(made.to_str().unwrap()), "the bot is given its full path: {said}");

    // A refusal says why, without the key.
    let (failed, said) = call(&s, &key, "image_create", json!({ "prompt": "refuse" })).await;
    assert!(failed && said.contains("rejected") && !said.contains("a-key"), "{said}");

    // Outside a running turn every call counts in one turn: four in all, the refused one among them.
    for _ in 0..2 {
        assert!(!call(&s, &key, "image_create", json!({ "prompt": "more" })).await.0);
    }
    let (failed, said) = call(&s, &key, "image_create", json!({ "prompt": "too many" })).await;
    assert!(failed && said.contains("already made 4"), "{said}");
    assert_eq!(fake.lock().unwrap().asked.len(), 4, "the fifth never reaches the provider");
}

#[tokio::test]
async fn a_picture_the_bot_has_is_worked_on_and_one_outside_its_folders_is_not_sent() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, _, bot) = caller(&s).await;
    let (base, fake) = fake_provider().await;
    give_key(&s, "openai", &base).await;
    let own = dir.path().join("workspaces").join(&bot);
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join("logo.png"), PNG).unwrap();
    std::fs::write(own.join("notes.txt"), "not a picture").unwrap();
    std::fs::write(dir.path().join("private.png"), PNG).unwrap();

    let (failed, said) = call(&s, &key, "image_create", json!({ "prompt": "make it blue", "from": ["logo.png"] })).await;
    assert!(!failed && said.contains("picture-"), "{said}");
    {
        let f = fake.lock().unwrap();
        let sent = f.asked[0].1.pointer("/images/0/image_url").and_then(Value::as_str).unwrap();
        assert!(sent.starts_with("data:image/png;base64,iVBOR"), "{sent}");
        assert!(f.asked[0].1.get("size").is_none(), "the picture's own shape is kept");
    }
    let outside = dir.path().join("private.png");
    for (from, why) in [(json!([outside.to_str().unwrap()]), ""), (json!(["notes.txt"]), "is not a PNG, JPEG or WebP picture"), (json!(vec!["logo.png"; 6]), "At most 5")] {
        let (failed, said) = call(&s, &key, "image_create", json!({ "prompt": "make it blue", "from": from })).await;
        assert!(failed && said.contains(why), "{said}");
    }
    assert_eq!(fake.lock().unwrap().asked.len(), 1, "nothing else reached the provider");
}

#[tokio::test]
async fn a_video_is_made_as_a_job_with_an_xai_key_and_one_a_turn() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, chat, bot) = caller(&s).await;
    let (base, fake) = fake_provider().await;
    give_key(&s, "openai", &base).await;
    assert!(!tool_names(&s, &key).await.contains(&"video_create".to_owned()), "only xAI makes videos");
    give_key(&s, "xai", &base).await;
    assert!(tool_names(&s, &key).await.contains(&"video_create".to_owned()));

    let (failed, said) = call(&s, &key, "video_create", json!({ "prompt": "waves at dusk", "seconds": 40, "shape": "portrait" })).await;
    assert!(!failed && said.contains("15-second video") && said.contains("video-"), "{said}");
    {
        let f = fake.lock().unwrap();
        let (auth, body) = &f.asked[0];
        assert_eq!(auth, "Bearer a-key");
        assert_eq!((body["duration"].as_u64(), body["aspect_ratio"].as_str()), (Some(15), Some("9:16")), "the length is held to what xAI makes");
        assert_eq!(f.polls, 3, "asked again after a failure of the provider's own, until done");
    }
    let files = bot_files(&s, &chat, &bot).await;
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["mime"], "video/mp4");

    let (failed, said) = call(&s, &key, "video_create", json!({ "prompt": "again" })).await;
    assert!(failed && said.contains("already made 1"), "{said}");
}

#[tokio::test]
async fn a_video_asked_for_still_comes_when_its_turn_is_stopped_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, chat, bot) = caller(&s).await;
    let (base, fake) = fake_provider().await;
    give_key(&s, "xai", &base).await;
    // The agent hangs up once the job is started, as it does when the person stops the turn.
    let asked = call(&s, &key, "video_create", json!({ "prompt": "waves at dusk" }));
    let started = async {
        while fake.lock().unwrap().polls == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    };
    tokio::select! {
        said = asked => panic!("the video was there at once: {said:?}"),
        () = started => {}
    }
    for _ in 0..200 {
        if !bot_files(&s, &chat, &bot).await.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let files = bot_files(&s, &chat, &bot).await;
    assert_eq!(files.len(), 1, "it is paid for, so it is handed over");
    assert_eq!(files[0]["mime"], "video/mp4");
    s.shutdown().await;
}

#[tokio::test]
async fn the_chosen_provider_and_model_make_them_and_gemini_is_asked_in_its_own_terms() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, chat, bot) = caller(&s).await;
    let (base, fake) = fake_provider().await;
    give_key(&s, "openai", &base).await;
    let gemini = base.replace("/v1", "/v1beta/openai");
    give_key(&s, "gemini", &gemini).await;

    // A choice is a provider that makes it, and a model.
    assert_eq!(patch(&s, json!({ "video": "openai/sora-2" })).await.0, 400, "OpenAI makes no videos here");
    assert_eq!(patch(&s, json!({ "image": "deepseek/x" })).await.0, 400);
    let (status, body) = patch(&s, json!({ "image": " gemini/gemini-3.1-flash-image ", "video": "gemini/gemini-omni-1.1-flash" })).await;
    assert_eq!(status, 200, "{body}");
    let saved: protocol::MediaSettings = serde_json::from_str(&body).unwrap();
    assert_eq!((saved.image.as_str(), saved.video.as_str()), ("gemini/gemini-3.1-flash-image", "gemini/gemini-omni-1.1-flash"));

    // OpenAI has a key and comes first, but the choice is Gemini.
    let (failed, said) = call(&s, &key, "image_create", json!({ "prompt": "a green leaf", "shape": "portrait" })).await;
    assert!(!failed && said.contains("gemini/gemini-3.1-flash-image"), "{said}");
    {
        let f = fake.lock().unwrap();
        let (asked, body) = &f.asked[0];
        assert_eq!(asked, "a-key gemini-3.1-flash-image:generateContent", "Gemini's own API with its own key header");
        assert_eq!(body.pointer("/generationConfig/imageConfig/aspectRatio"), Some(&json!("2:3")));
    }

    // Only Gemini makes videos here, and it makes them in one request.
    assert!(tool_names(&s, &key).await.contains(&"video_create".to_owned()));
    let (failed, said) = call(&s, &key, "video_create", json!({ "prompt": "waves", "shape": "square" })).await;
    assert!(!failed && said.contains("landscape") && said.contains("gemini/gemini-omni-1.1-flash"), "{said}");
    assert_eq!(fake.lock().unwrap().asked[1].1.pointer("/response_format/aspect_ratio"), Some(&json!("16:9")));
    let files = bot_files(&s, &chat, &bot).await;
    assert_eq!(files.iter().map(|f| f["mime"].as_str().unwrap()).collect::<Vec<_>>(), ["image/png", "video/mp4"]);

    // Cleared, the first provider with a key makes pictures again.
    patch(&s, json!({ "image": "" })).await;
    let (failed, said) = call(&s, &key, "image_create", json!({ "prompt": "again" })).await;
    assert!(!failed && said.contains("openai/gpt-image-2"), "{said}");
}

async fn patch(s: &Server, body: Value) -> (u16, String) {
    s.http("PATCH", "/api/media", Some(&body.to_string()), &[]).await
}

async fn upload(s: &Server, name: &str, mime: &str, body: &[u8]) -> protocol::FileInfo {
    let res = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{}/api/files?name={name}", s.addr.port()))
        .bearer_auth(KEY)
        .header("Content-Type", mime)
        .body(body.to_vec())
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    serde_json::from_str(&res.text().await.unwrap()).unwrap()
}

#[tokio::test]
async fn a_file_sent_in_the_chat_is_found_by_a_word_inside_it_and_handed_to_the_bot() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, chat, bot) = caller(&s).await;
    let file = upload(&s, "notlar.txt", "text/plain", "Toplantı: İstanbul şubesinin kira sözleşmesi Ekim'de bitiyor.".as_bytes()).await;
    let body = json!({ "clientNonce": "n1", "text": "şunu sakla", "files": [file.id] }).to_string();
    assert_eq!(s.http("POST", &format!("/api/chats/{chat}/messages"), Some(&body), &[]).await.0, 200);

    let (failed, said) = call(&s, &key, "files_search", json!({ "query": "istanbul KİRA" })).await;
    assert!(!failed && said.contains("notlar.txt") && said.contains("İstanbul şubesinin"), "{said}");
    let path = said.lines().find_map(|l| l.trim().strip_prefix("path: ")).expect("a path");
    assert!(path.contains(&bot) && std::fs::read_to_string(path).unwrap().contains("kira"), "the bot can open it: {path}");

    let (failed, said) = call(&s, &key, "files_search", json!({ "query": "notlar" })).await;
    assert!(!failed && said.contains("notlar.txt"), "found by its name: {said}");
    let (failed, said) = call(&s, &key, "files_search", json!({ "query": "ankara" })).await;
    assert!(!failed && said.starts_with("No file matches"), "{said}");
}

#[tokio::test]
async fn a_deck_is_made_from_the_bots_words_and_a_picture_in_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (key, chat, bot) = caller(&s).await;
    let folder = dir.path().join("workspaces").join(&bot);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("leaf.png"), PNG).unwrap();
    let slides = json!([
        { "title": "Çeyrek Özeti", "subtitle": "Ekim – Aralık", "notes": "Merhaba & hoş geldiniz" },
        { "title": "Öne çıkanlar", "text": "Üç başlık:", "bullets": ["Satışlar %12 arttı", "İki yeni şube", "Müşteri <memnuniyeti> yükseldi"], "image": "leaf.png" },
        { "layout": "section", "title": "Sırada ne var" },
        { "title": "Görsel", "image": "leaf.png" }
    ]);
    let (failed, said) = call(&s, &key, "slides_create", json!({ "title": "Çeyrek / Özet", "slides": slides, "theme": "dark" })).await;
    assert!(!failed && said.contains("4 slides") && said.contains("Çeyrek Özet.pptx"), "{said}");
    let files = bot_files(&s, &chat, &bot).await;
    assert_eq!(files[0]["mime"], "application/vnd.openxmlformats-officedocument.presentationml.presentation");
    let deck = std::fs::read(folder.join("attachments").join(&s.app.owner.id).join("made/Çeyrek Özet.pptx")).unwrap();
    assert!(deck.starts_with(b"PK\x03\x04"));
    // Set to keep the deck for a look in an app that opens it.
    if let Ok(to) = std::env::var("ORB_KEEP_DECK") {
        std::fs::write(to, &deck).unwrap();
    }

    // A picture outside the bot's folders is refused, and nothing is made.
    let outside = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(outside.path(), PNG).unwrap();
    let bad = json!([{ "title": "x", "image": outside.path() }]);
    let (failed, said) = call(&s, &key, "slides_create", json!({ "title": "x", "slides": bad })).await;
    assert!(failed && said.contains("outside your folders"), "{said}");
}
