//! Error texts come in the language the request asks for, and the person's language is kept for their bots.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;

fn message(body: &str) -> (String, String) {
    let e: protocol::ApiError = serde_json::from_str(body).unwrap_or_else(|_| panic!("{body}"));
    (serde_json::to_value(e.code).unwrap().as_str().unwrap().to_owned(), e.message)
}

#[tokio::test]
async fn errors_come_in_the_language_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let tr = ("Accept-Language", "tr-TR,tr;q=0.9,en;q=0.8");

    let (status, body) = s.http("PATCH", "/api/chats/nope", Some(r#"{"title":"x"}"#), &[tr]).await;
    assert_eq!((status, message(&body)), (404, ("not_found".into(), "Böyle bir sohbet yok.".into())));
    let (_, body) = s.http("PATCH", "/api/chats/nope", Some(r#"{"title":"x"}"#), &[]).await;
    assert_eq!(message(&body).1, "No such chat.", "English when none is asked for");
    // The other languages, by their primary tag; one with no catalog gets English.
    for (asked, expected) in [("de-AT", "de"), ("zh-Hant-TW", "zh"), ("ar", "ar"), ("sv-SE", "en")] {
        let (_, body) = s.http("PATCH", "/api/chats/nope", Some(r#"{"title":"x"}"#), &[("Accept-Language", asked)]).await;
        let catalog: std::collections::BTreeMap<String, String> =
            serde_json::from_str(&std::fs::read_to_string(format!("../i18n/locales/{expected}.json")).unwrap()).unwrap();
        assert_eq!(message(&body).1, catalog["no_such_chat"], "{asked}");
    }

    // Refused before the handler: no key, a host this server does not answer to.
    let (status, body) = s.http("GET", "/api/state", None, &[tr, ("Authorization", "")]).await;
    assert_eq!((status, message(&body).1), (401, "Geçerli bir erişim anahtarı gerekli.".into()));
    let (status, body) = s.http("GET", "/api/health", None, &[tr, ("Host", "evil.example.com")]).await;
    assert_eq!((status, message(&body).1), (403, "Bilinmeyen sunucu adı.".into()));

    // A text with a value, and one with no catalog entry, which is sent as it is.
    let (status, body) = s.http("POST", "/api/bots", Some(r#"{"name":""}"#), &[tr]).await;
    assert_eq!((status, message(&body).1), (400, "Bot adı 1 ile 80 karakter arasında olmalı.".into()));
    let (status, body) = s.http("POST", "/api/bots", Some("{"), &[("Accept-Language", "tr")]).await;
    assert_eq!(status, 400);
    assert!(!message(&body).1.is_empty());

    // Refusals from the notes and routines, which agents also get (in English).
    let long = format!(r#"{{"text":"{}"}}"#, "x".repeat(2001));
    let (status, body) = s.http("POST", "/api/notes", Some(&long), &[tr]).await;
    assert_eq!((status, message(&body).1), (400, "Bir not en çok 2000 karakter olabilir.".into()));
    let (_, state) = s.http("GET", "/api/state", None, &[]).await;
    let state: protocol::ServerState = serde_json::from_str(&state).unwrap();
    let routine = r#"{"name":"Sabah","prompt":"Özet","schedule":{"type":"daily","time":"9:00"},"timezone":"Europe/Istanbul"}"#;
    let (status, body) = s.http("POST", &format!("/api/bots/{}/routines", state.bots[0].id), Some(routine), &[tr]).await;
    assert_eq!((status, message(&body).1), (400, "9:00 bir saat değil; SS:DD biçiminde yazın.".into()));
    s.shutdown().await;
}

#[tokio::test]
async fn the_persons_language_outlives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let owner = s.app.hub.chat(&chat).await.unwrap().unwrap().owner;
    let asked = |lang: &'static str| [("Accept-Language", lang)];
    assert_eq!(s.http("GET", "/api/state", None, &asked("ar-SA,ar;q=0.9")).await.0, 200);
    assert_eq!(s.app.known_locale_of(&owner), Some(i18n::Locale::Ar));
    s.shutdown().await;

    // A routine run or another bot's message after the restart, before the app asks again, still knows it.
    let s = Server::start(dir.path()).await;
    assert_eq!(s.app.known_locale_of(&owner), Some(i18n::Locale::Ar));
    assert_eq!(s.http("GET", "/api/state", None, &asked("tr")).await.0, 200);
    s.shutdown().await;
    let s = Server::start(dir.path()).await;
    assert_eq!(s.app.known_locale_of(&owner), Some(i18n::Locale::Tr), "the language the app asked for last is kept");
    s.shutdown().await;
}

#[tokio::test]
async fn a_long_error_put_in_another_language_is_sent_plain_and_readable() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    // Raw bytes, so a gzip header over plain JSON would show rather than be undone by the client.
    let raw = reqwest::Client::builder().no_gzip().build().unwrap();
    // An engine name long enough that the refusal naming it is packed before it is put in Turkish.
    let engine = "x".repeat(3000);
    let res = raw
        .post(format!("http://127.0.0.1:{}/api/bots", s.addr.port()))
        .bearer_auth(KEY)
        .header("Accept-Encoding", "gzip")
        .header("Accept-Language", "tr")
        .header("Content-Type", "application/json")
        .body(serde_json::json!({ "name": "Uzun", "engine": engine }).to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 400);
    assert!(res.headers().get("content-encoding").is_none(), "the Turkish body is plain: {:?}", res.headers());
    let body = res.text().await.unwrap();
    let (code, text) = message(&body);
    assert_eq!(code, "bad_request");
    assert!(text.contains(&engine) && !text.contains("Unknown"), "{text}");
    s.shutdown().await;
}

#[tokio::test]
async fn languages_asked_for_back_and_forth_keep_the_last() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let chat = s.chat().await;
    let owner = s.app.hub.chat(&chat).await.unwrap().unwrap().owner;
    // A phone in Turkish and a browser in English, one request after the other, then Arabic last.
    for lang in ["tr", "en", "tr", "en", "tr", "ar"] {
        assert_eq!(s.http("GET", "/api/state", None, &[("Accept-Language", lang)]).await.0, 200);
    }
    assert_eq!(s.app.known_locale_of(&owner), Some(i18n::Locale::Ar), "the request sees the language at once");
    s.shutdown().await;
    let s = Server::start(dir.path()).await;
    assert_eq!(s.app.known_locale_of(&owner), Some(i18n::Locale::Ar), "the last one asked for is the one written down");
    s.shutdown().await;
}
