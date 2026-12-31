//! Steps that need two people: a bot's owner lists the steps no single yes may let through, and such a step, once the
//! person in the chat allowed it, waits for a second yes from another of the server's managers (its owner or an
//! admin). A slip of one person then cannot move money or delete what matters alone; the list itself stays the
//! owner's to change.
//!
//! The list is written like the always-ask rules and holds whatever else the bot's rules say. The second person does
//! not see the chat: they get the step's words on their day page and on their phone, and answer there. A step nobody
//! answers in time is refused, as a card is.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use i18n::{Key, Text};
use protocol::{Person, SecondRules, SecondYes};
use sqlx::Row;
use tokio::sync::oneshot;

use crate::App;
use crate::api::{Failure, bad, own_bot};

/// The steps waiting for their second yes in this process, by id: answering one wakes its turn.
static WAITING: LazyLock<Mutex<HashMap<String, Waiter>>> = LazyLock::new(Mutex::default);

/// A step's chat, and where a manager's answer goes: their yes or no, and who they are.
type Waiter = (String, oneshot::Sender<(bool, Person)>);

/// How long a line is kept.
const KEEP_MS: i64 = 90 * 86_400_000;

/// The most rules one bot keeps on the list.
const RULES_MAX: usize = 50;

/// The bot's list, oldest first.
pub async fn rules(app: &App, bot: &str) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar("SELECT rule FROM second_rules WHERE bot = ? ORDER BY rowid").bind(bot).fetch_all(&app.hub.read).await?)
}

/// Whether the bot's agent has its steps decided by a gate only for this list: a bot with full access on an engine
/// that can ask. Codex is left out: given a gate it is asked about leaving its sandbox too, which full access refuses
/// without one, so a gate would let it do more.
pub async fn gates_full_access(app: &App, bot: &str, engine: &str) -> bool {
    matches!(engine, "claude" | "script") && has_rules(app, bot).await
}

/// Whether the bot has a list; one that cannot be read counts as having one, so its steps are not let through.
pub async fn has_rules(app: &App, bot: &str) -> bool {
    rules(app, bot).await.map_or(true, |r| !r.is_empty())
}

/// The managers other than `but` who can sign in: those who may give a second yes.
async fn others(app: &App, but: &str) -> anyhow::Result<Vec<Person>> {
    Ok(crate::access::people(app)
        .await?
        .into_iter()
        .filter(|p| p.id != but && p.linked != Some(false) && matches!(p.role, protocol::account::Role::Owner | protocol::account::Role::Admin))
        .map(|p| Person { id: p.id, name: p.name })
        .collect())
}

/// Whether someone besides `owner` could give a second yes here.
pub(crate) async fn possible(app: &App, owner: &str) -> anyhow::Result<bool> {
    Ok(!others(app, owner).await?.is_empty())
}

/// Sets the bot's list. A list is kept only while someone besides the bot's owner could give the second yes.
pub(crate) async fn set_rules(app: &App, bot: &str, owner: &str, given: &[String]) -> Result<SecondRules, Failure> {
    let list = crate::approvals::clean_rules(given, false).map_err(|t| Failure(axum::http::StatusCode::BAD_REQUEST, protocol::ErrorCode::BadRequest, t))?;
    if list.len() > RULES_MAX {
        return Err(bad(Key::SecondTooMany));
    }
    if !list.is_empty() && others(app, owner).await?.is_empty() {
        return Err(Failure(axum::http::StatusCode::CONFLICT, protocol::ErrorCode::Conflict, Key::SecondNobody.into()));
    }
    // One transaction, so a step decided meanwhile reads the old list or the new one, never none.
    let mut w = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *w).await.map_err(anyhow::Error::from)?;
    sqlx::query("DELETE FROM second_rules WHERE bot = ?").bind(bot).execute(&mut *tx).await.map_err(anyhow::Error::from)?;
    for rule in &list {
        sqlx::query("INSERT OR IGNORE INTO second_rules (bot, rule) VALUES (?, ?)").bind(bot).bind(rule).execute(&mut *tx).await.map_err(anyhow::Error::from)?;
    }
    crate::bot_versions::keep(&mut tx, bot).await?;
    tx.commit().await.map_err(anyhow::Error::from)?;
    drop(w);
    // A bot with full access gets or loses its gate as its agents start again.
    for chat in app.hub.bot_chats(bot).await? {
        if let Some(row) = app.hub.chat(&chat).await? {
            app.runners.reload(&row).await;
        }
    }
    listed(app, bot, owner).await
}

async fn listed(app: &App, bot: &str, owner: &str) -> Result<SecondRules, Failure> {
    let people = others(app, owner).await?;
    Ok(SecondRules { rules: rules(app, bot).await?, approvers: people })
}

