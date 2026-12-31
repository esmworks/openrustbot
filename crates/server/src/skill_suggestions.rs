//! Skills a bot proposes with `skill_propose`. A proposal is only text kept for the person until they answer it:
//! nothing is written into the bot's folder before they accept, and they can change the name, description and body
//! first. The person asked is always the one the bot works for in that chat, and only if they may change the bot's
//! skills themselves; the bot's owner is never asked in their place, since that would show them this person's
//! conversation. A proposal is deleted when it is accepted or dismissed, so a row is always an open one.

use crate::behaviour_cases::proposals::{self, Proposal, Verdict};
use crate::hub::Use;
use crate::mcp::Caller;
use crate::skill_history::{By, Change};
use crate::{App, new_id, now_ms};
use anyhow::bail;
use i18n::{Key, Text};
use protocol::{AcceptSkillSuggestion, ServerMsg, SkillSuggestion, SkillText};
use sqlx::Row;

/// Open proposals of one person for one bot, so a bot cannot bury the person in them.
pub const OPEN_MAX: i64 = 5;

const COLUMNS: &str = "id, bot, chat, name, description, body, created_at, updates, reason, work";

fn suggestion_of(r: &sqlx::sqlite::SqliteRow) -> SkillSuggestion {
    SkillSuggestion {
        id: r.get(0),
        bot: r.get(1),
        chat: r.get(2),
        name: r.get(3),
        description: r.get(4),
        body: r.get(5),
        created_at: r.get(6),
        updates: r.get::<i64, _>(7) != 0,
        evidence: None,
        reason: r.get(8),
        work: None,
    }
}

/// The finished work a proposal came from, as JSON, and why it is made.
pub(crate) struct Found<'a> {
    pub reason: &'a str,
    pub work: &'a str,
}

/// Why an answer was not carried out.
pub enum Refused {
    NotFound,
    /// The bot has a skill of this name now.
    Exists(String),
    /// The skill a proposal would replace was changed after the bot proposed it.
    Changed(String),
    Invalid(Text),
    Other(anyhow::Error),
}

impl From<anyhow::Error> for Refused {
    fn from(e: anyhow::Error) -> Self {
        Refused::Other(e)
    }
}

impl From<sqlx::Error> for Refused {
    fn from(e: sqlx::Error) -> Self {
        Refused::Other(e.into())
    }
}

/// What the bot's cases for a skill check; a new skill has none yet.
fn target_of(name: &str, updates: bool) -> Option<protocol::CaseTarget> {
    updates.then(|| protocol::CaseTarget { kind: protocol::CaseKind::Skill, of: Some(name.to_owned()) })
}

/// The proposal with the work it came from and how its text did in the bot's cases.
async fn with_evidence(app: &App, person: &str, r: &sqlx::sqlite::SqliteRow) -> anyhow::Result<SkillSuggestion> {
    let mut s = suggestion_of(r);
    s.work = crate::run_lessons::work_of(app, r.get(9)).await?;
    if let Some(target) = target_of(&s.name, s.updates) {
        s.evidence = proposals::evidence(app, person, &s.bot, &target, &crate::skills::text(&s.name, &s.description, &s.body)).await?;
    }
    Ok(s)
}

/// The person's open proposals, the newest first.
pub async fn list(app: &App, person: &str) -> anyhow::Result<Vec<SkillSuggestion>> {
    let rows = sqlx::query(&format!("SELECT {COLUMNS} FROM skill_suggestions WHERE person = ? ORDER BY created_at DESC, rowid DESC"))
        .bind(person)
        .fetch_all(&app.hub.read)
        .await?;
    let mut out = vec![];
    for r in &rows {
        out.push(with_evidence(app, person, r).await?);
    }
    Ok(out)
}

/// One of the person's open proposals; another person's is not found.
pub async fn get(app: &App, person: &str, id: &str) -> anyhow::Result<Option<SkillSuggestion>> {
    let row = sqlx::query(&format!("SELECT {COLUMNS} FROM skill_suggestions WHERE id = ? AND person = ?"))
        .bind(id)
        .bind(person)
        .fetch_optional(&app.hub.read)
        .await?;
    Ok(row.as_ref().map(suggestion_of))
}

/// Tells the person's clients to read their proposals again.
async fn announce(app: &App, person: &str) {
    let mut conn = app.hub.writer().await;
    match crate::hub::write_event(&mut conn, None, Some(person), |rev| ServerMsg::SkillSuggestionsChanged { rev, person: person.into() }).await {
        Ok(event) => {
            drop(conn);
            app.hub.publish(event);
        }
        Err(e) => tracing::warn!("cannot tell clients about a skill suggestion: {e:#}"),
    }
}

