//! A bot's web addresses for calls from other services. A bot may have many: one for a repository, one for a shop, each
//! with its own secret, filter and history, and none of them reaches another. A call runs the routine its address
//! belongs to and nothing else, so it is held by all that holds a run words from outside started (`routine_outside`),
//! by the routine's own settings and by the spending limits; an address made with only words to follow gets a routine of
//! its own, which its calls alone start.
//!
//! A run acts in its owner's name, so only the bot's owner makes addresses, for their own routines of that bot. The
//! address and the secret are shown once: the address is kept as a hash and the secret sealed, and neither is in a
//! list, an event or the access log.

use crate::App;
use crate::api::{Body, Failure, bad, body, own_bot, same, who_is};
use crate::hook_calls::{self, Taken};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use i18n::{Key, Text};
use protocol::{
    BotWebhook, BotWebhooks, EditBotWebhook, ErrorCode, MadeBotWebhook, NewBotWebhook, NewRoutine, Person, RenewBotWebhook, Schedule, WebhookCall, WebhookCalls, WebhookOutcome,
};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

type AppState = Arc<App>;

/// Where calls come; the last part stands for the access key, for this address alone.
pub const CALL_PATH: &str = "/api/hooks/bots/{webhook}/{token}";
/// Addresses one bot may have.
const PER_BOT: i64 = 20;
/// Calls one address takes in a minute; the sender is asked to try again after that.
const A_MINUTE: u32 = 60;
const LABEL_MAX: usize = 60;
/// How long a call is kept, and with it what tells a delivery sent again.
const KEEP_MS: i64 = 7 * 86_400_000;
/// Calls kept of one address: those that name no delivery, and those whose delivery is remembered.
const KEEP_PLAIN: i64 = 500;
const KEEP_NAMED: i64 = 10_000;
/// Calls one page of the history shows.
const SHOWN: i64 = 50;
/// A delivery still being taken after this was cut off by the server's end: its next try is taken.
const CUT_OFF_MS: i64 = 60_000;

pub(crate) fn routes() -> axum::Router<AppState> {
    use axum::routing::{get, patch, post};
    axum::Router::new()
        .route("/api/bots/{bot}/webhooks", get(list).post(create))
        .route("/api/bots/{bot}/webhooks/{webhook}", patch(edit).delete(remove))
        .route("/api/bots/{bot}/webhooks/{webhook}/renew", post(renew))
        .route("/api/bots/{bot}/webhooks/{webhook}/calls", get(calls))
        .merge(crate::webhook_try::routes())
}

fn gone() -> Failure {
    Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchWebhook.into())
}

