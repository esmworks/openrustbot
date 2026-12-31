//! The versions of what a bot does and may do: its instructions and description, its gates (what it asks about,
//! what it is never let do, what needs a second yes) and whom it hands work to. Each change keeps the whole of it, in
//! the transaction that makes the change, so a text replaced by mistake is not gone and what differs can be read.
//!
//! The change itself says who made it: whoever starts one does so within [`by`], and [`keep`], called where the
//! tables are written, reads it there. So a new way to change a bot is kept too, at worst without its author.
//!
//! A version is brought back by a person on the bot's page, never by a bot's own tool, through the checks a change by
//! hand goes through ([`restore`]). Bringing one back is a change like any other and makes a version of its own.

use crate::App;
use crate::access::Caller;
use crate::api::{Body, Failure, body, usable_bot, who_is};
use crate::hub::Use;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use i18n::Key;
use protocol::{Bot, BotVersion, BotVersionContent, BotVersionWhole, BotVersions, Delegation, ErrorCode, Person, RestoreBotVersion, UpdateBot};
use sqlx::{Row, SqliteConnection};
use std::sync::Arc;

/// The most versions kept of one bot, as its instructions may be long, and how long one is kept once another took its
/// place. The newest stays however old it is: it is what the next change is compared with.
const MOST: i64 = 50;
const KEEP_MS: i64 = 90 * 86_400_000;
/// Within this long, what one team file or one restore writes in several steps is one version.
const ONE_CHANGE_MS: i64 = 60_000;
const PREVIEW: usize = 160;

/// Who makes the change under way, and where it comes from.
#[derive(Debug, Clone, Default)]
pub struct By {
    kind: &'static str,
    person: Option<String>,
    source: Option<String>,
    /// The version the change was decided on; when the bot has a newer one the change is not made ([`Moved`]).
    onto: Option<String>,
}

impl By {
    pub fn person(id: &str) -> Self {
        By { kind: "person", person: Some(id.to_owned()), ..Default::default() }
    }

    /// A bot's tool, in the chat of `person`.
    pub fn bot(person: &str) -> Self {
        By { kind: "bot", ..By::person(person) }
    }

    /// Not made when the bot has a newer version than `version` by then.
    pub(crate) fn onto(self, version: Option<String>) -> Self {
        By { onto: version, ..self }
    }

    pub fn document(person: &str, url: &str) -> Self {
        By { kind: "document", source: Some(url.to_owned()), ..By::person(person) }
    }

    pub fn team(person: &str, name: &str) -> Self {
        By { kind: "team", source: Some(name.to_owned()), ..By::person(person) }
    }

    fn restored(person: &str, made: i64, onto: &str) -> Self {
        By { kind: "restored", source: Some(made.to_string()), onto: Some(onto.to_owned()), ..By::person(person) }
    }

    /// Whether the change writes a bot in several steps that are one to the person.
    fn in_steps(&self) -> bool {
        matches!(self.kind, "team" | "restored")
    }
}

tokio::task_local! {
    static BY: By;
}

/// Runs `change`, whose changes to bots are made by `who`.
pub async fn by<T>(who: By, change: impl Future<Output = T>) -> T {
    BY.scope(who, change).await
}

/// The bot changed since the version its change was decided on.
#[derive(Debug)]
pub struct Moved;

impl std::fmt::Display for Moved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the bot changed since")
    }
}

impl std::error::Error for Moved {}

/// The bot's newest version.
pub(crate) async fn newest(app: &App, bot: &str) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar("SELECT id FROM bot_versions WHERE bot = ? ORDER BY n DESC LIMIT 1").bind(bot).fetch_optional(&app.hub.read).await?)
}

/// Refuses the change under way when it was decided on a version that is no longer the newest. Called in the
/// transaction that makes it, before anything is written.
pub(crate) async fn check(conn: &mut SqliteConnection, bot: &str) -> anyhow::Result<()> {
    let Some(onto) = BY.try_with(|b| b.onto.clone()).ok().flatten() else { return Ok(()) };
    let newest: Option<String> = sqlx::query_scalar("SELECT id FROM bot_versions WHERE bot = ? ORDER BY n DESC LIMIT 1").bind(bot).fetch_optional(&mut *conn).await?;
    anyhow::ensure!(newest.is_none_or(|n| n == onto), Moved);
    Ok(())
}

