//! Skills given to every bot at once, by the server's managers to all bots on it or by a person to all of theirs, so a
//! rule every bot follows is written once. The agents read skills from the bot's folder alone, so a shared one is put
//! there too, and a record of what was put (`bot_shared_skills`) tells it apart from the bot's own files.
//!
//! Of one name, the bot's own comes first, then the person's, then the server's, unless one above is locked: that one
//! stands, and the bot's own is set aside until the lock is lifted. The folder is brought in line when a shared skill
//! changes, before an agent starts and before the list is read, each time by comparing, so doing it twice changes
//! nothing.
//!
//! A shared skill is only instructions. What a bot may do is held by its approvals, its connections and the steps that
//! need a second yes, none of which reads a skill.

use crate::App;
use crate::access::Caller;
use crate::api::{Body, Failure, body, is_admin, own_bot, who_is};
use crate::skill_history::{By, Change};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use i18n::Key;
use protocol::{ErrorCode, PutSharedSkill, SharedSkill, Skill, SkillLayer};
use sha2::Digest;
use std::collections::BTreeMap;
use std::path::Path as FsPath;
use std::sync::Arc;

pub const PATH: &str = "/api/shared-skills";
pub const ONE: &str = "/api/shared-skills/{layer}/{name}";
pub const ON: &str = "/api/bots/{bot}/skills/{name}/on";

/// The most shared skills of one layer: each one's description is in every bot's context.
const MOST: i64 = 50;

/// A shared skill as it applies to a bot.
#[derive(Clone, Debug, PartialEq)]
struct Shared {
    layer: SkillLayer,
    description: String,
    body: String,
    locked: bool,
}

/// What is recorded of a shared skill in a bot's folder.
#[derive(Clone, Debug, Default, PartialEq, sqlx::FromRow)]
struct Put {
    written: Option<String>,
    locked: bool,
    kept: Option<String>,
    stays: bool,
    off: bool,
}

fn digest(text: &str) -> String {
    sha2::Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// The shared skills that apply to the bots of `owner`, by name.
async fn applying(app: &App, owner: Option<&str>) -> anyhow::Result<BTreeMap<String, Shared>> {
    let rows: Vec<(Option<String>, String, String, String, bool)> =
        sqlx::query_as("SELECT owner, name, description, body, locked FROM shared_skills WHERE owner IS NULL OR owner = ? ORDER BY owner IS NOT NULL")
            .bind(owner)
            .fetch_all(&app.hub.read)
            .await?;
    let mut out: BTreeMap<String, Shared> = BTreeMap::new();
    for (of, name, description, body, locked) in rows {
        // The server's come first, so what is there already is the server's.
        if out.get(&name).is_some_and(|s| s.locked) {
            continue;
        }
        let layer = if of.is_some() { SkillLayer::Person } else { SkillLayer::Server };
        out.insert(name, Shared { layer, description, body, locked });
    }
    Ok(out)
}

async fn owner_of(app: &App, bot: &str) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar("SELECT owner FROM bots WHERE id = ?").bind(bot).fetch_optional(&app.hub.read).await?.flatten())
}

async fn records(app: &App, bot: &str) -> anyhow::Result<BTreeMap<String, Put>> {
    type Row = (String, Option<String>, bool, Option<String>, bool, bool);
    let rows: Vec<Row> = sqlx::query_as("SELECT name, written, locked, kept, stays, off FROM bot_shared_skills WHERE bot = ?").bind(bot).fetch_all(&app.hub.read).await?;
    Ok(rows.into_iter().map(|(name, written, locked, kept, stays, off)| (name, Put { written, locked, kept, stays, off })).collect())
}

