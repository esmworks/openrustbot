//! What a routine's runs show that could be mended or done better, read from its runs with no AI: a routine that
//! keeps failing, a step that fails with nowhere to go, waits nobody answers, runs that mostly say nothing while
//! nothing is checked first, and a routine that is on but never runs. Also how each saved version's runs went, so
//! an edit can be judged by its results.

use crate::App;
use crate::now_ms;
use protocol::{HealthFinding, Routine, RoutineAttention, RoutineHealth, RoutineVersion, RoutinesHealth, StepKind, VersionStats};
use sqlx::Row;
use crate::routines::get;

/// The days the health of a routine looks back over.
const HEALTH_DAYS: i64 = 30;

const DAY: i64 = 86_400_000;
/// The days a finding looks back over, as the health card does.
const LOOK_BACK_DAYS: i64 = 30;
/// Failed runs in a row that make a routine failing.
const FAILING_IN_A_ROW: u32 = 3;
/// Failures of one step, or waits that ended unanswered, that make a finding.
const STEP_FAILS: u32 = 3;
const WAITS_UNANSWERED: u32 = 2;
/// Runs, and the share of them that said nothing, that make a routine mostly quiet.
const QUIET_RUNS_MIN: u32 = 5;
const QUIET_SHARE: f64 = 0.8;

/// Whether an earlier version turned `routine` off after its failures and it stayed off since: the mark it wrote in
/// the routine's chat comes after the routine's last run.
async fn turned_off_by_failures(app: &App, routine: &Routine) -> anyhow::Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM messages WHERE chat = ? AND text LIKE 'Routine turned off after %'
         AND created_at >= COALESCE((SELECT MAX(ended_at) FROM routine_runs WHERE routine = ? AND status != 'skipped'), 0))",
    )
    .bind(&routine.chat)
    .bind(&routine.id)
    .fetch_one(&app.hub.read)
    .await?)
}

