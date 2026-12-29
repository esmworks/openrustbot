//! An authenticator app beside a person's keys (TOTP, RFC 6238). Opt-in, for each person themself. Once it is on, the
//! access key opens nothing by itself: it is traded, with a code, for a session of the device's own
//! (`POST /api/sessions/key`), and showing a pairing code or changing the access key takes a code too. A device that has
//! a session goes on as before, and so do programs on the server's machine (`access_keys`), which is how an owner who
//! lost the phone and the recovery codes gets back in.
//!
//! Signing in through an account is not covered: the account service vouches for the person there, by its own rules.

use crate::access::Caller;
use crate::access_keys::Via;
use crate::api::{Body, Failure, bad, body};
use crate::{App, now_ms, totp};
use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use i18n::{Key, Text};
use protocol::account::Role;
use protocol::{AccessKey, ConfirmSecondFactor, DeviceToken, ErrorCode, KeyDevice, Person, RecoveryCodes, SecondFactor, SecondFactorOn, SecondFactorSetup, WithCode};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::sync::Arc;

type AppState = Arc<App>;

/// Wrong codes taken before none is looked at for [`WAIT_MS`]: guessing six digits then takes years.
const TRIES: i64 = 5;
const WAIT_MS: i64 = 15 * 60_000;
const RECOVERY_CODES: usize = 10;
/// Seconds a code is good for.
const STEP: i64 = 30;

pub(crate) fn routes() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/api/second-factor", get(status_route).post(begin_route))
        .route("/api/second-factor/confirm", post(confirm_route))
        .route("/api/second-factor/recovery", post(recovery_route))
        .route("/api/second-factor/off", post(off_route))
        .route("/api/access-key/change", post(change_key_route))
}

fn hash(code: &str) -> String {
    Sha256::digest(code.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn bound(person: &str) -> Vec<u8> {
    format!("openrustbot second factor\0{person}").into_bytes()
}

fn refused(code: ErrorCode, words: Key) -> Failure {
    Failure(StatusCode::FORBIDDEN, code, words.into())
}

/// Whether codes are asked of this person.
pub(crate) async fn on(app: &App, person: &str) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM second_factors WHERE person = ? AND confirmed_at IS NOT NULL)").bind(person).fetch_one(&app.hub.read).await?)
}

/// Refuses the owner's access key where their authenticator app is asked for beside it.
pub(crate) async fn key_opens(app: &App, via: Via) -> Result<(), Failure> {
    if matches!(via, Via::AccessKey(_)) && on(app, &app.owner.id).await? {
        return Err(Failure(StatusCode::UNAUTHORIZED, ErrorCode::CodeNeeded, Key::SecondFactorKeyAlone.into()));
    }
    Ok(())
}

/// Lets the caller do what takes a code: with a right one, and without any when none is asked of them.
pub(crate) async fn passes(app: &App, caller: &Caller, given: Option<&str>) -> Result<(), Failure> {
    if caller.via == Via::Here || !on(app, &caller.person.id).await? {
        return Ok(());
    }
    check(app, &caller.person, given).await
}

/// Takes a code of the person's app, or a recovery code. Each works once.
async fn check(app: &App, person: &Person, given: Option<&str>) -> Result<(), Failure> {
    let typed: String = given.unwrap_or_default().chars().filter(|c| !c.is_whitespace() && *c != '-').collect::<String>().to_ascii_uppercase();
    if typed.is_empty() {
        return Err(refused(ErrorCode::CodeNeeded, Key::SecondFactorNeeded));
    }
    // Tried however many codes were wrong: it is too long to guess, and someone else's guesses must not lock the person
    // out of it.
    let app_code = typed.len() == 6 && typed.bytes().all(|b| b.is_ascii_digit());
    if !app_code {
        let used = sqlx::query("DELETE FROM second_factor_recovery WHERE person = ? AND hash = ?")
            .bind(&person.id)
            .bind(hash(&typed))
            .execute(&mut *app.hub.writer().await)
            .await
            .map_err(anyhow::Error::from)?
            .rows_affected();
        if used == 0 {
            return Err(refused(ErrorCode::CodeRefused, Key::SecondFactorWrong));
        }
        crate::access_log::record(app, Some(person), "second_factor.recovery_used", &person.id, None, &[]).await;
        return Ok(());
    }
    match app_code_taken(app, &person.id, &typed, now_ms()).await? {
        Taken::Yes => Ok(()),
        Taken::No { last_try } => {
            if last_try {
                crate::access_log::record(app, Some(person), "second_factor.wrong_codes", &person.id, None, &[]).await;
                tell(app, &person.id, Key::SecondFactorGuessedTitle, Key::SecondFactorGuessedBody.into()).await;
            }
            Err(refused(ErrorCode::CodeRefused, Key::SecondFactorWrong))
        }
        Taken::Wait => Err(Failure(StatusCode::TOO_MANY_REQUESTS, ErrorCode::CodeRefused, Key::SecondFactorWait.into())),
    }
}

