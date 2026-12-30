//! What gets a new device in: the access key and its change, and the codes of an authenticator app beside it.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::{KEY, Server};
use futures_util::StreamExt;
use protocol::{AccessKey, DeviceToken, SecondFactor, SecondFactorOn, SecondFactorSetup};
use server::totp;

fn bearer(key: &str) -> String {
    format!("Bearer {key}")
}

/// The code the app shows `steps` half minutes from now.
fn code(secret: &str, steps: i64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    totp::code(&totp::parse(secret).unwrap(), (now + steps * 30) as u64)
}

fn a_wrong_code(secret: &str) -> String {
    let near: Vec<String> = (-3..=3).map(|s| code(secret, s)).collect();
    (0..).map(|n| format!("{n:06}")).find(|c| !near.contains(c)).unwrap()
}

async fn call(s: &Server, key: &str, method: &str, path: &str, body: serde_json::Value) -> (u16, String) {
    s.http(method, path, Some(&body.to_string()), &[("Authorization", &bearer(key))]).await
}

fn here(dir: &std::path::Path) -> String {
    std::fs::read_to_string(dir.join("local-key")).unwrap()
}

/// Turns the second factor on as the caller of `key` and gives the app's secret with the answer.
async fn turn_on(s: &Server, key: &str) -> (String, SecondFactorOn) {
    let (status, body) = call(s, key, "POST", "/api/second-factor", serde_json::json!({})).await;
    assert_eq!(status, 200, "{body}");
    let setup: SecondFactorSetup = serde_json::from_str(&body).unwrap();
    assert_eq!(totp::parse(&setup.link).unwrap(), totp::parse(&setup.secret).unwrap(), "the link and the text say the same");
    let (status, _) = call(s, key, "GET", "/api/state", serde_json::json!({})).await;
    assert_eq!(status, 200, "nothing is asked before a code of it came back");
    // An older code, so the present one is left for the test.
    let (status, body) = call(s, key, "POST", "/api/second-factor/confirm", serde_json::json!({ "code": code(&setup.secret, -1), "device": "Ada's Mac" })).await;
    assert_eq!(status, 200, "{body}");
    (setup.secret, serde_json::from_str(&body).unwrap())
}

#[tokio::test]
async fn without_a_second_factor_the_access_key_and_pairing_work_as_before() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start_with(dir.path(), |c| c.public_url = Some("https://bots.example.com".into())).await;
    assert_eq!(s.http("GET", "/api/state", None, &[]).await.0, 200);
    let (status, body) = s.http("POST", "/api/pair", None, &[]).await;
    assert_eq!(status, 200, "a request without a body, as older apps send: {body}");
    let pair: protocol::account::PairCode = serde_json::from_str(&body).unwrap();
    let given = serde_json::json!({ "code": pair.code, "device": "Phone" }).to_string();
    let (status, body) = s.http("POST", "/api/sessions/pair", Some(&given), &[("Authorization", "")]).await;
    assert_eq!(status, 200, "{body}");
    let (_, log) = s.http("GET", "/api/access-log", None, &[]).await;
    assert!(log.contains("device.paired") && log.contains("Phone"), "{log}");
    let (_, body) = s.http("GET", "/api/second-factor", None, &[]).await;
    let now: SecondFactor = serde_json::from_str(&body).unwrap();
    assert!(!now.on && now.with_access_key && !now.changes_access_key, "{now:?}: this server was given its key");
    s.shutdown().await;
}

