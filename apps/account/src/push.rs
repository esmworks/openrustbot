//! The push relay: servers send notices to their people's phones through it, so Apple's key stays here and no
//! server holds it.
//!
//! A server registers a phone's APNs token and keeps only the token's hash, which names the device to this relay for
//! that server alone. A notice carries the text sealed with a key the phone gave its server; the relay writes its own
//! fixed words beside it and cannot read the bot's. Which of Apple's environments a token belongs to is learned on
//! the first notice: production first, then the sandbox, which is where a phone running a development build is.

use crate::{App, Body, Failure, Host, bad, body};
use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{Signature, SigningKey};
use p256::pkcs8::DecodePrivateKey;
use protocol::account::{
    ActivityPhase, HostActivity, HostActivityResult, HostPush, HostPushResult, PushDeviceMade, PushDeviceNew, PushKind,
};
use protocol::ErrorCode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Apple's two environments.
pub const PRODUCTION: &str = "https://api.push.apple.com";
pub const SANDBOX: &str = "https://api.sandbox.push.apple.com";
/// Notices one server may send in an hour, and phones it may register in an hour and keep.
pub const SENDS_PER_HOUR: u32 = 600;
pub const REGISTRATIONS_PER_HOUR: u32 = 120;
pub const DEVICES_MAX: i64 = 500;
/// Most devices one notice goes to, and the longest sealed text for one.
pub const NOTICE_DEVICES_MAX: usize = 500;
pub const SEALED_MAX: usize = 1400;
/// Apple takes a provider token for an hour and refuses one renewed more often than every twenty minutes.
const JWT_FOR: Duration = Duration::from_secs(40 * 60);
const HOUR_MS: i64 = 3_600_000;

/// The APNs key and where notices go.
pub struct ApnsConfig {
    /// The `.p8` key file's text (PKCS#8 PEM).
    pub key_pem: String,
    pub key_id: String,
    pub team_id: String,
    /// The app's bundle id.
    pub topic: String,
    /// Apple's hosts ([`PRODUCTION`], [`SANDBOX`]), or a test server's.
    pub production: String,
    pub sandbox: String,
}

pub(crate) struct Relay {
    apns: Option<Apns>,
    sends: Mutex<HashMap<String, Window>>,
    registrations: Mutex<HashMap<String, Window>>,
}

#[derive(Clone, Copy)]
struct Window {
    start: i64,
    count: u32,
}

/// Servers counted before those whose hour is over are dropped.
const WINDOWS_KEPT: usize = 1000;

/// Counts one more in `server`'s hour; false when the hour's `max` is reached.
fn take(map: &Mutex<HashMap<String, Window>>, server: &str, now: i64, n: u32, max: u32) -> bool {
    let mut map = map.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if map.len() >= WINDOWS_KEPT && !map.contains_key(server) {
        map.retain(|_, w| now - w.start < HOUR_MS);
    }
    let w = map.entry(server.to_owned()).or_insert(Window { start: now, count: 0 });
    if now - w.start >= HOUR_MS {
        *w = Window { start: now, count: 0 };
    }
    if w.count + n > max {
        return false;
    }
    w.count += n;
    true
}

impl Relay {
    pub(crate) fn new(config: Option<ApnsConfig>) -> anyhow::Result<Relay> {
        let apns = config.map(Apns::new).transpose()?;
        Ok(Relay { apns, sends: Mutex::default(), registrations: Mutex::default() })
    }
}

struct Apns {
    client: reqwest::Client,
    key: SigningKey,
    key_id: String,
    team_id: String,
    topic: String,
    production: String,
    sandbox: String,
    jwt: Mutex<Option<(Instant, String)>>,
}

/// What Apple said to one notice.
#[derive(Debug, PartialEq)]
enum Sent {
    Ok,
    /// The token is no longer the app's (410, or refused as unknown in both environments).
    Gone,
    /// The token belongs to the other environment.
    OtherEnvironment,
    Failed(String),
}

