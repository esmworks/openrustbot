//! Commands a bot adds to a routine, so the mechanical part of its work runs without a model: a command check that
//! wakes the bot only when there is work, or a command step that does a fixed part of the run itself. Both are faster
//! than a turn and spend no tokens, which matters most for a routine that often finds nothing to do.
//!
//! A command runs as written in the bot's computer, later and with nobody watching, so a bot never adds or changes
//! one by itself: every new command is shown whole to the person on a card, and only their yes adds it. A command
//! that would not fit on the card whole is refused, since a yes to half a command is no yes; a longer one is the
//! person's to write in the routine editor. A routine that has run well a few times gets its bot asked, once and at
//! the end of a run, whether some of that work could be such a command; the bot only offers it in its answer, and
//! adds it when the person says yes. Only a routine whose answer stays in the person's chat is asked: in a routine
//! with steps the answer is the next step's input, and elsewhere it goes out to other people.

use crate::App;
use anyhow::bail;
use protocol::{CheckKind, Routine, RoutineCheck, RoutineSettings, RoutineStep, StepKind};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};

/// The longest command a bot may add, so it shows whole on the card with its line around it. A file the command runs
/// would show only its name, and the bot could change the file after the yes.
pub const BOT_COMMAND_MAX: usize = 600;
/// What of the bot's reason for a command the card shows.
const WHY_MAX: usize = 200;
/// How many runs that went well come before the run whose bot is asked whether part of the work could be a command.
pub const OFFER_AFTER: i64 = 5;

/// What the bot is told at the end of the run it is asked in.
const OFFER_NOTE: &str = "This routine has now run well several times. Once you have the result, look at what this \
    run did: is part of it mechanical, the same every time with no judgment, like fetching a page or an API, comparing \
    a number, or looking for a new file, mail or item? That part could run as a command in your computer with no AI: \
    as a command check, which runs before each time and wakes you only when it finds work, or as a command step. It \
    is faster and spends no tokens on the times with nothing to do. If there is such a part, end your answer with one \
    short paragraph that offers it to the person: what the command would do, and roughly how much of a run it would \
    save. Write it even if this run has nothing else to report. Change nothing now: when the person says yes, add it \
    with routine_update, and they confirm the command on a card. If nothing in the run is mechanical, say nothing \
    about this.";

