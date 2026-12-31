//! What happened to a bot's skills: each change the server made to one, with its text before and after and who made
//! it, so a person can read what a skill said and take a change back, as with notes (`note_history.rs`).
//!
//! A bot can also change the file of a skill itself. The server is not told, so it compares the file with what the
//! last entry left when it writes the skill, starts the bot's agent or lists the changes, and writes down what it finds.
//! A skill with no entry yet has nothing to compare with. Entries older than [`KEEP_MS`] go.

use crate::App;
use crate::access::Caller;
use crate::api::{Body, Failure, body, usable_bot};
use crate::hub::Use;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use i18n::Key;
use protocol::{ErrorCode, RestoreSkill, SkillChange, SkillHistory};
use sqlx::{Row, SqliteConnection};
use std::collections::HashMap;
use std::sync::Arc;

pub const KEEP_MS: i64 = 90 * 86_400_000;
/// The most entries kept of one bot; a skill's text may be long.
const MOST: i64 = 300;
/// The most entries listed at once, newest first, and what of a text is listed.
const LISTED: i64 = 100;
const WORDS: usize = 1500;

/// Who made a change.
#[derive(Debug, Clone, Copy)]
pub enum By<'a> {
    Person(&'a str),
    Bot,
    /// A skill given to every bot was given, changed or taken back.
    Shared,
    /// The file was found changed: by the bot, or by hand.
    Outside,
}

impl By<'_> {
    fn word(self) -> &'static str {
        match self {
            Self::Person(_) => "person",
            Self::Bot => "bot",
            Self::Shared => "shared",
            Self::Outside => "outside",
        }
    }
}