impl Apns {
    fn new(c: ApnsConfig) -> anyhow::Result<Apns> {
        let key = SigningKey::from_pkcs8_pem(c.key_pem.trim()).map_err(|_| anyhow::anyhow!("the APNs key is not a P-256 key in PKCS#8 PEM (.p8)"))?;
        let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(10)).redirect(reqwest::redirect::Policy::none());
        // Apple speaks HTTP/2 only; over TLS that is agreed on, a plain test server is spoken to in it directly.
        if c.production.starts_with("http://") {
            builder = builder.http2_prior_knowledge();
        }
        Ok(Apns {
            client: builder.build()?,
            key,
            key_id: c.key_id,
            team_id: c.team_id,
            topic: c.topic,
            production: c.production.trim_end_matches('/').to_owned(),
            sandbox: c.sandbox.trim_end_matches('/').to_owned(),
            jwt: Mutex::new(None),
        })
    }

    /// The provider token, made again when it is old or Apple refused it.
    fn jwt(&self, renew: bool) -> String {
        let mut held = self.jwt.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((at, token)) = held.as_ref()
            && !renew
            && at.elapsed() < JWT_FOR
        {
            return token.clone();
        }
        let header = B64.encode(json!({ "alg": "ES256", "kid": self.key_id }).to_string());
        let iat = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
        let claims = B64.encode(json!({ "iss": self.team_id, "iat": iat }).to_string());
        let input = format!("{header}.{claims}");
        let signature: Signature = self.key.sign(input.as_bytes());
        let token = format!("{input}.{}", B64.encode(signature.to_bytes()));
        *held = Some((Instant::now(), token.clone()));
        token
    }

    fn base(&self, environment: &str) -> &str {
        if environment == "sandbox" { &self.sandbox } else { &self.production }
    }

    /// `soon` asks Apple to show it at once; without it Apple may hold it to save the phone's power. A Live Activity's
    /// updates go without it: Apple counts the ones sent at once against a budget, and drops them when it runs out.
    async fn send(&self, environment: &str, token: &str, push_type: &str, collapse: Option<&str>, payload: &Value, soon: bool) -> Sent {
        let topic = if push_type == "liveactivity" { format!("{}.push-type.liveactivity", self.topic) } else { self.topic.clone() };
        let url = format!("{}/3/device/{token}", self.base(environment));
        for attempt in 0..2 {
            let mut req = self
                .client
                .post(&url)
                .header("authorization", format!("bearer {}", self.jwt(attempt > 0)))
                .header("apns-topic", &topic)
                .header("apns-push-type", push_type)
                .header("apns-priority", if soon { "10" } else { "5" })
                .json(payload);
            if let Some(c) = collapse {
                req = req.header("apns-collapse-id", c);
            }
            let resp = match req.send().await {
                Ok(r) => r,
                Err(e) => return Sent::Failed(e.without_url().to_string()),
            };
            let status = resp.status();
            if status.is_success() {
                return Sent::Ok;
            }
            let reason = resp.json::<Value>().await.ok().and_then(|v| v.get("reason").and_then(Value::as_str).map(str::to_owned)).unwrap_or_default();
            match (status.as_u16(), reason.as_str()) {
                (410, _) | (400, "Unregistered") | (400, "ExpiredToken") => return Sent::Gone,
                (400, "BadDeviceToken") | (400, "DeviceTokenNotForTopic") => return Sent::OtherEnvironment,
                (403, "ExpiredProviderToken" | "InvalidProviderToken") if attempt == 0 => continue,
                _ => return Sent::Failed(format!("{status} {reason}")),
            }
        }
        Sent::Failed("the provider token was refused".into())
    }

    /// Sends to the token's environment, or finds it; the environment it went to.
    async fn deliver(&self, known: Option<&str>, token: &str, push_type: &str, collapse: Option<&str>, payload: &Value, soon: bool) -> Result<&'static str, Sent> {
        let order: [&'static str; 2] = if known == Some("sandbox") { ["sandbox", "production"] } else { ["production", "sandbox"] };
        for env in order {
            match self.send(env, token, push_type, collapse, payload, soon).await {
                Sent::Ok => return Ok(env),
                Sent::OtherEnvironment => continue,
                other => return Err(other),
            }
        }
        Err(Sent::Gone)
    }
}

fn hash(token: &str) -> String {
    Sha256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// An APNs token as hex: an id, not a guess at Apple's length, which may change.
fn token(text: &str) -> Result<String, Failure> {
    let t = text.trim().to_ascii_lowercase();
    if t.len() < 32 || t.len() > 200 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad("A device token is the hex APNs gives the phone."));
    }
    Ok(t)
}

fn too_many() -> Failure {
    Failure(StatusCode::TOO_MANY_REQUESTS, ErrorCode::Busy, "Too many notices from this server this hour.".into())
}

/// `GET /v1/host/push`: whether the relay can send at all.
pub(crate) async fn status(State(app): State<Arc<App>>) -> Json<HostPushResult> {
    Json(HostPushResult { configured: app.relay.apns.is_some(), ..Default::default() })
}