/// Brings one skill's file in line: what is recorded of it afterwards, and whether the file changed.
fn settle_one(data: &FsPath, bot: &str, name: &str, want: Option<&Shared>, had: Option<Put>) -> anyhow::Result<(Option<Put>, bool)> {
    let had = had.unwrap_or_default();
    let places = crate::skills::raw(data, bot, name)?;
    let now = places.iter().flatten().next().cloned();
    let ours = now.is_some() && now.as_deref().map(digest) == had.written;
    let restore = |own: &str| crate::skills::put_raw(data, bot, name, own);
    match want {
        Some(w) if w.locked || !had.off => {
            if !w.locked && let Some(own) = &had.kept {
                restore(own)?;
                return Ok((None, true));
            }
            let text = crate::skills::text(name, &w.description, &w.body);
            let same = now.as_deref() == Some(text.as_str());
            let own = now.filter(|_| !ours);
            if own.is_some() && !same && !w.locked {
                return Ok((None, false));
            }
            let stays = had.stays || had.written.is_none() && same;
            // A locked copy that was changed by hand is not the bot's own; it only goes back to what it was.
            let kept = had.kept.or(own.filter(|_| !same && !had.locked));
            let changed = places.iter().any(|p| p.as_deref() != Some(text.as_str()));
            if changed {
                crate::skills::put_raw(data, bot, name, &text)?;
            }
            Ok((Some(Put { written: Some(digest(&text)), locked: w.locked, kept, stays, off: had.off }), changed))
        }
        want => {
            let changed = match &had.kept {
                Some(own) => {
                    restore(own)?;
                    true
                }
                None if ours && !(had.stays && want.is_none()) => {
                    crate::skills::remove_raw(data, bot, name)?;
                    true
                }
                None => false,
            };
            Ok((want.map(|_| Put { off: true, ..Default::default() }), changed))
        }
    }
}

/// Brings the shared skills in the bot's folder in line with what is shared now; whether a file changed.
pub async fn settle(app: &App, bot: &str) -> anyhow::Result<bool> {
    settle_by(app, bot, By::Shared).await
}

/// [`settle`], with who the changes are written down as made by.
async fn settle_by(app: &App, bot: &str, by: By<'_>) -> anyhow::Result<bool> {
    // One at a time: the record is read, the files are written and the record is kept, in that order.
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    let want = applying(app, owner_of(app, bot).await?.as_deref()).await?;
    let had = records(app, bot).await?;
    if want.is_empty() && had.is_empty() {
        return Ok(false);
    }
    let (data, id) = (app.config.data_dir.clone(), bot.to_owned());
    let before = had.clone();
    let (after, changes) = tokio::task::spawn_blocking(move || {
        let names: std::collections::BTreeSet<String> = want.keys().chain(had.keys()).cloned().collect();
        let (mut after, mut changes) = (vec![], vec![]);
        crate::skills::alone(|| {
            for name in names {
                let read = || crate::skills::raw(&data, &id, &name).ok().and_then(|[now, _]| now);
                let before = read();
                match settle_one(&data, &id, &name, want.get(&name), had.get(&name).cloned()) {
                    Ok((put, moved)) => {
                        if moved {
                            changes.push(Change { name: name.clone(), before, after: read() });
                        }
                        after.push((name, put));
                    }
                    // The others are still brought in line; this one is tried again the next time.
                    Err(e) => tracing::warn!(bot = id, skill = name, "a shared skill could not be put into the bot's folder: {e:#}"),
                }
            }
        });
        (after, changes)
    })
    .await?;
    let mut w = app.hub.writer().await;
    for (name, put) in after.into_iter().filter(|(name, put)| before.get(name) != put.as_ref()) {
        match put {
            None => {
                sqlx::query("DELETE FROM bot_shared_skills WHERE bot = ? AND name = ?").bind(bot).bind(&name).execute(&mut *w).await?;
            }
            Some(p) => {
                sqlx::query("INSERT OR REPLACE INTO bot_shared_skills (bot, name, written, locked, kept, stays, off) VALUES (?, ?, ?, ?, ?, ?, ?)")
                    .bind(bot)
                    .bind(&name)
                    .bind(p.written)
                    .bind(p.locked)
                    .bind(p.kept)
                    .bind(p.stays)
                    .bind(p.off)
                    .execute(&mut *w)
                    .await?;
            }
        }
    }
    drop(w);
    crate::skill_history::record_or_log(app, bot, &changes, by).await;
    Ok(!changes.is_empty())
}

/// [`settle`] where the work goes on either way.
pub async fn settle_or_log(app: &App, bot: &str) -> bool {
    settle(app, bot).await.unwrap_or_else(|e| {
        tracing::warn!(bot, "the shared skills could not be brought in line: {e:#}");
        false
    })
}

/// Settles every bot a change reaches; a running agent of one whose files changed starts again before its next turn, as
/// agents read their skills when they start.
async fn settle_all(app: &App, owner: Option<&str>) -> anyhow::Result<()> {
    let bots: Vec<String> = sqlx::query_scalar("SELECT id FROM bots WHERE ?1 IS NULL OR owner = ?1").bind(owner).fetch_all(&app.hub.read).await?;
    for bot in bots {
        if !settle_or_log(app, &bot).await {
            continue;
        }
        for chat in app.hub.bot_chats(&bot).await? {
            if let Some(row) = app.hub.chat(&chat).await? {
                app.runners.reload(&row).await;
            }
        }
    }
    Ok(())
}