/// The findings for `routine`, whose last 30 days `h` counted; the most pressing first.
pub async fn findings(app: &App, routine: &Routine, h: &RoutineHealth) -> anyhow::Result<Vec<HealthFinding>> {
    let since = crate::now_ms() - LOOK_BACK_DAYS * DAY;
    let mut out = vec![];

    let latest: Vec<Option<String>> = sqlx::query_scalar("SELECT outcome FROM routine_runs WHERE routine = ? AND status NOT IN ('skipped', 'running', 'waiting') ORDER BY started_at DESC LIMIT ?")
        .bind(&routine.id)
        .bind(crate::routines::STOP_AFTER_FAILURES.max(i64::from(FAILING_IN_A_ROW)))
        .fetch_all(&app.hub.read)
        .await?;
    let in_a_row = latest.iter().take_while(|o| o.as_deref() == Some("failed")).count() as u32;
    // One an earlier version turned off after its failures (its chat says so, after its last run) waits for the person;
    // one the person switched off is theirs; one still on keeps failing.
    if !routine.enabled && i64::from(in_a_row) >= crate::routines::STOP_AFTER_FAILURES && turned_off_by_failures(app, routine).await? {
        out.push(HealthFinding { code: "turned-off".into(), count: in_a_row, ..Default::default() });
    } else if routine.enabled && in_a_row >= FAILING_IN_A_ROW {
        out.push(HealthFinding { code: "failing".into(), count: in_a_row, ..Default::default() });
    }

    // Its bot's sign-in was refused: its times wait until it works again, which only the person can mend.
    if routine.enabled && crate::routine_retry::signed_out_since(app, &routine.id, crate::now_ms()).await.is_some() {
        out.push(HealthFinding { code: "signed-out".into(), count: 1, ..Default::default() });
    }

    // Steps are known by their ids: a run went through the steps the routine had then, which an edit since may have
    // moved, and a step gone since has nothing to mend.
    let step_of = |id: &str| routine.steps.iter().find(|s| s.id == id);
    // A step that fails with no route for its failure ends the run each time.
    let failed_steps: Vec<(String, i64)> = sqlx::query_as(
        "SELECT s.step, COUNT(*) FROM routine_step_runs s JOIN routine_runs r ON r.id = s.run
         WHERE r.routine = ? AND r.started_at >= ? AND s.status = 'failed' AND s.step IS NOT NULL GROUP BY s.step",
    )
    .bind(&routine.id)
    .bind(since)
    .fetch_all(&app.hub.read)
    .await?;
    for (id, count) in failed_steps {
        let Some(step) = step_of(&id) else { continue };
        let count = u32::try_from(count).unwrap_or(u32::MAX);
        if count >= STEP_FAILS && step.on_error.is_none() && !matches!(step.kind, StepKind::Wait | StepKind::Approval) {
            out.push(HealthFinding { code: "step-fails".into(), step: Some(step.id.clone()), count, ..Default::default() });
        }
    }
    // A wait that ran out stops its step with the reason the engine words for it; a "no" from the person is an answer.
    let unanswered: Vec<(String, i64)> = sqlx::query_as(
        "SELECT s.step, COUNT(*) FROM routine_step_runs s JOIN routine_runs r ON r.id = s.run
         WHERE r.routine = ? AND r.started_at >= ? AND s.status = 'stopped' AND s.step IS NOT NULL
         AND (s.reason LIKE ? OR s.reason LIKE ?) GROUP BY s.step",
    )
    .bind(&routine.id)
    .bind(since)
    .bind(format!("{}%", crate::routines::UNANSWERED_WORDS))
    .bind(format!("{}%", crate::routines::NOT_COME_WORDS))
    .fetch_all(&app.hub.read)
    .await?;
    for (id, count) in unanswered {
        let Some(step) = step_of(&id).filter(|s| matches!(s.kind, StepKind::Wait | StepKind::Approval)) else { continue };
        let count = u32::try_from(count).unwrap_or(u32::MAX);
        if count >= WAITS_UNANSWERED {
            out.push(HealthFinding { code: "wait-times-out".into(), step: Some(step.id.clone()), count, ..Default::default() });
        }
    }

    // Runs that only find nothing to say cost a turn each; a check before the run could skip them for free.
    let checked_first = !routine.settings.checks.is_empty() || routine.settings.watch_url.is_some() || routine.settings.watch_tool.is_some() || routine.settings.gate;
    if !checked_first && h.total >= QUIET_RUNS_MIN && f64::from(h.quiet) >= QUIET_SHARE * f64::from(h.total) {
        let cost: Option<f64> = sqlx::query_scalar(
            "SELECT SUM(u.cost_usd) FROM routine_run_turns t JOIN routine_runs r ON r.id = t.run JOIN turn_usage u ON u.turn = t.turn
             WHERE r.routine = ? AND r.started_at >= ? AND r.outcome = 'quiet'",
        )
        .bind(&routine.id)
        .bind(since)
        .fetch_one(&app.hub.read)
        .await?;
        out.push(HealthFinding { code: "mostly-quiet".into(), count: h.quiet, cost_usd: cost.filter(|c| *c > 0.0), ..Default::default() });
    }

    // A run planned for later, as a monthly or a one-time routine has, is a routine that runs, however long ago its
    // last run was.
    if routine.enabled && routine.next_run_at.is_none_or(|next| next <= crate::now_ms()) {
        let row = sqlx::query("SELECT created_at, (SELECT MAX(started_at) FROM routine_runs WHERE routine = ?) FROM routines WHERE id = ?")
            .bind(&routine.id)
            .bind(&routine.id)
            .fetch_optional(&app.hub.read)
            .await?;
        if let Some(row) = row {
            let created: i64 = row.get(0);
            let last: Option<i64> = row.get(1);
            if created < since && last.is_none_or(|l| l < since) {
                out.push(HealthFinding { code: "idle".into(), ..Default::default() });
            }
        }
    }
    let mut shown = vec![];
    for f in out {
        if !hidden(app, &routine.id, &f).await {
            shown.push(f);
        }
    }
    Ok(shown)
}

const HIDDEN_FOR: i64 = 30 * DAY;

fn hidden_key(code: &str, step: Option<&str>) -> String {
    format!("hidden:{code}:{}", step.unwrap_or(""))
}

async fn hidden(app: &App, routine: &str, f: &HealthFinding) -> bool {
    crate::routine_triggers::noted(app, routine, &hidden_key(&f.code, f.step.as_deref())).await.is_some_and(|at| crate::now_ms() - at < HIDDEN_FOR)
}