enum Taken {
    Yes,
    /// It is wrong, and whether it was the last one looked at for a while.
    No { last_try: bool },
    Wait,
}

/// Compares and marks the code used in one transaction, so of two requests with the same code one gets in.
async fn app_code_taken(app: &App, person: &str, typed: &str, now: i64) -> anyhow::Result<Taken> {
    let mut w = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *w).await?;
    let Some(row) = sqlx::query("SELECT secret, last_step, wrong, wrong_since FROM second_factors WHERE person = ?").bind(person).fetch_optional(&mut *tx).await? else {
        return Ok(Taken::No { last_try: false });
    };
    let (last, mut wrong, mut since): (i64, i64, i64) = (row.get(1), row.get(2), row.get(3));
    if now - since >= WAIT_MS {
        (wrong, since) = (0, now);
    }
    if wrong >= TRIES {
        return Ok(Taken::Wait);
    }
    let sealed: Vec<u8> = row.get(0);
    let secret = app.secrets.open(&sealed, &bound(person)).and_then(|kept| totp::parse(&kept).ok());
    let secret = secret.ok_or_else(|| anyhow::anyhow!("the authenticator secret kept for a person cannot be opened"))?;
    let step = now / 1000 / STEP;
    // The step before and after are taken too, for a phone whose clock is a little off.
    let found = (step - 1..=step + 1).find(|s| *s > last && crate::api::same(totp::code(&secret, (s * STEP).max(0) as u64).as_bytes(), typed.as_bytes()));
    let taken = match found {
        Some(step) => {
            sqlx::query("UPDATE second_factors SET last_step = ?, wrong = 0 WHERE person = ?").bind(step).bind(person).execute(&mut *tx).await?;
            Taken::Yes
        }
        None => {
            wrong += 1;
            sqlx::query("UPDATE second_factors SET wrong = ?, wrong_since = ? WHERE person = ?").bind(wrong).bind(since).bind(person).execute(&mut *tx).await?;
            Taken::No { last_try: wrong == TRIES }
        }
    };
    tx.commit().await?;
    Ok(taken)
}

/// Tells the person's phones something about who gets in as them, whatever notices they chose.
pub(crate) async fn tell(app: &App, person: &str, title: Key, words: Text) {
    let locale = app.locale_of(person);
    crate::push::needs_you(app, person, None, &Text::from(title).render(locale), &words.render(locale)).await;
}

/// A device got in as `person`, by a pairing code or the access key: it is in the access log and told on their phones,
/// as whoever took a code that was not theirs says nothing.
pub(crate) async fn device_added(app: &App, person: &Person, device: &str, by: &str) {
    crate::access_log::record(app, Some(person), by, &person.id, Some(device.trim()), &[]).await;
    tell(app, &person.id, Key::DeviceAddedTitle, Text::with(Key::DeviceAddedBody, [("device", device.trim().to_owned())])).await;
}

async fn status(app: &App, caller: &Caller) -> anyhow::Result<SecondFactor> {
    let since: Option<Option<i64>> = sqlx::query_scalar("SELECT confirmed_at FROM second_factors WHERE person = ?").bind(&caller.person.id).fetch_optional(&app.hub.read).await?;
    let since = since.flatten();
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM second_factor_recovery WHERE person = ?").bind(&caller.person.id).fetch_one(&app.hub.read).await?;
    Ok(SecondFactor {
        on: since.is_some(),
        since,
        recovery_left: if since.is_some() { left as u32 } else { 0 },
        with_access_key: matches!(caller.via, Via::AccessKey(_)),
        changes_access_key: caller.role == Role::Owner && app.keys.changeable(),
    })
}

