//! An agent step on the routine's own bot may run on a model of its own. The model is written on the run
//! (`routine_runs.step_model`) before the step starts. A run in the person's main chat goes on in a session of its own
//! for each turn (`routine_session`), which reads it as it starts, so the chat's own agent stays on the bot's model. A
//! run in the routine's own chat is that chat's agent's turn: its agent is started again on the model
//! (`runners.reload`), which keeps the chat's session, and `of_chat` reads it only while the run is running, so a run
//! that ends any way, or waits, never leaves its chat on it.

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

/// The model the agent of `chat` runs on, when it is not the bot's: the model of the step a run is at, else the
/// routine's own for the routine that runs (or is tried) there, or whose run goes on there now.
pub async fn model_of_chat(app: &App, chat: &str) -> Option<String> {
    let model = asked_model_of_chat(app, chat).await?;
    let engine: Option<String> =
        sqlx::query_scalar("SELECT b.engine FROM chats c JOIN bots b ON b.id = c.bot WHERE c.id = ?").bind(chat).fetch_optional(&app.hub.read).await.ok().flatten();
    suited(engine.as_deref().unwrap_or_default(), model, chat)
}

/// The model whose limit holds the agent of `chat`: the one it runs on. Only OpenCode has a limit of some of its models
/// (Go's), so for the others the bot's stands, and nothing is read.
pub(crate) async fn for_limits(app: &App, chat: &crate::hub::ChatRow) -> Option<String> {
    let own = if chat.engine == "opencode" { model_of_chat(app, &chat.id).await } else { None };
    own.or_else(|| chat.bot.model.clone())
}

/// The model of its own `run` is at, its step's or its routine's, whichever chat it writes in; none when that is the
/// bot's. Read for an OpenCode bot alone, as in [`for_limits`].
pub(crate) async fn of_run(app: &App, run: &str, engine: &str) -> Option<String> {
    if engine != "opencode" {
        return None;
    }
    let row: Option<(Option<String>, String)> = sqlx::query_as("SELECT r.step_model, o.settings FROM routine_runs r JOIN routines o ON o.id = r.routine WHERE r.id = ?")
        .bind(run)
        .fetch_optional(&app.hub.read)
        .await
        .unwrap_or_else(|e| {
            tracing::error!(run, "cannot read the run's model: {e:#}");
            None
        });
    let (step, settings) = row?;
    let model = step.or_else(|| serde_json::from_str::<protocol::RoutineSettings>(&settings).ok()?.model).filter(|m| !m.trim().is_empty())?;
    suited(engine, model, run)
}

/// The model a failed turn of `chat` ran on, which it names to the fallback and whose limit rests: `run`'s own for a
/// run in a session of its own, else the chat's.
pub(crate) async fn failed(app: &App, chat: &crate::hub::ChatRow, run: Option<&crate::routine_session::RunTurn>) -> String {
    if let Some(model) = run.and_then(|r| r.plan.model.clone()) {
        return model;
    }
    model_of_chat(app, &chat.id).await.or_else(|| chat.bot.model.clone()).unwrap_or_default()
}

/// The model a step, a trial or the routine asks the agent of `chat` to run on, whether or not its bot can.
async fn asked_model_of_chat(app: &App, chat: &str) -> Option<String> {
    let settings: Option<String> =
        sqlx::query_scalar("SELECT settings FROM routines WHERE chat = ?1 OR trial_chat = ?1 OR id = (SELECT routine FROM chats WHERE id = ?1) LIMIT 1")
            .bind(chat)
            .fetch_optional(&app.hub.read)
            .await
            .ok()
            .flatten();
    let own = settings.and_then(|s| serde_json::from_str::<protocol::RoutineSettings>(&s).ok()).and_then(|s| s.model);
    // A step with a model of its own, while it runs, comes before the routine's, and a trial's asked model before both.
    if let Some(tried) = crate::routine_trials::model_of_chat(app, chat).await {
        return Some(tried);
    }
    if let Some(step) = of_chat(app, chat).await {
        return Some(step);
    }
    // A run in the main chat goes on in a session of its own on its model (`routine_session`).
    own
}

/// The model a running run holds its chat on for the step it is at.
pub async fn of_chat(app: &App, chat: &str) -> Option<String> {
    sqlx::query_scalar(
        "SELECT r.step_model FROM routine_runs r JOIN routines o ON o.id = r.routine
          WHERE r.chat = ?1 AND o.chat = ?1 AND r.status = 'running' AND r.step_model IS NOT NULL LIMIT 1",
    )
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
    if !crate::routine_session::apart(app, run).await {
        reload(app, chat).await;
    }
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
    if let Some(chat) = chat
        && !crate::routine_session::apart(app, run).await
    {
        reload(app, &chat).await;
    }
}

