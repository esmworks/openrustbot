//! Asking a bot from a script or another program: `POST /api/ask/{bot}` with `{ "text": ... }` gives the bot's answer
//! once its turn has ended, or, when that takes longer than the wait, where the answer will be. The words go to the
//! person's main chat with the bot, so the person sees in the app what was asked and answered, and the bot works as it
//! does there: its approvals, limits and pause hold. The words are a script's, not the person's own, so the bot changes
//! no note, routine or bot setting from them and they answer no card (`asked_words`).
//!
//! A script is let in with an ask key the person made for it (`/api/ask-keys`), or with what the apps use. An ask key
//! stands for its person on this route alone: it reads no chat, changes no setting and opens no socket, so a key left
//! in a script lets someone list the person's bots (name, id and description) and ask them, and no more. Only a key's hash is kept; the key is shown once, when
//! it is made, and deleting it shuts it out at once. The same asking is open to coding agents over MCP (`ask_mcp`).

use crate::App;
use crate::api::{Failure, bad};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::{get, post};
use axum::{Json, Router};
use i18n::Key;
use protocol::{Ask, AskKey, Asked, Author, ErrorCode, MadeAskKey, MessageStatus, NewAskKey, Person};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::sync::Arc;
use std::time::Duration;

/// What the nonce of a message sent through the ask API starts with.
pub(crate) const NONCE_PREFIX: &str = "ask:";

type AppState = Arc<App>;

/// What a key's id starts with, so a key is told from a device's session at a glance.
const ID_PREFIX: &str = "ak";
/// Keys one person may have, and the longest name.
const KEYS_MAX: i64 = 20;
const NAME_MAX: usize = 80;
/// The wait for an answer when none is asked, and the longest.
const WAIT: u32 = 120;
const WAIT_MAX: u32 = 600;
/// How often a wait looks whether the turn has ended.
const LOOK_EVERY: Duration = Duration::from_millis(300);
/// The longest words one ask takes, as a message in the apps.
const TEXT_MAX: usize = 20_000;
/// A key's last use is written at most this often.
const USED_EVERY_MS: i64 = 60_000;

/// The routes for the person's own keys, behind the apps' own access.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/api/ask-keys", get(list).post(make)).route("/api/ask-keys/{id}", axum::routing::delete(remove))
}

/// The ask routes, outside the apps' access check: they read the key themselves. Besides the plain route, the same
/// asking is offered over MCP to coding agents (`ask_mcp`).
pub(crate) fn ask_route() -> Router<AppState> {
    Router::new().route("/api/ask/{bot}", post(ask)).route(crate::ask_mcp::PATH, post(crate::ask_mcp::handle))
}

