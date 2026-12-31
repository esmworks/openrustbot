//! Changes to a bot's instructions that wait for a person. The server proposes them after that person corrected the bot
//! or refused it a step (`instruction_review.rs`), or its finished work was gone over (`run_lessons.rs`); a proposal is only text kept for them, and the instructions change
//! when they accept it, through the same path as an edit on the bot's page. No tool of a bot reaches this.
//!
//! They are told to the person they came from and nobody else: a proposal quotes that person's conversation, which the
//! bot's owner, or another who may edit it, has not seen.
//!
//! A proposal takes out one piece of text and puts another in its place, and is good only for the instructions it was
//! made for: once they changed, it can no longer be accepted.

use crate::access::Caller;
use crate::api::{Failure, INSTRUCTIONS_MAX, bad, change_bot, seen_by, usable_bot, who_is};
use crate::bot_versions::{self, By};
use crate::hub::Use;
use crate::{App, new_id, now_ms};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use i18n::{Key, Text};
use protocol::{AcceptInstructionSuggestion, Bot, ErrorCode, InstructionSuggestion, Person, ServerMsg, SuggestionTrigger, UpdateBot};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::sync::Arc;

/// Open proposals of one person for one bot, so they are not buried in them.
const OPEN_MAX: i64 = 5;
/// A proposal is one small change: the longest text it takes out or puts in, and what is said about it, in characters.
pub(crate) const PIECE_MAX: usize = 2_000;
const TITLE_MAX: usize = 80;
const REASON_MAX: usize = 400;
/// The dismissed changes kept of one person and bot, and how long.
pub(crate) const REFUSED_MAX: i64 = 40;
const REFUSED_MS: i64 = 180 * 86_400_000;

/// What the instructions said, to know later whether they still do.
pub(crate) fn fingerprint(instructions: &str) -> String {
    Sha256::digest(instructions.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// A change as the review answered it.
pub(crate) struct Change<'a> {
    pub title: &'a str,
    pub reason: &'a str,
    pub old: &'a str,
    pub new: &'a str,
}

/// Where a change came from and what it was made for.
pub(crate) struct From<'a> {
    pub person: &'a str,
    pub bot: &'a str,
    pub chat: Option<&'a str>,
    /// The message, card or piece of work, which has one proposal at most.
    pub signal: &'a str,
    pub kind: &'a str,
    pub quote: &'a str,
    pub instructions: &'a str,
    pub version: Option<&'a str>,
    /// The finished work it came from, as JSON.
    pub work: Option<&'a str>,
}

/// `instructions` with `old` replaced by `new`, or why it cannot be.
pub(crate) fn replaced(instructions: &str, old: &str, new: &str) -> Result<String, &'static str> {
    if old.trim().is_empty() || new.trim().is_empty() {
        return Err("it takes out or puts in nothing");
    }
    if old == new {
        return Err("it changes nothing");
    }
    if old.chars().count() > PIECE_MAX || new.chars().count() > PIECE_MAX {
        return Err("it is a rewrite, not a small change");
    }
    let Some(at) = instructions.find(old) else { return Err("the text it takes out is not in the instructions") };
    if instructions.rfind(old) != Some(at) {
        return Err("the text it takes out is there more than once");
    }
    let whole = instructions.replacen(old, new, 1);
    if whole.chars().count() > INSTRUCTIONS_MAX { Err("the instructions would be too long") } else { Ok(whole) }
}

