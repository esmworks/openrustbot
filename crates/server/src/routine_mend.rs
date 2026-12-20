//! A routine that keeps failing asks its own bot how to mend it. When the person is told a routine failed its last
//! runs (`routine_health::tell_if_failing`, at most once a week), the same advice the person can ask for on the
//! routine's page (`routine_trials`) is started by itself; once the bot answers, its suggestion is written in the chat
//! the person was told in, with the whole new instructions, so the person reads it where they read the failure.
//!
//! What a run learned from failing is only proposed: the routine stays as it is until the person applies it, there or
//! by asking the bot. The advice reads the runs' outputs, which may hold text from outside (a mail, a page), so it is
//! never applied unasked. It is not started for a bot that cannot be held to looking, a paused one, or one whose
//! routine was given advice in the last week.

use crate::App;
use protocol::{Routine, RoutineAdvice, RoutineStep, RoutineTrial, StartTrial, TrialKind, TrialStatus};

/// What marks a trial as started here, so its end is told in the chat.
const MARK: &str = "mend:";
/// How long after one advice on a routine another is started by itself.
const AGAIN_AFTER: i64 = 7 * 86_400_000;

/// After the person was told `routine` keeps failing: asks its bot for advice, unless that is not to be done now.
pub(crate) async fn ask(app: &App, owner: &str, routine: &Routine) {
    let recent: Option<i64> = sqlx::query_scalar("SELECT MAX(started_at) FROM routine_trials WHERE routine = ? AND kind = 'advice'")
        .bind(&routine.id)
        .fetch_one(&app.hub.read)
        .await
        .unwrap_or_else(|e| {
            tracing::warn!(routine = routine.id, "cannot read the routine's last advice: {e:#}");
            Some(i64::MAX)
        });
    if recent.is_some_and(|at| crate::now_ms().saturating_sub(at) < AGAIN_AFTER) {
        return;
    }
    let start = StartTrial { kind: TrialKind::Advice, ..Default::default() };
    match crate::routine_trials::start_trial(app, owner, routine, &start).await {
        Ok(trial) => crate::routine_triggers::note(app, &routine.id, &format!("{MARK}{}", trial.id), crate::now_ms()).await,
        // A bot that cannot be held to looking, a paused one, or a trial already running: nothing to do.
        Err(e) => tracing::info!(routine = routine.id, "no advice for a failing routine: {e:?}"),
    }
}

/// After a trial ended: one started here and answered with advice is told in the routine's chat.
pub(crate) async fn trial_ended(app: &App, trial: &RoutineTrial) {
    if crate::routine_triggers::noted(app, &trial.routine, &format!("{MARK}{}", trial.id)).await.is_none() {
        return;
    }
    let (TrialStatus::Done, Some(advice)) = (trial.status, &trial.advice) else { return };
    let said = async {
        let (owner, routine) = crate::routines::get(app, &trial.routine).await?.ok_or_else(|| anyhow::anyhow!("the routine is gone"))?;
        let Some(changes) = changes(&routine.prompt, &routine.steps, advice) else { return anyhow::Ok(()) };
        let (_, bot) = app.hub.bot(&routine.bot).await?.ok_or_else(|| anyhow::anyhow!("the routine's bot is gone"))?;
        let chat = crate::run_place::chat_for_run(app, &owner, &routine).await?;
        let text = i18n::Text::with(i18n::Key::RoutineMendAdvice, [("routine", routine.name.clone()), ("why", advice.why.clone()), ("changes", changes)])
            .render(app.locale_of(&owner));
        app.hub.add_bot_message(&chat, &bot, &text).await?;
        Ok(())
    };
    if let Err(e) = said.await {
        tracing::warn!(trial = trial.id, "cannot tell the advice for a failing routine: {e:#}");
    }
}

/// The new instructions the advice gives, as the person reads them: the routine's own, then each changed bot step by
/// its place; none when it changes nothing.
fn changes(prompt: &str, steps: &[RoutineStep], advice: &RoutineAdvice) -> Option<String> {
    let mut out = vec![];
    if advice.prompt.trim() != prompt.trim() {
        out.push(advice.prompt.trim().to_owned());
    }
    for step in &advice.steps {
        if let Some(n) = steps.iter().position(|s| s.id == step.id) {
            out.push(format!("#{}: {}", n + 1, step.prompt.trim()));
        }
    }
    (!out.is_empty()).then(|| out.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{StepAdvice, StepKind};

    #[test]
    fn the_changes_name_new_instructions_and_steps_by_place_and_nothing_when_all_stays() {
        let steps = [
            RoutineStep { id: "a".into(), kind: StepKind::Agent, prompt: "Read it.".into(), ..Default::default() },
            RoutineStep { id: "b".into(), kind: StepKind::Agent, prompt: "Sum it up.".into(), ..Default::default() },
        ];
        let same = RoutineAdvice { why: "Fine.".into(), prompt: " Check the mail. ".into(), steps: vec![] };
        assert_eq!(changes("Check the mail.", &steps, &same), None);
        let new = RoutineAdvice {
            why: "Too long.".into(),
            prompt: "Check the mail since the last run.".into(),
            steps: vec![StepAdvice { id: "b".into(), prompt: "Sum it up in three lines.".into() }, StepAdvice { id: "gone".into(), prompt: "x".into() }],
        };
        assert_eq!(changes("Check the mail.", &steps, &new).as_deref(), Some("Check the mail since the last run.\n\n#2: Sum it up in three lines."));
    }
}