fn hash(secret: &str) -> String {
    Sha256::digest(secret.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

async fn list(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<Vec<AskKey>>, Failure> {
    let rows = sqlx::query("SELECT id, name, created_at, last_used_at FROM ask_keys WHERE person = ? ORDER BY created_at, rowid")
        .bind(&me.id)
        .fetch_all(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(Json(rows.iter().map(|r| AskKey { id: r.get(0), name: r.get(1), created_at: r.get(2), last_used_at: r.get(3) }).collect()))
}

async fn make(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Json(body): Json<NewAskKey>) -> Result<Json<MadeAskKey>, Failure> {
    let name: String = body.name.trim().chars().take(NAME_MAX).collect();
    if name.is_empty() {
        return Err(bad(Key::AskKeyNameNeeded));
    }
    let held: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ask_keys WHERE person = ?").bind(&me.id).fetch_one(&app.hub.read).await.map_err(anyhow::Error::from)?;
    if held >= KEYS_MAX {
        return Err(bad(i18n::Text::with(Key::AskKeysTooMany, [("max", KEYS_MAX.to_string())])));
    }
    let id = format!("{ID_PREFIX}{}", crate::new_id());
    let secret: String = {
        use base64::Engine;
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
    };
    let now = crate::now_ms();
    sqlx::query("INSERT INTO ask_keys (id, person, name, secret_hash, created_at) VALUES (?, ?, ?, ?, ?)")
        .bind(&id)
        .bind(&me.id)
        .bind(&name)
        .bind(hash(&secret))
        .bind(now)
        .execute(&mut *app.hub.writer().await)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(Json(MadeAskKey { secret: format!("{id}.{secret}"), key: AskKey { id, name, created_at: now, last_used_at: None } }))
}

async fn remove(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    let gone = sqlx::query("DELETE FROM ask_keys WHERE id = ? AND person = ?")
        .bind(&id)
        .bind(&me.id)
        .execute(&mut *app.hub.writer().await)
        .await
        .map_err(anyhow::Error::from)?;
    if gone.rows_affected() == 0 {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchAskKey.into()));
    }
    Ok(StatusCode::NO_CONTENT)
}

/// The person an ask key `<id>.<secret>` stands for, while they are still on the server.
async fn by_key(app: &App, given: &str) -> anyhow::Result<Option<Person>> {
    let Some((id, secret)) = given.split_once('.') else { return Ok(None) };
    if !id.starts_with(ID_PREFIX) {
        return Ok(None);
    }
    let row = sqlx::query(
        "SELECT k.secret_hash, k.last_used_at, p.id, p.name FROM ask_keys k JOIN people p ON p.id = k.person WHERE k.id = ? AND p.removed_at IS NULL",
    )
    .bind(id)
    .fetch_optional(&app.hub.read)
    .await?;
    let Some(row) = row else { return Ok(None) };
    if !crate::api::same(hash(secret).as_bytes(), row.get::<&str, _>(0).as_bytes()) {
        return Ok(None);
    }
    let now = crate::now_ms();
    if row.get::<Option<i64>, _>(1).is_none_or(|at| now - at > USED_EVERY_MS) {
        sqlx::query("UPDATE ask_keys SET last_used_at = ? WHERE id = ?").bind(now).bind(id).execute(&mut *app.hub.writer().await).await?;
    }
    Ok(Some(Person { id: row.get(2), name: row.get(3) }))
}

/// Who asks: an ask key's person, or whoever the apps' access key or a device's session is.
pub(crate) async fn asker(app: &App, headers: &HeaderMap) -> Result<Person, Failure> {
    let refused = || Failure(StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized, Key::KeyNeeded.into());
    let given = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("Bearer ")).ok_or_else(refused)?;
    if let Some(via) = app.keys.via(given) {
        crate::second_factor::key_opens(app, via).await?;
        return Ok(crate::access::owner(app, via).await?.person);
    }
    if let Some(person) = by_key(app, given).await? {
        return Ok(person);
    }
    match crate::access::by_token(app, given).await? {
        Some(caller) => Ok(caller.person),
        None => Err(refused()),
    }
}

async fn ask(State(app): State<AppState>, Path(bot): Path<String>, headers: HeaderMap, body: Result<Json<Ask>, axum::extract::rejection::JsonRejection>) -> Result<Json<Asked>, Failure> {
    let me = asker(&app, &headers).await?;
    let Json(body) = body.map_err(|e| Failure(StatusCode::BAD_REQUEST, ErrorCode::BadRequest, i18n::Text::Raw(e.body_text())))?;
    Ok(Json(ask_bot(&app, &me, &bot, &body).await?))
}

/// Sends `body` to `me`'s main chat with `bot` and waits for its answer as long as the body asks.
pub(crate) async fn ask_bot(app: &App, me: &Person, bot: &str, body: &Ask) -> Result<Asked, Failure> {
    let text = body.text.trim();
    if text.is_empty() || text.chars().count() > TEXT_MAX {
        return Err(bad(i18n::Text::with(Key::AskTextNeeded, [("max", TEXT_MAX.to_string())])));
    }
    let no_such_bot = || Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchBot.into());
    if app.hub.use_of(&me.id, bot).is_none() {
        return Err(no_such_bot());
    }
    let Some((_, found)) = app.hub.bot(bot).await? else { return Err(no_such_bot()) };
    // Refused before a chat is made for it: delivering would refuse it too, and leave the new chat empty.
    if found.archived == Some(true) {
        return Err(bad(Key::BotArchived));
    }
    let chat = match app.hub.main_chat(&me.id, bot).await? {
        Some(id) => id,
        None => app.hub.create_chat(&me.id, bot, &found.name).await?.id,
    };
    let chat = crate::api::visible_chat(app, me, &chat).await?;
    let nonce = match body.nonce.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) if n.len() <= 100 => format!("{NONCE_PREFIX}{n}"),
        Some(_) => return Err(Failure(StatusCode::BAD_REQUEST, ErrorCode::BadRequest, i18n::Text::Raw("A nonce is 100 characters at most.".into()))),
        None => format!("{NONCE_PREFIX}{}", crate::new_id()),
    };
    let sent = crate::api::deliver(app, me, &chat, &nonce, text, vec![], None).await?;
    let wait = Duration::from_secs(u64::from(body.wait.unwrap_or(WAIT).clamp(1, WAIT_MAX)));
    let answered = tokio::time::timeout(wait, answer_after(app, &chat.id, &sent.message.id)).await;
    let (done, status, answer) = match answered {
        Ok(Ok(Some((status, words)))) => (true, Some(status), Some(words)),
        Ok(Err(e)) => return Err(e.into()),
        _ => (false, None, None),
    };
    Ok(Asked { chat: chat.id, message: sent.message.id, done, status, answer })
}

