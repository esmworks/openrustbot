//! Speech to text through the person's own provider (played by a small server): the dictation route, and voice notes
//! that reach the bot as the words said while the sound file stays attached. A message is never held back or dropped
//! because the words could not be had.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use common::*;
use protocol::{FileInfo, Part};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Fake {
    /// The authorization header and the whole multipart body of each request.
    asked: Vec<(String, String)>,
    failing: bool,
}

async fn transcriptions(State(fake): State<Arc<Mutex<Fake>>>, headers: HeaderMap, raw: axum::body::Bytes) -> Result<Json<Value>, StatusCode> {
    let mut f = fake.lock().unwrap();
    let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    f.asked.push((auth, String::from_utf8_lossy(&raw).into_owned()));
    if f.failing {
        return Err(StatusCode::INTERNAL_SERVER_ERROR);
    }
    Ok(Json(json!({ "text": "  buy milk on the way \n" })))
}

async fn fake_provider() -> (String, Arc<Mutex<Fake>>) {
    let fake = Arc::new(Mutex::new(Fake::default()));
    let router = Router::new().route("/v1/audio/transcriptions", post(transcriptions)).with_state(fake.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (format!("http://{addr}/v1"), fake)
}

async fn choose_model(s: &Server, base: &str) {
    let (status, body) = s.http("PUT", "/api/providers/custom", Some(&json!({ "key": "own-key", "baseUrl": base }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = s.http("PATCH", "/api/voice", Some(&json!({ "transcription": "custom/whisper-1" }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
}

async fn post_audio(s: &Server, query: &str, mime: &str, body: Vec<u8>) -> (u16, String) {
    let res = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{}/api/transcribe{query}", s.addr.port()))
        .bearer_auth(KEY)
        .header("Content-Type", mime)
        .body(body)
        .send()
        .await
        .unwrap();
    (res.status().as_u16(), res.text().await.unwrap())
}

async fn upload(s: &Server, name: &str, mime: &str, body: Vec<u8>) -> FileInfo {
    let res = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{}/api/files?name={name}", s.addr.port()))
        .bearer_auth(KEY)
        .header("Content-Type", mime)
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    serde_json::from_str(&res.text().await.unwrap()).unwrap()
}

async fn send(s: &Server, chat: &str, nonce: &str, text: &str, file: &FileInfo) -> protocol::Sent {
    let body = json!({ "clientNonce": nonce, "text": text, "files": [file.id] }).to_string();
    let (status, body) = s.http("POST", &format!("/api/chats/{chat}/messages"), Some(&body), &[]).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str(&body).unwrap()
}

#[tokio::test]
async fn dictation_needs_a_chosen_model_and_returns_the_words() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (base, fake) = fake_provider().await;

    // Off by default: nothing is sent anywhere, and the app is told so it can hide the button.
    let (_, body) = s.http("GET", "/api/transcribe", None, &[]).await;
    assert!(!serde_json::from_str::<protocol::TranscribeAvailable>(&body).unwrap().available);
    let (status, _) = post_audio(&s, "", "audio/mp4", vec![1; 10]).await;
    assert_eq!(status, 400);
    assert!(fake.lock().unwrap().asked.is_empty());

    // Anthropic has no audio endpoint, and a model needs its provider.
    for body in [json!({ "transcription": "anthropic/claude" }), json!({ "transcription": "nowhere/x" }), json!({ "transcription": "whisper-1" })] {
        assert_eq!(s.http("PATCH", "/api/voice", Some(&body.to_string()), &[]).await.0, 400, "{body}");
    }
    // A change refused for one field keeps none of the others.
    let mixed = json!({ "transcription": "custom/whisper-1", "live": "anthropic/x" }).to_string();
    assert_eq!(s.http("PATCH", "/api/voice", Some(&mixed), &[]).await.0, 400);
    let (_, body) = s.http("GET", "/api/voice", None, &[]).await;
    assert_eq!(serde_json::from_str::<protocol::VoiceSettings>(&body).unwrap().transcription, "");

    choose_model(&s, &base).await;
    let (_, body) = s.http("GET", "/api/transcribe", None, &[]).await;
    assert!(serde_json::from_str::<protocol::TranscribeAvailable>(&body).unwrap().available);
    let (status, body) = post_audio(&s, "?lang=tr", "audio/mp4", b"sound".to_vec()).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(serde_json::from_str::<protocol::Transcript>(&body).unwrap().text, "buy milk on the way");
    {
        let f = fake.lock().unwrap();
        let (auth, sent) = &f.asked[0];
        assert_eq!(auth, "Bearer own-key");
        for want in ["name=\"model\"", "whisper-1", "name=\"language\"", "tr", "filename=\"recording.m4a\"", "audio/mp4", "sound"] {
            assert!(sent.contains(want), "{want} is in what the provider got: {sent}");
        }
    }

    // The language the person chose for their recordings wins over the app's. An own endpoint is not shown the
    // punctuated words, as it may refuse a field it does not know.
    for bad in ["deu", "d1", "d e"] {
        assert_eq!(s.http("PATCH", "/api/voice", Some(&json!({ "dictationLanguage": bad }).to_string()), &[]).await.0, 400, "{bad}");
    }
    let (status, body) = s.http("PATCH", "/api/voice", Some(&json!({ "dictationLanguage": " DE " }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(serde_json::from_str::<protocol::VoiceSettings>(&body).unwrap().dictation_language, "de");
    assert_eq!(post_audio(&s, "?lang=tr", "audio/mp4", b"sound".to_vec()).await.0, 200);
    {
        let f = fake.lock().unwrap();
        let sent = &f.asked.last().unwrap().1;
        assert!(sent.contains("name=\"language\"\r\n\r\nde\r\n"), "{sent}");
        assert!(!sent.contains("name=\"prompt\""), "{sent}");
    }

    // A model that takes a list of languages is given one, and not the single field besides.
    for model in ["custom/gpt-transcribe", "custom/gpt-transcribe-2026-11-01"] {
        assert_eq!(s.http("PATCH", "/api/voice", Some(&json!({ "transcription": model }).to_string()), &[]).await.0, 200);
        assert_eq!(post_audio(&s, "", "audio/mp4", b"sound".to_vec()).await.0, 200);
        let f = fake.lock().unwrap();
        let sent = &f.asked.last().unwrap().1;
        assert!(sent.contains("name=\"languages[]\"\r\n\r\nde\r\n") && !sent.contains("name=\"language\""), "{sent}");
    }
    s.http("PATCH", "/api/voice", Some(&json!({ "dictationLanguage": "" }).to_string()), &[]).await;

    // Not audio, or over the cap, is refused before the provider hears of it.
    let asked = fake.lock().unwrap().asked.len();
    assert_eq!(post_audio(&s, "", "application/pdf", vec![1; 10]).await.0, 400);
    assert_eq!(post_audio(&s, "", "audio/mp4", vec![1; (24 << 20) + 1]).await.0, 413);
    assert_eq!(fake.lock().unwrap().asked.len(), asked);

    // A provider that fails is a clear error, not a hang or an empty text.
    fake.lock().unwrap().failing = true;
    assert_eq!(post_audio(&s, "", "audio/mp4", vec![1; 10]).await.0, 502);

    // Off again.
    s.http("PATCH", "/api/voice", Some(&json!({ "transcription": "" }).to_string()), &[]).await;
    assert_eq!(post_audio(&s, "", "audio/mp4", vec![1; 10]).await.0, 400);
    s.shutdown().await;
}

#[tokio::test]
async fn a_voice_note_is_saved_and_delivered_with_its_words_and_keeps_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (base, fake) = fake_provider().await;
    choose_model(&s, &base).await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;

    let note = upload(&s, "voice-20260101-101010.m4a", "audio/mp4", b"sound".to_vec()).await;
    let sent = send(&s, &chat, "n1", "listen", &note).await;
    match sent.message.parts.as_slice() {
        [Part::Text { text }, Part::File { id, .. }] => assert_eq!((text.as_str(), id.as_str()), ("listen\n🎤 buy milk on the way", note.id.as_str())),
        other => panic!("{other:?}"),
    }
    let (_, answer) = feed.until_bot_message().await;
    let said = text_of(&answer);
    assert!(said.contains("🎤 buy milk on the way") && said.contains("voice-20260101-101010.m4a"), "the bot reads the words and sees the file: {said}");

    // A note alone is a message made of its words and its file; a retry is not transcribed twice.
    let again = upload(&s, "voice-2.m4a", "audio/mp4", b"other".to_vec()).await;
    let sent = send(&s, &chat, "n2", "", &again).await;
    assert!(matches!(sent.message.parts.as_slice(), [Part::Text { text }, Part::File { .. }] if text == "🎤 buy milk on the way"));
    feed.until_bot_message().await;
    let asked = fake.lock().unwrap().asked.len();
    send(&s, &chat, "n2", "", &again).await;
    assert_eq!(fake.lock().unwrap().asked.len(), asked);

    // Audio that is not a voice note is a file like any other.
    let song = upload(&s, "song.mp3", "audio/mpeg", b"la".to_vec()).await;
    let sent = send(&s, &chat, "n3", "a song", &song).await;
    assert!(matches!(sent.message.parts.as_slice(), [Part::Text { text }, Part::File { .. }] if text == "a song"));
    assert_eq!(fake.lock().unwrap().asked.len(), asked);
    s.shutdown().await;
}

#[tokio::test]
async fn a_voice_note_goes_through_unchanged_when_transcription_is_off_or_fails() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (base, fake) = fake_provider().await;
    let chat = s.chat().await;
    let mut feed = s.connect(None).await;

    let note = upload(&s, "voice-1.m4a", "audio/mp4", b"sound".to_vec()).await;
    let sent = send(&s, &chat, "n1", "off", &note).await;
    assert!(matches!(sent.message.parts.as_slice(), [Part::Text { text }, Part::File { .. }] if text == "off"));
    feed.until_bot_message().await;
    assert!(fake.lock().unwrap().asked.is_empty(), "nothing is sent to a provider the person did not choose");

    choose_model(&s, &base).await;
    fake.lock().unwrap().failing = true;
    let sent = send(&s, &chat, "n2", "failing", &note).await;
    assert!(matches!(sent.message.parts.as_slice(), [Part::Text { text }, Part::File { .. }] if text == "failing"));
    let (_, answer) = feed.until_bot_message().await;
    assert!(!text_of(&answer).contains('🎤'));
    assert!(!fake.lock().unwrap().asked.is_empty());
    s.shutdown().await;
}

/// What the speech provider was asked: the authorization header and the JSON body.
type Spoken = Arc<Mutex<Vec<(String, Value)>>>;

async fn speech(State(asked): State<Spoken>, headers: HeaderMap, Json(body): Json<Value>) -> Vec<u8> {
    let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    asked.lock().unwrap().push((auth, body));
    b"ID3-mp3-bytes".to_vec()
}

#[tokio::test]
async fn words_are_read_aloud_by_the_chosen_model_and_voice_only_once_one_is_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let asked: Spoken = Arc::default();
    let router = Router::new().route("/v1/audio/speech", post(speech)).with_state(asked.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let speak = |text: &str| {
        let body = json!({ "text": text }).to_string();
        let s = &s;
        async move { s.http("POST", "/api/speech", Some(&body), &[]).await }
    };

    assert_eq!(speak("hello").await.0, 400, "no model is chosen yet");
    let (status, body) = s.http("PUT", "/api/providers/custom", Some(&json!({ "key": "own-key", "baseUrl": format!("http://{addr}/v1") }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = s.http("PATCH", "/api/voice", Some(&json!({ "speech": "anthropic/claude" }).to_string()), &[]).await;
    assert_eq!(status, 400, "Anthropic has no speech: {body}");
    let (status, body) = s.http("PATCH", "/api/voice", Some(&json!({ "speech": "custom/kokoro", "speechVoice": " af_heart " }).to_string()), &[]).await;
    assert_eq!(status, 200, "{body}");
    let saved: protocol::VoiceSettings = serde_json::from_str(&body).unwrap();
    assert_eq!((saved.speech.as_str(), saved.speech_voice.as_str()), ("custom/kokoro", "af_heart"));

    let res = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{}/api/speech", s.addr.port()))
        .bearer_auth(KEY)
        .json(&json!({ "text": "  Merhaba, nasılsın?  " }))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.headers()["content-type"], "audio/mpeg");
    assert_eq!(res.bytes().await.unwrap().as_ref(), b"ID3-mp3-bytes");
    let (auth, body) = asked.lock().unwrap()[0].clone();
    assert_eq!(auth, "Bearer own-key");
    assert_eq!(body, json!({ "model": "kokoro", "input": "Merhaba, nasılsın?", "voice": "af_heart", "response_format": "mp3" }));
    assert_eq!(speak("   ").await.0, 400, "nothing to read");
    s.shutdown().await;
}
