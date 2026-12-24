//! "Save as skill" on a bot's answer (`POST /api/messages/{message}/skill`): the bot is asked, in a turn of its own,
//! to write the steps that answer took as a skill it proposes (`skill_propose`), keeping the steps that did the work
//! and making the values from the person's message parameters. The server lists the steps from what it saw, since the
//! agent's own memory of the turn may be summarised away by then; nothing is saved until the person accepts the
//! proposal, and the bot is told not to run the steps again.

use crate::App;
use crate::api::{Failure, bad};
use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use i18n::Key;
use protocol::{Author, Part, Person};
use std::sync::Arc;

/// The most steps the bot is shown.
const STEPS_MAX: usize = 40;

pub(crate) fn routes() -> Router<Arc<App>> {
    Router::new().route("/api/messages/{message}/skill", post(save_as_skill))
}

async fn save_as_skill(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(message): Path<String>) -> Result<Json<serde_json::Value>, Failure> {
    let Some(m) = app.hub.message(&message).await? else { return Err(bad(Key::SkillFromTurnNone)) };
    let Some(chat) = app.hub.chat(&m.chat).await?.filter(|c| c.owner == me.id) else { return Err(bad(Key::SkillFromTurnNone)) };
    if !matches!(m.author, Author::Bot { .. }) {
        return Err(bad(Key::SkillFromTurnNone));
    }
    let steps: Vec<String> = m
        .parts
        .iter()
        .filter_map(|p| match p {
            Part::Tool { name, title, .. } => Some(match title { Some(t) => format!("- {name}: {}", crate::hub::excerpt(t, 200)), None => format!("- {name}") }),
            _ => None,
        })
        .take(STEPS_MAX)
        .collect();
    if steps.is_empty() {
        return Err(bad(Key::SkillFromTurnNoSteps));
    }
    // What the person asked: their last words before the answer.
    let asked: Option<String> = sqlx::query_scalar(
        "SELECT text FROM messages WHERE chat = ? AND author_kind = 'person' AND created_at <= ? ORDER BY created_at DESC, rowid DESC LIMIT 1",
    )
    .bind(&chat.id)
    .bind(m.created_at)
    .fetch_optional(&app.hub.read)
    .await
    .map_err(anyhow::Error::from)?;
    let asked = asked.map(|a| format!("Their message was: {:?}\n", crate::hub::excerpt(&a, 600))).unwrap_or_default();
    let prompt = format!(
        "[The person asked you to save how you did one of your answers as a skill, so it goes the same way next time.]\n\
         {asked}Your answer took these steps:\n{}\n\n\
         Propose it as a skill with skill_propose: keep the steps that did the work and drop the dead ends and retries; \
         make the values from their message (names, dates, amounts, addresses, files) what the skill asks for or reads \
         from the request, not fixed words. Do not run the steps again. Say in one line what you proposed.",
        steps.join("\n")
    );
    app.runners.send(&chat, crate::runner::Command::Pressed { prompt, marks: Default::default() }).await;
    Ok(Json(serde_json::json!({ "started": true })))
}