/// What a step that needs a second yes is, for the person who gives it.
pub struct Asked<'a> {
    pub bot: &'a str,
    pub bot_name: &'a str,
    pub chat: &'a str,
    pub rule: &'a str,
    pub what: &'a str,
    pub detail: Option<&'a str>,
    /// Who gave the first yes.
    pub first: &'a Person,
}

/// Waits for another manager's answer to a step the first person allowed: their yes, or None for a no or no answer.
pub async fn ask(app: &App, asked: Asked<'_>) -> anyhow::Result<Result<Person, Option<Person>>> {
    let people = others(app, &asked.first.id).await?;
    if people.is_empty() {
        return Ok(Err(None));
    }
    let id = uuid::Uuid::new_v4().to_string();
    let now = crate::now_ms();
    {
        let mut w = app.hub.writer().await;
        sqlx::query("DELETE FROM second_yeses WHERE asked_at < ?").bind(now - KEEP_MS).execute(&mut *w).await?;
        // A line left waiting when the server stopped waits for nobody.
        let gone = i64::try_from(app.config.card_waits.second.as_millis()).unwrap_or(i64::MAX);
        sqlx::query("UPDATE second_yeses SET state = 'expired' WHERE state = 'waiting' AND asked_at < ?").bind(now.saturating_sub(gone)).execute(&mut *w).await?;
    }
    sqlx::query(
        "INSERT INTO second_yeses (id, bot, bot_name, chat, rule, what, detail, first_by, first_name, asked_at, state)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'waiting')",
    )
    .bind(&id)
    .bind(asked.bot)
    .bind(asked.bot_name)
    .bind(asked.chat)
    .bind(asked.rule)
    .bind(asked.what)
    .bind(asked.detail)
    .bind(&asked.first.id)
    .bind(&asked.first.name)
    .bind(now)
    .execute(&mut *app.hub.writer().await)
    .await?;
    // Waited on only once its line is written: a line that could not be written leaves nothing waiting.
    let (tx, rx) = oneshot::channel();
    WAITING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(id.clone(), (asked.chat.to_owned(), tx));
    for p in &people {
        let locale = app.locale_of(&p.id);
        let title = Text::with(Key::SecondPushTitle, [("name", asked.first.name.clone())]).render(locale);
        let body = Text::with(Key::SecondPushBody, [("bot", asked.bot_name.to_owned()), ("what", asked.what.to_owned())]).render(locale);
        crate::push::needs_you(app, &p.id, Some((protocol::NoticeKind::Approval, asked.bot)), &title, &body).await;
    }
    let answer = tokio::time::timeout(app.config.card_waits.second, rx).await;
    WAITING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&id);
    let (state, out) = match answer {
        Ok(Ok((true, by))) => ("allowed", Ok(by)),
        Ok(Ok((false, by))) => ("refused", Err(Some(by))),
        // Nobody answered, or the server is stopping.
        _ => ("expired", Err(None)),
    };
    let by = match &out {
        Ok(p) | Err(Some(p)) => Some(p.id.clone()),
        Err(None) => None,
    };
    sqlx::query("UPDATE second_yeses SET state = ?, by_person = ?, decided_at = ? WHERE id = ? AND state = 'waiting'")
        .bind(state)
        .bind(by)
        .bind(crate::now_ms())
        .bind(&id)
        .execute(&mut *app.hub.writer().await)
        .await?;
    Ok(out)
}

/// The steps waiting for a second yes that `person` may give, oldest first.
pub async fn waiting_for(app: &App, person: &str, role: protocol::account::Role) -> anyhow::Result<Vec<SecondYes>> {
    if !matches!(role, protocol::account::Role::Owner | protocol::account::Role::Admin) {
        return Ok(Vec::new());
    }
    let ids: Vec<String> = WAITING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).keys().cloned().collect();
    let rows = sqlx::query(
        "SELECT id, bot, bot_name, rule, what, detail, first_name, asked_at FROM second_yeses
         WHERE state = 'waiting' AND first_by != ? ORDER BY asked_at",
    )
    .bind(person)
    .fetch_all(&app.hub.read)
    .await?;
    // A row of a turn this process no longer waits on (the server restarted) waits for nobody.
    Ok(rows
        .iter()
        .filter(|r| ids.contains(&r.get::<String, _>(0)))
        .map(|r| SecondYes {
            id: r.get(0),
            bot: r.get(1),
            bot_name: r.get(2),
            rule: r.get(3),
            what: r.get(4),
            detail: r.get(5),
            first_name: r.get(6),
            asked_at: r.get(7),
        })
        .collect())
}