/// Makes the secret for the person's app. Asked for again before it is confirmed, another takes its place.
async fn begin(app: &App, caller: &Caller) -> Result<SecondFactorSetup, Failure> {
    if on(app, &caller.person.id).await? {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::SecondFactorOnAlready.into()));
    }
    let secret = totp::encode(&rand::random::<[u8; 20]>());
    sqlx::query("INSERT INTO second_factors (person, secret) VALUES (?, ?) ON CONFLICT(person) DO UPDATE SET secret = excluded.secret, last_step = 0, wrong = 0")
        .bind(&caller.person.id)
        .bind(app.secrets.seal(&secret, &bound(&caller.person.id)))
        .execute(&mut *app.hub.writer().await)
        .await
        .map_err(anyhow::Error::from)?;
    // The app lists its codes by these: the server's name tells two servers of one person apart.
    let server = crate::access::public_url(app).and_then(|u| url::Url::parse(&u).ok()).and_then(|u| u.host_str().map(str::to_owned));
    let account = server.unwrap_or_else(|| caller.person.name.clone());
    let mut link = url::Url::parse("otpauth://totp/").map_err(anyhow::Error::from)?;
    link.set_path(&format!("OpenRustBot:{account}"));
    link.query_pairs_mut().append_pair("secret", &secret).append_pair("issuer", "OpenRustBot");
    Ok(SecondFactorSetup { secret, link: link.into() })
}

async fn confirm(app: &App, caller: &Caller, given: &ConfirmSecondFactor) -> Result<SecondFactorOn, Failure> {
    let pending: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM second_factors WHERE person = ? AND confirmed_at IS NULL)")
        .bind(&caller.person.id)
        .fetch_one(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    if !pending {
        return Err(bad(Key::SecondFactorNotBegun));
    }
    // A recovery code of an earlier time is no proof that the app has the new secret.
    let typed: String = given.code.chars().filter(char::is_ascii_digit).collect();
    if typed.len() != 6 {
        return Err(refused(ErrorCode::CodeRefused, Key::SecondFactorWrong));
    }
    check(app, &caller.person, Some(&typed)).await?;
    // Before the key stops opening the server, so the app that turns it on is not left outside.
    let session = match caller.via {
        Via::AccessKey(_) => Some(crate::access::new_session(app, &caller.person.id, &given.device, None, None, None).await?),
        Via::Session | Via::Here => None,
    };
    let recovery = new_recovery(app, &caller.person.id, true).await?;
    crate::access_log::record(app, Some(&caller.person), "second_factor.on", &caller.person.id, None, &[]).await;
    crate::access::access_changed(app);
    Ok(SecondFactorOn { recovery, session })
}

/// Makes the person's recovery codes in place of those before, and turns the second factor on with them (`first`).
async fn new_recovery(app: &App, person: &str, first: bool) -> anyhow::Result<RecoveryCodes> {
    // Sixteen characters of base32: eighty bits, so it needs no limit on tries.
    let codes: Vec<String> = (0..RECOVERY_CODES).map(|_| totp::encode(&rand::random::<[u8; 10]>())).collect();
    let mut w = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *w).await?;
    if first {
        sqlx::query("UPDATE second_factors SET confirmed_at = ? WHERE person = ?").bind(now_ms()).bind(person).execute(&mut *tx).await?;
    }
    sqlx::query("DELETE FROM second_factor_recovery WHERE person = ?").bind(person).execute(&mut *tx).await?;
    for code in &codes {
        sqlx::query("INSERT INTO second_factor_recovery (person, hash) VALUES (?, ?)").bind(person).bind(hash(code)).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    let shown = |code: &String| code.as_bytes().chunks(4).map(String::from_utf8_lossy).collect::<Vec<_>>().join("-");
    Ok(RecoveryCodes { codes: codes.iter().map(shown).collect() })
}

async fn off(app: &App, caller: &Caller, given: Option<&str>) -> Result<(), Failure> {
    if !on(app, &caller.person.id).await? {
        return Ok(());
    }
    passes(app, caller, given).await?;
    {
        let mut w = app.hub.writer().await;
        let mut tx = sqlx::Connection::begin(&mut *w).await.map_err(anyhow::Error::from)?;
        for table in ["second_factors", "second_factor_recovery"] {
            sqlx::query(&format!("DELETE FROM {table} WHERE person = ?")).bind(&caller.person.id).execute(&mut *tx).await.map_err(anyhow::Error::from)?;
        }
        tx.commit().await.map_err(anyhow::Error::from)?;
    }
    crate::access_log::record(app, Some(&caller.person), "second_factor.off", &caller.person.id, None, &[]).await;
    tell(app, &caller.person.id, Key::SecondFactorOffTitle, Key::SecondFactorOffBody.into()).await;
    Ok(())
}