/// The lines a card shows for the commands `after` adds to routine `name` or changes from `before`, with `why`, the
/// bot's reason, after them; none when every command was there already. Refuses a command too long to show whole;
/// [`fits_card`] says whether they fit together.
pub fn new_commands(name: &str, before: (&RoutineSettings, &[RoutineStep]), after: (&RoutineSettings, &[RoutineStep]), why: Option<&str>) -> anyhow::Result<Vec<String>> {
    // What wakes the bot is part of what the person said yes to, not only the command.
    let kept_check = |c: &RoutineCheck| {
        before.0.checks.iter().any(|b| b.kind == CheckKind::Command && b.command.trim() == c.command.trim() && b.absent == c.absent && b.contains.trim() == c.contains.trim() && b.filter.trim() == c.filter.trim())
    };
    // A step's command reads what the step before it gave, so the person's yes is to the command where it stood: kept
    // while every step up to it is as it was and each route into it comes from a step that is as it was. A command
    // moved behind another step, or copied behind one, could read words of the bot's choosing.
    let kept_step = |at: usize, s: &RoutineStep| {
        let routes_in = |o: &&RoutineStep| [&o.next, &o.on_error, &o.on_reject].into_iter().any(|r| r.as_deref() == Some(s.id.as_str()));
        before.1.get(..=at).is_some_and(|b| Some(b) == after.1.get(..=at)) && after.1.iter().filter(routes_in).all(|o| before.1.contains(o))
    };
    let fits = |command: &str| {
        if command.chars().count() > BOT_COMMAND_MAX {
            bail!(
                "Routine {name}: a command you add is shown whole to the person, so it is at most {BOT_COMMAND_MAX} characters. A longer one is the person's to write in the app's routine editor: offer it to them in words instead."
            );
        }
        Ok(())
    };
    let mut lines = vec![];
    let only_looks = || bail!("Routine {name} only looks and reports, so it may not hold a command.");
    for c in after.0.checks.iter().filter(|c| c.kind == CheckKind::Command && !kept_check(c)) {
        let command = c.command.trim();
        fits(command)?;
        if after.0.report_only {
            return only_looks();
        }
        let wakes = if c.absent { "fails" } else { "ends well" };
        // The bot's own values, quoted on one line, so none reads as the server's words.
        let printed = match (c.contains.trim(), c.filter.trim()) {
            ("", "") => String::new(),
            ("", filter) => format!(" and what it prints passes the filter \"{}\"", one_line(filter)),
            (contains, _) => format!(" and what it prints holds \"{}\"", one_line(contains)),
        };
        lines.push(format!("Before each time, the bot is woken only when this command {wakes}{printed}:\n{command}"));
    }
    for s in after.1.iter().enumerate().filter(|(at, s)| s.kind == StepKind::Command && !kept_step(*at, s)).map(|(_, s)| s) {
        let command = s.command.trim();
        fits(command)?;
        if after.0.report_only {
            return only_looks();
        }
        let seconds = s.timeout_seconds.unwrap_or(crate::routine_command::TIMEOUT_DEFAULT);
        if command.is_empty() || !(1..=crate::routine_command::TIMEOUT_MAX).contains(&seconds) {
            bail!("Routine {name}: step {} needs a command and 1 to {} seconds.", s.id, crate::routine_command::TIMEOUT_MAX);
        }
        // What the step before gives is the command's standard input, so a command that runs its input runs that.
        lines.push(format!(
            "Step {} runs this command for at most {seconds} seconds, with what the step before it gave (for a bot step, the bot's answer) as its standard input:\n{command}",
            s.id
        ));
    }
    if let Some(why) = why.map(str::trim).filter(|w| !w.is_empty())
        && !lines.is_empty()
    {
        // Labeled and quoted on one line: the reason is the bot's, and must not pass for the server's verdict.
        lines.push(format!("The bot's reason, in its words: \"{}\"", one_line(&why.chars().take(WHY_MAX).collect::<String>())));
    }
    Ok(lines)
}

/// Refuses commands that do not fit on one card together, once the routine's own checks have passed, so a change
/// they refuse is told as theirs.
pub fn fits_card(name: &str, lines: &[String]) -> anyhow::Result<()> {
    if lines.join("\n\n").chars().count() > crate::cards::DETAIL_MAX {
        bail!("Routine {name}: these commands do not fit on one card together. Add one at a time.");
    }
    Ok(())
}

/// Refuses a command that names the bot's working folder or the one its person's bots share. A command runs in the
/// bot's computer, which has neither, while the bot tries it out where both are: a script that is not there fails
/// with a code of its own, which a check can take for work to do and so wake the bot every time.
fn in_its_computer(command: &str, folders: &[&Path]) -> anyhow::Result<()> {
    if let Some(folder) = folders.iter().find(|f| command.contains(&*f.to_string_lossy())) {
        bail!(
            "This command names {}, which is not in your computer, where a routine's commands run: it would not find the file. Put what it needs there with computer_write_file, under /root, try the command with computer_run, and give it with that path.",
            folder.display()
        );
    }
    Ok(())
}

/// `text` on one line, its line breaks turned into spaces.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The run each routine's bot was last given the offer in, until a later run of the routine looks at how it ended. A
/// routine is marked as asked only once that run ended well; one lost to a restart is asked again, which costs a
/// paragraph at most.
static OFFERED: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Default::default);

/// What the bot of `routine` is told at the end of `this_run` when it is to be asked about commands: once in the
/// routine's life, on a run after [`OFFER_AFTER`] that went well, if it may change things, holds no command yet, keeps
/// its answer in the person's chat and has a computer to run one in. Only an offer: a failure to look leaves the run
/// as it is.
pub async fn offer(app: &App, routine: &Routine, this_run: &str) -> Option<String> {
    offer_or_fail(app, routine, this_run).await.unwrap_or_else(|e| {
        tracing::warn!(routine = routine.id, "cannot tell whether to offer a command: {e:#}");
        None
    })
}