/// Hides a finding for a while, or mends it where that is plain: a wait nobody answers in time waits twice as long.
pub async fn act(app: &App, owner: &str, routine: Routine, action: &protocol::FindingAction) -> Result<(), crate::notes::Error> {
    if !action.apply {
        crate::routine_triggers::note(app, &routine.id, &hidden_key(&action.code, action.step.as_deref()), crate::now_ms()).await;
        return Ok(());
    }
    let refused = || crate::notes::Error::Refused(i18n::Key::RoutineFindingApply.into());
    if action.code != "wait-times-out" {
        return Err(refused());
    }
    let mut steps = routine.steps.clone();
    let step = steps.iter_mut().find(|s| Some(&s.id) == action.step.as_ref() && matches!(s.kind, StepKind::Wait | StepKind::Approval) && s.days.is_some_and(|d| d < 30)).ok_or_else(refused)?;
    step.days = step.days.map(|d| (d * 2).min(30));
    let id = routine.id.clone();
    let change = protocol::EditRoutine { steps: Some(steps), ..Default::default() };
    let before = routine.clone();
    let mended = crate::routines::edit(app, owner, routine, &change).await?;
    crate::access_log::routine(app, crate::access_log::person(app, owner).await.as_ref(), &mended, Some(&before), false).await;
    // Mended, it waits for runs under the longer wait to show again, rather than inviting a second doubling.
    crate::routine_triggers::note(app, &id, &hidden_key(&action.code, action.step.as_deref()), crate::now_ms()).await;
    Ok(())
}

/// The person's routines whose runs need a look, the most pressing first: those failing, then the others with a
/// finding or a trigger that does not work.
pub async fn of_owner(app: &App, owner: &str) -> anyhow::Result<RoutinesHealth> {
    let ids: Vec<String> = sqlx::query_scalar("SELECT r.id FROM routines r JOIN bots b ON b.id = r.bot WHERE r.owner = ? AND b.archived_at IS NULL ORDER BY r.name")
        .bind(owner)
        .fetch_all(&app.hub.read)
        .await?;
    let mut out = vec![];
    for id in ids {
        let h = crate::routines::health(app, &id).await?;
        let mut findings = h.findings;
        findings.extend(h.trigger_problems.into_iter().map(|code| HealthFinding { code, ..Default::default() }));
        if !findings.is_empty() {
            out.push(RoutineAttention { routine: id, findings });
        }
    }
    let weight = |a: &RoutineAttention| if a.findings.iter().any(|f| f.code == "failing") { 0 } else { 1 };
    out.sort_by_key(weight);
    Ok(RoutinesHealth { routines: out })
}

/// Each version's runs: those started while it was the routine's, from its save to the next one's. A version saved
/// before the oldest run kept has no count, since its runs are gone.
pub async fn with_stats(app: &App, routine: &str, mut versions: Vec<RoutineVersion>) -> anyhow::Result<Vec<RoutineVersion>> {
    let rows = sqlx::query("SELECT id, status, outcome, started_at, ended_at FROM routine_runs WHERE routine = ? AND status <> 'skipped'")
        .bind(routine)
        .fetch_all(&app.hub.read)
        .await?;
    let costs: std::collections::HashMap<String, f64> = sqlx::query_as::<_, (String, Option<f64>)>(
        "SELECT t.run, SUM(u.cost_usd) FROM routine_run_turns t JOIN routine_runs r ON r.id = t.run JOIN turn_usage u ON u.turn = t.turn
         WHERE r.routine = ? GROUP BY t.run",
    )
    .bind(routine)
    .fetch_all(&app.hub.read)
    .await?
    .into_iter()
    .map(|(run, cost)| (run, cost.unwrap_or(0.0)))
    .collect();
    let oldest = rows.iter().map(|r| r.get::<i64, _>(3)).min();
    // Newest first: each version runs until the one before it in the list.
    let mut until = i64::MAX;
    for v in &mut versions {
        let from = v.at;
        if oldest.is_none_or(|o| until <= o) {
            until = from;
            continue;
        }
        let mut s = VersionStats::default();
        let (mut took, mut measured) = (0i64, 0i64);
        for r in rows.iter().filter(|r| (from..until).contains(&r.get::<i64, _>(3))) {
            s.runs += 1;
            match r.get::<Option<String>, _>(2).as_deref() {
                Some("ok") => s.ok += 1,
                Some("quiet") => s.quiet += 1,
                Some(_) => s.failed += 1,
                None => {}
            }
            if let Some(ended) = r.get::<Option<i64>, _>(4) {
                took += (ended - r.get::<i64, _>(3)).max(0);
                measured += 1;
            }
            s.cost_usd += costs.get(&r.get::<String, _>(0)).copied().unwrap_or(0.0);
        }
        s.avg_ms = (measured > 0).then(|| took / measured);
        v.stats = Some(s);
        until = from;
    }
    Ok(versions)
}

/// How long after telling that a routine keeps failing it is told again.
const TOLD_AGAIN_AFTER: i64 = 7 * DAY;
const TOLD_KEY: &str = "told:failing";