/// [`propose`], after the cases the bot has for the skill ran on its new text: a text they fail goes back to the bot.
pub async fn propose_checked(app: &App, caller: &Caller, name: &str, description: &str, body: &str, updates: bool, not_repeating: Option<&str>) -> anyhow::Result<String> {
    let mut found = None;
    // One that waits, or cannot be kept, is refused by [`propose`] with the reason, with no cases run for it.
    let (kept, body_kept) = (crate::redact::redact(description, &[]), crate::redact::redact(body, &[]));
    let waits: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM skill_suggestions WHERE person = ? AND bot = ? AND name = ?").bind(&caller.person).bind(&caller.bot).bind(name).fetch_optional(&app.hub.read).await?;
    if let (Some(target), None, Ok(kept), Some((_, bot))) = (target_of(name, updates), waits, crate::skills::check(name, &kept, &body_kept), app.hub.bot(&caller.bot).await?) {
        let text = crate::skills::text(name, &kept, &body_kept);
        match proposals::check(app, &Proposal { person: &caller.person, bot: &bot, target, text: &text, card: false }).await? {
            Verdict::Back { why, .. } => return Ok(why),
            Verdict::Go(evidence) => found = evidence,
        }
    }
    let said = propose(app, caller, name, description, body, updates, not_repeating).await?;
    Ok(format!("{said}{}", proposals::for_bot(found.as_ref())))
}

/// Runs the cases for the skill on the new text that waits for the person, whose answer does not wait for them.
pub(crate) async fn try_waiting(app: &App, caller: &Caller, name: &str) {
    let done = async {
        let waiting = list(app, &caller.person).await?.into_iter().find(|s| s.bot == caller.bot && s.name == name);
        let (Some(s), Some((_, bot))) = (waiting, app.hub.bot(&caller.bot).await?) else { return anyhow::Ok(()) };
        if let Some(target) = target_of(name, s.updates) {
            proposals::in_background(app, &caller.person, &bot, target, Some(crate::skills::text(&s.name, &s.description, &s.body))).await;
        }
        Ok(())
    };
    if let Err(e) = done.await {
        tracing::warn!(bot = caller.bot, "cannot run the cases of a suggested skill: {e:#}");
    }
}

/// The bot's proposal, for the person the caller works for: a new skill, or with `updates` a new text for one it
/// has. A new one close to a skill the bot has or a proposal that waits is refused unless `not_repeating` names that
/// one, as the bot's word that it is a different task. The refusals are for the bot to read.
pub async fn propose(app: &App, caller: &Caller, name: &str, description: &str, body: &str, updates: bool, not_repeating: Option<&str>) -> anyhow::Result<String> {
    propose_found(app, caller, name, description, body, updates, not_repeating, None).await
}

