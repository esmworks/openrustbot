//! Notices to people's phones: a bot's finished answer, a card that waits for them, work that failed; and Live
//! Activities that follow a chat's work while the phone is closed.
//!
//! Apple's key is not here: the account service the server is linked to relays every notice. The server's own
//! account service (`apps/account`, `push`) is handed a phone's token, and the server keeps only the name it gives,
//! which works for this server alone. The openrustbot.com account has each phone register its token itself, under
//! the phone's sign-in; the server names that phone by its token's hash and its person by their account, and Live
//! Activities are not moved. Each notice's words are sealed with a key the phone made for this server (AES-256-GCM),
//! so the relay carries them to Apple without reading them; the phone opens them. Without a link to such a service
//! the server says it cannot send, and nothing else changes.

use crate::access::{Caller, Kind};
use crate::api::{Failure, bad};
use crate::push_away::News;
use crate::{App, now_ms};
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use axum::http::StatusCode;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use i18n::{Key, Text};
use protocol::account::{ActivityPhase, HostActivity, HostActivityResult, HostPush, HostPushResult, PushDeviceMade, PushDeviceNew, PushKind};
use protocol::{
    ActivityStart, ActivityStarted, Author, CardSpec, CardState, ChatMessage, ErrorCode, MessageStatus, Part, PushDevice, PushDevices,
    NoticeKind, PushLevel, PushMute, PushPlatform, PushRegister, ServerMsg,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

/// The most words a notice carries; the phone shows a few lines.
const TITLE_MAX: usize = 64;
const BODY_MAX: usize = 240;
/// The relay takes at most this much sealed text for one phone.
const SEALED_MAX: usize = 1400;
/// A message is told of once, and only while it is new: a later change (a reaction) sends nothing.
const NEW_FOR_MS: i64 = 2 * 60_000;
/// How long a stopping server gives the notices under way.
const LAST_WORDS: std::time::Duration = std::time::Duration::from_secs(5);
const REMEMBERED: usize = 2000;
/// Live Activities a chat may have (a person's phones), and how long one is followed.
const ACTIVITIES_PER_CHAT: usize = 5;
const ACTIVITY_FOR_MS: i64 = 8 * 3_600_000;

#[derive(Default)]
pub struct Push {
    told: Mutex<(HashSet<String>, VecDeque<String>)>,
    activities: Mutex<HashMap<String, Vec<Activity>>>,
}

#[derive(Clone)]
struct Activity {
    person: String,
    token: String,
    since: i64,
    phase: ActivityPhase,
    started_at: i64,
}

impl Push {
    /// True the first time `id` is seen.
    fn first(&self, id: &str) -> bool {
        let mut told = self.told.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if !told.0.insert(id.to_owned()) {
            return false;
        }
        told.1.push_back(id.to_owned());
        if told.1.len() > REMEMBERED
            && let Some(old) = told.1.pop_front()
        {
            told.0.remove(&old);
        }
        true
    }
}

/// The level as it is stored; none for one a newer app names and this server does not know, which keeps the level
/// the phone had.
fn level_name(level: PushLevel) -> Option<&'static str> {
    match level {
        PushLevel::All => Some("all"),
        PushLevel::NeedsYou => Some("needsYou"),
        PushLevel::Off => Some("off"),
        PushLevel::Unknown => None,
    }
}

fn level_of(name: &str) -> PushLevel {
    match name {
        "needsYou" => PushLevel::NeedsYou,
        "off" => PushLevel::Off,
        _ => PushLevel::All,
    }
}

fn bound(device: &str, person: &str) -> Vec<u8> {
    format!("push-seal:{device}:{person}").into_bytes()
}

/// The account service that carries notices to Apple, as the server's link names it.
struct Relay {
    kind: Kind,
    service: String,
    /// The server's bearer for the service's host routes.
    secret: String,
}

impl Relay {
    /// The openrustbot.com account keeps each phone's token under the phone's own sign-in, so the server names a phone
    /// by its token's hash and a person by their account; the server's own account service (`apps/account`) keeps
    /// the tokens the server hands it. Only the latter moves Live Activities.
    fn by_account(&self) -> bool {
        self.kind == Kind::Openrustbot
    }
}

/// Where the server's notices go, when it is linked to an account service.
async fn relay(app: &App) -> Result<Relay, Text> {
    let state = app.link.lock().await;
    match &state.link {
        Some(l) => Ok(Relay { kind: l.kind, service: l.service.trim_end_matches('/').to_owned(), secret: l.secret.clone() }),
        None => Err(Key::PushNotLinked.into()),
    }
}

