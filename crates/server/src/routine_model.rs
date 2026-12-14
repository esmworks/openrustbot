//! An agent step on the routine's own bot may run on a model of its own. A chat's agent is started on one model, so
//! the model is changed by starting the agent again (`runners.reload`), which keeps the chat's session: the step
//! goes on in the same conversation as the steps around it, and the bot still remembers what the run did before.
//! (A step asked of another bot, or in a chat of its own for that model, would have to be told what happened so
//! far, and its answer would not be part of the run's conversation.)
//!
//! The model is written on the run (`routine_runs.step_model`) before the agent is started again, and
//! `of_chat` reads it only while the run is running, so a run that ends any way, or waits, never leaves its chat on
//! it. Runs write in the person's main chat (`run_place`), so what the person writes there while the step goes on is
//! answered on the step's model too.

use crate::App;
use crate::notes::Error;
use i18n::{Key, Text};

/// The longest a step's model name is.
pub const MODEL_MAX: usize = 200;

/// A step's model as it is kept, or why it cannot be: written as the bot's own is, and for a codezal bot as
/// `provider/model`. Empty means the routine's model, else the bot's.
pub fn checked(engine: &str, model: Option<&str>, step: usize) -> Result<Option<String>, Error> {
    let Some(model) = model.map(str::trim).filter(|m| !m.is_empty()) else { return Ok(None) };
    let shape_ok = model.chars().count() <= MODEL_MAX && !model.chars().any(char::is_whitespace) && (engine != "codezal" || engine::codezal::split_model(model).is_some());
    if !shape_ok {
        return Err(Error::Refused(Text::with(Key::RoutineStepModel, [("step", step.to_string()), ("max", MODEL_MAX.to_string())])));
    }
    Ok(Some(model.to_owned()))
}

/// The model a running run holds its chat on for the step it is at.
pub async fn of_chat(app: &App, chat: &str) -> Option<String> {
    sqlx::query_scalar("SELECT step_model FROM routine_runs WHERE chat = ? AND status = 'running' AND step_model IS NOT NULL LIMIT 1")
        .bind(chat)
        .fetch_optional(&app.hub.read)
        .await
        .ok()
        .flatten()
}

/// Puts the run's chat on `model` (none: the routine's, else the bot's) for the step about to start, starting its
/// agent again when that is another model than it holds now.
pub async fn use_for_step(app: &App, run: &str, chat: &str, model: Option<&str>) -> anyhow::Result<()> {
    let model = model.map(str::trim).filter(|m| !m.is_empty());
    let held: Option<String> = sqlx::query_scalar("SELECT step_model FROM routine_runs WHERE id = ?").bind(run).fetch_optional(&app.hub.read).await?.flatten();
    if held.as_deref() == model {
        return Ok(());
    }
    // Written first: the agent reads it as it starts.
    sqlx::query("UPDATE routine_runs SET step_model = ? WHERE id = ?").bind(model).bind(run).execute(&mut *app.hub.writer().await).await?;
    reload(app, chat).await;
    Ok(())
}

/// Lets go of a model a step held the run's chat on, when it held one.
pub async fn release(app: &App, run: &str) {
    let held: Option<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT step_model, chat FROM routine_runs WHERE id = ?").bind(run).fetch_optional(&app.hub.read).await.ok().flatten();
    let Some((Some(_), chat)) = held else { return };
    if let Err(e) = sqlx::query("UPDATE routine_runs SET step_model = NULL WHERE id = ?").bind(run).execute(&mut *app.hub.writer().await).await {
        tracing::error!(run, "cannot let a routine's chat go back to its model: {e:#}");
        return;
    }
    if let Some(chat) = chat {
        reload(app, &chat).await;
    }
}

async fn reload(app: &App, chat: &str) {
    if let Ok(Some(chat)) = app.hub.chat(chat).await {
        app.runners.reload(&chat).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_model_is_written_as_the_bots_engine_takes_it() {
        assert_eq!(checked("claude", Some(" opus "), 1).unwrap().as_deref(), Some("opus"));
        assert_eq!(checked("claude", Some("  "), 1).unwrap(), None);
        assert_eq!(checked("claude", None, 1).unwrap(), None);
        assert!(checked("claude", Some("two words"), 1).is_err());
        assert!(checked("claude", Some(&"m".repeat(MODEL_MAX + 1)), 1).is_err());
        // A codezal bot names its provider.
        assert!(checked("codezal", Some("opus"), 1).is_err());
        assert_eq!(checked("codezal", Some("openai/gpt-5"), 1).unwrap().as_deref(), Some("openai/gpt-5"));
    }
}