#[expect(clippy::too_many_arguments)]
pub(crate) async fn propose_found(app: &App, caller: &Caller, name: &str, description: &str, body: &str, updates: bool, not_repeating: Option<&str>, found: Option<&Found<'_>>) -> anyhow::Result<String> {
    if app.hub.use_of(&caller.person, &caller.bot) < Some(Use::Edit) {
        bail!(
            "The person you work for may not change this bot's skills, so a skill cannot be proposed to them. \
             Do not look for someone else to ask; tell the person what the steps are in your answer instead."
        );
    }
    // What looks like a secret never reaches the person's screen or the bot's folder through a proposal.
    let description = crate::redact::redact(description, &[]);
    let body = crate::redact::redact(body, &[]);
    let description = crate::skills::check(name, &description, &body).map_err(|t| anyhow::anyhow!("{}", t.render(i18n::Locale::En)))?;
    match (crate::skills::exists(&app.config.data_dir, &caller.bot, name), updates) {
        (true, false) => bail!("You already have a skill named {name}. Propose it again under another name, or propose it with update to change it."),
        (false, true) => bail!("You have no skill named {name} to update. Propose it as a new skill."),
        _ => {}
    }
    if crate::skill_layers::locked(app, &caller.bot, name).await? {
        bail!("The skill {name} is given to every bot and locked, so it is not changed on one. Tell the person what you would change instead.");
    }
    if !updates {
        let skills: Vec<(String, String)> =
            crate::skills::list(&app.config.data_dir, &caller.bot)?.into_iter().map(|s| (s.name, s.description)).collect();
        let waiting: Vec<(String, String)> = sqlx::query_as("SELECT name, description FROM skill_suggestions WHERE person = ? AND bot = ?")
            .bind(&caller.person)
            .bind(&caller.bot)
            .fetch_all(&app.hub.read)
            .await?;
        let like = |list: &[(String, String)]| {
            crate::skill_shape::repeats(name, &description, list.iter().map(|(n, d)| (n.as_str(), d.as_str())))
                .filter(|other| not_repeating != Some(*other))
                .map(str::to_owned)
        };
        // A skill it has can be changed with update; a proposal that waits cannot, until the person answers it.
        if let Some(other) = like(&skills) {
            bail!(
                "This looks like your skill {other}. If it is the same work, propose {other} again with update to change \
                 its steps. If it is a different task, propose it again with not_duplicate_of: {other}."
            );
        }
        if let Some(other) = like(&waiting) {
            bail!(
                "This looks like {other}, which you proposed and the person has not answered yet. If it is the same \
                 work, wait for their answer. If it is a different task, propose it again with not_duplicate_of: {other}."
            );
        }
    }
    let id = new_id();
    // What a new text would replace, as it is now: accepting it later must not undo a change made in between.
    let base = if updates { crate::skills::get(&app.config.data_dir, &caller.bot, name)?.map(|s| crate::skills::text(&s.name, &s.description, &s.body)) } else { None };
    {
        // Counted and written under the one writer, so two calls at once cannot pass the limit together.
        let mut conn = app.hub.writer().await;
        let open: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM skill_suggestions WHERE person = ? AND bot = ?").bind(&caller.person).bind(&caller.bot).fetch_one(&mut *conn).await?;
        if open >= OPEN_MAX {
            bail!("{OPEN_MAX} skills you proposed are waiting for the person already. Do not propose more until they have answered some.");
        }
        let same: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM skill_suggestions WHERE person = ? AND bot = ? AND name = ?")
            .bind(&caller.person)
            .bind(&caller.bot)
            .bind(name)
            .fetch_one(&mut *conn)
            .await?;
        if same > 0 {
            bail!("A skill named {name} is waiting for the person already. Wait for their answer, or propose a different skill.");
        }
        sqlx::query("INSERT INTO skill_suggestions (id, person, bot, chat, name, description, body, created_at, updates, base, reason, work) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(&id)
            .bind(&caller.person)
            .bind(&caller.bot)
            .bind(&caller.chat)
            .bind(name)
            .bind(&description)
            .bind(body.trim_end())
            .bind(now_ms())
            .bind(updates)
            .bind(&base)
            .bind(found.map_or("", |f| f.reason))
            .bind(found.map(|f| f.work))
            .execute(&mut *conn)
            .await?;
    }
    announce(app, &caller.person).await;
    Ok(format!(
        "Proposed the skill {name} to the person. It is not in your skills until they accept it, and they may change it first. \
         Tell them briefly that you proposed it; do not use it as if you had it."
    ))
}

/// Accepts a proposal with the person's changes: checks it as a direct write is checked, refuses a name the bot has
/// (unless the proposal updates that very skill), writes the skill and closes the proposal. The caller has already checked that the person may change the bot.
pub async fn accept(app: &App, person: &str, found: &SkillSuggestion, edit: AcceptSkillSuggestion) -> Result<SkillText, Refused> {
    let name = edit.name.map(|n| n.trim().to_owned()).unwrap_or_else(|| found.name.clone());
    let description = edit.description.unwrap_or_else(|| found.description.clone());
    let body = edit.body.unwrap_or_else(|| found.body.clone());
    let description = crate::skills::check(&name, &description, &body).map_err(Refused::Invalid)?;
    if crate::skill_layers::locked(app, &found.bot, &name).await? {
        return Err(Refused::Invalid(i18n::Key::SkillLocked.into()));
    }
    let data = app.config.data_dir.clone();
    let (bot, n, d, b) = (found.bot.clone(), name.clone(), description.clone(), body.clone());
    let replaces = found.updates && name == found.name;
    let base: Option<String> = sqlx::query_scalar("SELECT base FROM skill_suggestions WHERE id = ?").bind(&found.id).fetch_optional(&app.hub.read).await?.flatten();
    // Checked and written with no other skill write in between, so two answers at once cannot both pass the check
    // and overwrite each other.
    let (written, before) = tokio::task::spawn_blocking(move || {
        let mut before = None;
        crate::skills::put_unless(&data, &bot, &n, &d, &b, || {
            [before, _] = crate::skills::raw(&data, &bot, &n)?;
            if replaces {
                let now = crate::skills::get(&data, &bot, &n)?.map(|s| crate::skills::text(&s.name, &s.description, &s.body));
                // A proposal from before the text was kept has none to compare, and is taken as it was before.
                if base.is_some_and(|b| now.is_some_and(|now| now != b)) {
                    return Ok(Some(Refused::Changed(n.clone())));
                }
            } else if crate::skills::exists(&data, &bot, &n) {
                return Ok(Some(Refused::Exists(n.clone())));
            }
            Ok(None)
        })
        .map(|refused| (refused, before))
    })
    .await
    .map_err(anyhow::Error::from)??;
    if let Some(refused) = written {
        return Err(refused);
    }
    let change = Change { before, after: Some(crate::skills::text(&name, &description, &body)), name: name.clone() };
    crate::skill_history::record_or_log(app, &found.bot, &[change], By::Person(person)).await;
    close(app, person, &found.id).await?;
    Ok(SkillText { name, description, body: body.trim_end().to_owned() })
}

/// Dismisses a proposal.
pub async fn dismiss(app: &App, person: &str, id: &str) -> Result<(), Refused> {
    // Kept so a look for repeated work does not propose it again; a new text for a skill it has may be needed later.
    sqlx::query(
        "INSERT OR REPLACE INTO skill_refusals (person, bot, name, description, at)
         SELECT person, bot, name, description, ? FROM skill_suggestions WHERE id = ? AND person = ? AND updates = 0",
    )
    .bind(now_ms())
    .bind(id)
    .bind(person)
    .execute(&mut *app.hub.writer().await)
    .await?;
    // A new text the bot itself proposed may be needed later; one its finished work brought would only come again.
    let from_work: Option<(String, String, String, String)> =
        sqlx::query_as("SELECT bot, name, description, body FROM skill_suggestions WHERE id = ? AND person = ? AND updates = 1 AND work IS NOT NULL").bind(id).bind(person).fetch_optional(&app.hub.read).await?;
    if let Some((bot, name, description, body)) = from_work {
        crate::run_lessons::skill_dismissed(app, person, &bot, &name, &description, &body).await?;
    }
    if close(app, person, id).await? { Ok(()) } else { Err(Refused::NotFound) }
}

async fn close(app: &App, person: &str, id: &str) -> Result<bool, Refused> {
    let done = sqlx::query("DELETE FROM skill_suggestions WHERE id = ? AND person = ?").bind(id).bind(person).execute(&mut *app.hub.writer().await).await?;
    if done.rows_affected() > 0 {
        announce(app, person).await;
    }
    Ok(done.rows_affected() > 0)
}

/// The refusal as the API words it.
pub fn failure(r: Refused) -> crate::api::Failure {
    use axum::http::StatusCode;
    use protocol::ErrorCode;
    match r {
        Refused::NotFound => crate::api::Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchSkillSuggestion.into()),
        Refused::Exists(name) => crate::api::Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Text::with(Key::SkillExists, [("name", name)])),
        Refused::Changed(name) => crate::api::Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Text::with(Key::SkillChangedSinceProposal, [("name", name)])),
        Refused::Invalid(why) => crate::api::bad(why),
        Refused::Other(e) => e.into(),
    }
}

/// The tool's description: when a bot should propose a skill, kept here and not in every turn's prompt.
pub const TOOL_DESCRIPTION: &str = "Propose a skill (a reusable set of instructions) to the person you work for. Do it when \
    this conversation showed a way of doing work the person will ask for again that you did not have: you failed or \
    had to try again before it worked, the person corrected how you did it, or they taught you the steps; or when \
    the person asks you to turn this conversation into a skill. Do not propose one for a one-off task, or for what \
    went right the first time. Nothing is saved until the person accepts, and they can change it first. name: \
    lowercase letters and digits joined by hyphens, at most 64 (weekly-report). description: one line saying when \
    you should use the skill. steps: at most 8, each one thing to do, written so they stand on their own, without this \
    conversation's details; pitfalls: at most 5 things that went wrong or nearly did; check: how to tell the work came \
    out right. body: words to put before the steps, or the whole text when steps do not fit. Never put secrets, \
    passwords, tokens or personal data in it. A few proposals may wait at once. A name you already have is refused \
    unless you set update: then the proposal replaces that skill's description and text, which suits a skill whose \
    steps turned out wrong or out of date. A new skill close to one you have is refused too; propose it as an update \
    of that one, or, when it is really a different task, name that one in not_duplicate_of.";