/// `PUT /v1/host/push/devices`.
pub(crate) async fn register(State(app): State<Arc<App>>, Extension(Host(server)): Extension<Host>, b: Body<PushDeviceNew>) -> Result<Json<PushDeviceMade>, Failure> {
    let given = body(b)?;
    let token = token(&given.token)?;
    let lang = given.lang.filter(|l| l.len() <= 8 && l.chars().all(|c| c.is_ascii_alphabetic() || c == '-'));
    let now = app.now();
    if !take(&app.relay.registrations, &server, now, 1, REGISTRATIONS_PER_HOUR) {
        return Err(too_many());
    }
    let id = hash(&token);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM push_devices WHERE server = ? AND id != ?").bind(&server).bind(&id).fetch_one(&app.db).await?;
    if count >= DEVICES_MAX {
        return Err(bad("This server has registered as many phones as it may; remove one first."));
    }
    sqlx::query(
        "INSERT INTO push_devices (server, id, token, lang, created_at) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (server, id) DO UPDATE SET lang = excluded.lang",
    )
    .bind(&server)
    .bind(&id)
    .bind(&token)
    .bind(lang)
    .bind(now)
    .execute(&app.db)
    .await?;
    Ok(Json(PushDeviceMade { device: id }))
}

/// `DELETE /v1/host/push/devices/{device}`.
pub(crate) async fn unregister(State(app): State<Arc<App>>, Extension(Host(server)): Extension<Host>, Path(device): Path<String>) -> Result<StatusCode, Failure> {
    sqlx::query("DELETE FROM push_devices WHERE server = ? AND id = ?").bind(&server).bind(&device).execute(&app.db).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The relay's own words for a notice, which the phone shows when it cannot open the sealed text.
fn words(kind: PushKind, lang: Option<&str>) -> (&'static str, &'static str) {
    let tr = lang.is_some_and(|l| l.starts_with("tr"));
    match (kind, tr) {
        (PushKind::Reply, true) => ("OpenRustBot", "Yeni bir cevap var"),
        (PushKind::Reply, false) => ("OpenRustBot", "There is a new answer"),
        (PushKind::NeedsYou, true) => ("OpenRustBot", "Bir bot seni bekliyor"),
        (PushKind::NeedsYou, false) => ("OpenRustBot", "A bot is waiting for you"),
        (PushKind::Error, true) => ("OpenRustBot", "Bir iş yarıda kaldı"),
        (PushKind::Error, false) => ("OpenRustBot", "A task stopped before it finished"),
        (PushKind::Test, true) => ("OpenRustBot", "Bildirimler çalışıyor"),
        (PushKind::Test, false) => ("OpenRustBot", "Notifications work"),
    }
}

fn kind_name(kind: PushKind) -> &'static str {
    match kind {
        PushKind::Reply => "reply",
        PushKind::NeedsYou => "needsYou",
        PushKind::Error => "error",
        PushKind::Test => "test",
    }
}

/// An id that is safe as a header and in the payload.
fn plain_id(text: &str) -> Option<&str> {
    (!text.is_empty() && text.len() <= 64 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')).then_some(text)
}

/// `POST /v1/host/push`.
pub(crate) async fn push(State(app): State<Arc<App>>, Extension(Host(server)): Extension<Host>, b: Body<HostPush>) -> Result<Json<HostPushResult>, Failure> {
    let given = body(b)?;
    let Some(apns) = app.relay.apns.as_ref() else {
        return Ok(Json(HostPushResult::default()));
    };
    let mut devices = given.devices;
    devices.sort();
    devices.dedup();
    if devices.len() > NOTICE_DEVICES_MAX {
        return Err(bad("A notice goes to at most 500 phones."));
    }
    if given.sealed.values().any(|s| s.len() > SEALED_MAX || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')) {
        return Err(bad("A sealed text is base64url, at most 1400 characters."));
    }
    let chat = given.chat.as_deref().and_then(plain_id);
    let now = app.now();
    if !take(&app.relay.sends, &server, now, devices.len() as u32, SENDS_PER_HOUR) {
        return Err(too_many());
    }
    let mut result = HostPushResult { configured: true, ..Default::default() };
    for device in devices {
        let row: Option<(String, Option<String>, Option<String>)> = sqlx::query_as("SELECT token, lang, environment FROM push_devices WHERE server = ? AND id = ?")
            .bind(&server)
            .bind(&device)
            .fetch_optional(&app.db)
            .await?;
        let Some((token, lang, environment)) = row else {
            result.gone.push(device);
            continue;
        };
        let (title, text) = words(given.kind, lang.as_deref());
        let mut aps = json!({ "alert": { "title": title, "body": text }, "sound": "default" });
        let mut payload = json!({ "kind": kind_name(given.kind) });
        if let (Some(aps), Some(payload)) = (aps.as_object_mut(), payload.as_object_mut()) {
            if let Some(c) = chat {
                aps.insert("thread-id".into(), json!(c));
                payload.insert("chat".into(), json!(c));
            }
            if let Some(sealed) = given.sealed.get(&device) {
                // The phone's extension opens it and writes the bot's words in place of the relay's.
                aps.insert("mutable-content".into(), json!(1));
                payload.insert("sealed".into(), json!(sealed));
            }
        }
        if let Some(payload) = payload.as_object_mut() {
            payload.insert("aps".into(), aps);
        }
        let collapse = chat.map(|c| format!("{}:{c}", kind_name(given.kind)));
        match apns.deliver(environment.as_deref(), &token, "alert", collapse.as_deref(), &payload, true).await {
            Ok(env) => {
                result.sent += 1;
                sqlx::query("UPDATE push_devices SET environment = ?, last_sent_at = ? WHERE server = ? AND id = ?")
                    .bind(env)
                    .bind(now)
                    .bind(&server)
                    .bind(&device)
                    .execute(&app.db)
                    .await?;
            }
            Err(Sent::Gone) => {
                sqlx::query("DELETE FROM push_devices WHERE server = ? AND id = ?").bind(&server).bind(&device).execute(&app.db).await?;
                result.gone.push(device);
            }
            Err(e) => tracing::warn!(server, "a notice did not go: {e:?}"),
        }
    }
    Ok(Json(result))
}

fn phase_name(phase: ActivityPhase) -> &'static str {
    match phase {
        ActivityPhase::Working => "working",
        ActivityPhase::Waiting => "waiting",
        ActivityPhase::Done => "done",
        ActivityPhase::Failed => "failed",
        ActivityPhase::Stopped => "stopped",
    }
}