/// Text as two changes are compared: folded, with its spacing not counted.
fn same(text: &str) -> String {
    crate::search::fold(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cut(text: &str, most: usize) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect()
}

/// Keeps a proposal for the person. The error says why it is none, for the log.
pub(crate) async fn propose(app: &App, from: &From<'_>, change: &Change<'_>) -> anyhow::Result<()> {
    let whole = replaced(from.instructions, change.old, change.new).map_err(anyhow::Error::msg)?;
    // Neither a secret nor the mark it was hidden behind in the person's words belongs in the instructions.
    let hidden = change.new.contains(crate::redact::MASK) && !change.old.contains(crate::redact::MASK);
    anyhow::ensure!(!hidden && crate::redact::redact(change.new, &[]) == change.new, "it looks to hold a secret");
    let base = fingerprint(from.instructions);
    {
        // Counted and written under the one writer, so the limits hold.
        let mut conn = app.hub.writer().await;
        // One made for instructions that are gone can only be dismissed, and would take the place of this one.
        sqlx::query("DELETE FROM instruction_suggestions WHERE person = ? AND bot = ? AND base <> ?").bind(from.person).bind(from.bot).bind(&base).execute(&mut *conn).await?;
        let open: Vec<(String, String)> = sqlx::query_as("SELECT old, new FROM instruction_suggestions WHERE person = ? AND bot = ?").bind(from.person).bind(from.bot).fetch_all(&mut *conn).await?;
        anyhow::ensure!((open.len() as i64) < OPEN_MAX, "{OPEN_MAX} are waiting for the person already");
        let refused = refused_in(&mut conn, from.person, from.bot).await?;
        let (old, new) = (same(change.old), same(change.new));
        anyhow::ensure!(!open.iter().any(|(o, n)| same(o) == old && same(n) == new), "the same change is waiting already");
        anyhow::ensure!(!refused.iter().any(|(o, n)| same(o) == old && same(n) == new), "the person dismissed the same change");
        sqlx::query(
            "INSERT OR IGNORE INTO instruction_suggestions (id, person, bot, chat, signal, kind, title, reason, quote, old, new, base, base_version, work, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(new_id())
        .bind(from.person)
        .bind(from.bot)
        .bind(from.chat)
        .bind(from.signal)
        .bind(from.kind)
        .bind(cut(&crate::redact::redact(change.title, &[]), TITLE_MAX))
        .bind(cut(&crate::redact::redact(change.reason, &[]), REASON_MAX))
        .bind(from.quote)
        .bind(change.old)
        .bind(change.new)
        .bind(&base)
        .bind(from.version)
        .bind(from.work)
        .bind(now_ms())
        .execute(&mut *conn)
        .await?;
    }
    announce(app, from.person).await;
    // The person can answer it before they end; what they found then stands beside it.
    if let Some((_, bot)) = app.hub.bot(from.bot).await? {
        crate::behaviour_cases::proposals::in_background(app, from.person, &bot, Default::default(), Some(whole)).await;
    }
    Ok(())
}

async fn refused_in(conn: &mut sqlx::SqliteConnection, person: &str, bot: &str) -> anyhow::Result<Vec<(String, String)>> {
    Ok(sqlx::query_as("SELECT old, new FROM instruction_refusals WHERE person = ? AND bot = ? AND at > ? ORDER BY at DESC LIMIT ?")
        .bind(person)
        .bind(bot)
        .bind(now_ms() - REFUSED_MS)
        .bind(REFUSED_MAX)
        .fetch_all(&mut *conn)
        .await?)
}

/// The changes the person dismissed lately and those that wait for them, as pairs of old and new text: what a review
/// must not propose again.
pub(crate) async fn known(app: &App, person: &str, bot: &str) -> anyhow::Result<(Vec<(String, String)>, Vec<(String, String)>)> {
    let mut conn = app.hub.read.acquire().await?;
    let open = sqlx::query_as("SELECT old, new FROM instruction_suggestions WHERE person = ? AND bot = ?").bind(person).bind(bot).fetch_all(&mut *conn).await?;
    Ok((refused_in(&mut conn, person, bot).await?, open))
}

/// Tells the person's clients to read their proposals again.
async fn announce(app: &App, person: &str) {
    let mut conn = app.hub.writer().await;
    match crate::hub::write_event(&mut conn, None, Some(person), |rev| ServerMsg::InstructionSuggestionsChanged { rev, person: person.into() }).await {
        Ok(event) => {
            drop(conn);
            app.hub.publish(event);
        }
        Err(e) => tracing::warn!("cannot tell clients about a suggested change of instructions: {e:#}"),
    }
}

/// The person's open proposals, the newest first, for the bots whose instructions they may still change.
async fn open(app: &App, person: &str, id: Option<&str>) -> anyhow::Result<Vec<InstructionSuggestion>> {
    let rows = sqlx::query(
        "SELECT s.*, COALESCE(b.instructions, '') AS now, COALESCE(b.instructions_url, '') AS url FROM instruction_suggestions s JOIN bots b ON b.id = s.bot
         WHERE s.person = ?1 AND (?2 IS NULL OR s.id = ?2) ORDER BY s.created_at DESC, s.rowid DESC",
    )
    .bind(person)
    .bind(id)
    .fetch_all(&app.hub.read)
    .await?;
    let mut out = vec![];
    for r in rows.iter().filter(|r| app.hub.use_of(person, r.get("bot")) >= Some(Use::Edit)) {
        let whole = replaced(r.get("now"), r.get("old"), r.get("new"));
        let evidence = match &whole {
            Ok(whole) => crate::behaviour_cases::proposals::evidence(app, person, r.get("bot"), &Default::default(), whole).await?,
            Err(_) => None,
        };
        out.push(InstructionSuggestion {
            evidence,
            work: crate::run_lessons::work_of(app, r.get("work")).await?,
            id: r.get("id"),
            bot: r.get("bot"),
            chat: r.get("chat"),
            source: r.get("signal"),
            trigger: match r.get("kind") {
                "correction" => SuggestionTrigger::Correction,
                "refused" => SuggestionTrigger::RefusedApproval,
                "work" => SuggestionTrigger::Work,
                _ => SuggestionTrigger::Unknown,
            },
            title: r.get("title"),
            reason: r.get("reason"),
            quote: r.get("quote"),
            old: r.get("old"),
            new: r.get("new"),
            base_version: r.get("base_version"),
            stale: !r.get::<&str, _>("url").is_empty() || fingerprint(r.get("now")) != r.get::<&str, _>("base"),
            created_at: r.get("created_at"),
        });
    }
    Ok(out)
}

async fn one(app: &App, person: &str, id: &str) -> Result<InstructionSuggestion, Failure> {
    open(app, person, Some(id)).await?.pop().ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchInstructionSuggestion.into()))
}