/// Whether a chat's turn waits for a second yes: no hang, however long it is quiet.
pub fn waits(chat: &str) -> bool {
    WAITING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).values().any(|(c, _)| c == chat)
}

/// Lets go of what a chat's turn waits for, as it stops: the step is refused, and nobody is asked any more.
pub async fn stop_chat(app: &App, chat: &str) {
    let ids: Vec<String> = {
        let mut map = WAITING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let ids: Vec<String> = map.iter().filter(|(_, (c, _))| c == chat).map(|(id, _)| id.clone()).collect();
        for id in &ids {
            map.remove(id);
        }
        ids
    };
    for id in ids {
        let result = sqlx::query("UPDATE second_yeses SET state = 'stopped', decided_at = ? WHERE id = ? AND state = 'waiting'")
            .bind(crate::now_ms())
            .bind(&id)
            .execute(&mut *app.hub.writer().await)
            .await;
        if let Err(e) = result {
            tracing::warn!(chat, "cannot note a stopped second yes: {e}");
        }
    }
}

/// Hands a manager's answer to the waiting step. The first yes's own person cannot give the second.
async fn answer(app: &App, caller: &crate::access::Caller, id: &str, allow: bool) -> Result<(), Failure> {
    managers_only(caller)?;
    let row: Option<String> = sqlx::query_scalar("SELECT first_by FROM second_yeses WHERE id = ? AND state = 'waiting'").bind(id).fetch_optional(&app.hub.read).await.map_err(anyhow::Error::from)?;
    let Some(first) = row else {
        return Err(Failure(axum::http::StatusCode::NOT_FOUND, protocol::ErrorCode::NotFound, Key::SecondGone.into()));
    };
    if first == caller.person.id {
        return Err(Failure(axum::http::StatusCode::FORBIDDEN, protocol::ErrorCode::Forbidden, Key::SecondSamePerson.into()));
    }
    let Some((_, tx)) = WAITING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(id) else {
        return Err(Failure(axum::http::StatusCode::NOT_FOUND, protocol::ErrorCode::NotFound, Key::SecondGone.into()));
    };
    let _ = tx.send((allow, caller.person.clone()));
    Ok(())
}

fn managers_only(caller: &crate::access::Caller) -> Result<(), Failure> {
    if matches!(caller.role, protocol::account::Role::Owner | protocol::account::Role::Admin) {
        Ok(())
    } else {
        Err(Failure(axum::http::StatusCode::FORBIDDEN, protocol::ErrorCode::Forbidden, Key::SettingsManagersOnly.into()))
    }
}

// ---- Routes ---------------------------------------------------------------------------------------------------

type State = axum::extract::State<Arc<App>>;
type Me = axum::Extension<Person>;
type CallerOf = axum::Extension<crate::access::Caller>;

/// `GET /api/bots/{bot}/second-rules`: the bot's list, and who could give the second yes.
pub async fn get_rules(axum::extract::State(app): State, axum::Extension(me): Me, axum::extract::Path(bot): axum::extract::Path<String>) -> Result<axum::Json<SecondRules>, Failure> {
    own_bot(&app, &me, &bot).await?;
    Ok(axum::Json(listed(&app, &bot, &me.id).await?))
}

/// `PUT /api/bots/{bot}/second-rules`.
pub async fn put_rules(
    axum::extract::State(app): State,
    axum::Extension(me): Me,
    axum::extract::Path(bot): axum::extract::Path<String>,
    given: crate::api::Body<protocol::PutSecondRules>,
) -> Result<axum::Json<SecondRules>, Failure> {
    let given = crate::api::body(given)?;
    own_bot(&app, &me, &bot).await?;
    Ok(axum::Json(crate::bot_versions::by(crate::bot_versions::By::person(&me.id), set_rules(&app, &bot, &me.id, &given.rules)).await?))
}

/// `GET /api/second-yes`: the steps waiting for the caller's second yes.
pub async fn get_waiting(axum::extract::State(app): State, axum::Extension(caller): CallerOf) -> Result<axum::Json<Vec<SecondYes>>, Failure> {
    Ok(axum::Json(waiting_for(&app, &caller.person.id, caller.role).await?))
}

/// `POST /api/second-yes/{id}`: the caller's answer.
pub async fn post_answer(
    axum::extract::State(app): State,
    axum::Extension(caller): CallerOf,
    axum::extract::Path(id): axum::extract::Path<String>,
    given: crate::api::Body<protocol::SecondAnswer>,
) -> Result<axum::http::StatusCode, Failure> {
    let given = crate::api::body(given)?;
    answer(&app, &caller, &id, given.allow).await?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}
