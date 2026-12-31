//! Cases when a change is proposed for what they check: a bot's instructions, one of its skills or a routine. They run on
//! the proposed text before the person is asked. A case that fails goes back to the bot with what was wrong, twice at
//! most; after that, or when the bot stands by its text and proposes the same again, the person gets the proposal with
//! what did not pass. Nothing here says yes for the person, and nothing keeps a proposal from them for good.

use super::{RUN_COLUMNS, fingerprint, judge, kind_name, list, of_target, one_run, run, run_of};
use crate::notes::Error;
use crate::{App, now_ms};
use i18n::{Key, Text};
use protocol::{Bot, CaseEvidence, CaseRun, CaseRunStatus, CaseStatus, CaseTarget};
use std::time::{Duration, Instant};

/// How many failed runs in a row go back to the bot, and how long they count.
const FIXES: i64 = 2;
const IN_A_ROW: i64 = 2 * 3_600_000;
/// What a run says of a text holds this long, while no case changed.
const HOLDS: i64 = 86_400_000;
/// How long a bot's tool waits for the cases, under the time an agent waits for a tool.
pub(super) const TOOL_WAIT: Duration = Duration::from_secs(8 * 60);
/// A card shown in the same call as its cases waits for the person too, so the cases may have taken only this long.
const BEFORE_A_CARD: Duration = Duration::from_secs(100);

/// A text proposed to `person` for `target` of `bot`.
pub(crate) struct Proposal<'a> {
    pub person: &'a str,
    pub bot: &'a Bot,
    pub target: CaseTarget,
    pub text: &'a str,
    /// The same call then waits for the person on a card.
    pub card: bool,
}

pub(crate) enum Verdict {
    /// On to the person, with what the cases found when there are any.
    Go(Option<CaseEvidence>),
    /// Not yet, and why, for the bot; `failed` when a case did not pass.
    Back { failed: bool, why: String },
}

/// Runs the cases on a proposed text, or reads what they said of it a moment ago.
pub(crate) async fn check(app: &App, p: &Proposal<'_>) -> anyhow::Result<Verdict> {
    let cases = of_target(app, p.person, &p.bot.id, Some(&p.target)).await?;
    if cases.is_empty() || run::why_not(p.bot).is_some() {
        return Ok(Verdict::Go(None));
    }
    let back = |failed, why: String| Ok(Verdict::Back { failed, why });
    let began = Instant::now();
    let known = latest(app, p.person, &p.bot.id, &p.target, p.text, true).await?.filter(|r| r.error.is_none() && r.status != CaseRunStatus::Stopped);
    let told_before = known.as_ref().is_some_and(|r| r.status != CaseRunStatus::Running);
    let id = match known {
        Some(r) => r.id,
        None => {
            let ask = run::Ask { person: p.person, bot: p.bot, origin: "proposal", cases, target: Some(p.target.clone()), text: Some(p.text.to_owned()) };
            match run::start(app, ask).await {
                Ok(r) => r.id,
                Err(Error::Refused(why)) => return back(false, format!("The cases that check this could not run: {} Try again in a minute.", why.render(i18n::Locale::En))),
                Err(Error::Other(e)) => return Err(e),
            }
        }
    };
    if !run::wait(&id, TOOL_WAIT).await {
        return back(false, "The cases that check this still run. Call this again with the same text in a few minutes.".into());
    }
    let Some(r) = one_run(app, p.person, &p.bot.id, &id).await? else { return Ok(Verdict::Go(None)) };
    let evidence = Some(evidence_of(&r));
    let failed = r.results.iter().any(|c| c.status == CaseStatus::Failed);
    if told_before {
        return Ok(Verdict::Go(evidence));
    }
    if failed {
        let tries = failed_in_a_row(app, p).await?;
        if tries <= FIXES {
            return back(
                true,
                format!(
                    "Not proposed yet: the cases kept for this do not all pass with your text. {}\n\nChange your text so that they pass and call this again; {} more \
                     tries go back to you, then the person sees it as it is. If a case is what is wrong and not your text, call this again with the same text: the \
                     person then sees both.",
                    judge::words(&r),
                    FIXES - tries
                ),
            );
        }
    }
    if p.card && began.elapsed() > BEFORE_A_CARD {
        return back(false, format!("{} Call this again with the same text now, and the person is asked.", judge::words(&r)));
    }
    Ok(Verdict::Go(evidence))
}

/// Runs the cases of `target` without waiting for them, on `text` when it is not what is saved. Cases that cannot run now
/// are passed over: the person can run them.
pub(crate) async fn in_background(app: &App, person: &str, bot: &Bot, target: CaseTarget, text: Option<String>) {
    let started = async {
        let cases = of_target(app, person, &bot.id, Some(&target)).await?;
        if cases.is_empty() {
            return Ok(());
        }
        let origin = if text.is_some() { "proposal" } else { "change" };
        run::start(app, run::Ask { person, bot, origin, cases, target: Some(target), text }).await.map(|_| ())
    };
    if let Err(e) = started.await {
        tracing::info!(bot = bot.id, "a bot's cases did not run after a change: {e}");
    }
}