#[tokio::test]
async fn with_a_second_factor_the_key_alone_opens_nothing_and_with_a_code_makes_a_session() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start_with(dir.path(), |c| c.public_url = Some("https://bots.example.com".into())).await;
    let mut open = s.connect(None).await;
    let (secret, on) = turn_on(&s, KEY).await;
    let mine = on.session.expect("the app that turned it on with the key gets a session").token;
    assert_eq!(on.recovery.codes.len(), 10);

    // The key alone, from here and in the shape a proxy on this machine sends.
    let proxied = [("Host", "bots.example.com"), ("X-Forwarded-For", "198.51.100.7")];
    for headers in [&[][..], &proxied[..]] {
        let (status, body) = s.http("GET", "/api/state", None, headers).await;
        assert_eq!(status, 401, "{body}");
        assert!(body.contains("code_needed"), "{body}");
    }
    let (status, _) = s.http("POST", "/api/ask/x", Some(r#"{"text":"hi"}"#), &[]).await;
    assert_eq!(status, 401, "nor where a script asks a bot");
    let closed = async { while let Some(Ok(m)) = open.ws.next().await { if m.is_close() { break } } };
    tokio::time::timeout(std::time::Duration::from_secs(10), closed).await.expect("what the key had opened closes");
    assert_eq!(call(&s, &mine, "GET", "/api/state", serde_json::json!({})).await.0, 200);
    assert_eq!(call(&s, &here(dir.path()), "GET", "/api/state", serde_json::json!({})).await.0, 200, "programs on the machine go on");

    let trade = async |key: &str, code: Option<&str>| {
        let given = serde_json::json!({ "key": key, "code": code, "device": "Laptop" }).to_string();
        s.http("POST", "/api/sessions/key", Some(&given), &[("Authorization", "")]).await
    };
    assert!(trade(KEY, None).await.1.contains("code_needed"));
    assert!(trade("0000000000000000000000000000000000000", Some(&code(&secret, 0))).await.1.contains("unauthorized"));
    assert!(trade(KEY, Some(&a_wrong_code(&secret))).await.1.contains("code_refused"));
    let now = code(&secret, 0);
    let (status, body) = trade(KEY, Some(&now)).await;
    assert_eq!(status, 200, "{body}");
    let laptop: DeviceToken = serde_json::from_str(&body).unwrap();
    assert_eq!(call(&s, &laptop.token, "GET", "/api/state", serde_json::json!({})).await.0, 200);
    assert!(trade(KEY, Some(&now)).await.1.contains("code_refused"), "a code works once");
    assert!(trade(KEY, Some(&code(&secret, -1))).await.1.contains("code_refused"), "nor does one from before it");

    // A pairing code takes one too, and here the next one, as of a phone whose clock is ahead.
    let (status, body) = call(&s, &mine, "POST", "/api/pair", serde_json::json!({})).await;
    assert_eq!((status, body.contains("code_needed")), (403, true), "{body}");
    let (status, body) = call(&s, &mine, "POST", "/api/pair", serde_json::json!({ "code": code(&secret, 1) })).await;
    assert_eq!(status, 200, "{body}");
    s.shutdown().await;
}

#[tokio::test]
async fn a_recovery_code_works_once_and_past_the_wrong_codes_that_stop_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let (secret, on) = turn_on(&s, KEY).await;
    let mine = on.session.unwrap().token;
    let off = async |key: &str, code: &str| call(&s, key, "POST", "/api/second-factor/off", serde_json::json!({ "code": code })).await;
    let wrong = a_wrong_code(&secret);
    for _ in 0..5 {
        assert_eq!(off(&mine, &wrong).await.0, 403);
    }
    assert_eq!(off(&mine, &code(&secret, 0)).await.0, 429, "a right one is not looked at either");
    let spare = &on.recovery.codes[0];
    let made = async |code: &str| call(&s, &mine, "POST", "/api/second-factor/recovery", serde_json::json!({ "code": code })).await;
    let (status, body) = made(&spare.to_lowercase().replace('-', " ")).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(made(spare).await.0, 403, "used");
    assert_eq!(made(&on.recovery.codes[1]).await.0, 403, "new ones took the place of the old");
    let new: protocol::RecoveryCodes = serde_json::from_str(&body).unwrap();
    assert_eq!(off(&mine, &new.codes[3]).await.0, 204);
    assert_eq!(s.http("GET", "/api/state", None, &[]).await.0, 200, "the key opens the server by itself again");
    let (_, log) = s.http("GET", "/api/access-log", None, &[]).await;
    for line in ["second_factor.on", "second_factor.wrong_codes", "second_factor.recovery_used", "second_factor.off"] {
        assert!(log.contains(line), "{line}: {log}");
    }
    assert!(!log.contains(&secret) && !log.contains(spare.as_str()));
    s.shutdown().await;
}