/// Trades the access key for a session of the device's own: the way in for a new device with only the key, once a code
/// is asked beside it.
pub(crate) async fn with_key(app: &App, given: &KeyDevice) -> Result<DeviceToken, Failure> {
    if !matches!(app.keys.via(given.key.trim()), Some(Via::AccessKey(_))) {
        return Err(Failure(StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized, Key::KeyNeeded.into()));
    }
    let owner = crate::access::owner(app, Via::AccessKey(0)).await?;
    if on(app, &owner.person.id).await? {
        check(app, &owner.person, given.code.as_deref()).await?;
    }
    let session = crate::access::new_session(app, &owner.person.id, &given.device, None, None, None).await?;
    device_added(app, &owner.person, &given.device, "device.key").await;
    Ok(session)
}

/// Makes another access key in place of the one before. Only what was opened with that key closes; paired devices have
/// sessions of their own.
async fn change_key(app: &App, caller: &Caller, given: Option<&str>) -> Result<AccessKey, Failure> {
    if caller.role != Role::Owner {
        return Err(refused(ErrorCode::Forbidden, Key::AccessKeyOwnerOnly));
    }
    if !app.keys.changeable() {
        return Err(bad(Key::AccessKeyGiven));
    }
    passes(app, caller, given).await?;
    let key = app.keys.change(&app.config.data_dir).map_err(|e| anyhow::anyhow!("cannot write the new access key: {e}"))?;
    crate::access_log::record(app, Some(&caller.person), "access_key.changed", &caller.person.id, None, &[]).await;
    crate::access::access_changed(app);
    Ok(AccessKey { key })
}

// ---- The routes ------------------------------------------------------------------------------------------------------

type Who = axum::Extension<Caller>;

/// The code of a request that may come without a body, as from an app that knows of no code.
pub(crate) fn code_of(bytes: &[u8]) -> Result<Option<String>, Failure> {
    if bytes.trim_ascii().is_empty() {
        return Ok(None);
    }
    serde_json::from_slice::<WithCode>(bytes).map(|w| w.code).map_err(|e| bad(Text::Raw(e.to_string())))
}

async fn status_route(State(app): State<AppState>, axum::Extension(caller): Who) -> Result<Json<SecondFactor>, Failure> {
    Ok(Json(status(&app, &caller).await?))
}

async fn begin_route(State(app): State<AppState>, axum::Extension(caller): Who) -> Result<Json<SecondFactorSetup>, Failure> {
    Ok(Json(begin(&app, &caller).await?))
}

async fn confirm_route(State(app): State<AppState>, axum::Extension(caller): Who, b: Body<ConfirmSecondFactor>) -> Result<Json<SecondFactorOn>, Failure> {
    Ok(Json(confirm(&app, &caller, &body(b)?).await?))
}

async fn recovery_route(State(app): State<AppState>, axum::Extension(caller): Who, bytes: axum::body::Bytes) -> Result<Json<RecoveryCodes>, Failure> {
    if !on(&app, &caller.person.id).await? {
        return Err(bad(Key::SecondFactorNotBegun));
    }
    passes(&app, &caller, code_of(&bytes)?.as_deref()).await?;
    let made = new_recovery(&app, &caller.person.id, false).await?;
    crate::access_log::record(&app, Some(&caller.person), "second_factor.new_recovery", &caller.person.id, None, &[]).await;
    Ok(Json(made))
}

async fn off_route(State(app): State<AppState>, axum::Extension(caller): Who, bytes: axum::body::Bytes) -> Result<StatusCode, Failure> {
    off(&app, &caller, code_of(&bytes)?.as_deref()).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn change_key_route(State(app): State<AppState>, axum::Extension(caller): Who, bytes: axum::body::Bytes) -> Result<Json<AccessKey>, Failure> {
    Ok(Json(change_key(&app, &caller, code_of(&bytes)?.as_deref()).await?))
}
