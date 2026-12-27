//! What goes wrong on the server, kept for its owner. The log holds it all, but nobody reads a log until they already
//! know something is wrong.
//!
//! Each error and warning the server logs, and each panic, is counted with those of its kind: the same module saying
//! the same thing, apart from what differs from one time to the next (an id, a path, why it failed). A line of the code
//! would tell them apart better, but it moves with every version, and every old problem would then come back as new.
//!
//! The owner alone reads them, as the words may name what others did. What looks like a secret is hidden before it is
//! kept. Their phones are told of a new kind, or of one that suddenly comes far more often, and only that there is one:
//! a notice passes through others' servers, so it holds none of the words. Trouble inside a library is kept but never
//! told, as it is mostly a network that came and went.

mod kinds;
mod watch;

use crate::access::Caller;
use crate::api::{Body, Failure, body};
use crate::{App, now_ms};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json, routing};
use i18n::{Key, Text};
use protocol::{ErrorCode, Problem, ProblemLevel, ProblemSwitch, Problems};
use sqlx::{Connection, Row};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};
use watch::Crash;
pub use watch::{Seen, Watch, keep_crashes, watch};

/// This module, whose own failures are logged but not kept.
const OWN: &str = "server::problems";

/// How often what was heard is written down.
const EVERY: std::time::Duration = std::time::Duration::from_secs(30);
/// The most kinds held between two writes, kept in all, and kept from one module; past the last, what comes is counted
/// together, so a message no two of which are alike cannot push the others out.
const HELD: usize = 500;
const KEPT: i64 = 500;
const PER_SOURCE: i64 = 40;
const KEEP_MS: i64 = 30 * DAY_MS;
const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 24 * HOUR_MS;
/// The most kept of the last one's words, in characters.
const SAMPLE: usize = 1500;

/// At most one notice in this long: what comes meanwhile is told with the next.
const TELL_EVERY_MS: i64 = 3 * HOUR_MS;
/// How long after a notice that did not go it is tried again.
const RETRY_MS: i64 = 10 * 60_000;
/// For the first day what comes is taken as known, or the first look would report whatever has always been so.
const LEARN_MS: i64 = DAY_MS;
/// A known kind is told again when it comes this often in an hour, and this many times more than it used to.
const MANY: i64 = 50;
const MORE: i64 = 10;

/// When the server began to keep problems, when the next notice may go, and `off` when the owner wants no notices.
const SINCE: &str = "problems_since";
const NEXT: &str = "problems_next_notice";
const TELLS: &str = "problems_tell";

/// Those of one kind heard since the last write.
struct Heard {
    level: ProblemLevel,
    sample: String,
    version: String,
    count: i64,
    first_at: i64,
    last_at: i64,
}

type Held = HashMap<(String, String), Heard>;

fn hold(held: &mut Held, level: ProblemLevel, source: String, words: &str, sample: String, version: String, at: i64) {
    let key = (source, kinds::kind(words));
    if let Some(h) = held.get_mut(&key) {
        h.count += 1;
        h.last_at = at;
        h.sample = sample;
        if level == ProblemLevel::Error {
            h.level = level;
        }
    } else if held.len() < HELD {
        held.insert(key, Heard { level, sample, version, count: 1, first_at: at, last_at: at });
    }
}

fn hear(held: &mut Held, seen: Seen) {
    let words = crate::redact::redact(&seen.words, &[]);
    // `name=value` each, so a value named as a secret is hidden with the rest.
    let with = crate::redact::redact(&seen.with.join(", "), &[]);
    let sample = if with.is_empty() { words.clone() } else { format!("{words} ({with})") };
    let level = if seen.error { ProblemLevel::Error } else { ProblemLevel::Warning };
    hold(held, level, seen.source, &words, sample.chars().take(SAMPLE).collect(), env!("CARGO_PKG_VERSION").into(), seen.at);
}

fn hear_crash(held: &mut Held, crash: Crash) {
    // Its secrets were hidden before it reached the file.
    let words = crash.words;
    let sample = format!("{}: {words}", crash.place).chars().take(SAMPLE).collect();
    let file = crash.place.rsplit_once(':').map_or(crash.place.as_str(), |(file, _)| file).to_owned();
    hold(held, ProblemLevel::Crash, file, &words, sample, crash.version, crash.at);
}