/// The bot as it is now, as far as a version holds it.
async fn now(conn: &mut SqliteConnection, bot: &str) -> anyhow::Result<Option<BotVersionContent>> {
    let Some(r) = sqlx::query("SELECT description, instructions, instructions_url, approval, reviewer FROM bots WHERE id = ?").bind(bot).fetch_optional(&mut *conn).await? else {
        return Ok(None);
    };
    let some = |i: usize| r.get::<Option<String>, _>(i).filter(|v| !v.is_empty());
    let mut rules: [Vec<String>; 3] = Default::default();
    for (kind, list) in ["allow", "ask", "block"].into_iter().zip(&mut rules) {
        *list = sqlx::query_scalar("SELECT pattern FROM approval_rules WHERE bot = ? AND kind = ? ORDER BY position, rowid").bind(bot).bind(kind).fetch_all(&mut *conn).await?;
    }
    let [allow_rules, ask_rules, block_rules] = rules;
    let delegation: Option<String> = sqlx::query_scalar("SELECT rule FROM bot_delegation WHERE bot = ?").bind(bot).fetch_optional(&mut *conn).await?;
    Ok(Some(BotVersionContent {
        description: some(0),
        instructions: some(1),
        instructions_url: some(2),
        // Kept as `full` or as nothing, which is the same.
        approval: some(3).filter(|a| a != "full"),
        reviewer: some(4),
        allow_rules,
        ask_rules,
        block_rules,
        second_yes: sqlx::query_scalar("SELECT rule FROM second_rules WHERE bot = ? ORDER BY rowid").bind(bot).fetch_all(&mut *conn).await?,
        delegation: delegation.map(|d| serde_json::from_str::<Delegation>(&d)).transpose()?.unwrap_or_default(),
    }))
}

/// The names of the fields that differ.
fn differ(a: &BotVersionContent, b: &BotVersionContent) -> Vec<&'static str> {
    [
        ("description", a.description != b.description),
        ("instructions", a.instructions != b.instructions),
        ("instructionsUrl", a.instructions_url != b.instructions_url),
        ("approval", a.approval != b.approval),
        ("reviewer", a.reviewer != b.reviewer),
        ("allowRules", a.allow_rules != b.allow_rules),
        ("askRules", a.ask_rules != b.ask_rules),
        ("blockRules", a.block_rules != b.block_rules),
        ("secondYes", a.second_yes != b.second_yes),
        ("delegation", a.delegation != b.delegation),
    ]
    .into_iter()
    .filter(|(_, d)| *d)
    .map(|(f, _)| f)
    .collect()
}

/// Whether the field is one only the bot's owner may change.
fn owners(field: &str) -> bool {
    !matches!(field, "description" | "instructions")
}

/// Keeps the bot as a change just left it, when it left it different. Called in the change's transaction.
pub(crate) async fn keep(conn: &mut SqliteConnection, bot: &str) -> anyhow::Result<()> {
    let Some(content) = now(conn, bot).await? else { return Ok(()) };
    let who = BY.try_with(Clone::clone).unwrap_or(By { kind: "server", ..Default::default() });
    let at = crate::now_ms();
    let last = sqlx::query("SELECT id, at, by, person, source, content FROM bot_versions WHERE bot = ? ORDER BY n DESC LIMIT 2").bind(bot).fetch_all(&mut *conn).await?;
    let read = |i: usize| last.get(i).map(|r| serde_json::from_str::<BotVersionContent>(r.get("content"))).transpose();
    let before = read(0)?;
    if before.as_ref() == Some(&content) {
        return Ok(());
    }
    let text = serde_json::to_string(&content)?;
    let same_change = |r: &sqlx::sqlite::SqliteRow| {
        who.in_steps() && r.get::<&str, _>("by") == who.kind && r.get::<Option<String>, _>("person") == who.person && r.get::<Option<String>, _>("source") == who.source && at - r.get::<i64, _>("at") < ONE_CHANGE_MS
    };
    if let Some(step) = last.first().filter(|r| same_change(r)) {
        let fields = read(1)?.map(|b| differ(&b, &content)).unwrap_or_default();
        sqlx::query("UPDATE bot_versions SET content = ?, fields = ? WHERE id = ?")
            .bind(text)
            .bind(serde_json::to_string(&fields)?)
            .bind(step.get::<&str, _>("id"))
            .execute(&mut *conn)
            .await?;
        return Ok(());
    }
    let fields = before.map(|b| differ(&b, &content)).unwrap_or_default();
    sqlx::query("INSERT INTO bot_versions (id, bot, at, by, person, source, fields, content) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(crate::new_id())
        .bind(bot)
        .bind(at)
        .bind(who.kind)
        .bind(&who.person)
        .bind(&who.source)
        .bind(serde_json::to_string(&fields)?)
        .bind(text)
        .execute(&mut *conn)
        .await?;
    // A version is as old as the change that replaced it, so what a bot did for months can still be brought back after
    // a change today.
    sqlx::query(
        "DELETE FROM bot_versions WHERE bot = ?1 AND (n NOT IN (SELECT n FROM bot_versions WHERE bot = ?1 ORDER BY n DESC LIMIT ?2)
            OR EXISTS (SELECT 1 FROM bot_versions next WHERE next.bot = ?1 AND next.n > bot_versions.n AND next.at < ?3))",
    )
    .bind(bot)
    .bind(MOST)
    .bind(at - KEEP_MS)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Keeps every bot that has no version yet as it is: those made before versions were kept, whose next change would
/// otherwise have nothing before it.
pub(crate) async fn start(hub: &crate::hub::Hub) -> anyhow::Result<()> {
    let mut w = hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *w).await?;
    let bots: Vec<String> = sqlx::query_scalar("SELECT id FROM bots WHERE id NOT IN (SELECT bot FROM bot_versions)").fetch_all(&mut *tx).await?;
    for bot in bots {
        keep(&mut tx, &bot).await?;
    }
    tx.commit().await?;
    Ok(())
}