/// How the openrustbot.com account names a phone: the SHA-256 of its token in lowercase hex. Apple's token is hex and
/// taken in lower case; Google's is taken as it is, as its small and capital letters differ. None when it is no token
/// of that platform.
fn device_of_token(token: &str, platform: PushPlatform) -> Option<String> {
    let token = token.trim();
    let token = match platform {
        PushPlatform::Ios => ((32..=200).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_hexdigit())).then(|| token.to_ascii_lowercase())?,
        PushPlatform::Android => ((32..=4096).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_graphic())).then(|| token.to_owned())?,
        PushPlatform::Unknown => return None,
    };
    Some(Sha256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect())
}

/// `POST /v1/host/push` as the openrustbot.com account takes it: the people to notify by their account, and the
/// phones of theirs that want this notice.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountPush<'a> {
    users: [&'a str; 1],
    devices: &'a [String],
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    bot_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thread_id: Option<&'a str>,
    sealed: &'a std::collections::BTreeMap<String, String>,
}

/// The openrustbot.com account's answer: for each person named, how many of their phones took the notice.
#[derive(serde::Deserialize)]
struct AccountPushResult {
    configured: bool,
    #[serde(default)]
    sent: HashMap<String, u32>,
}

/// The account's words for a notice: something happened, or the person is wanted.
fn account_kind(kind: PushKind) -> &'static str {
    match kind {
        PushKind::Reply | PushKind::Error => "activity",
        PushKind::NeedsYou => "needsYou",
        PushKind::Test => "test",
    }
}