/// `POST /v1/host/push/activity`: the activity's state holds only its phase and start, nothing the bot said.
pub(crate) async fn activity(State(app): State<Arc<App>>, Extension(Host(server)): Extension<Host>, b: Body<HostActivity>) -> Result<Json<HostActivityResult>, Failure> {
    let given = body(b)?;
    let token = token(&given.token)?;
    let Some(apns) = app.relay.apns.as_ref() else {
        return Ok(Json(HostActivityResult::default()));
    };
    let now = app.now();
    if !take(&app.relay.sends, &server, now, 1, SENDS_PER_HOUR) {
        return Err(too_many());
    }
    let secs = now / 1000;
    let mut aps = json!({
        "timestamp": secs,
        "event": if given.end { "end" } else { "update" },
        "content-state": { "phase": phase_name(given.phase), "since": given.since as f64 / 1000.0 },
    });
    if let Some(aps) = aps.as_object_mut() {
        if given.end {
            let keep = if given.phase == ActivityPhase::Failed { 3600 } else { 900 };
            aps.insert("dismissal-date".into(), json!(secs + keep));
        } else {
            aps.insert("stale-date".into(), json!(secs + 1800));
        }
    }
    // The end shows at once; the updates before it may wait.
    let gone = match apns.deliver(None, &token, "liveactivity", None, &json!({ "aps": aps }), given.end).await {
        Ok(_) => false,
        Err(Sent::Gone) => true,
        Err(e) => {
            tracing::warn!(server, "an activity update did not go: {e:?}");
            false
        }
    };
    Ok(Json(HostActivityResult { configured: true, gone }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_whose_hour_is_over_are_not_counted_for_ever() {
        let map = Mutex::default();
        for i in 0..WINDOWS_KEPT {
            assert!(take(&map, &format!("old-{i}"), 0, 1, 1));
        }
        assert!(take(&map, "late", HOUR_MS - 1, 1, 1));
        assert!(take(&map, "new", HOUR_MS, 1, 1));
        assert_eq!(map.lock().unwrap().len(), 2);
        assert!(!take(&map, "late", HOUR_MS, 1, 1), "an hour still going keeps its count");
    }

    #[test]
    fn a_token_is_hex_and_its_hash_names_it() {
        assert!(token("zz").is_err());
        assert!(token(&"ab".repeat(8)).is_err());
        let t = token(&"AB".repeat(32)).ok().unwrap();
        assert_eq!(t, "ab".repeat(32));
        assert_eq!(hash(&t).len(), 64);
    }

    #[test]
    fn an_hour_holds_only_so_many() {
        let map = Mutex::default();
        assert!(take(&map, "s", 0, 599, 600));
        assert!(take(&map, "s", 10, 1, 600));
        assert!(!take(&map, "s", 20, 1, 600));
        assert!(take(&map, "other", 20, 1, 600));
        assert!(take(&map, "s", HOUR_MS, 1, 600));
    }
}