const COLUMNS: &str = "v.id, v.at, v.by, p.name AS who, v.source, v.fields, v.content FROM bot_versions v LEFT JOIN people p ON p.id = v.person";

fn from_row(r: &sqlx::sqlite::SqliteRow) -> anyhow::Result<(BotVersion, BotVersionContent)> {
    let content: BotVersionContent = serde_json::from_str(r.get("content"))?;
    let preview = content.instructions.as_deref().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(PREVIEW).collect();
    let version = BotVersion { id: r.get("id"), at: r.get("at"), by: r.get("by"), who: r.get("who"), source: r.get("source"), fields: serde_json::from_str(r.get("fields"))?, preview };
    Ok((version, content))
}

fn owns(me: &Person, bot: &Bot) -> bool {
    bot.owner.as_deref() == Some(me.id.as_str())
}

/// What someone who may edit the bot but does not own it is told: the second yeses and the handover are read by the
/// owner alone elsewhere too.
fn told(content: BotVersionContent, owner: bool) -> BotVersionContent {
    if owner { content } else { BotVersionContent { second_yes: vec![], delegation: Delegation::default(), ..content } }
}

fn gone() -> Failure {
    Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchBotVersion.into())
}

fn moved() -> Failure {
    Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::BotChangedSince.into())
}

/// A change's failure, a bot that changed meanwhile being the person's to look at again.
pub(crate) fn failed(e: anyhow::Error) -> Failure {
    if e.is::<Moved>() { moved() } else { e.into() }
}

async fn list(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<BotVersions>, Failure> {
    let bot = usable_bot(&app, &me, &bot, Use::Edit).await?;
    let rows = sqlx::query(&format!("SELECT {COLUMNS} WHERE v.bot = ? ORDER BY v.n DESC")).bind(&bot.id).fetch_all(&app.hub.read).await.map_err(anyhow::Error::from)?;
    let versions = rows.iter().map(|r| from_row(r).map(|(v, _)| v)).collect::<anyhow::Result<_>>()?;
    Ok(Json(BotVersions { versions }))
}

/// The version `id` of the bot, and what the one before it held.
async fn whole(app: &App, bot: &str, id: &str) -> Result<BotVersionWhole, Failure> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} WHERE v.bot = ?1 AND v.n <= (SELECT n FROM bot_versions WHERE bot = ?1 AND id = ?2) ORDER BY v.n DESC LIMIT 2"))
        .bind(bot)
        .bind(id)
        .fetch_all(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    let (version, content) = from_row(rows.first().ok_or_else(gone)?)?;
    let before = rows.get(1).map(from_row).transpose()?.map(|(_, c)| c);
    Ok(BotVersionWhole { version, content, before })
}

async fn one(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path((bot, id)): Path<(String, String)>) -> Result<Json<BotVersionWhole>, Failure> {
    let bot = usable_bot(&app, &me, &bot, Use::Edit).await?;
    let w = whole(&app, &bot.id, &id).await?;
    let owner = owns(&me, &bot);
    Ok(Json(BotVersionWhole { version: w.version, content: told(w.content, owner), before: w.before.map(|b| told(b, owner)) }))
}