fn hash(token: &str) -> String {
    Sha256::digest(token.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// What a secret is sealed to: the row it belongs to, so it opens nowhere else.
fn bound(id: &str) -> Vec<u8> {
    format!("openrustbot bot webhook\0{id}").into_bytes()
}

fn path_of(id: &str, token: &str) -> String {
    format!("/api/hooks/bots/{id}/{token}")
}

fn outcome_word(o: WebhookOutcome) -> &'static str {
    match o {
        WebhookOutcome::Ran => "ran",
        WebhookOutcome::Waiting => "waiting",
        WebhookOutcome::Filtered => "filtered",
        WebhookOutcome::Repeated => "repeated",
        WebhookOutcome::Ping => "ping",
        WebhookOutcome::BadSignature => "bad_signature",
        WebhookOutcome::Refused => "refused",
        WebhookOutcome::Unknown => "taking",
    }
}

fn outcome_of(word: &str) -> WebhookOutcome {
    serde_json::from_value(word.into()).unwrap_or(WebhookOutcome::Unknown)
}

// ---- What is kept ---------------------------------------------------------------------------------------------------

async fn of_bot(app: &App, bot: &str) -> anyhow::Result<Vec<BotWebhook>> {
    let rows = sqlx::query(
        "SELECT w.id, w.label, w.routine, r.name, w.secret IS NOT NULL, w.filter, w.enabled, w.created_at, c.at, c.outcome, c.event, c.run
           FROM bot_webhooks w JOIN routines r ON r.id = w.routine
           LEFT JOIN bot_webhook_calls c ON c.id = (SELECT MAX(id) FROM bot_webhook_calls WHERE webhook = w.id)
          WHERE w.bot = ? ORDER BY w.created_at, w.id",
    )
    .bind(bot)
    .fetch_all(&app.hub.read)
    .await?;
    Ok(rows
        .iter()
        .map(|r| BotWebhook {
            id: r.get(0),
            label: r.get(1),
            routine: r.get(2),
            routine_name: r.get(3),
            signed: r.get(4),
            filter: r.get(5),
            enabled: r.get(6),
            created_at: r.get(7),
            last_call: r.get::<Option<i64>, _>(8).map(|at| WebhookCall { at, outcome: outcome_of(r.get(9)), event: r.get(10), run: r.get(11) }),
        })
        .collect())
}

pub(crate) async fn one(app: &App, bot: &str, id: &str) -> Result<BotWebhook, Failure> {
    of_bot(app, bot).await?.into_iter().find(|w| w.id == id).ok_or_else(gone)
}

fn checked_label(given: &str) -> Result<String, Failure> {
    let label = given.trim();
    if label.is_empty() || label.chars().count() > LABEL_MAX || label.chars().any(char::is_control) {
        return Err(bad(Key::WebhookLabel));
    }
    Ok(label.to_owned())
}

fn checked_filter(given: Option<&str>) -> Result<Option<String>, Failure> {
    let filter = given.map(str::trim).filter(|f| !f.is_empty());
    if let Some(f) = filter {
        crate::routine_filter::check(f, |_| true).map_err(|why| bad(Text::with(Key::RoutineTriggerFilter, [("why", why)])))?;
    }
    Ok(filter.map(str::to_owned))
}

/// A secret as the sender gave it.
fn checked_secret(given: &str) -> Result<String, Failure> {
    let secret = crate::secrets::pasted(given).filter(|s| (8..=300).contains(&s.len()));
    secret.ok_or_else(|| bad(Key::WebhookSecret))
}

/// `routine` when it is `me`'s and of `bot`: an address feeds no one else's work.
pub(crate) async fn target(app: &App, me: &Person, bot: &str, routine: &str) -> Result<protocol::Routine, Failure> {
    match crate::routines::get(app, routine).await? {
        Some((owner, r)) if owner == me.id && r.bot == bot => Ok(r),
        _ => Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchRoutine.into())),
    }
}

/// Writes the change in the access log, by the address's name; never the address or its secret.
async fn note(app: &App, me: &Person, bot: &protocol::Bot, action: &str, label: &str, fields: &[String]) {
    crate::access_log::record(app, Some(&who_is(me)), action, &bot.id, Some(&format!("{} · {label}", bot.name)), fields).await;
}

// ---- The API --------------------------------------------------------------------------------------------------------

async fn list(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<BotWebhooks>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    Ok(Json(BotWebhooks { webhooks: of_bot(&app, &bot.id).await? }))
}