fn level_name(level: ProblemLevel) -> &'static str {
    match level {
        ProblemLevel::Crash => "crash",
        ProblemLevel::Error => "error",
        ProblemLevel::Warning | ProblemLevel::Unknown => "warning",
    }
}

fn level_of(name: &str) -> ProblemLevel {
    match name {
        "crash" => ProblemLevel::Crash,
        "error" => ProblemLevel::Error,
        _ => ProblemLevel::Warning,
    }
}

/// Whether a problem comes from a library: its module is in none of the server's own crates. A crash counts as the
/// server's own wherever it stopped, as something of the server's stopped with it.
fn outside(level: ProblemLevel, source: &str) -> bool {
    const OURS: [&str; 7] = ["server", "engine", "relay", "runtimes", "egress", "openrustbot_server", "ticket"];
    level != ProblemLevel::Crash && !OURS.contains(&source.split("::").next().unwrap_or_default())
}

/// Writes down what was heard, and lets go of what is old.
async fn write(app: &App, held: &Held, now: i64) -> anyhow::Result<()> {
    let mut w = app.hub.writer().await;
    let mut tx = Connection::begin(&mut *w).await?;
    for ((source, kind), h) in held {
        let known: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM problems WHERE source = ? AND kind = ?)").bind(source).bind(kind).fetch_one(&mut *tx).await?;
        let full = !known && sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM problems WHERE source = ?").bind(source).fetch_one(&mut *tx).await? >= PER_SOURCE;
        let hour = h.last_at / HOUR_MS;
        sqlx::query(
            "INSERT INTO problems (source, kind, level, sample, version, count, first_at, last_at, hour, hour_count) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?6)
             ON CONFLICT (source, kind) DO UPDATE SET
                level = CASE WHEN excluded.level = 'warning' THEN level ELSE excluded.level END,
                sample = excluded.sample, version = excluded.version, count = count + excluded.count, last_at = excluded.last_at,
                hour_count = CASE WHEN hour = excluded.hour THEN hour_count ELSE 0 END + excluded.hour_count, hour = excluded.hour",
        )
        .bind(source)
        .bind(if full { kinds::OTHER } else { kind })
        .bind(level_name(h.level))
        .bind(&h.sample)
        .bind(&h.version)
        .bind(h.count)
        .bind(h.first_at)
        .bind(h.last_at)
        .bind(hour)
        .execute(&mut *tx)
        .await?;
    }
    if !held.is_empty() {
        // One the owner silenced stays, or it would be told as new when it came again.
        sqlx::query("DELETE FROM problems WHERE muted = 0 AND last_at < ?").bind(now - KEEP_MS).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM problems WHERE id NOT IN (SELECT id FROM problems ORDER BY last_at DESC LIMIT ?)").bind(KEPT).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Sorts what came since the last look: what is new, or suddenly comes far more often, waits to be told (`waiting`), and
/// what is never told is taken as known. Done at every look, as an increase may be over before the next notice may go.
async fn sort(app: &App, now: i64, learning: bool, quiet: bool) -> anyhow::Result<()> {
    let rows = sqlx::query(
        "SELECT id, level, source FROM problems WHERE muted = 0 AND waiting = 0 AND level <> 'warning' AND (told_at IS NULL OR
            (told_at < ?1 AND hour = ?2 AND hour_count >= ?3 AND hour_count >= ?4 * (count - hour_count) / MAX(1, hour - first_at / ?5)))",
    )
    .bind(now - DAY_MS)
    .bind(now / HOUR_MS)
    .bind(MANY)
    .bind(MORE)
    .bind(HOUR_MS)
    .fetch_all(&app.hub.read)
    .await?;
    if rows.is_empty() && !quiet {
        return Ok(());
    }
    let mut w = app.hub.writer().await;
    let mut tx = Connection::begin(&mut *w).await?;
    for r in &rows {
        let (id, level): (i64, _) = (r.get(0), level_of(r.get(1)));
        let known = quiet || outside(level, r.get(2)) || (learning && level != ProblemLevel::Crash);
        let sorted = if known { "UPDATE problems SET told_at = ? WHERE id = ?" } else { "UPDATE problems SET waiting = 1, told_at = COALESCE(told_at, ?) WHERE id = ?" };
        sqlx::query(sorted).bind(now).bind(id).execute(&mut *tx).await?;
    }
    if quiet {
        // What waited when the owner turned the notices off is not told once they are on again.
        sqlx::query("UPDATE problems SET waiting = 0, told_at = ? WHERE waiting = 1").bind(now).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Tells the owner's phones what waits to be told. Returns how many kinds were told, none when it is not yet time or the
/// notice did not go: it is then tried again.
pub async fn tell(app: &App, now: i64) -> anyhow::Result<usize> {
    let time = |v: Option<String>| v.and_then(|v| v.parse::<i64>().ok());
    let since = match time(crate::usage::setting(app, SINCE).await?) {
        Some(since) => since,
        None => {
            crate::usage::set_setting(app, SINCE, Some(now.to_string())).await?;
            now
        }
    };
    let quiet = crate::usage::setting(app, TELLS).await?.as_deref() == Some("off");
    sort(app, now, now - since < LEARN_MS, quiet).await?;
    if quiet || time(crate::usage::setting(app, NEXT).await?).is_some_and(|at| now < at) {
        return Ok(0);
    }
    let waiting: Vec<(i64, String)> = sqlx::query_as("SELECT id, level FROM problems WHERE waiting = 1 AND muted = 0").fetch_all(&app.hub.read).await?;
    if waiting.is_empty() {
        return Ok(0);
    }
    let owner: Option<String> = sqlx::query_scalar("SELECT id FROM people WHERE role = 'owner' AND removed_at IS NULL ORDER BY created_at LIMIT 1").fetch_optional(&app.hub.read).await?;
    if let Some(owner) = owner {
        let crashed = waiting.iter().any(|(_, level)| level_of(level) == ProblemLevel::Crash);
        let body = if crashed { Key::ProblemsPushCrash.into() } else { Text::with(Key::ProblemsPushBody, [("count", waiting.len().to_string())]) };
        if let Err(e) = crate::push::problems(app, &owner, body).await {
            tracing::debug!("a notice of the server's problems did not go: {e}");
            crate::usage::set_setting(app, NEXT, Some((now + RETRY_MS).to_string())).await?;
            return Ok(0);
        }
    }
    crate::usage::set_setting(app, NEXT, Some((now + TELL_EVERY_MS).to_string())).await?;
    let mut w = app.hub.writer().await;
    let mut tx = Connection::begin(&mut *w).await?;
    for (id, _) in &waiting {
        sqlx::query("UPDATE problems SET waiting = 0, told_at = ? WHERE id = ?").bind(now).bind(id).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(waiting.len())
}

/// What was heard and is not yet written down.
#[derive(Default)]
pub struct Unwritten {
    held: Held,
    /// The crashes moved aside are written down, and only their file is still to be deleted.
    crashes_kept: bool,
}

/// Writes down the crashes since the last look and what was heard. What could not be written is held for the next time;
/// trouble with the crashes' file does not keep the rest from being written.
async fn write_down(app: &App, unwritten: &mut Unwritten, now: i64) -> anyhow::Result<()> {
    if !unwritten.crashes_kept {
        match watch::crashes(&app.config.data_dir) {
            Ok(None) => {}
            Ok(Some(crashes)) => {
                let mut held = Held::new();
                crashes.into_iter().for_each(|c| hear_crash(&mut held, c));
                write(app, &held, now).await?;
                unwritten.crashes_kept = true;
            }
            Err(e) => tracing::warn!(target: "server::problems", "cannot read the crashes: {e}"),
        }
    }
    if unwritten.crashes_kept {
        match watch::forget_crashes(&app.config.data_dir) {
            Ok(()) => unwritten.crashes_kept = false,
            Err(e) => tracing::warn!(target: "server::problems", "cannot delete the crashes that were kept: {e}"),
        }
    }
    write(app, &unwritten.held, now).await?;
    unwritten.held.clear();
    Ok(())
}

async fn round(app: &App, now: i64) -> anyhow::Result<usize> {
    write_down(app, &mut *app.problems.lock().await, now).await?;
    tell(app, now).await
}

/// Keeps what the watch hears until it is finished with.
pub struct Keeper {
    finish: oneshot::Sender<()>,
    task: tokio::task::JoinHandle<()>,
}

pub fn keep(app: Arc<App>, mut heard: mpsc::Receiver<Seen>) -> Keeper {
    let (finish, mut finished) = oneshot::channel();
    let task = tokio::spawn(async move {
        let mut tick = tokio::time::interval(EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let last = tokio::select! {
                Some(seen) = heard.recv() => {
                    hear(&mut app.problems.lock().await.held, seen);
                    continue;
                }
                _ = tick.tick() => false,
                _ = &mut finished => true,
            };
            if last {
                while let Ok(seen) = heard.try_recv() {
                    hear(&mut app.problems.lock().await.held, seen);
                }
            }
            if let Err(e) = round(&app, now_ms()).await {
                tracing::warn!(target: "server::problems", "cannot keep the server's problems: {e:#}");
            }
            if last {
                return;
            }
        }
    });
    Keeper { finish, task }
}

impl Keeper {
    /// Writes down what is left, once the server has stopped.
    pub async fn finish(self) {
        let _ = self.finish.send(());
        let _ = self.task.await;
    }
}

// ---------- what the owner reads and changes ----------

type AppState = Arc<App>;

pub(crate) fn routes() -> axum::Router<AppState> {
    axum::Router::new()
        .route("/api/problems", routing::get(get).delete(clear))
        .route("/api/problems/tells", routing::put(set_tells))
        .route("/api/problems/{id}", routing::delete(clear_one))
        .route("/api/problems/{id}/muted", routing::put(set_muted))
}

fn owner(caller: &Caller) -> Result<(), Failure> {
    if caller.role != protocol::account::Role::Owner {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::ProblemsOwnerOnly.into()));
    }
    Ok(())
}

async fn list(app: &App) -> anyhow::Result<Problems> {
    let rows = sqlx::query(
        "SELECT id, level, source, kind, sample, version, count, first_at, last_at, muted FROM problems
         ORDER BY CASE level WHEN 'crash' THEN 0 WHEN 'error' THEN 1 ELSE 2 END, last_at DESC",
    )
    .fetch_all(&app.hub.read)
    .await?;
    let problems = rows
        .iter()
        .map(|r| {
            let (level, source) = (level_of(r.get(1)), r.get::<String, _>(2));
            Problem {
                id: r.get(0),
                level,
                outside: outside(level, &source),
                source,
                kind: r.get(3),
                sample: r.get(4),
                version: r.get(5),
                count: r.get(6),
                first_at: r.get(7),
                last_at: r.get(8),
                muted: r.get(9),
            }
        })
        .collect();
    Ok(Problems { problems, tells: crate::usage::setting(app, TELLS).await?.as_deref() != Some("off") })
}

async fn get(State(app): State<AppState>, Extension(caller): Extension<Caller>) -> Result<Json<Problems>, Failure> {
    owner(&caller)?;
    Ok(Json(list(&app).await?))
}

/// Takes these as dealt with: one that comes again is new. What was heard of them before goes too, so it does not come
/// back as new with the next write; a kind the owner has not seen yet stays.
async fn deal_with(app: &App, ids: &[i64]) -> anyhow::Result<()> {
    let mut unwritten = app.problems.lock().await;
    write_down(app, &mut unwritten, now_ms()).await?;
    let mut w = app.hub.writer().await;
    let mut tx = Connection::begin(&mut *w).await?;
    for id in ids {
        sqlx::query("DELETE FROM problems WHERE id = ?").bind(id).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Those the owner silenced stay.
async fn clear(State(app): State<AppState>, Extension(caller): Extension<Caller>) -> Result<Json<Problems>, Failure> {
    owner(&caller)?;
    let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM problems WHERE muted = 0").fetch_all(&app.hub.read).await.map_err(anyhow::Error::from)?;
    deal_with(&app, &ids).await?;
    Ok(Json(list(&app).await?))
}

async fn clear_one(State(app): State<AppState>, Extension(caller): Extension<Caller>, Path(id): Path<i64>) -> Result<Json<Problems>, Failure> {
    owner(&caller)?;
    deal_with(&app, &[id]).await?;
    Ok(Json(list(&app).await?))
}

async fn set_muted(State(app): State<AppState>, Extension(caller): Extension<Caller>, Path(id): Path<i64>, b: Body<ProblemSwitch>) -> Result<Json<Problems>, Failure> {
    owner(&caller)?;
    let on = body(b)?.on;
    sqlx::query("UPDATE problems SET muted = ? WHERE id = ?").bind(on).bind(id).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    Ok(Json(list(&app).await?))
}

async fn set_tells(State(app): State<AppState>, Extension(caller): Extension<Caller>, b: Body<ProblemSwitch>) -> Result<Json<Problems>, Failure> {
    owner(&caller)?;
    let off = (!body(b)?.on).then(|| "off".to_owned());
    crate::usage::set_setting(&app, TELLS, off).await?;
    Ok(Json(list(&app).await?))
}
