//! What a person's bots learned, in one answer: how many notes and skills each keeps, what it asks about, the skills
//! it proposes, and what changed lately in its notes and skills. Each is still read and answered where it was; this only
//! gathers them, so the person sees in one place what to look over.

use crate::App;
use crate::access::Caller;
use crate::api::Failure;
use crate::hub::Use;
use axum::Json;
use axum::extract::State;
use protocol::{Learned, LearnedBot};
use std::collections::HashMap;
use std::sync::Arc;

/// `GET /api/learned`: of the bots the caller may change.
pub async fn route(State(app): State<Arc<App>>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<Learned>, Failure> {
    Ok(Json(of(&app, &caller.person.id).await?))
}

pub async fn of(app: &App, person: &str) -> anyhow::Result<Learned> {
    let bots: Vec<String> = app.hub.bots(person).await?.into_iter().filter(|b| b.archived != Some(true)).map(|b| b.id).filter(|b| app.hub.use_of(person, b) >= Some(Use::Edit)).collect();
    let now = crate::now_ms();
    let notes: HashMap<String, i64> =
        sqlx::query_as("SELECT bot, COUNT(*) FROM notes WHERE owner = ? AND bot IS NOT NULL AND (expires_at IS NULL OR expires_at > ?) GROUP BY bot")
            .bind(person)
            .bind(now)
            .fetch_all(&app.hub.read)
            .await?
            .into_iter()
            .collect();
    let (data, ids) = (app.config.data_dir.clone(), bots.clone());
    let skills: Vec<usize> = tokio::task::spawn_blocking(move || ids.iter().map(|b| crate::skills::list(&data, b).map_or(0, |s| s.len())).collect()).await?;
    Ok(Learned {
        flags: crate::memory_flags::open(app, person).await?.flags,
        suggestions: crate::skill_suggestions::list(app, person).await?,
        note_suggestions: crate::run_lessons::list(app, person).await?,
        skill_changes: crate::skill_history::list(app, person, &bots).await?,
        note_changes: crate::note_history::list(app, person).await?.changes,
        bots: bots
            .into_iter()
            .zip(skills)
            .map(|(bot, skills)| LearnedBot { notes: u32::try_from(notes.get(&bot).copied().unwrap_or(0)).unwrap_or(u32::MAX), skills: u32::try_from(skills).unwrap_or(u32::MAX), bot })
            .collect(),
    })
}