async fn restore_route(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path((bot, id)): Path<(String, String)>,
    b: Body<RestoreBotVersion>,
) -> Result<Json<Bot>, Failure> {
    let given = body(b)?;
    let bot = usable_bot(&app, &me, &bot, Use::Edit).await?;
    let version = whole(&app, &bot.id, &id).await?;
    let who = By::restored(&me.id, version.version.at, &given.current);
    // On its own task: an app that goes away does not leave the bot half brought back.
    let done = tokio::spawn(async move { Box::pin(by(who, restore(&app, &me, &caller, &bot, version.content))).await }).await.map_err(anyhow::Error::from)??;
    Ok(Json(done))
}

/// Gives the bot back what `to` holds. What could be refused is looked at before anything is written.
async fn restore(app: &App, me: &Person, caller: &Caller, bot: &Bot, mut to: BotVersionContent) -> Result<Bot, Failure> {
    let have = {
        let mut conn = app.hub.read.acquire().await.map_err(anyhow::Error::from)?;
        check(&mut conn, &bot.id).await.map_err(failed)?;
        now(&mut conn, &bot.id).await?.ok_or_else(gone)?
    };
    let differing = differ(&have, &to);
    if differing.is_empty() {
        return Ok(crate::api::seen_by(me, bot.clone()));
    }
    if !owns(me, bot) && differing.iter().any(|f| owners(f)) {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::BotVersionOwnerOnly.into()));
    }
    let has = |field: &str| differing.contains(&field);
    if has("secondYes") && !to.second_yes.is_empty() && !crate::second_yes::possible(app, &me.id).await? {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::SecondNobody.into()));
    }
    // A bot deleted since is no longer named; the limit stays, so nothing opens by a deletion.
    let theirs: Vec<String> = app.hub.bots(&me.id).await?.into_iter().map(|b| b.id).collect();
    to.delegation.to.retain(|t| t.bot.as_ref().is_none_or(|id| theirs.contains(id)));
    to.delegation.escalate = to.delegation.escalate.filter(|e| theirs.contains(&e.bot));

    let or_empty = |v: &Option<String>| Some(v.clone().unwrap_or_default());
    // Words that came from a document go back with its address, which a change by hand cannot do.
    let from_document = to.instructions_url.is_some() && (has("instructions") || has("instructionsUrl"));
    let change = UpdateBot {
        description: has("description").then(|| or_empty(&to.description)).flatten(),
        instructions: (has("instructions") && !from_document).then(|| or_empty(&to.instructions)).flatten(),
        instructions_url: (has("instructionsUrl") && !from_document).then(String::new),
        approval: has("approval").then(|| to.approval.clone().unwrap_or_else(|| "full".into())),
        reviewer: has("reviewer").then(|| or_empty(&to.reviewer)).flatten(),
        allow_rules: has("allowRules").then(|| to.allow_rules.clone()),
        ask_rules: has("askRules").then(|| to.ask_rules.clone()),
        block_rules: has("blockRules").then(|| to.block_rules.clone()),
        ..Default::default()
    };
    // Always made, though it may change nothing: what follows goes on from the version it was found on.
    let mut updated = crate::api::change_bot(app, me, caller, &bot.id, change).await?;
    let mut steps = BY.try_with(Clone::clone).unwrap_or_default();
    steps.onto = None;
    by(steps, async {
        if from_document {
            let (url, text) = (to.instructions_url.as_deref().unwrap_or_default(), to.instructions.as_deref().unwrap_or_default());
            updated = crate::instructions_doc::put_back(app, &bot.id, url, text).await?;
        }
        if has("secondYes") {
            crate::second_yes::set_rules(app, &bot.id, &me.id, &to.second_yes).await?;
        }
        if has("delegation") {
            crate::delegation::save(app, me, bot, to.delegation).await?;
        }
        Ok::<_, Failure>(())
    })
    .await?;
    let fields: Vec<String> = differing.iter().map(|f| (*f).to_owned()).collect();
    crate::access_log::record(app, Some(&who_is(me)), "bot.restored", &bot.id, Some(&bot.name), &fields).await;
    Ok(crate::api::seen_by(me, updated))
}

pub fn routes() -> axum::Router<Arc<App>> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/api/bots/{bot}/versions", get(list))
        .route("/api/bots/{bot}/versions/{id}", get(one))
        .route("/api/bots/{bot}/versions/{id}/restore", post(restore_route))
}