/// An id the account passes on for a tap to open, or none when it is not one the account takes.
fn account_id(id: Option<&str>) -> Option<&str> {
    id.filter(|id| (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
}

fn unreachable(e: impl std::fmt::Display) -> Failure {
    Failure(StatusCode::BAD_GATEWAY, ErrorCode::Internal, Text::with(Key::PushRelayUnreachable, [("why", e.to_string())]))
}

/// Seals a notice's words for one phone: `0x01 ‖ nonce(12) ‖ ciphertext ‖ tag(16)`, base64url, the version byte as
/// associated data. What is sealed is `{"t": title, "b": body, "c": chat}`.
pub fn seal(key: &[u8; 32], title: &str, body: &str, chat: Option<&str>) -> String {
    let cipher = Aes256Gcm::new(key.into());
    let title: String = title.chars().take(TITLE_MAX).collect();
    let mut body: String = body.chars().take(BODY_MAX).collect();
    loop {
        let plain = json!({ "t": title, "b": body, "c": chat }).to_string();
        let nonce: [u8; 12] = rand::random();
        #[expect(clippy::expect_used, reason = "AES-GCM only fails to seal input beyond its length limit, and this is a short notice")]
        let sealed = cipher.encrypt(&Nonce::from(nonce), Payload { msg: plain.as_bytes(), aad: &[1] }).expect("sealing in memory");
        let mut out = vec![1u8];
        out.extend_from_slice(&nonce);
        out.extend_from_slice(&sealed);
        let text = B64.encode(out);
        if text.len() <= SEALED_MAX || body.is_empty() {
            return text;
        }
        // Many-byte letters: give up words until it fits.
        let keep = body.chars().count() * 3 / 4;
        body = body.chars().take(keep).collect();
    }
}

/// Opens [`seal`]'s output; the phone does the same.
pub fn open(key: &[u8; 32], sealed: &str) -> Option<serde_json::Value> {
    let bytes = B64.decode(sealed).ok()?;
    let [1, rest @ ..] = bytes.as_slice() else { return None };
    if rest.len() < 12 + 16 {
        return None;
    }
    let cipher = Aes256Gcm::new(key.into());
    let (nonce, body) = rest.split_first_chunk::<12>()?;
    let plain = cipher.decrypt(&Nonce::from(*nonce), Payload { msg: body, aad: &[1] }).ok()?;
    serde_json::from_slice(&plain).ok()
}

fn seal_key(text: &str) -> Result<[u8; 32], Failure> {
    B64.decode(text.trim()).ok().and_then(|k| <[u8; 32]>::try_from(k).ok()).ok_or_else(|| bad(Key::PushBadSealKey))
}

/// `GET /api/push`.
pub async fn list(app: &App, caller: &Caller) -> Result<PushDevices, Failure> {
    let rows = sqlx::query("SELECT id, name, level, created_at FROM push_devices WHERE person = ? ORDER BY created_at")
        .bind(&caller.person.id)
        .fetch_all(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    let devices = rows
        .iter()
        .map(|r| PushDevice { id: r.get(0), name: r.get(1), level: level_of(&r.get::<String, _>(2)), created_at: r.get(3) })
        .collect();
    let mutes = sqlx::query("SELECT bot, until FROM push_mutes WHERE person = ? AND (until IS NULL OR until > ?)")
        .bind(&caller.person.id)
        .bind(now_ms())
        .fetch_all(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?
        .iter()
        .map(|r| PushMute { bot: r.get(0), until: r.get(1) })
        .collect();
    let (available, reason) = match relay(app).await {
        Ok(_) => (true, None),
        Err(why) => (false, Some(why.render(app.locale_of(&caller.person.id)))),
    };
    let away = Some(crate::push_away::chosen(app, &caller.person.id).await?);
    let choices = Some(crate::push_kinds::chosen(app, &caller.person.id).await?);
    Ok(PushDevices { available, reason, devices, mutes, away, choices })
}

/// `PUT /api/push/device`: registers the phone with the relay and keeps the name it gives.
pub async fn register(app: &App, caller: &Caller, given: PushRegister) -> Result<PushDevice, Failure> {
    let key = seal_key(&given.seal_key)?;
    let relay = relay(app).await.map_err(bad)?;
    let name = given.name.map(|n| n.trim().chars().take(60).collect::<String>()).filter(|n| !n.is_empty());
    let made = if relay.by_account() {
        // The phone registered its token with the account itself, under its sign-in; the server only names it.
        let device = device_of_token(&given.token, given.platform.unwrap_or_default()).ok_or_else(|| bad(Key::PushBadToken))?;
        PushDeviceMade { device }
    } else if given.platform.unwrap_or_default() != PushPlatform::Ios {
        // That service has Apple's key only.
        return Err(bad(Key::PushBadToken));
    } else {
        let resp = app
            .http
            .put(format!("{}/v1/host/push/devices", relay.service))
            .bearer_auth(&relay.secret)
            .json(&PushDeviceNew { token: given.token, lang: given.lang })
            .send()
            .await
            .map_err(|e| unreachable(e.without_url()))?;
        if resp.status() == StatusCode::BAD_REQUEST {
            return Err(bad(Key::PushBadToken));
        }
        if !resp.status().is_success() {
            return Err(unreachable(resp.status()));
        }
        resp.json().await.map_err(|e| unreachable(e.without_url()))?
    };
    let now = now_ms();
    // A phone that changed hands on this server (paired anew as someone else) is the new person's now, at the level
    // it asks for; the same person's phone registering again keeps the level they chose unless it names one.
    let row = sqlx::query(
        "INSERT INTO push_devices (id, person, session, level, seal, name, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (id) DO UPDATE SET
           level = CASE WHEN push_devices.person = excluded.person AND ?8 = 0 THEN push_devices.level ELSE excluded.level END,
           person = excluded.person, session = excluded.session, seal = excluded.seal, name = excluded.name
         RETURNING level, created_at",
    )
    .bind(&made.device)
    .bind(&caller.person.id)
    .bind(&caller.session)
    .bind(given.level.and_then(level_name).unwrap_or("all"))
    .bind(app.secrets.seal(&B64.encode(key), &bound(&made.device, &caller.person.id)))
    .bind(&name)
    .bind(now)
    .bind(given.level.and_then(level_name).is_some())
    .fetch_one(&mut *app.hub.writer().await)
    .await
    .map_err(anyhow::Error::from)?;
    let level = level_of(row.get::<String, _>("level").as_str());
    Ok(PushDevice { id: made.device, name, level, created_at: row.get("created_at") })
}

fn no_device() -> Failure {
    Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::PushNoDevice.into())
}

/// `PATCH /api/push/devices/{id}`.
pub async fn set_level(app: &App, caller: &Caller, id: &str, level: PushLevel) -> Result<(), Failure> {
    let done = sqlx::query("UPDATE push_devices SET level = COALESCE(?, level) WHERE id = ? AND person = ?")
        .bind(level_name(level))
        .bind(id)
        .bind(&caller.person.id)
        .execute(&mut *app.hub.writer().await)
        .await
        .map_err(anyhow::Error::from)?;
    if done.rows_affected() == 0 {
        return Err(no_device());
    }
    Ok(())
}

/// `DELETE /api/push/devices/{id}`: the relay forgets the phone too, when it can be reached.
pub async fn remove(app: &App, caller: &Caller, id: &str) -> Result<(), Failure> {
    let done = sqlx::query("DELETE FROM push_devices WHERE id = ? AND person = ?").bind(id).bind(&caller.person.id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    if done.rows_affected() == 0 {
        return Err(no_device());
    }
    forget_at_relay(app, &[id.to_owned()]).await;
    Ok(())
}

async fn forget_at_relay(app: &App, ids: &[String]) {
    // The account forgets a phone's token when the phone signs out there, not when a server lets go of it.
    let Ok(relay) = relay(app).await else { return };
    if relay.by_account() {
        return;
    }
    for id in ids {
        if let Err(e) = app.http.delete(format!("{}/v1/host/push/devices/{id}", relay.service)).bearer_auth(&relay.secret).send().await {
            tracing::warn!("the push relay did not forget a phone: {}", e.without_url());
        }
    }
}

/// `PUT /api/push/mutes/{bot}` and `DELETE`: `until` none mutes for good.
pub async fn mute(app: &App, caller: &Caller, bot: &str, until: Option<Option<i64>>) -> Result<(), Failure> {
    if app.hub.use_of(&caller.person.id, bot).is_none() {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchBot.into()));
    }
    let q = match until {
        Some(until) => sqlx::query("INSERT INTO push_mutes (person, bot, until) VALUES (?, ?, ?) ON CONFLICT (person, bot) DO UPDATE SET until = excluded.until")
            .bind(&caller.person.id)
            .bind(bot)
            .bind(until),
        None => sqlx::query("DELETE FROM push_mutes WHERE person = ? AND bot = ?").bind(&caller.person.id).bind(bot),
    };
    q.execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    // Their other open apps show which bots are muted, and would keep showing what was so before.
    app.hub.publish(ServerMsg::NoticeChoicesChanged { person: caller.person.id.clone() });
    Ok(())
}

/// `POST /api/push/test`: a notice to the person's phones; how many took it.
pub async fn test(app: &App, caller: &Caller) -> Result<u32, Failure> {
    let words = Said::Text(Key::PushTestBody.into());
    let sent = notify(app, &caller.person.id, PushKind::Test, None, None, &Said::Plain("OpenRustBot".into()), &words).await.map_err(|why| bad(Text::Raw(why)))?;
    Ok(sent)
}

/// Tells `person` that something waits for them outside their own chats: news of a kind they may not want from a bot, or
/// (`about` none) what they are told whatever they chose. A notice that does not go is logged.
pub async fn needs_you(app: &App, person: &str, about: Option<(NoticeKind, &str)>, title: &str, body: &str) {
    if let Some((kind, bot)) = about
        && !crate::push_kinds::told(app, person, kind, Some(bot)).await
    {
        return;
    }
    if let Err(e) = notify(app, person, PushKind::NeedsYou, None, None, &Said::Plain(title.into()), &Said::Plain(body.into())).await {
        tracing::debug!("a notice did not go: {e}");
    }
}

/// Tells the server's owner that something goes wrong on it. The notice says no more than that, as it leaves the server.
pub(crate) async fn problems(app: &App, owner: &str, body: Text) -> Result<u32, String> {
    notify(app, owner, PushKind::NeedsYou, None, None, &Said::Text(Key::ProblemsPushTitle.into()), &Said::Text(body)).await
}

/// What a notice says: words as they are (a bot's answer, its name), or a text put in each phone's own language.
enum Said {
    Plain(String),
    Text(Text),
}

impl Said {
    fn render(&self, locale: i18n::Locale) -> String {
        match self {
            Said::Plain(words) => words.clone(),
            Said::Text(text) => text.render(locale),
        }
    }
}

/// Sends one notice to a person's phones that want it; how many took it.
async fn notify(app: &App, person: &str, kind: PushKind, chat: Option<&str>, bot: Option<&str>, title: &Said, body: &Said) -> Result<u32, String> {
    let now = now_ms();
    if let Some(bot) = bot
        && matches!(kind, PushKind::Reply | PushKind::Error)
    {
        let muted: Option<i64> = sqlx::query_scalar("SELECT 1 FROM push_mutes WHERE person = ? AND bot = ? AND (until IS NULL OR until > ?)")
            .bind(person)
            .bind(bot)
            .bind(now)
            .fetch_optional(&app.hub.read)
            .await
            .map_err(|e| e.to_string())?;
        if muted.is_some() {
            return Ok(0);
        }
    }
    let wanted = match kind {
        PushKind::Reply => "('all')",
        PushKind::NeedsYou | PushKind::Error => "('all', 'needsYou')",
        PushKind::Test => "('all', 'needsYou', 'off')",
    };
    // A phone whose device session ended (signed out, removed) gets nothing and is forgotten.
    let ended: Vec<String> = sqlx::query_scalar(
        "SELECT p.id FROM push_devices p JOIN device_sessions s ON s.id = p.session WHERE p.person = ? AND s.ended_at IS NOT NULL",
    )
    .bind(person)
    .fetch_all(&app.hub.read)
    .await
    .map_err(|e| e.to_string())?;
    if !ended.is_empty() {
        forget(app, &ended).await;
    }
    let rows = sqlx::query(&format!("SELECT id, seal, session FROM push_devices WHERE person = ? AND level IN {wanted}"))
        .bind(person)
        .fetch_all(&app.hub.read)
        .await
        .map_err(|e| e.to_string())?;
    if rows.is_empty() {
        return Ok(0);
    }
    let mut devices = Vec::new();
    let mut sealed = std::collections::BTreeMap::new();
    for r in &rows {
        let id: String = r.get(0);
        let key = app.secrets.open(&r.get::<Vec<u8>, _>(1), &bound(&id, person)).and_then(|k| B64.decode(k).ok()).and_then(|k| <[u8; 32]>::try_from(k).ok());
        if let Some(key) = key {
            // Each phone in the language it asks in; one that has not asked since, in the person's.
            let session: Option<String> = r.get(2);
            let locale = session.and_then(|s| crate::locales::of_device(app, &s)).unwrap_or_else(|| app.locale_of(person));
            sealed.insert(id.clone(), seal(&key, &title.render(locale), &body.render(locale), chat));
        }
        devices.push(id);
    }
    let relay = relay(app).await.map_err(|t| t.render(i18n::Locale::En))?;
    if relay.by_account() {
        return notify_by_account(app, &relay, person, &devices, kind, chat, bot, &sealed).await;
    }
    let resp = app
        .http
        .post(format!("{}/v1/host/push", relay.service))
        .bearer_auth(&relay.secret)
        .json(&HostPush { devices, kind, chat: chat.map(str::to_owned), sealed })
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    if !resp.status().is_success() {
        return Err(format!("the push relay answered {}", resp.status()));
    }
    let result: HostPushResult = resp.json().await.map_err(|e| e.without_url().to_string())?;
    if !result.configured {
        return Err(Text::from(Key::PushRelayNotConfigured).render(i18n::Locale::En));
    }
    if !result.gone.is_empty() {
        forget(app, &result.gone).await;
    }
    Ok(result.sent)
}

/// Sends one notice through the openrustbot.com account: to the person's account, and only to the phones named.
#[expect(clippy::too_many_arguments, reason = "the notice's parts, passed on from `notify` as they are")]
async fn notify_by_account(
    app: &App,
    relay: &Relay,
    person: &str,
    devices: &[String],
    kind: PushKind,
    chat: Option<&str>,
    bot: Option<&str>,
    sealed: &std::collections::BTreeMap<String, String>,
) -> Result<u32, String> {
    // Someone who came in without the account (the owner before the link, a key) has no phones there.
    let account: Option<String> = sqlx::query_scalar("SELECT account FROM people WHERE id = ?")
        .bind(person)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(|e| e.to_string())?
        .flatten();
    let Some(account) = account else { return Ok(0) };
    let body = AccountPush {
        users: [&account],
        devices,
        kind: account_kind(kind),
        bot_id: account_id(bot),
        thread_id: account_id(chat),
        sealed,
    };
    let resp = app
        .http
        .post(format!("{}/v1/host/push", relay.service))
        .bearer_auth(&relay.secret)
        .json(&body)
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    if !resp.status().is_success() {
        return Err(format!("the push relay answered {}", resp.status()));
    }
    let result: AccountPushResult = resp.json().await.map_err(|e| e.without_url().to_string())?;
    if !result.configured {
        return Err(Text::from(Key::PushRelayNotConfigured).render(i18n::Locale::En));
    }
    Ok(result.sent.values().sum())
}

async fn forget(app: &App, ids: &[String]) {
    for id in ids {
        let _ = sqlx::query("DELETE FROM push_devices WHERE id = ?").bind(id).execute(&mut *app.hub.writer().await).await;
    }
    forget_at_relay(app, ids).await;
}

/// `PUT /api/chats/{chat}/activity`.
pub async fn start_activity(app: &App, caller: &Caller, chat: &str, given: ActivityStart) -> Result<ActivityStarted, Failure> {
    if app.hub.is_group_chat(chat) || !app.hub.can_see(&caller.person.id, chat).await {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchChat.into()));
    }
    let token = given.token.trim().to_ascii_lowercase();
    if token.len() < 32 || token.len() > 200 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad(Key::PushBadToken));
    }
    // The openrustbot.com account does not move Live Activities; the phone ends one nobody moves on.
    if relay(app).await.ok().is_none_or(|r| r.by_account()) {
        return Ok(ActivityStarted { pushing: false });
    }
    let now = now_ms();
    {
        let mut all = app.push.activities.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let list = all.entry(chat.to_owned()).or_default();
        list.retain(|a| now - a.started_at < ACTIVITY_FOR_MS && a.token != token);
        // The phone gives a new token for the same activity now and then; one per person and start.
        list.retain(|a| !(a.person == caller.person.id && a.since == given.since));
        if list.len() >= ACTIVITIES_PER_CHAT {
            list.remove(0);
        }
        list.push(Activity { person: caller.person.id.clone(), token, since: given.since, phase: ActivityPhase::Working, started_at: now });
    }
    // The phone hands its token over only after its message is sent; a quick turn may have ended by then, and nothing
    // would move the activity on again.
    if !app.hub.running(chat).await {
        let ended: Option<String> = sqlx::query_scalar(
            "SELECT status FROM messages WHERE chat = ? AND author_kind = 'bot' AND turn IS NOT NULL AND created_at >= ?
             ORDER BY created_at DESC LIMIT 1",
        )
        .bind(chat)
        .bind(given.since)
        .fetch_optional(&app.hub.read)
        .await
        .ok()
        .flatten();
        if let Some(status) = ended {
            let phase = match status.as_str() {
                "done" => ActivityPhase::Done,
                "failed" => ActivityPhase::Failed,
                _ => ActivityPhase::Stopped,
            };
            move_activities(app, chat, phase, true).await;
        }
    }
    Ok(ActivityStarted { pushing: true })
}