#[tokio::test]
async fn an_owner_without_phone_and_codes_turns_it_off_from_the_machine() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    turn_on(&s, KEY).await;
    let old = here(dir.path());
    s.shutdown().await;
    let s = Server::start(dir.path()).await;
    assert_eq!(s.http("GET", "/api/state", None, &[]).await.0, 401, "a restart does not turn it off");
    assert_eq!(call(&s, &old, "GET", "/api/state", serde_json::json!({})).await.0, 401, "the machine's key is new at every start");
    assert_eq!(call(&s, &here(dir.path()), "POST", "/api/second-factor/off", serde_json::json!({})).await.0, 204);
    assert_eq!(s.http("GET", "/api/state", None, &[]).await.0, 200);
    s.shutdown().await;
}

#[tokio::test]
async fn changing_the_access_key_closes_what_it_opened_and_leaves_paired_devices() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start_with(dir.path(), |c| {
        c.access_key = None;
        c.public_url = Some("https://bots.example.com".into());
    })
    .await;
    let old = std::fs::read_to_string(dir.path().join("access-key")).unwrap();
    let (_, body) = call(&s, &old, "POST", "/api/pair", serde_json::json!({})).await;
    let pair: protocol::account::PairCode = serde_json::from_str(&body).unwrap();
    let given = serde_json::json!({ "code": pair.code, "device": "Phone" }).to_string();
    let (_, body) = s.http("POST", "/api/sessions/pair", Some(&given), &[("Authorization", "")]).await;
    let phone: DeviceToken = serde_json::from_str(&body).unwrap();

    let mut by_key = s.connect_as(&old, None).await;
    let (status, body) = call(&s, &phone.token, "POST", "/api/access-key/change", serde_json::json!({})).await;
    assert_eq!(status, 200, "{body}");
    let new: AccessKey = serde_json::from_str(&body).unwrap();
    let closed = async { while let Some(Ok(m)) = by_key.ws.next().await { if m.is_close() { break } } };
    tokio::time::timeout(std::time::Duration::from_secs(10), closed).await.expect("a socket opened with the old key closes");
    let opens = async |key: &str| call(&s, key, "GET", "/api/state", serde_json::json!({})).await.0;
    assert_eq!((opens(&old).await, opens(&new.key).await, opens(&phone.token).await), (401, 200, 200));
    assert_eq!(std::fs::read_to_string(dir.path().join("access-key")).unwrap(), new.key);
    s.shutdown().await;
}

#[tokio::test]
async fn many_wrong_pairing_codes_from_one_place_are_refused_and_show_in_the_access_log() {
    let dir = tempfile::tempdir().unwrap();
    let s = Server::start(dir.path()).await;
    let from = async |place: &str| {
        let given = r#"{"code":"nope","device":"Phone"}"#;
        s.http("POST", "/api/sessions/pair", Some(given), &[("Authorization", ""), ("X-Forwarded-For", place)]).await.0
    };
    for _ in 0..10 {
        assert_eq!(from("198.51.100.7").await, 401);
    }
    assert_eq!((from("198.51.100.7").await, from("203.0.113.4, 198.51.100.7").await, from("198.51.100.8").await), (429, 429, 401));
    // Sent all at once, no more of them are looked at.
    let sent = futures_util::future::join_all((0..40).map(|_| from("198.51.100.9"))).await;
    assert_eq!(sent.iter().filter(|status| **status == 401).count(), 10, "{sent:?}");
    let (_, log) = s.http("GET", "/api/access-log", None, &[]).await;
    assert!(log.contains("device.refused") && log.contains("198.51.100.7"), "{log}");
    s.shutdown().await;
}
