//! A routine whose web address only posts (`RoutineSettings.hook_post`): the words of each call are written in its
//! chat as its bot's message, with no AI and so no cost, for a sender whose words are already the message (a
//! monitoring alert, a form's answer). The call is still recorded as a run, so the routine's history and health show
//! it, and its answer goes to the routine's chat-app channel as a run's would.
//!
//! The words are someone else's, so they go into the routine's own chat, cleaned of hidden text, even where its runs
//! write in the person's main chat: there they would stand as the bot's own words, which its later turns go on from
//! and the notes review learns from (`memory_review` leaves a routine's own chat out).

use protocol::{Routine, RoutineRun, RunOutcome, RunStatus};

use crate::App;
use crate::notes::Error;

/// Writes `given` in the routine's chat as its bot's message, with a run that says so.
pub async fn post(app: &App, routine: &Routine, given: &str) -> Result<RoutineRun, Error> {
    let chat = routine.chat.clone();
    let Some((_, bot)) = app.hub.bot(&routine.bot).await? else { return Err(Error::Other(anyhow::anyhow!("the routine's bot is gone"))) };
    let cleaned = engine::unseen::clean(given);
    let text = cleaned.trim();
    let text = if text.is_empty() { "(The call came with no words.)" } else { text };
    let said = app.hub.add_bot_message(&chat, &bot, text).await?;
    let now = crate::now_ms();
    let run = RoutineRun {
        id: crate::new_id(),
        routine: routine.id.clone(),
        slot: None,
        started_at: now,
        ended_at: Some(now),
        status: RunStatus::Done,
        reason: Some("Posted as it came, with no AI.".into()),
        message: Some(said.id.clone()),
        outcome: Some(RunOutcome::Ok),
        steps: vec![],
        resume_at: None,
        chat: Some(chat.clone()),
        repeats: None,
    };
    {
        let mut conn = app.hub.writer().await;
        sqlx::query(
            "INSERT INTO routine_runs (id, routine, started_at, ended_at, status, reason, message, outcome, chat, given)
             VALUES (?, ?, ?, ?, 'done', ?, ?, 'ok', ?, ?)",
        )
        .bind(&run.id)
        .bind(&run.routine)
        .bind(now)
        .bind(now)
        .bind(&run.reason)
        .bind(&said.id)
        .bind(&chat)
        .bind(given)
        .execute(&mut *conn)
        .await
        .map_err(anyhow::Error::from)?;
        // The run's result, as a step's output, is what goes to the routine's channel.
        sqlx::query("INSERT INTO routine_step_runs (run, position, status, output, started_at, ended_at) VALUES (?, 0, 'done', ?, ?, ?)")
            .bind(&run.id)
            .bind(text)
            .bind(now)
            .bind(now)
            .execute(&mut *conn)
            .await
            .map_err(anyhow::Error::from)?;
    }
    if let Some(app) = app.runners.app() {
        let id = run.id.clone();
        tokio::spawn(async move { crate::routines::send_result(&app, &id).await });
    }
    crate::routines::announce(app, &routine.id).await;
    Ok(run)
}