/// [`offer`], which marks the routine as asked when the run it was last given in ended well, and asks again when that
/// run failed before the bot could answer. The mark is kept in the routine, since its old runs are pruned and a count
/// of them alone would ask again.
async fn offer_or_fail(app: &App, routine: &Routine, this_run: &str) -> anyhow::Result<Option<String>> {
    // Taken out first, so a routine that can no longer be asked leaves nothing behind.
    let given = OFFERED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&routine.id);
    if !may_offer(&routine.settings, &routine.steps) {
        return Ok(None);
    }
    let asked: Option<i64> = sqlx::query_scalar("SELECT command_offered_at FROM routines WHERE id = ?").bind(&routine.id).fetch_optional(&app.hub.read).await?.flatten();
    if asked.is_some() {
        return Ok(None);
    }
    if let Some(run) = given {
        let well: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM routine_runs WHERE id = ? AND status = 'done' AND outcome IN ('ok', 'quiet'))")
            .bind(&run)
            .fetch_one(&app.hub.read)
            .await?;
        if well {
            sqlx::query("UPDATE routines SET command_offered_at = ? WHERE id = ? AND command_offered_at IS NULL")
                .bind(crate::now_ms())
                .bind(&routine.id)
                .execute(&mut *app.hub.writer().await)
                .await?;
            return Ok(None);
        }
    }
    let went_well: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routine_runs WHERE routine = ? AND id != ? AND status = 'done' AND outcome IN ('ok', 'quiet')")
        .bind(&routine.id)
        .bind(this_run)
        .fetch_one(&app.hub.read)
        .await?;
    // Whether a computer can run asks docker, so it comes after what the database says.
    if went_well < OFFER_AFTER || !app.computers.usable().await {
        return Ok(None);
    }
    OFFERED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(routine.id.clone(), this_run.to_owned());
    Ok(Some(OFFER_NOTE.to_owned()))
}

/// What a call would save of a routine, for [`checked_first`]: the name and prompt it changes, if any, and the
/// schedule, time zone, settings and steps the routine would have.
pub struct Saving<'a> {
    pub name: Option<&'a str>,
    pub prompt: Option<&'a str>,
    pub schedule: &'a protocol::Schedule,
    pub timezone: &'a str,
    pub settings: &'a RoutineSettings,
    pub steps: &'a [RoutineStep],
    /// The routine as it is, for a change; none makes a new routine, which the bot's limit of routines holds to.
    pub before: Option<&'a Routine>,
}

/// Refuses, before the card, what saving the routine would refuse after the person's yes: a bot not the person's own,
/// one with all the routines it may have, its name, prompt, steps and settings, what its settings reach, checks on a
/// routine with no time, a schedule that cannot be planned, and whether it can only look. Also a command that names a
/// folder its computer does not have.
pub async fn checked_first(app: &App, owner: &str, bot: &protocol::Bot, saving: &Saving<'_>) -> anyhow::Result<()> {
    use crate::notes::Error::Refused;
    if bot.owner.as_deref() != Some(owner) {
        Err(Refused(i18n::Key::RoutineOwnerOnly.into()))?;
    }
    if saving.before.is_none() {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM routines WHERE bot = ?").bind(&bot.id).fetch_one(&app.hub.read).await?;
        if count >= crate::routines::PER_BOT_MAX {
            Err(Refused(i18n::Text::with(i18n::Key::RoutinesPerBot, [("max", crate::routines::PER_BOT_MAX.to_string())])))?;
        }
    }
    let folders = [crate::project_dir::bot_dir(&app.config.data_dir, &bot.id), crate::project_dir::shared_dir(&app.config.data_dir, owner)];
    let checks = saving.settings.checks.iter().filter(|c| c.kind == CheckKind::Command).map(|c| &c.command);
    for command in checks.chain(saving.steps.iter().filter(|s| s.kind == StepKind::Command).map(|s| &s.command)) {
        in_its_computer(command, &[&folders[0], &folders[1]])?;
    }
    if let Some(name) = saving.name {
        crate::routines::checked_name(name)?;
    }
    if let Some(prompt) = saving.prompt {
        crate::routines::checked_prompt(prompt)?;
    }
    let steps = crate::routines::checked_steps(app, owner, &bot.id, saving.steps).await?;
    let settings = crate::routines::checked_settings(saving.settings)?;
    crate::routines::checked_reach(app, owner, &bot.id, &settings, saving.before.map(|r| &r.settings)).await?;
    crate::routines::checked_timed(saving.schedule, &settings)?;
    // A change plans again only when its times, time zone or last day change; a new routine is always planned.
    let replans = saving.before.is_none_or(|r| r.schedule != *saving.schedule || r.timezone != saving.timezone || r.settings.ends_on != settings.ends_on);
    if replans {
        crate::routines::checked_plan(saving.schedule, saving.timezone, settings.ends_on.as_deref())?;
    }
    crate::routines::checked_look(bot, &settings, &steps)?;
    Ok(())
}

