//! How a person's bots keep notes, for that person alone: the embeddings model that lets search find notes by meaning,
//! how often a bot goes over a chat to update its notes, whether quiet chats are looked over for loose ends, the hours
//! they are reminded in (`person_hours`), and what bots may start by themselves (`proactivity`). Kept on the person,
//! not on the server or a bot, because the notes are the person's and the text of them goes to a provider only when
//! the person chose one.

use crate::App;
use crate::api::{Body, Failure, bad, body};
use axum::Json;
use axum::extract::State;
use i18n::Key;
use protocol::{EditMemorySettings, MemorySettings, Person};
use std::sync::Arc;

/// How many of the person's turns pass between two reviews of a chat; 0 is never.
pub const REVIEW_CHOICES: [u32; 4] = [0, 10, 20, 40];

/// The person's settings.
pub async fn read(app: &App, person: &str) -> anyhow::Result<MemorySettings> {
    let row: Option<(String, i64, bool)> =
        sqlx::query_as("SELECT memory_embeddings, memory_review_every, loose_ends FROM people WHERE id = ?").bind(person).fetch_optional(&app.hub.read).await?;
    let (embeddings, every, loose_ends) = row.unwrap_or_else(|| (String::new(), 20, true));
    let hours = crate::person_hours::of(app, person).await?;
    let mut settings = MemorySettings {
        embeddings,
        review_every: u32::try_from(every).unwrap_or(20),
        loose_ends,
        work_finder: crate::work_finder::on(app, person).await?,
        remind_from: u8::try_from(hours.from).ok(),
        remind_until: u8::try_from(hours.until).ok(),
        ..Default::default()
    };
    crate::proactivity::read_into(app, person, &mut settings).await?;
    Ok(settings)
}

/// The provider and the model id of an embeddings model, or why it is not one.
pub fn embeddings_model(model: &str) -> Option<(&str, &str)> {
    let (provider, id) = engine::codezal::split_model(model)?;
    // Anthropic has no embeddings endpoint; every other provider here speaks the OpenAI shape.
    let probe = engine::codezal::Provider { id: provider.into(), api_key: String::new(), base_url: None };
    (engine::codezal::endpoint(&probe).0 != "anthropic").then_some((provider, id))
}

pub async fn get(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<MemorySettings>, Failure> {
    Ok(Json(read(&app, &me.id).await?))
}

pub async fn edit(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    b: Body<EditMemorySettings>,
) -> Result<Json<MemorySettings>, Failure> {
    let edit = body(b)?;
    let embeddings = edit.embeddings.as_deref().map(str::trim);
    if let Some(m) = embeddings
        && !m.is_empty()
        && embeddings_model(m).is_none()
    {
        return Err(bad(Key::MemoryEmbeddingsModel));
    }
    if edit.review_every.is_some_and(|n| !REVIEW_CHOICES.contains(&n)) {
        return Err(bad(Key::MemoryReviewEvery));
    }
    crate::proactivity::check(&edit)?;
    if edit.remind_from.is_some() || edit.remind_until.is_some() {
        crate::person_hours::choose(&app, &me.id, edit.remind_from, edit.remind_until).await?;
    }
    if let Some(zone) = edit.timezone.as_deref() {
        crate::person_hours::heard(&app, &me.id, zone).await?;
    }
    crate::proactivity::edit(&app, &me, &edit).await?;
    save(&app, &me.id, embeddings, edit.review_every, edit.loose_ends).await?;
    // A new model means every note needs a new vector.
    if embeddings.is_some() {
        app.memory_work.notes_changed();
    }
    Ok(Json(read(&app, &me.id).await?))
}

async fn save(app: &App, person: &str, embeddings: Option<&str>, review_every: Option<u32>, loose_ends: Option<bool>) -> anyhow::Result<()> {
    let mut w = app.hub.writer().await;
    if let Some(m) = embeddings {
        sqlx::query("UPDATE people SET memory_embeddings = ? WHERE id = ?").bind(m).bind(person).execute(&mut *w).await?;
    }
    if let Some(n) = review_every {
        sqlx::query("UPDATE people SET memory_review_every = ? WHERE id = ?").bind(n).bind(person).execute(&mut *w).await?;
    }
    if let Some(on) = loose_ends {
        sqlx::query("UPDATE people SET loose_ends = ? WHERE id = ?").bind(on).bind(person).execute(&mut *w).await?;
    }
    Ok(())
}