/// The bot's skills with where each comes from, and the shared ones turned off for it.
pub async fn list(app: &App, bot: &str) -> anyhow::Result<Vec<Skill>> {
    settle_or_log(app, bot).await;
    let (data, id) = (app.config.data_dir.clone(), bot.to_owned());
    let mut out = tokio::task::spawn_blocking(move || crate::skills::list(&data, &id)).await??;
    let shared = applying(app, owner_of(app, bot).await?.as_deref()).await?;
    let records = records(app, bot).await?;
    for skill in &mut out {
        let Some(s) = shared.get(&skill.name) else { continue };
        if records.get(&skill.name).is_some_and(|p| p.written.is_some()) {
            skill.layer = Some(s.layer);
            skill.locked = s.locked;
        } else {
            skill.overrides = Some(s.layer);
        }
    }
    let off: Vec<Skill> = shared
        .iter()
        .filter(|(name, _)| records.get(*name).is_some_and(|p| p.off) && !out.iter().any(|k| k.name == **name))
        .map(|(name, s)| Skill { name: name.clone(), description: s.description.clone(), layer: Some(s.layer), off: true, ..Default::default() })
        .collect();
    out.extend(off);
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

/// Whether a shared skill of this name is locked for the bot, so it is not changed or taken away on it.
pub async fn locked(app: &App, bot: &str, name: &str) -> anyhow::Result<bool> {
    Ok(applying(app, owner_of(app, bot).await?.as_deref()).await?.get(name).is_some_and(|s| s.locked))
}

/// Takes a skill from the bot: a shared one is turned off for it alone, and its own is deleted, after which a shared one
/// of the name takes its place. Whether there was one. The caller has seen that it is not [`locked`].
pub async fn take(app: &App, bot: &str, name: &str, by: By<'_>) -> anyhow::Result<bool> {
    settle(app, bot).await?;
    if turn_off(app, bot, name).await? {
        settle_by(app, bot, by).await?;
        return Ok(true);
    }
    let found = crate::skill_history::remove(app, bot, name, by).await?;
    settle(app, bot).await?;
    Ok(found)
}

/// Marks a shared skill the bot has as off for it alone, for the next [`settle`]; whether it has one of the name.
pub async fn turn_off(app: &App, bot: &str, name: &str) -> anyhow::Result<bool> {
    let shared = applying(app, owner_of(app, bot).await?.as_deref()).await?.contains_key(name);
    if !shared || records(app, bot).await?.get(name).is_none_or(|p| p.written.is_none()) {
        return Ok(false);
    }
    sqlx::query("UPDATE bot_shared_skills SET off = 1 WHERE bot = ? AND name = ?").bind(bot).bind(name).execute(&mut *app.hub.writer().await).await?;
    Ok(true)
}

pub(crate) fn is_locked() -> Failure {
    Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::SkillLocked.into())
}