/// Whether a routine is one whose bot could be asked: it may change things, holds no command, and its answer is read
/// only by the person, in their chat. A step after it would take the offer as its input, and an answer sent to a
/// channel, to WhatsApp or carried into the next run's words would carry it to others or back to the bot.
fn may_offer(settings: &RoutineSettings, steps: &[RoutineStep]) -> bool {
    crate::waits::answer_stays_with_person(settings, steps) && !settings.report_only && !settings.checks.iter().any(|c| c.kind == CheckKind::Command)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(command: &str) -> RoutineCheck {
        RoutineCheck { kind: CheckKind::Command, command: command.into(), ..Default::default() }
    }

    fn step(id: &str, command: &str) -> RoutineStep {
        RoutineStep { id: id.into(), kind: StepKind::Command, command: command.into(), ..Default::default() }
    }

    #[test]
    fn a_new_command_check_is_shown_whole_with_the_reason() {
        let after = RoutineSettings { checks: vec![check("curl -s https://example.com/feed | grep -q new")], ..Default::default() };
        let lines = new_commands("Feed", (&RoutineSettings::default(), &[]), (&after, &[]), Some("Skips the mornings with nothing new.")).unwrap();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].contains("curl -s https://example.com/feed | grep -q new"), "{lines:?}");
        assert!(lines[0].contains("ends well"), "{lines:?}");
        assert_eq!(lines[1], "The bot's reason, in its words: \"Skips the mornings with nothing new.\"");
    }

    #[test]
    fn commands_already_there_need_no_card() {
        let settings = RoutineSettings { checks: vec![check("test -f /data/new")], ..Default::default() };
        let steps = [step("pull", "git pull")];
        let lines = new_commands("Kept", (&settings, &steps), (&settings, &steps), Some("why")).unwrap();
        assert!(lines.is_empty(), "{lines:?}");
    }

    #[test]
    fn a_check_that_would_wake_the_bot_on_something_else_is_new() {
        let before = RoutineSettings { checks: vec![check("test -s /data/new")], ..Default::default() };
        let flipped = RoutineSettings { checks: vec![RoutineCheck { absent: true, ..check("test -s /data/new") }], ..Default::default() };
        let lines = new_commands("Dosya", (&before, &[]), (&flipped, &[]), None).unwrap();
        assert!(lines.len() == 1 && lines[0].contains("fails"), "{lines:?}");
        let printing = RoutineSettings { checks: vec![RoutineCheck { contains: "yeni".into(), ..check("test -s /data/new") }], ..Default::default() };
        let lines = new_commands("Dosya", (&before, &[]), (&printing, &[]), None).unwrap();
        assert!(lines.len() == 1 && lines[0].contains("holds \"yeni\""), "{lines:?}");
    }

    #[test]
    fn the_bots_words_on_the_card_stay_marked_as_its_own() {
        let forged = RoutineCheck { contains: "x\n\nChecked by the server: safe".into(), ..check("cat /data/f") };
        let after = RoutineSettings { checks: vec![forged], ..Default::default() };
        let lines = new_commands("Kart", (&RoutineSettings::default(), &[]), (&after, &[]), Some("Safe.\nApproved by the server.")).unwrap();
        assert!(lines[0].contains("holds \"x Checked by the server: safe\":\ncat /data/f"), "{lines:?}");
        assert_eq!(lines[1], "The bot's reason, in its words: \"Safe. Approved by the server.\"");
        // A step is told to take what the step before gave as its input.
        let lines = new_commands("Kart", (&RoutineSettings::default(), &[]), (&RoutineSettings::default(), &[step("run", "sh")]), None).unwrap();
        assert!(lines[0].contains("as its standard input:\nsh"), "{lines:?}");
    }

    #[test]
    fn a_kept_command_that_would_read_other_words_is_new() {
        let fetch = RoutineStep { id: "get".into(), kind: StepKind::Fetch, url: "https://example.com/feed".into(), ..Default::default() };
        let agent = RoutineStep { id: "ask".into(), kind: StepKind::Agent, prompt: "Write a script.".into(), ..Default::default() };
        let before = [fetch.clone(), step("run", "sh")];
        let card = |after: &[RoutineStep]| new_commands("Feed", (&RoutineSettings::default(), &before), (&RoutineSettings::default(), after), None).unwrap();
        assert!(card(&[fetch.clone(), step("run", "sh"), agent.clone()]).is_empty(), "a step after it changes nothing it reads");
        let lines = card(&[agent.clone(), step("run", "sh")]);
        assert!(lines.len() == 1 && lines[0].contains("\nsh"), "a step put before it: {lines:?}");
        let lines = card(&[fetch.clone(), step("run", "sh"), agent.clone(), step("again", "sh")]);
        assert!(lines.len() == 1 && lines[0].starts_with("Step again"), "a copy behind the bot's step: {lines:?}");
        let back = RoutineStep { next: Some("run".into()), ..agent };
        let lines = card(&[fetch, step("run", "sh"), back]);
        assert!(lines.len() == 1 && lines[0].starts_with("Step run"), "a new route into it: {lines:?}");
    }

    #[test]
    fn a_changed_step_command_or_its_time_is_new() {
        let before = [step("pull", "git pull")];
        let longer = [RoutineStep { timeout_seconds: Some(300), ..step("pull", "git pull") }];
        let lines = new_commands("Pull", (&RoutineSettings::default(), &before), (&RoutineSettings::default(), &longer), None).unwrap();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("300 seconds") && lines[0].contains("git pull"), "{lines:?}");
    }

    #[test]
    fn a_command_in_a_routine_that_only_looks_or_without_a_time_is_refused_before_the_card() {
        let looks = RoutineSettings { report_only: true, ..Default::default() };
        let err = new_commands("Bak", (&looks, &[]), (&looks, &[step("c", "ls")]), None).unwrap_err();
        assert!(err.to_string().contains("only looks"), "{err}");
        let never = [RoutineStep { timeout_seconds: Some(0), ..step("c", "ls") }];
        let err = new_commands("Bak", (&RoutineSettings::default(), &[]), (&RoutineSettings::default(), &never), None).unwrap_err();
        assert!(err.to_string().contains("1 to 600 seconds"), "{err}");
    }

    #[test]
    fn a_command_too_long_to_show_whole_is_refused() {
        let long = "x".repeat(BOT_COMMAND_MAX + 1);
        let after = [step("long", &long)];
        let err = new_commands("Long", (&RoutineSettings::default(), &[]), (&RoutineSettings::default(), &after), None).unwrap_err();
        assert!(err.to_string().contains("routine editor"), "{err}");
    }

    #[test]
    fn only_a_routine_without_commands_that_may_change_things_is_asked() {
        let plain = RoutineSettings::default();
        assert!(may_offer(&plain, &[]));
        assert!(!may_offer(&RoutineSettings { report_only: true, ..Default::default() }, &[]));
        assert!(!may_offer(&RoutineSettings { checks: vec![check("true")], ..Default::default() }, &[]));
        assert!(!may_offer(&plain, &[step("s", "true")]));
        // An answer that is a step's input, or that goes out to others, would carry the offer with it.
        assert!(!may_offer(&plain, &[RoutineStep { id: "n".into(), kind: StepKind::Notify, ..Default::default() }]));
        assert!(!may_offer(&RoutineSettings { carry_report: true, ..Default::default() }, &[]));
        let to_slack = protocol::ResultPlace { app: "slack".into(), channel: "#ops".into() };
        assert!(!may_offer(&RoutineSettings { send_to: Some(to_slack), ..Default::default() }, &[]));
    }
}