/// The failed runs of proposals for the same thing since one passed.
async fn failed_in_a_row(app: &App, p: &Proposal<'_>) -> anyhow::Result<i64> {
    Ok(sqlx::query_scalar(
        "SELECT COUNT(*) FROM bot_case_runs WHERE bot = ?1 AND person = ?2 AND origin = 'proposal' AND kind = ?3 AND of = ?4 AND status = 'failed' AND started_at > ?5
            AND started_at > (SELECT COALESCE(MAX(started_at), 0) FROM bot_case_runs WHERE bot = ?1 AND person = ?2 AND origin = 'proposal' AND kind = ?3 AND of = ?4 AND status = 'passed')",
    )
    .bind(&p.bot.id)
    .bind(p.person)
    .bind(kind_name(p.target.kind))
    .bind(p.target.of.as_deref().unwrap_or_default())
    .bind(now_ms() - IN_A_ROW)
    .fetch_one(&app.hub.read)
    .await?)
}

/// The person's last run of `target`'s cases on `text`; with `good`, only one that still says something of it.
async fn latest(app: &App, person: &str, bot: &str, target: &CaseTarget, text: &str, good: bool) -> anyhow::Result<Option<CaseRun>> {
    let row = sqlx::query(&format!(
        "SELECT {RUN_COLUMNS} FROM bot_case_runs WHERE bot = ?1 AND person = ?2 AND tried = ?3
            AND (NOT ?4 OR (started_at > ?5 AND started_at >= (SELECT COALESCE(MAX(changed_at), 0) FROM bot_cases WHERE bot = ?1 AND kind = ?6 AND of = ?7)))
          ORDER BY started_at DESC, rowid DESC LIMIT 1"
    ))
    .bind(bot)
    .bind(person)
    .bind(fingerprint(target, text))
    .bind(good)
    .bind(now_ms() - HOLDS)
    .bind(kind_name(target.kind))
    .bind(target.of.as_deref().unwrap_or_default())
    .fetch_optional(&app.hub.read)
    .await?;
    Ok(row.map(|r| run_of(app, person, &r)))
}

fn evidence_of(r: &CaseRun) -> CaseEvidence {
    let costs: Vec<f64> = r.results.iter().filter_map(|c| c.cost_usd).collect();
    CaseEvidence {
        run: r.id.clone(),
        running: r.status == CaseRunStatus::Running,
        passed: r.results.iter().filter(|c| c.status == CaseStatus::Passed).count() as u32,
        count: r.count,
        failed: r.results.iter().filter(|c| c.status != CaseStatus::Passed).map(|c| c.name.clone()).collect(),
        model: r.model.clone(),
        tokens: r.results.iter().map(|c| c.tokens).sum(),
        cost_usd: (!costs.is_empty()).then(|| costs.iter().sum()),
    }
}

/// How `text` did in the cases of `target` when they last ran on it for the person.
pub(crate) async fn evidence(app: &App, person: &str, bot: &str, target: &CaseTarget, text: &str) -> anyhow::Result<Option<CaseEvidence>> {
    Ok(latest(app, person, bot, target, text, false).await?.map(|r| evidence_of(&r)))
}

/// The evidence in a line for the person.
pub(crate) fn line(app: &App, person: &str, e: &CaseEvidence) -> String {
    let locale = app.locale_of(person);
    let tokens = Text::with(Key::CasesTokens, [("tokens", e.tokens.to_string())]).render(locale);
    let ran = e.model.clone().into_iter().chain([tokens]).chain(e.cost_usd.map(|c| format!("${c:.2}"))).collect::<Vec<_>>().join(", ");
    let (key, names) = if e.passed == e.count { (Key::CasesAllPassed, String::new()) } else { (Key::CasesSomePassed, e.failed.join(", ")) };
    Text::with(key, [("passed", e.passed.to_string()), ("count", e.count.to_string()), ("names", names), ("ran", ran)]).render(locale)
}

/// What the bot is told of the evidence that went to the person with its proposal; nothing when there is none.
pub(crate) fn for_bot(e: Option<&CaseEvidence>) -> String {
    match e {
        None => String::new(),
        Some(e) if e.passed == e.count => format!(" All {} cases kept for it passed.", e.count),
        Some(e) => format!(" {} of {} cases kept for it passed; not these: {}. The person sees that, so say why in a line.", e.passed, e.count, e.failed.join(", ")),
    }
}

/// Whether the bot has any case `person` may run.
pub(super) async fn any(app: &App, person: &str, bot: &str) -> bool {
    list(app, person, bot).await.is_ok_and(|cases| cases.iter().any(|c| !c.waiting))
}