/// The chat was deleted: its activities have nothing left to follow.
pub(crate) fn chat_gone(app: &App, chat: &str) {
    app.push.activities.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(chat);
}

/// Moves a chat's activities to `phase`, or ends them.
async fn move_activities(app: &App, chat: &str, phase: ActivityPhase, end: bool) {
    let due: Vec<Activity> = {
        let mut all = app.push.activities.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(list) = all.get_mut(chat) else { return };
        let due: Vec<Activity> = list.iter().filter(|a| end || a.phase != phase).cloned().collect();
        if end {
            all.remove(chat);
        } else {
            list.iter_mut().for_each(|a| a.phase = phase);
        }
        due
    };
    if due.is_empty() {
        return;
    }
    let Ok(relay) = relay(app).await else { return };
    if relay.by_account() {
        return;
    }
    for a in due {
        let sent = app
            .http
            .post(format!("{}/v1/host/push/activity", relay.service))
            .bearer_auth(&relay.secret)
            .json(&HostActivity { token: a.token.clone(), phase, since: a.since, end })
            .send()
            .await;
        let gone = match sent {
            Ok(r) if r.status().is_success() => r.json::<HostActivityResult>().await.is_ok_and(|r| r.gone),
            Ok(r) => {
                tracing::warn!("the push relay refused an activity update: {}", r.status());
                false
            }
            Err(e) => {
                tracing::warn!("the push relay cannot be reached: {}", e.without_url());
                false
            }
        };
        if gone {
            let mut all = app.push.activities.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(list) = all.get_mut(chat) {
                list.retain(|x| x.token != a.token);
                if list.is_empty() {
                    all.remove(chat);
                }
            }
        }
    }
}