/// One skill's `SKILL.md` before and after a change; none where there was none.
#[derive(Debug, Clone, Default)]
pub struct Change {
    pub name: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

async fn insert(conn: &mut SqliteConnection, bot: &str, change: &Change, by: By<'_>, at: i64) -> sqlx::Result<()> {
    if change.before == change.after {
        return Ok(());
    }
    sqlx::query("INSERT INTO skill_history (id, bot, name, before, after, by, person, at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(crate::new_id())
        .bind(bot)
        .bind(&change.name)
        .bind(&change.before)
        .bind(&change.after)
        .bind(by.word())
        .bind(if let By::Person(id) = by { Some(id) } else { None })
        .bind(at)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// What the last entry of a skill left; the outer none when it has no entry.
async fn left(conn: &mut SqliteConnection, bot: &str, name: &str) -> sqlx::Result<Option<Option<String>>> {
    sqlx::query_scalar("SELECT after FROM skill_history WHERE bot = ? AND name = ? ORDER BY at DESC, rowid DESC LIMIT 1").bind(bot).bind(name).fetch_optional(&mut *conn).await
}

/// Writes down changes to `bot`'s skills. A skill whose file was not what its last entry left was changed outside in
/// between, which gets an entry of its own first.
pub async fn record(app: &App, bot: &str, changes: &[Change], by: By<'_>) -> anyhow::Result<()> {
    if changes.iter().all(|c| c.before == c.after) {
        return Ok(());
    }
    let now = crate::now_ms();
    let mut w = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *w).await?;
    for change in changes {
        if let Some(last) = left(&mut tx, bot, &change.name).await? {
            insert(&mut tx, bot, &Change { name: change.name.clone(), before: last, after: change.before.clone() }, By::Outside, now).await?;
        }
        insert(&mut tx, bot, change, by, now).await?;
    }
    sqlx::query("DELETE FROM skill_history WHERE at < ? OR bot = ?2 AND rowid NOT IN (SELECT rowid FROM skill_history WHERE bot = ?2 ORDER BY at DESC, rowid DESC LIMIT ?3)")
        .bind(now - KEEP_MS)
        .bind(bot)
        .bind(MOST)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// [`record`] after a change that stands either way.
pub async fn record_or_log(app: &App, bot: &str, changes: &[Change], by: By<'_>) {
    if let Err(e) = record(app, bot, changes, by).await {
        tracing::warn!(bot, "a change to a skill was not written down: {e:#}");
    }
}

/// Writes down what changed in the files of skills that have entries, since those entries.
pub async fn look(app: &App, bot: &str) {
    if let Err(e) = look_at(app, bot).await {
        tracing::warn!(bot, "cannot see whether the bot's skills changed: {e:#}");
    }
}

async fn look_at(app: &App, bot: &str) -> anyhow::Result<()> {
    // SQLite takes the bare `after` from the row that holds the maximum.
    let rows: Vec<(String, Option<String>, i64)> =
        sqlx::query_as("SELECT name, after, MAX(rowid) FROM skill_history WHERE bot = ? GROUP BY name").bind(bot).fetch_all(&app.hub.read).await?;
    if rows.is_empty() {
        return Ok(());
    }
    let (data, id) = (app.config.data_dir.clone(), bot.to_owned());
    let found = tokio::task::spawn_blocking(move || {
        crate::skills::alone(|| {
            rows.into_iter()
                .filter_map(|(name, last, _)| {
                    let [now, _] = crate::skills::raw(&data, &id, &name).ok()?;
                    (now != last).then_some(Change { name, before: last, after: now })
                })
                .collect::<Vec<_>>()
        })
    })
    .await?;
    if found.is_empty() {
        return Ok(());
    }
    let now = crate::now_ms();
    let mut w = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *w).await?;
    for change in &found {
        // Written down meanwhile by the change itself.
        if left(&mut tx, bot, &change.name).await? == Some(change.before.clone()) {
            insert(&mut tx, bot, change, By::Outside, now).await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

/// Writes a skill into the bot's folder and writes the change down.
pub async fn put(app: &App, bot: &str, name: &str, description: &str, body: &str, by: By<'_>) -> anyhow::Result<()> {
    let (data, id, n, text) = (app.config.data_dir.clone(), bot.to_owned(), name.to_owned(), crate::skills::text(name, description, body));
    let after = text.clone();
    let before = tokio::task::spawn_blocking(move || {
        crate::skills::alone(|| {
            let [before, _] = crate::skills::raw(&data, &id, &n)?;
            crate::skills::put_raw(&data, &id, &n, &text).map(|()| before)
        })
    })
    .await??;
    record_or_log(app, bot, &[Change { name: name.to_owned(), before, after: Some(after) }], by).await;
    Ok(())
}

/// Deletes a skill of the bot's own, with its folder, and writes the change down; whether there was one.
pub async fn remove(app: &App, bot: &str, name: &str, by: By<'_>) -> anyhow::Result<bool> {
    if crate::skills::folder_name(name).as_deref() != Some(name) {
        return Ok(false);
    }
    let (data, id, n) = (app.config.data_dir.clone(), bot.to_owned(), name.to_owned());
    let (before, found) = tokio::task::spawn_blocking(move || {
        crate::skills::alone(|| {
            let [before, _] = crate::skills::raw(&data, &id, &n)?;
            crate::skills::remove_folder(&data, &id, &n).map(|found| (before, found))
        })
    })
    .await??;
    record_or_log(app, bot, &[Change { name: name.to_owned(), before, after: None }], by).await;
    Ok(found)
}

fn words(text: Option<String>) -> Option<String> {
    let (_, description, body) = crate::skills::parse(text.as_deref()?).unwrap_or_else(|| (String::new(), String::new(), text.clone().unwrap_or_default()));
    let whole = if description.is_empty() { body } else { format!("{description}\n\n{body}") };
    Some(whole.chars().take(WORDS).collect())
}

/// The latest changes to the skills of `bots`, each saying whether it can be taken back now: the skill still says what
/// it said after it.
pub async fn list(app: &App, me: &str, bots: &[String]) -> anyhow::Result<Vec<SkillChange>> {
    for bot in bots {
        look(app, bot).await;
    }
    let rows = sqlx::query(
        "SELECT h.id, h.bot, h.name, h.before, h.after, h.by, h.person, h.at, p.name AS who,
                h.rowid = (SELECT l.rowid FROM skill_history l WHERE l.bot = h.bot AND l.name = h.name ORDER BY l.at DESC, l.rowid DESC LIMIT 1) AS last
           FROM skill_history h LEFT JOIN people p ON p.id = h.person
          WHERE h.bot IN (SELECT value FROM json_each(?)) ORDER BY h.at DESC, h.rowid DESC LIMIT ?",
    )
    .bind(serde_json::to_string(bots)?)
    .bind(LISTED)
    .fetch_all(&app.hub.read)
    .await?;
    let mut out = vec![];
    let mut now: HashMap<(String, String), Option<String>> = HashMap::new();
    for r in rows.iter().filter(|r| r.get::<bool, _>("last")) {
        now.insert((r.get("bot"), r.get("name")), r.get("after"));
    }
    for r in &rows {
        let (bot, name): (String, String) = (r.get("bot"), r.get("name"));
        let after: Option<String> = r.get("after");
        // What the last entry left is what the file says, as they were just compared; an older change can be taken back
        // when the skill came to say the same again. The last entry of a skill is newer, so it is in the list as well.
        let restorable = now.get(&(bot.clone(), name.clone())).is_some_and(|n| *n == after);
        let person: Option<String> = r.get("person");
        out.push(SkillChange {
            id: r.get("id"),
            restorable: restorable && !crate::skill_layers::locked(app, &bot, &name).await?,
            bot,
            name,
            before: words(r.get("before")),
            after: words(after),
            by: r.get("by"),
            who: if person.as_deref() == Some(me) { None } else { r.get("who") },
            at: r.get("at"),
        });
    }
    Ok(out)
}

/// `GET /api/bots/{bot}/skill-history`: for those who may change the bot, as it holds what its skills say.
pub async fn list_route(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>, Path(bot): Path<String>) -> Result<Json<SkillHistory>, Failure> {
    let bot = usable_bot(&app, &caller.person, &bot, Use::Edit).await?;
    Ok(Json(SkillHistory { changes: list(&app, &caller.person.id, &[bot.id]).await? }))
}

/// `POST /api/bots/{bot}/skills/{name}/restore`: takes a change back, when nothing changed the skill since. The skill
/// says again what it did before it, or goes when there was none.
pub async fn restore_route(
    State(app): State<Arc<App>>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path((bot, name)): Path<(String, String)>,
    b: Body<RestoreSkill>,
) -> Result<StatusCode, Failure> {
    let change = body(b)?.change;
    let bot = usable_bot(&app, &caller.person, &bot, Use::Edit).await?;
    let row: Option<(Option<String>, Option<String>)> = sqlx::query_as("SELECT before, after FROM skill_history WHERE id = ? AND bot = ? AND name = ?")
        .bind(&change)
        .bind(&bot.id)
        .bind(&name)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    let Some((before, after)) = row else { return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchSkill.into())) };
    if crate::skill_layers::locked(&app, &bot.id, &name).await? {
        return Err(crate::skill_layers::is_locked());
    }
    let (data, id, n, back, left) = (app.config.data_dir.clone(), bot.id.clone(), name.clone(), before.clone(), after.clone());
    let done = tokio::task::spawn_blocking(move || {
        crate::skills::alone(|| -> anyhow::Result<bool> {
            let [now, _] = crate::skills::raw(&data, &id, &n)?;
            if now != left {
                return Ok(false);
            }
            match &back {
                Some(text) => crate::skills::put_raw(&data, &id, &n, text)?,
                // What was put beside the skill since is the bot's own.
                None => crate::skills::remove_raw(&data, &id, &n)?,
            }
            Ok(true)
        })
    })
    .await
    .map_err(anyhow::Error::from)??;
    if !done {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::SkillChangedSince.into()));
    }
    if before.is_none() {
        // A skill given to every bot would come back at once: taking back that it came turns it off for this bot.
        crate::skill_layers::turn_off(&app, &bot.id, &name).await?;
    }
    let back_again = before.is_some();
    let target = protocol::CaseTarget { kind: protocol::CaseKind::Skill, of: Some(name.clone()) };
    record_or_log(&app, &bot.id, &[Change { name, before: after, after: before }], By::Person(&caller.person.id)).await;
    crate::skill_layers::settle_or_log(&app, &bot.id).await;
    if back_again {
        crate::behaviour_cases::proposals::in_background(&app, &caller.person.id, &bot, target, None).await;
    }
    Ok(StatusCode::NO_CONTENT)
}