/// After a run of `routine` failed: when its last runs all failed, tells the person once a week in its chat, with no
/// AI, so a routine that breaks while nobody looks at it does not stay broken; its bot is then asked how to mend it
/// (`routine_mend`).
pub(crate) async fn tell_if_failing(app: &App, owner: &str, routine: &str, why: &str) {
    let latest: Vec<Option<String>> = sqlx::query_scalar("SELECT outcome FROM routine_runs WHERE routine = ? AND status NOT IN ('skipped', 'running', 'waiting') ORDER BY started_at DESC LIMIT 10")
        .bind(routine)
        .fetch_all(&app.hub.read)
        .await
        .unwrap_or_default();
    let in_a_row = latest.iter().take_while(|o| o.as_deref() == Some("failed")).count();
    if in_a_row < FAILING_IN_A_ROW as usize {
        return;
    }
    let now = crate::now_ms();
    if crate::routine_triggers::noted(app, routine, TOLD_KEY).await.is_some_and(|at| now - at < TOLD_AGAIN_AFTER) {
        return;
    }
    crate::routine_triggers::note(app, routine, TOLD_KEY, now).await;
    let said = async {
        let (_, r) = crate::routines::get(app, routine).await?.ok_or_else(|| anyhow::anyhow!("the routine is gone"))?;
        let (_, bot) = app.hub.bot(&r.bot).await?.ok_or_else(|| anyhow::anyhow!("the routine's bot is gone"))?;
        let chat = crate::run_place::chat_for_run(app, owner, &r).await?;
        let why: String = why.chars().take(300).collect();
        // What follows the person's work is on the assistant's panel, not among the routines.
        let text = if r.follows_work {
            i18n::Text::with(i18n::Key::WorkFinderKeepsFailing, [("count", in_a_row.to_string()), ("why", why)])
        } else {
            i18n::Text::with(i18n::Key::RoutineKeepsFailing, [("routine", r.name.clone()), ("count", in_a_row.to_string()), ("why", why)])
        };
        let text = text.render(app.locale_of(owner));
        app.hub.add_bot_message(&chat, &bot, &text).await?;
        crate::routine_mend::ask(app, owner, &r).await;
        anyhow::Ok(())
    };
    if let Err(e) = said.await {
        tracing::warn!(routine, "cannot tell that a routine keeps failing: {e:#}");
    }
}

/// How the routine's runs of the last 30 days went.
pub async fn health(app: &App, routine: &str) -> anyhow::Result<RoutineHealth> {
    let since = now_ms() - HEALTH_DAYS * 86_400_000;
    let rows = sqlx::query("SELECT status, outcome, started_at, ended_at, repeats FROM routine_runs WHERE routine = ? AND started_at >= ?")
        .bind(routine)
        .bind(since)
        .fetch_all(&app.hub.read)
        .await?;
    let mut h = RoutineHealth::default();
    let (mut took, mut measured) = (0i64, 0i64);
    for r in &rows {
        let status: String = r.get(0);
        if status == "skipped" {
            h.skipped += r.try_get::<i64, _>(4).unwrap_or(1).max(1) as u32;
            continue;
        }
        h.total += 1;
        let outcome: Option<String> = r.get(1);
        let Some(outcome) = outcome else { continue };
        match outcome.as_str() {
            "ok" => h.ok += 1,
            "quiet" => h.quiet += 1,
            _ => h.failed += 1,
        }
        let started: i64 = r.get(2);
        if let Some(ended) = r.get::<Option<i64>, _>(3) {
            took += (ended - started).max(0);
            measured += 1;
        }
        h.since = Some(h.since.map_or(started, |s: i64| s.min(started)));
    }
    h.avg_ms = (measured > 0).then(|| took / measured);
    // A turn's cost is NULL when neither its engine nor the price list knew it; the sum leaves those out.
    let (cost, unknown): (Option<f64>, i64) = sqlx::query_as(
        "SELECT SUM(u.cost_usd), COUNT(*) - COUNT(u.cost_usd) FROM routine_run_turns t
         JOIN routine_runs r ON r.id = t.run JOIN turn_usage u ON u.turn = t.turn
         WHERE r.routine = ? AND r.started_at >= ?",
    )
    .bind(routine)
    .bind(since)
    .fetch_one(&app.hub.read)
    .await?;
    h.cost_usd = cost.unwrap_or(0.0);
    h.cost_unknown = unknown > 0;
    h.trigger_problems = crate::routine_triggers::problems(app, routine).await;
    if let Some((_, r)) = get(app, routine).await? {
        h.findings = crate::routine_health::findings(app, &r, &h).await?;
    }
    Ok(h)
}
