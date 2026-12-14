//! Which chat a routine's run writes in: the bot's main chat with the person, so the person reads their bot in one
//! place and a run's report reaches them where they talk with it. A chat of its own is opened only by the person.
//!
//! A routine with a model of its own, or one that only looks, holds the main chat to that while one of its runs goes
//! on there: the chat's agent is started again on the routine's model or held to looking when the run starts or comes
//! back from waiting, and let go when it waits or ends (`hold_for_run`). An agent is started on one model and held or
//! not as a whole, so what the person writes in the main chat meanwhile, and the turns of other runs going on there,
//! are answered under the same hold: looking only while any of those runs only looks, on the model of the oldest of
//! them that has one.
//!
//! The routine's own chat is still where it writes when the person has no main chat with the bot, or when a chat app
//! (Telegram, Slack, Discord, Teams) writes into the main chat: the app is sent each bot message there as it is
//! saved, a quiet run's answer before it is taken back.

use crate::App;
use protocol::{Routine, RoutineSettings};

/// Whether a run of a routine with these settings changes how the agent of the chat it runs in starts.
fn holds(settings: &RoutineSettings) -> bool {
    settings.report_only || settings.model.as_deref().is_some_and(|m| !m.trim().is_empty())
}

/// The settings of the routines whose runs go on in `chat` now, oldest run first, leaving out a routine whose own
/// chat it is (its settings hold there always). Several routines may run in the main chat at once.
pub async fn running_settings(app: &App, chat: &str) -> anyhow::Result<Vec<RoutineSettings>> {
    let settings: Vec<String> = sqlx::query_scalar(
        "SELECT o.settings FROM routine_runs r JOIN routines o ON o.id = r.routine
          WHERE r.chat = ?1 AND r.status = 'running' AND o.chat != ?1 ORDER BY r.started_at, r.id",
    )
    .bind(chat)
    .fetch_all(&app.hub.read)
    .await?;
    Ok(settings.iter().map(|s| serde_json::from_str(s)).collect::<Result<_, _>>()?)
}

/// Has the agent of the chat run `run` writes in started again once no turn runs, when its routine holds that chat to
/// a model or to looking: called as the run starts, comes back, waits or ends, so the agent takes the hold or lets it
/// go.
pub async fn hold_for_run(app: &App, run: &str) {
    let row: Option<(Option<String>, String, String)> = sqlx::query_as(
        "SELECT r.chat, o.chat, o.settings FROM routine_runs r JOIN routines o ON o.id = r.routine WHERE r.id = ?",
    )
    .bind(run)
    .fetch_optional(&app.hub.read)
    .await
    .ok()
    .flatten();
    let Some((Some(chat), own, settings)) = row else { return };
    if chat == own || !serde_json::from_str::<RoutineSettings>(&settings).is_ok_and(|s| holds(&s)) {
        return;
    }
    if let Ok(Some(row)) = app.hub.chat(&chat).await {
        app.runners.reload(&row).await;
    }
}

/// The chat a run of `routine` that `owner` starts now writes in: the owner's main chat with its bot, or the
/// routine's own when the owner has no chat of their own with the bot or a chat app writes into it.
pub async fn chat_for_run(app: &App, owner: &str, routine: &Routine) -> anyhow::Result<String> {
    let Some(main) = app.hub.main_chat(owner, &routine.bot).await? else { return Ok(routine.chat.clone()) };
    if crate::telegram::linked(app, &main).await || crate::chatapp_out::linked(app, &main).await.is_some() {
        return Ok(routine.chat.clone());
    }
    Ok(main)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_or_looking_only_holds_the_chat_a_run_goes_on_in() {
        assert!(!holds(&RoutineSettings::default()));
        assert!(holds(&RoutineSettings { report_only: true, ..Default::default() }));
        assert!(holds(&RoutineSettings { model: Some("claude-sonnet-5-5".into()), ..Default::default() }));
        assert!(!holds(&RoutineSettings { model: Some("  ".into()), ..Default::default() }));
    }
}
