//! A routine that keeps failing asks its own bot how to mend it. When the person is told a routine failed its last
//! runs (`routine_health::tell_if_failing`, at most once a week), the same advice the person can ask for on the
//! routine's page (`routine_trials`) is started by itself; once the bot answers, the person is told in the same chat
//! that a suggestion is ready.
//!
//! The suggestion's words are not written in the chat: the advice reads the runs' outputs, which may hold text from
//! outside (a mail, a page), and the chat is what the notes review learns from. The bot finds them with the routine
//! (`routine_read`, [`pending`]) when the person asks to see or apply them, and the routine stays as it is until the
//! person does. Advice is not started for a bot that cannot be held to looking, a paused one, or a routine that was
//! given advice in the last week.

use crate::App;
use protocol::{Routine, RoutineAdvice, RoutineStep, RoutineTrial, StartTrial, TrialKind, TrialStatus};

/// What marks a trial as started here, so its end is told in the chat.
const MARK: &str = "mend:";
const DAY: i64 = 86_400_000;
/// How long after one advice on a routine another is started by itself.
const AGAIN_AFTER: i64 = 7 * DAY;
/// How long a suggestion not applied is shown with the routine.
const SHOWN_FOR: i64 = 14 * DAY;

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

/// After a trial ended: one started here and answered with advice that changes something is told in the chat.
pub(crate) async fn trial_ended(app: &App, trial: &RoutineTrial) {
    if crate::routine_triggers::noted(app, &trial.routine, &format!("{MARK}{}", trial.id)).await.is_none() {
        return;
    }
    let (TrialStatus::Done, Some(advice)) = (trial.status, &trial.advice) else { return };
    let said = async {
        let (owner, routine) = crate::routines::get(app, &trial.routine).await?.ok_or_else(|| anyhow::anyhow!("the routine is gone"))?;
        if changes(&routine.prompt, &routine.steps, advice).is_none() {
            return anyhow::Ok(());
        }
        let (_, bot) = app.hub.bot(&routine.bot).await?.ok_or_else(|| anyhow::anyhow!("the routine's bot is gone"))?;
        let chat = crate::run_place::chat_for_run(app, &owner, &routine).await?;
        let text = if routine.follows_work {
            i18n::Text::from(i18n::Key::WorkFinderMendAdvice)
        } else {
            i18n::Text::with(i18n::Key::RoutineMendAdvice, [("routine", routine.name.clone())])
        };
        let text = text.render(app.locale_of(&owner));
        app.hub.add_bot_message(&chat, &bot, &text).await?;
        Ok(())
    };
    if let Err(e) = said.await {
        tracing::warn!(trial = trial.id, "cannot tell the advice for a failing routine: {e:#}");
    }
}

/// The latest suggestion for `routine` that is not in it yet, as `routine_read` tells the bot; empty without one.
pub(crate) async fn pending(app: &App, routine: &Routine) -> anyhow::Result<String> {
    let now = crate::now_ms();
    let trials = crate::routine_trials::trials(app, &routine.id).await?;
    let latest = trials.iter().find(|t| t.kind == TrialKind::Advice && t.status == TrialStatus::Done && now - t.started_at < SHOWN_FOR);
    let Some((advice, changes)) = latest.and_then(|t| t.advice.as_ref()).and_then(|a| Some((a, changes(&routine.prompt, &routine.steps, a)?))) else {
        return Ok(String::new());
    };
    Ok(format!(
        "\nA suggestion from its last runs, not applied (show it when the person asks; apply it with routine_update only \
         when they ask you to): {}\nIts new instructions:\n{changes}",
        advice.why.trim()
    ))
}

/// The new instructions the advice gives, as the person reads them: the routine's own, then each changed bot step by
/// its place; none when it changes nothing.
fn changes(prompt: &str, steps: &[RoutineStep], advice: &RoutineAdvice) -> Option<String> {
    let mut out = vec![];
    if advice.prompt.trim() != prompt.trim() {
        out.push(advice.prompt.trim().to_owned());
    }
    // A step already as advised changes nothing: the person may have applied the advice since.
    for step in &advice.steps {
        if let Some(n) = steps.iter().position(|s| s.id == step.id && s.prompt.trim() != step.prompt.trim()) {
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
        // Once applied, it changes nothing.
        let applied = [steps[0].clone(), RoutineStep { prompt: "Sum it up in three lines.".into(), ..steps[1].clone() }];
        assert_eq!(changes("Check the mail since the last run.", &applied, &new), None);
    }
}