/// Whether `model` is one a bot on `engine` can run: a codezal bot names its provider (`anthropic/claude-haiku-4-5`),
/// a Claude bot does not, as the CLI takes no provider's name. Other engines' names are left to them.
pub fn suits(engine: &str, model: &str) -> bool {
    match engine {
        "codezal" => engine::codezal::split_model(model).is_some(),
        "claude" => !model.contains('/'),
        _ => true,
    }
}

/// A routine's or a step's `model` for the agent of `chat`, on `engine`: none, so the bot's own model runs, when it is
/// not one that engine can run. A bot moved to another engine may still have routines written for the one before,
/// and such a run would otherwise fail every time it comes.
pub fn suited(engine: &str, model: String, chat: &str) -> Option<String> {
    if suits(engine, &model) {
        return Some(model);
    }
    tracing::warn!(chat, engine, model, "a routine's model does not suit its bot's engine; the bot's own model runs");
    None
}

/// Clears the models that the routines of `bot` give it, for the run and for its own steps, which a bot moved to
/// `engine` cannot run: the bot's own model runs them from then on. Says how many routines changed.
pub async fn fit_to_engine(conn: &mut sqlx::SqliteConnection, bot: &str, engine: &str) -> anyhow::Result<u64> {
    let routines: Vec<(String, String, String)> = sqlx::query_as("SELECT id, settings, steps FROM routines WHERE bot = ?").bind(bot).fetch_all(&mut *conn).await?;
    let mut changed = 0;
    for (id, settings, steps) in routines {
        let (settings, settings_changed) = fit_settings(&settings, engine);
        let (steps, steps_changed) = fit_steps(&steps, engine);
        if !settings_changed && !steps_changed {
            continue;
        }
        sqlx::query("UPDATE routines SET settings = ?, steps = ? WHERE id = ?").bind(settings).bind(steps).bind(&id).execute(&mut *conn).await?;
        tracing::info!(routine = id, engine, "a routine's model its bot's new engine cannot run was cleared");
        changed += 1;
    }
    Ok(changed)
}

fn unsuited(engine: &str, model: Option<&serde_json::Value>) -> bool {
    model.and_then(serde_json::Value::as_str).is_some_and(|m| !m.trim().is_empty() && !suits(engine, m.trim()))
}

fn fit_settings(settings: &str, engine: &str) -> (String, bool) {
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(settings) else { return (settings.to_owned(), false) };
    let Some(object) = value.as_object_mut().filter(|o| unsuited(engine, o.get("model"))) else { return (settings.to_owned(), false) };
    object.insert("model".into(), serde_json::Value::Null);
    (value.to_string(), true)
}

fn fit_steps(steps: &str, engine: &str) -> (String, bool) {
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(steps) else { return (steps.to_owned(), false) };
    let mut changed = false;
    for step in value.as_array_mut().into_iter().flatten().filter_map(serde_json::Value::as_object_mut) {
        if unsuited(engine, step.get("model")) {
            step.insert("model".into(), serde_json::Value::Null);
            changed = true;
        }
    }
    if changed { (value.to_string(), true) } else { (steps.to_owned(), false) }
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

    #[test]
    fn a_model_written_for_the_other_engine_is_left_for_the_bots_own() {
        assert!(suits("codezal", "anthropic/claude-haiku-4-5"));
        assert!(!suits("codezal", "haiku"));
        assert!(suits("claude", "haiku"));
        assert!(!suits("claude", "anthropic/claude-haiku-4-5"));
        assert_eq!(suited("codezal", "haiku".into(), "c"), None);
        assert_eq!(suited("codezal", "openai/gpt-5".into(), "c").as_deref(), Some("openai/gpt-5"));

        let (settings, changed) = fit_settings(r#"{"model":"haiku","missed":"run"}"#, "codezal");
        assert!(changed);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&settings).unwrap(), serde_json::json!({"model": null, "missed": "run"}));
        assert!(!fit_settings(r#"{"model":"openai/gpt-5"}"#, "codezal").1);
        assert!(!fit_settings(r#"{"model":null}"#, "codezal").1);

        let (steps, changed) = fit_steps(r#"[{"id":"a","model":"sonnet"},{"id":"b","model":"openai/gpt-5"},{"id":"c"}]"#, "codezal");
        assert!(changed);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&steps).unwrap(), serde_json::json!([{"id": "a", "model": null}, {"id": "b", "model": "openai/gpt-5"}, {"id": "c"}]));
        assert!(!fit_steps("[]", "codezal").1);
    }
}