/// `POST /api/bots/{bot}/skills/{name}/on`: gives the bot a shared skill again that was turned off for it.
pub async fn on_route(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>, Path((bot, name)): Path<(String, String)>) -> Result<StatusCode, Failure> {
    let bot = crate::api::usable_bot(&app, &caller.person, &bot, crate::hub::Use::Edit).await?;
    let done = sqlx::query("UPDATE bot_shared_skills SET off = 0 WHERE bot = ? AND name = ? AND off = 1").bind(&bot.id).bind(&name).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    if done.rows_affected() == 0 {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchSkill.into()));
    }
    settle_by(&app, &bot.id, By::Person(&caller.person.id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/shared-skills`: what every bot on the server is given and what the caller's bots are. A guest has no
/// bots, so what the server gives its own is not told them.
pub async fn list_route(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<Vec<SharedSkill>>, Failure> {
    let rows: Vec<(Option<String>, String, String, bool)> =
        sqlx::query_as("SELECT owner, name, description, locked FROM shared_skills WHERE (owner IS NULL AND NOT ?) OR owner = ? ORDER BY owner IS NOT NULL, name")
            .bind(app.hub.is_guest(&caller.person.id))
            .bind(&caller.person.id)
            .fetch_all(&app.hub.read)
            .await
            .map_err(anyhow::Error::from)?;
    let layer = |of: Option<String>| if of.is_some() { SkillLayer::Person } else { SkillLayer::Server };
    Ok(Json(rows.into_iter().map(|(of, name, description, locked)| SharedSkill { name, description, layer: layer(of), locked }).collect()))
}

/// Whose the layer's skills are: none for the server's, which only its managers change.
fn owner_in(caller: &Caller, layer: SkillLayer) -> Result<Option<String>, Failure> {
    match layer {
        SkillLayer::Person => Ok(Some(caller.person.id.clone())),
        SkillLayer::Server if is_admin(caller) => Ok(None),
        SkillLayer::Server => Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::SettingsManagersOnly.into())),
    }
}

/// `PUT /api/shared-skills/{layer}/{name}`: gives a skill to every bot of the layer, in the words sent or as one of the
/// caller's bots has it; with neither, only whether it is locked changes.
pub async fn put_route(
    State(app): State<Arc<App>>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path((layer, name)): Path<(SkillLayer, String)>,
    b: Body<PutSharedSkill>,
) -> Result<StatusCode, Failure> {
    let owner = owner_in(&caller, layer)?;
    let put = body(b)?;
    let no_such = || Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchSkill.into());
    let before: Option<(String, String, bool)> = sqlx::query_as("SELECT description, body, locked FROM shared_skills WHERE owner IS ? AND name = ?")
        .bind(&owner)
        .bind(&name)
        .fetch_optional(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    let (description, text) = match (put.bot, put.description, put.body) {
        (Some(bot), _, _) => {
            let bot = own_bot(&app, &caller.person, &bot).await?;
            let (data, n) = (app.config.data_dir.clone(), name.clone());
            let found = tokio::task::spawn_blocking(move || crate::skills::get(&data, &bot.id, &n)).await.map_err(anyhow::Error::from)??;
            found.map(|s| (s.description, s.body)).ok_or_else(no_such)?
        }
        (None, Some(description), Some(text)) => (description, text),
        _ => before.as_ref().map(|(d, b, _)| (d.clone(), b.clone())).ok_or_else(no_such)?,
    };
    let description = crate::skills::check(&name, &description, &text).map_err(crate::api::bad)?;
    let text = text.trim_end().to_owned();
    // It goes to every bot, and into what each of them is told.
    if crate::redact::redact(&text, &[]) != text || crate::redact::redact(&description, &[]) != description {
        return Err(crate::api::bad(Key::SharedSkillSecret));
    }
    let locked = put.locked.unwrap_or_else(|| before.as_ref().is_some_and(|b| b.2));
    {
        let mut w = app.hub.writer().await;
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM shared_skills WHERE owner IS ?").bind(&owner).fetch_one(&mut *w).await.map_err(anyhow::Error::from)?;
        if before.is_none() && count >= MOST {
            return Err(crate::api::bad(i18n::Text::with(Key::SharedSkillsFull, [("most", MOST.to_string())])));
        }
        sqlx::query("INSERT OR REPLACE INTO shared_skills (owner, name, description, body, locked) VALUES (?, ?, ?, ?, ?)")
            .bind(&owner)
            .bind(&name)
            .bind(&description)
            .bind(&text)
            .bind(locked)
            .execute(&mut *w)
            .await
            .map_err(anyhow::Error::from)?;
    }
    if owner.is_none() {
        let mut fields = vec![];
        let was = before.as_ref();
        if was.is_none_or(|b| b.0 != description) {
            fields.push("description".to_owned());
        }
        if was.is_none_or(|b| b.1 != text) {
            fields.push("body".to_owned());
        }
        if was.map_or(locked, |b| b.2 != locked) {
            fields.push("locked".to_owned());
        }
        let action = if was.is_some() { "skill.changed" } else { "skill.shared" };
        if !fields.is_empty() {
            crate::access_log::record(&app, Some(&who_is(&caller.person)), action, "skill", Some(&name), &fields).await;
        }
    }
    settle_all(&app, owner.as_deref()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /api/shared-skills/{layer}/{name}`: bots no longer get it. One that had it of its own keeps it.
pub async fn delete_route(
    State(app): State<Arc<App>>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path((layer, name)): Path<(SkillLayer, String)>,
) -> Result<StatusCode, Failure> {
    let owner = owner_in(&caller, layer)?;
    let gone = sqlx::query("DELETE FROM shared_skills WHERE owner IS ? AND name = ?").bind(&owner).bind(&name).execute(&mut *app.hub.writer().await).await.map_err(anyhow::Error::from)?;
    if gone.rows_affected() == 0 {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchSkill.into()));
    }
    if owner.is_none() {
        crate::access_log::record(&app, Some(&who_is(&caller.person)), "skill.unshared", "skill", Some(&name), &[]).await;
    }
    settle_all(&app, owner.as_deref()).await?;
    Ok(StatusCode::NO_CONTENT)
}