async fn create(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>, b: Body<NewBotWebhook>) -> Result<Json<MadeBotWebhook>, Failure> {
    let new = body(b)?;
    let bot = own_bot(&app, &me, &bot).await?;
    let label = checked_label(&new.label)?;
    let filter = checked_filter(new.filter.as_deref())?;
    let pasted = new.secret.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(checked_secret).transpose()?;
    let full = || bad(Text::with(Key::WebhooksFull, [("max", PER_BOT.to_string())]));
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bot_webhooks WHERE bot = ?").bind(&bot.id).fetch_one(&app.hub.read).await.map_err(anyhow::Error::from)?;
    if count >= PER_BOT {
        return Err(full());
    }
    let made = pasted.is_none().then(crate::oauth::random_token);
    let secret = if new.unsigned { None } else { pasted.or_else(|| made.clone()) };
    // Last of all: a refused address leaves no routine behind.
    let words = new.prompt.as_deref().map(str::trim).filter(|p| !p.is_empty());
    let routine = match (new.routine.as_deref(), words) {
        (Some(id), None) => target(&app, &me, &bot.id, id).await?,
        (None, Some(prompt)) => {
            let timezone = new.timezone.clone().unwrap_or_else(|| "UTC".into());
            let new = NewRoutine {
                name: label.clone(),
                prompt: prompt.to_owned(),
                schedule: Schedule::Manual {},
                timezone,
                enabled: Some(true),
                steps: None,
                settings: None,
                layout: None,
                notes: None,
            };
            let routine = crate::routines::create(&app, &me.id, &bot, &new).await?;
            crate::access_log::routine(&app, Some(&who_is(&me)), &routine, None, false).await;
            routine
        }
        _ => return Err(bad(Key::WebhookTarget)),
    };
    let (id, token) = (crate::new_id(), crate::oauth::random_token());
    let sealed = secret.as_deref().map(|s| app.secrets.seal(s, &bound(&id)));
    sqlx::query("INSERT INTO bot_webhooks (id, bot, routine, owner, label, token, secret, filter, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(&id)
        .bind(&bot.id)
        .bind(&routine.id)
        .bind(&me.id)
        .bind(&label)
        .bind(hash(&token))
        .bind(sealed)
        .bind(filter)
        .bind(crate::now_ms())
        .execute(&mut *app.hub.writer().await)
        .await
        .map_err(anyhow::Error::from)?;
    note(&app, &me, &bot, "webhook.created", &label, &[]).await;
    Ok(Json(MadeBotWebhook { webhook: one(&app, &bot.id, &id).await?, path: Some(path_of(&id, &token)), secret: made.filter(|_| !new.unsigned) }))
}

async fn edit(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path((bot, id)): Path<(String, String)>,
    b: Body<EditBotWebhook>,
) -> Result<Json<BotWebhook>, Failure> {
    let change = body(b)?;
    let bot = own_bot(&app, &me, &bot).await?;
    let mut w = one(&app, &bot.id, &id).await?;
    if let Some(label) = &change.label {
        w.label = checked_label(label)?;
    }
    if let Some(filter) = &change.filter {
        w.filter = checked_filter(Some(filter))?;
    }
    if let Some(routine) = &change.routine {
        w.routine = target(&app, &me, &bot.id, routine).await?.id;
    }
    w.enabled = change.enabled.unwrap_or(w.enabled);
    let secret = change.secret.as_deref().map(checked_secret).transpose()?;
    let sealed = secret.as_deref().map(|s| app.secrets.seal(s, &bound(&id)));
    sqlx::query("UPDATE bot_webhooks SET label = ?, filter = ?, routine = ?, enabled = ?, secret = COALESCE(?, secret) WHERE id = ?")
        .bind(&w.label)
        .bind(&w.filter)
        .bind(&w.routine)
        .bind(w.enabled)
        .bind(sealed)
        .bind(&id)
        .execute(&mut *app.hub.writer().await)
        .await
        .map_err(anyhow::Error::from)?;
    let fields = crate::access_log::fields_of(&change);
    if !fields.is_empty() {
        note(&app, &me, &bot, "webhook.changed", &w.label, &fields).await;
    }
    Ok(Json(one(&app, &bot.id, &id).await?))
}

async fn renew(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path((bot, id)): Path<(String, String)>,
    b: Body<RenewBotWebhook>,
) -> Result<Json<MadeBotWebhook>, Failure> {
    let only_secret = body(b)?.secret;
    let bot = own_bot(&app, &me, &bot).await?;
    let w = one(&app, &bot.id, &id).await?;
    let new = crate::oauth::random_token();
    let query = if only_secret {
        sqlx::query("UPDATE bot_webhooks SET secret = ? WHERE id = ?").bind(app.secrets.seal(&new, &bound(&id)))
    } else {
        sqlx::query("UPDATE bot_webhooks SET token = ? WHERE id = ?").bind(hash(&new))
    };
    query.bind(&id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    note(&app, &me, &bot, "webhook.changed", &w.label, &[if only_secret { "secret" } else { "address" }.to_owned()]).await;
    let webhook = one(&app, &bot.id, &id).await?;
    Ok(Json(if only_secret { MadeBotWebhook { webhook, path: None, secret: Some(new) } } else { MadeBotWebhook { webhook, path: Some(path_of(&id, &new)), secret: None } }))
}

async fn remove(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path((bot, id)): Path<(String, String)>) -> Result<Json<BotWebhooks>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    let w = one(&app, &bot.id, &id).await?;
    sqlx::query("DELETE FROM bot_webhooks WHERE id = ?").bind(&id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    note(&app, &me, &bot, "webhook.deleted", &w.label, &[]).await;
    Ok(Json(BotWebhooks { webhooks: of_bot(&app, &bot.id).await? }))
}

async fn calls(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path((bot, id)): Path<(String, String)>) -> Result<Json<WebhookCalls>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    one(&app, &bot.id, &id).await?;
    let rows = sqlx::query("SELECT at, outcome, event, run FROM bot_webhook_calls WHERE webhook = ? ORDER BY id DESC LIMIT ?")
        .bind(&id)
        .bind(SHOWN)
        .fetch_all(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(Json(WebhookCalls { calls: rows.iter().map(|r| WebhookCall { at: r.get(0), outcome: outcome_of(r.get(1)), event: r.get(2), run: r.get(3) }).collect() }))
}

// ---- A call ---------------------------------------------------------------------------------------------------------

/// How many calls each address got in the minute that began at the time kept with it.
#[derive(Default)]
struct Pace(Mutex<HashMap<String, (i64, u32)>>);

impl Pace {
    /// Counts a call to `webhook` at `now_ms`; false when its minute is full. Minutes gone by are dropped, so the map
    /// holds only addresses called within the last one.
    fn lets(&self, webhook: &str, now_ms: i64) -> bool {
        let mut map = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        map.retain(|_, (began, _)| now_ms - *began < 60_000);
        let (_, count) = map.entry(webhook.to_owned()).or_insert((now_ms, 0));
        *count = count.saturating_add(1);
        *count <= A_MINUTE
    }
}

static PACE: LazyLock<Pace> = LazyLock::new(Default::default);

/// Notes a call to `webhook`; with a delivery one that came before is not noted again, and none is given.
async fn noted(app: &App, webhook: &str, outcome: WebhookOutcome, event: Option<&str>, delivery: Option<&str>) -> anyhow::Result<Option<i64>> {
    let now = crate::now_ms();
    let mut w = app.hub.writer().await;
    let id: Option<i64> = sqlx::query_scalar(
        "INSERT INTO bot_webhook_calls (webhook, at, outcome, event, delivery) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (webhook, delivery) WHERE delivery IS NOT NULL DO UPDATE SET at = excluded.at
          WHERE bot_webhook_calls.outcome = 'taking' AND bot_webhook_calls.at < ?2 - ?6
         RETURNING id",
    )
    .bind(webhook)
    .bind(now)
    .bind(outcome_word(outcome))
    .bind(event)
    .bind(delivery)
    .bind(CUT_OFF_MS)
    .fetch_optional(&mut *w)
    .await?;
    sqlx::query("DELETE FROM bot_webhook_calls WHERE at < ?").bind(now - KEEP_MS).execute(&mut *w).await?;
    let (named, keep) = if delivery.is_some() { ("IS NOT NULL", KEEP_NAMED) } else { ("IS NULL", KEEP_PLAIN) };
    sqlx::query(&format!(
        "DELETE FROM bot_webhook_calls WHERE webhook = ?1 AND delivery {named}
            AND id <= (SELECT id FROM bot_webhook_calls WHERE webhook = ?1 AND delivery {named} ORDER BY id DESC LIMIT 1 OFFSET ?2)"
    ))
    .bind(webhook)
    .bind(keep)
    .execute(&mut *w)
    .await?;
    Ok(id)
}

/// Writes what came of the call noted as `id`; one that was not taken gives its delivery up, so that the sender's next
/// try of it is a new one.
async fn settled(app: &App, id: i64, outcome: WebhookOutcome, run: Option<&str>) -> anyhow::Result<()> {
    sqlx::query("UPDATE bot_webhook_calls SET outcome = ?1, run = ?2, delivery = CASE WHEN ?1 = 'refused' THEN NULL ELSE delivery END WHERE id = ?3")
        .bind(outcome_word(outcome))
        .bind(run)
        .bind(id)
        .execute(&mut *app.hub.writer().await)
        .await?;
    Ok(())
}

pub async fn called(State(app): State<AppState>, Path((id, token)): Path<(String, String)>, headers: HeaderMap, sent: axum::body::Body) -> Result<Response, Failure> {
    let row = sqlx::query("SELECT bot, routine, owner, token, secret, filter, enabled FROM bot_webhooks WHERE id = ?")
        .bind(&id)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?
        .ok_or_else(gone)?;
    if !same(row.get::<&str, _>(3).as_bytes(), hash(&token).as_bytes()) {
        return Err(gone());
    }
    let (bot, routine, owner): (String, String, String) = (row.get(0), row.get(1), row.get(2));
    // An address goes with its owner: one of a removed person, or of a bot that is no longer theirs, is none.
    if !hook_calls::owner_here(&app, &owner).await? || !matches!(app.hub.bot(&bot).await?, Some((of, _)) if of == owner) {
        return Err(gone());
    }
    if !PACE.lets(&id, crate::now_ms()) {
        return Err(Failure(StatusCode::TOO_MANY_REQUESTS, ErrorCode::Busy, Text::with(Key::WebhookTooOften, [("max", A_MINUTE.to_string())])));
    }
    let bytes = hook_calls::body(sent).await?;
    // The sender writes this header; only a short plain name of it is kept.
    let event = crate::hook_signature::event_header(&headers).map(|e| e.chars().filter(|c| !c.is_control()).take(60).collect::<String>());
    let event = event.as_deref();
    let proof = match row.get::<Option<Vec<u8>>, _>(4) {
        Some(sealed) => {
            let secret = app.secrets.open(&sealed, &bound(&id)).ok_or_else(|| anyhow::anyhow!("the secret of a web address does not open"))?;
            match crate::hook_signature::holds(&secret, &headers, &bytes, crate::now_ms() / 1000) {
                Some(proof) => Some(proof),
                None => {
                    noted(&app, &id, WebhookOutcome::BadSignature, event, None).await?;
                    return Err(Failure(StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized, Key::WebhookSignature.into()));
                }
            }
        }
        None => None,
    };
    if hook_calls::is_ping(&headers) {
        noted(&app, &id, WebhookOutcome::Ping, event, None).await?;
        return Ok(hook_calls::pong());
    }
    let off = !row.get::<bool, _>(6);
    let ready = if off { Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::WebhookOff.into())) } else { target_of(&app, &owner, &routine).await };
    let routine = match ready {
        Ok(r) => r,
        Err(e) => {
            noted(&app, &id, WebhookOutcome::Refused, event, None).await?;
            return Err(e);
        }
    };
    let delivery = crate::hook_signature::delivery_of(proof.as_ref(), &headers, &bytes);
    let Some(call) = noted(&app, &id, WebhookOutcome::Unknown, event, delivery.as_deref()).await? else {
        noted(&app, &id, WebhookOutcome::Repeated, event, None).await?;
        return Ok(hook_calls::repeated());
    };
    // The address's own filter comes first: what it turns away is not for this routine at all, a waiting run included.
    let filter: Option<String> = row.get(5);
    if !hook_calls::passes(filter.as_deref(), &headers, &bytes) {
        settled(&app, call, WebhookOutcome::Filtered, None).await?;
        return Ok(Taken::Filtered.into_response());
    }
    // In a task of its own: a sender that hangs up while the run starts does not leave the call half taken, which its
    // next try would then run a second time.
    let taking = tokio::spawn(async move {
        let taken = hook_calls::take(&app, &owner, &routine, None, &headers, &bytes).await;
        let (outcome, run) = match &taken {
            Ok(t) if t.run().is_some() => (WebhookOutcome::Ran, t.run()),
            Ok(_) => (WebhookOutcome::Waiting, None),
            Err(_) => (WebhookOutcome::Refused, None),
        };
        settled(&app, call, outcome, run).await?;
        taken
    });
    Ok(taking.await.map_err(anyhow::Error::from)??.into_response())
}

/// The routine an address feeds, when a call may run it now.
async fn target_of(app: &App, owner: &str, routine: &str) -> Result<protocol::Routine, Failure> {
    match crate::routines::get(app, routine).await? {
        Some((of, r)) if of == owner => hook_calls::ready(app, &r).await.map(|()| r),
        _ => Err(gone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_minute_holds_one_address_and_not_the_others() {
        let pace = Pace::default();
        for _ in 0..A_MINUTE {
            assert!(pace.lets("a", 1_000));
        }
        assert!(!pace.lets("a", 2_000));
        assert!(pace.lets("b", 2_000));
        assert!(pace.lets("a", 61_000));
        assert_eq!(pace.0.lock().unwrap().len(), 2);
    }
}