/// The bot's answer to `message` of `chat`: the words of the turn that took it, once that turn has ended, with how it
/// ended. Looks until it finds one; the caller bounds the wait.
///
/// The turn is the one that took the message, not the first one after it: a routine's run or a follow-up may start in
/// the chat before it, and a turn already going when the message came (a retry of a question being answered) may be
/// the one answering it. Words sent with an ask key are never steered into a turn (`api::deliver_with`), so a turn takes
/// them as it starts, and they are answered in it with those that waited with them.
pub(crate) async fn answer_after(app: &App, chat: &str, message: &str) -> anyhow::Result<Option<(MessageStatus, String)>> {
    loop {
        if let Some((turn, status)) = turn_that_took(app, chat, message).await?
            && status != "running"
        {
            return Ok(Some(answer_of(app, chat, &turn, &status).await?));
        }
        tokio::time::sleep(LOOK_EVERY).await;
    }
}

/// The first turn of `chat` that took `message`, with its status: one whose newest message taken (`took_through`) is
/// that message or one saved after it.
async fn turn_that_took(app: &App, chat: &str, message: &str) -> anyhow::Result<Option<(String, String)>> {
    Ok(sqlx::query_as(
        "SELECT t.id, t.status FROM turns t
           JOIN messages asked ON asked.id = ?1
           JOIN messages through ON through.id = t.took_through
         WHERE t.chat = ?2
           AND (through.created_at > asked.created_at OR (through.created_at = asked.created_at AND through.rowid >= asked.rowid))
         ORDER BY t.started_at, t.rowid
         LIMIT 1",
    )
    .bind(message)
    .bind(chat)
    .fetch_optional(&app.hub.read)
    .await?)
}

/// What the ended `turn` of `chat` said, and how it ended: its status as the turn saved it (`status`).
async fn answer_of(app: &App, chat: &str, turn: &str, status: &str) -> anyhow::Result<(MessageStatus, String)> {
    // The turn's own messages, however many the chat has after them.
    let payloads: Vec<String> = sqlx::query_scalar(
        "SELECT e.payload FROM messages m JOIN events e ON e.rev = m.rev WHERE m.chat = ? AND m.turn = ? AND m.author_kind = 'bot' ORDER BY m.rev",
    )
    .bind(chat)
    .bind(turn)
    .fetch_all(&app.hub.read)
    .await?;
    let mut words = Vec::new();
    let mut last = None;
    for payload in payloads {
        let protocol::ServerMsg::Message { message: m, .. } = serde_json::from_str(&payload)? else { continue };
        if !matches!(m.author, Author::Bot { .. }) || m.event.is_some() {
            continue;
        }
        let said = crate::runner::answer_text(&m);
        if !said.trim().is_empty() {
            words.push(said);
        }
        last = Some(m.status);
    }
    let status = serde_json::from_value(serde_json::Value::String(status.to_owned())).ok().or(last).unwrap_or(MessageStatus::Done);
    Ok((status, words.join("\n\n")))
}