fn words(parts: &[Part]) -> String {
    parts
        .iter()
        .filter_map(|p| match p {
            Part::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

/// Follows the hub and tells people's phones; ends with the server.
pub fn spawn(app: Arc<App>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut feed = app.hub.feed();
        let mut stopping = app.stopping.subscribe();
        let mut telling = tokio::task::JoinSet::new();
        loop {
            tokio::select! {
                got = feed.recv() => match got {
                    Ok(msg) => {
                        // A notice waits on the relay; the feed must not.
                        let app = app.clone();
                        telling.spawn(async move { on_event(&app, &msg).await });
                    }
                    // Missed notices are not sent late: a notice an hour old helps nobody.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                },
                Some(_) = telling.join_next() => {}
                _ = crate::stopped(&mut stopping) => break,
            }
        }
        // What waited for the person to leave goes now; a relay that does not answer does not hold up the stop.
        let _ = tokio::time::timeout(LAST_WORDS, async { while telling.join_next().await.is_some() {} }).await;
    })
}

async fn on_event(app: &App, msg: &ServerMsg) {
    match msg {
        ServerMsg::TurnStarted { chat, .. } => move_activities(app, chat, ActivityPhase::Working, false).await,
        ServerMsg::Message { message, hushed, .. } => on_message(app, message, *hushed).await,
        ServerMsg::Card { card, .. } if card.state == CardState::Pending => {
            move_activities(app, &card.chat, ActivityPhase::Waiting, false).await;
            if !app.push.first(&format!("card:{}", card.id)) {
                return;
            }
            let question = match &card.spec {
                CardSpec::Question { questions } => questions.iter().map(|q| q.question.as_str()).collect::<Vec<_>>().join(" "),
                CardSpec::Form { title, .. } => title.clone(),
                _ => return,
            };
            let Ok(Some(chat)) = app.hub.chat(&card.chat).await else { return };
            let about = if crate::cards::is_approval(card) { NoticeKind::Approval } else { NoticeKind::Question };
            let title = Said::Text(Text::with(Key::PushNeedsYouTitle, [("bot", chat.bot.name.clone())]));
            let question = Said::Plain(question);
            // A card that is the owner's alone to answer calls nobody else, nor does any in a group chat.
            let people = if crate::cards::owners_alone(app, card) || chat.group { vec![chat.owner.clone()] } else { concerned(app, &chat).await };
            let telling = people.iter().map(|person| async {
                if !crate::push_kinds::told(app, person, about, Some(&card.bot)).await
                    || !crate::push_away::reaches_phones(app, person, PushKind::NeedsYou, card.place(), News::Question(&card.id)).await
                {
                    return;
                }
                // Opened where it shows: a card asked between bots shows where the person reads.
                if let Err(e) = notify(app, person, PushKind::NeedsYou, Some(card.place()), Some(&card.bot), &title, &question).await {
                    tracing::debug!("a card's notice did not go: {e}");
                }
            });
            futures_util::future::join_all(telling).await;
        }
        _ => {}
    }
}

async fn on_message(app: &App, m: &ChatMessage, hushed: bool) {
    let Author::Bot { id: bot, name } = &m.author else { return };
    let (kind, phase) = match m.status {
        MessageStatus::Done => (Some(PushKind::Reply), ActivityPhase::Done),
        MessageStatus::Failed => (Some(PushKind::Error), ActivityPhase::Failed),
        MessageStatus::Stopped | MessageStatus::Interrupted => (None, ActivityPhase::Stopped),
        MessageStatus::Unknown => return,
    };
    if m.turn.is_some() {
        move_activities(app, &m.chat, phase, true).await;
    }
    let Some(kind) = kind else { return };
    if now_ms() - m.created_at > NEW_FOR_MS || !app.push.first(&format!("message:{}", m.id)) {
        return;
    }
    if hushed {
        return;
    }
    let Ok(Some(chat)) = app.hub.chat(&m.chat).await else { return };
    let body = match kind {
        PushKind::Error => Said::Text(Text::with(Key::PushFailedBody, [("why", m.error.clone().unwrap_or_default())])),
        _ => {
            let words = words(&m.parts);
            // An answer that leaves the chat was hushed as its turn ended (`quiet_hold`). Words that stay in the chat
            // are told, without a quiet word under them.
            let words = crate::quiet_hold::without_quiet(&words);
            if words.is_empty() {
                return;
            }
            Said::Plain(words.to_owned())
        }
    };
    let about = if kind == PushKind::Error { NoticeKind::Error } else { crate::push_kinds::of_answer(app, m.turn.as_deref()).await };
    let title = Said::Plain(name.clone());
    // Side by side: each waits until its person is away from their computer.
    let people = concerned(app, &chat).await;
    let telling = people.iter().map(|person| async {
        if !crate::push_kinds::told(app, person, about, Some(bot)).await
            || !crate::push_away::reaches_phones(app, person, kind, &m.chat, News::Answer(&m.id)).await
        {
            return;
        }
        if let Err(e) = notify(app, person, kind, Some(&m.chat), Some(bot), &title, &body).await {
            tracing::debug!("an answer's notice did not go: {e}");
        }
    });
    futures_util::future::join_all(telling).await;
}

/// Whose phones hear of a chat's news: its owner's, and in a shared chat those of the others who wrote there.
async fn concerned(app: &App, chat: &crate::hub::ChatRow) -> Vec<String> {
    let mut people = vec![chat.owner.clone()];
    people.extend(app.hub.wrote_together(&chat.id).await.unwrap_or_else(|e| {
        tracing::warn!(chat = chat.id, "cannot read who writes in a shared chat: {e:#}");
        vec![]
    }));
    people
}

/// Tells `chat`'s owner that a look at a guest's conversation answered yes to questions they asked to hear about.
/// The notice holds only their own questions and the guest's name, nothing the model wrote.
pub(crate) async fn review_flagged(app: &App, chat: &str, guest: &str, questions: &str) {
    let Ok(Some(found)) = app.hub.chat(chat).await else { return };
    if !crate::push_kinds::told(app, &found.owner, NoticeKind::Question, Some(&found.bot.id)).await {
        return;
    }
    let body = Said::Text(Text::with(Key::ReviewFlaggedBody, [("guest", guest.to_owned()), ("questions", questions.to_owned())]));
    if let Err(e) = notify(app, &found.owner, PushKind::NeedsYou, Some(chat), Some(&found.bot.id), &Said::Plain(found.bot.name.clone()), &body).await {
        tracing::debug!("a review's notice did not go: {e}");
    }
}

/// Tells the owner of a routine that its bot's sign-in was refused, so its runs wait: a notice, as the chat line alone
/// is read only by someone who opens it.
pub(crate) async fn routine_signed_out(app: &App, chat: &str, routine: &protocol::Routine) {
    let Ok(Some(found)) = app.hub.chat(chat).await else { return };
    if !crate::push_kinds::told(app, &found.owner, NoticeKind::Error, Some(&found.bot.id)).await {
        return;
    }
    let body = Said::Text(if routine.follows_work {
        Text::from(Key::PushWorkFinderSignedOutBody)
    } else {
        Text::with(Key::PushRoutineSignedOutBody, [("name", routine.name.clone())])
    });
    if let Err(e) = notify(app, &found.owner, PushKind::Error, Some(chat), Some(&found.bot.id), &Said::Plain(found.bot.name.clone()), &body).await {
        tracing::debug!("a routine's notice did not go: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_notice_opens_only_with_its_key() {
        let key = [9u8; 32];
        let sealed = seal(&key, "Ada", "Bitti: 3 dosya güncellendi", Some("chat-1"));
        assert!(sealed.len() <= SEALED_MAX);
        let opened = open(&key, &sealed).unwrap();
        assert_eq!(opened, json!({ "t": "Ada", "b": "Bitti: 3 dosya güncellendi", "c": "chat-1" }));
        assert!(open(&[8u8; 32], &sealed).is_none());
        let long = "ğ".repeat(2000);
        let sealed = seal(&key, &long, &long, None);
        assert!(sealed.len() <= SEALED_MAX);
        assert_eq!(open(&key, &sealed).unwrap()["t"].as_str().unwrap().chars().count(), TITLE_MAX);
    }

    /// The phone's own test opens this same text, so the two sides keep to one format.
    #[test]
    fn the_phones_vector_opens() {
        let sealed = "Ac9NiNhb7Y87zku1TmaG2L-EzUM73KmvFCyUVxtmxg4i-JiQ2Dqhmkjh7WVVLMTFp1hDW2lbTVhKIP3ltJLnGe0hWtiOf14YnLkFAx8ljy527HnMTPSH";
        assert_eq!(open(&[7u8; 32], sealed).unwrap(), json!({ "t": "Ada", "b": "Bitti: 3 dosya güncellendi", "c": "chat-1" }));
    }

    /// The account keeps each token's hash by the same rule; a phone named otherwise would get nothing.
    #[test]
    fn a_phone_is_named_as_the_account_names_it() {
        let apple = "AB".repeat(32);
        assert_eq!(device_of_token(&apple, PushPlatform::Ios), device_of_token(&apple.to_lowercase(), PushPlatform::Ios));
        let google = "cXyZ:APA91b-_".repeat(8);
        assert!(device_of_token(&google, PushPlatform::Android).is_some());
        assert_ne!(device_of_token(&google, PushPlatform::Android), device_of_token(&google.to_lowercase(), PushPlatform::Android));
        assert_eq!(device_of_token(&google, PushPlatform::Ios), None);
        assert_eq!(device_of_token("with a space in it, and long enough to be one", PushPlatform::Android), None);
    }

    #[test]
    fn a_message_is_told_of_once() {
        let p = Push::default();
        assert!(p.first("a"));
        assert!(!p.first("a"));
        for i in 0..REMEMBERED {
            p.first(&i.to_string());
        }
        assert!(p.first("a"), "the oldest are forgotten");
    }
}