fn stale() -> Failure {
    Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::InstructionSuggestionStale.into())
}

async fn close(app: &App, person: &str, id: &str) -> anyhow::Result<()> {
    let gone = sqlx::query("DELETE FROM instruction_suggestions WHERE id = ? AND person = ?").bind(id).bind(person).execute(&mut *app.hub.writer().await).await?;
    if gone.rows_affected() > 0 {
        announce(app, person).await;
    }
    Ok(())
}

async fn list(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<Vec<InstructionSuggestion>>, Failure> {
    Ok(Json(open(&app, &me.id, None).await?))
}

/// The body may be empty, which takes the change as it was suggested.
async fn accept_route(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(id): Path<String>,
    given: axum::body::Bytes,
) -> Result<Json<Bot>, Failure> {
    let edit: AcceptInstructionSuggestion =
        if given.iter().all(u8::is_ascii_whitespace) { Default::default() } else { serde_json::from_slice(&given).map_err(|e| bad(Text::Raw(e.to_string())))? };
    // On its own task: an app that goes away does not leave the change made and the proposal open.
    let done = tokio::spawn(async move { Box::pin(accept(&app, &me, &caller, &id, edit)).await }).await.map_err(anyhow::Error::from)??;
    Ok(Json(done))
}

async fn accept(app: &App, me: &Person, caller: &Caller, id: &str, edit: AcceptInstructionSuggestion) -> Result<Bot, Failure> {
    let bot = one(app, &me.id, id).await?.bot;
    // The version is read before the text: a change made after either is refused when this one is written.
    let version = bot_versions::newest(app, &bot).await?;
    let found = one(app, &me.id, id).await?;
    let bot = usable_bot(app, me, &bot, Use::Edit).await?;
    if found.stale {
        return Err(stale());
    }
    let new = edit.new.as_deref().unwrap_or(&found.new);
    if new.trim().is_empty() {
        return Err(bad(Key::InstructionSuggestionEmpty));
    }
    // The person's own words may be as long as the instructions; only a proposal is held to a small change.
    let now = bot.instructions.as_deref().unwrap_or_default();
    if now.matches(found.old.as_str()).count() != 1 {
        return Err(stale());
    }
    let change = UpdateBot { instructions: Some(now.replacen(&found.old, new, 1)), ..Default::default() };
    let updated = bot_versions::by(By::person(&me.id).onto(version), change_bot(app, me, caller, &bot.id, change)).await?;
    close(app, &me.id, id).await?;
    crate::access_log::record(app, Some(&who_is(me)), "bot.suggestion", &bot.id, Some(&bot.name), &["instructions".to_owned()]).await;
    Ok(seen_by(me, updated))
}

async fn dismiss(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    let found = one(&app, &me.id, &id).await?;
    // One the instructions passed by says nothing about whether the change was wanted.
    if !found.stale {
        let mut conn = app.hub.writer().await;
        sqlx::query("INSERT OR REPLACE INTO instruction_refusals (person, bot, old, new, at) VALUES (?, ?, ?, ?, ?)")
            .bind(&me.id)
            .bind(&found.bot)
            .bind(&found.old)
            .bind(&found.new)
            .bind(now_ms())
            .execute(&mut *conn)
            .await
            .map_err(anyhow::Error::from)?;
        sqlx::query(
            "DELETE FROM instruction_refusals WHERE person = ?1 AND bot = ?2
               AND (at < ?3 OR rowid NOT IN (SELECT rowid FROM instruction_refusals WHERE person = ?1 AND bot = ?2 ORDER BY at DESC, rowid DESC LIMIT ?4))",
        )
        .bind(&me.id)
        .bind(&found.bot)
        .bind(now_ms() - REFUSED_MS)
        .bind(REFUSED_MAX)
        .execute(&mut *conn)
        .await
        .map_err(anyhow::Error::from)?;
    }
    close(&app, &me.id, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub fn routes() -> axum::Router<Arc<App>> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/api/instruction-suggestions", get(list))
        .route("/api/instruction-suggestions/{id}/accept", post(accept_route))
        .route("/api/instruction-suggestions/{id}/dismiss", post(dismiss))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_one_small_piece_of_text_found_once() {
        let now = "Answer in Turkish.\nSend reports by mail.\nBe brief.";
        assert_eq!(replaced(now, "Send reports by mail.", "Ask before you send a report.").unwrap(), "Answer in Turkish.\nAsk before you send a report.\nBe brief.");
        assert!(replaced(now, "Call the customer.", "x").is_err(), "text that is not there");
        assert!(replaced("a b a", "a", "c").is_err(), "text found twice");
        assert!(replaced("aaa", "aa", "c").is_err(), "text found twice over itself");
        assert!(replaced(now, " ", "x").is_err(), "nothing taken out");
        assert!(replaced(now, "Be brief.", "").is_err(), "nothing put in");
        assert!(replaced(now, "Be brief.", "Be brief.").is_err(), "nothing changed");
        assert!(replaced(now, "Be brief.", &"x".repeat(PIECE_MAX + 1)).is_err(), "a rewrite");
        assert!(replaced(&"y".repeat(INSTRUCTIONS_MAX), "y", "zz").is_err(), "more than instructions hold");
    }
}
