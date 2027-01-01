//! The commands a bot's work on a task has to pass: set on the bot's page, one to a line, and shown in an open task
//! with what each gave, where they can be run again or stopped.

pub(crate) mod own_branch;

use crate::panels::{Loaded, choice};
use crate::settings::card;
use crate::text::{plural, t};
use crate::{Host, Incoming, shell};
use protocol::{CheckResult, CheckState, Task, TaskCheck, TaskCheckRun, TaskChecks, TaskChecksPage, TaskStatus};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, el, icon, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

const EACH: [u32; 5] = [60, 300, 600, 1800, 3600];
const TOTAL: [u32; 4] = [600, 1800, 3600, 7200];
const FIXES: [u32; 5] = [0, 1, 2, 3, 5];
/// What a command gets that was never given a time.
const USUAL: u32 = 600;

#[derive(Default)]
pub struct Page {
    /// The bot the rest is of.
    bot: String,
    /// None until read, for one who does not run the server, and on a server that has no checks.
    page: Option<TaskChecksPage>,
    commands: TextEdit,
    /// What every command is given; none while they are given different times, which stay.
    each: Option<u32>,
    total: u32,
    fixes: u32,
}

impl Page {
    fn of(bot: String, page: TaskChecksPage) -> Page {
        let rule = &page.rule;
        let first = rule.checks.first().map_or(USUAL, |c| c.seconds);
        Page {
            commands: TextEdit::new(rule.checks.iter().map(|c| c.command.as_str()).collect::<Vec<_>>().join("\n")),
            each: rule.checks.iter().all(|c| c.seconds == first).then_some(first),
            total: rule.total_seconds,
            fixes: rule.fixes,
            page: Some(page),
            bot,
        }
    }

    /// The rule as the page says it now.
    fn rule(&self) -> TaskChecks {
        let kept = |command: &str| self.page.as_ref().and_then(|p| p.rule.checks.iter().find(|c| c.command == command)).map_or(USUAL, |c| c.seconds);
        let checks = self.commands.text.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| TaskCheck { command: l.to_owned(), seconds: self.each.unwrap_or_else(|| kept(l)) }).collect();
        TaskChecks { checks, total_seconds: self.total, fixes: self.fixes }
    }
}

/// What the bot's page says of them beside their name; none when it has no such part.
pub(crate) fn of_bot(s: &Host, bot: &str) -> Option<String> {
    let page = s.bot_rules.checks.page.as_ref().filter(|_| s.bot_rules.checks.bot == bot)?;
    Some(if page.rule.checks.is_empty() { t!("checks_off").to_owned() } else { plural!("checks_count", page.rule.checks.len()) })
}

fn chips(p: &Pal, key: &str, title: &'static str, hint: Option<&'static str>, all: &[(u32, String)], now: Option<u32>, set: fn(&mut Page, u32)) -> El {
    let list = all.iter().map(|(n, words)| {
        let n = *n;
        choice(p, &format!("{key}-{n}"), words, now == Some(n)).on_press(move |s: &mut Host| set(&mut s.bot_rules.checks, n))
    });
    crate::botpage::parts::block(key, crate::botpage::labelled(p, key, title, hint).child(row().key("chips").w_full().gap(8.0).flex_wrap().children(list)))
}

fn minutes(all: &[u32]) -> Vec<(u32, String)> {
    all.iter().map(|s| (*s, plural!("checks_minutes", (*s / 60) as usize))).collect()
}

/// The bot's page of them.
pub(crate) fn page(s: &Host, p: &Pal, bot: &str) -> Option<Vec<El>> {
    let c = &s.bot_rules.checks;
    let read = c.page.as_ref().filter(|_| c.bot == bot)?;
    let own = own_branch::setting(s, p, bot);
    let mut out = vec![];
    if let Some(why) = &read.why_not {
        out.push(text(why.clone()).font(type_::BODY).color(p.muted).wrap());
        if read.rule.checks.is_empty() {
            // What keeps the checks from being set mostly keeps this too, and is said once.
            return Some(out.into_iter().chain(own.filter(|_| s.bot_rules.own_branch.as_ref().is_some_and(|(_, o)| o.on))).collect());
        }
    }
    let field = crate::botpage::input(p, "checks-commands", t!("checks_commands"), t!("checks_commands_example"), &c.commands, true, |s| &mut s.bot_rules.checks.commands);
    let save = button(p, "checks-save", t!("botpage_save"), Variant::Submit, None, c.rule() != read.rule).on_press(|s: &mut Host| s.save_checks());
    let fixes: Vec<(u32, String)> = FIXES.iter().map(|n| (*n, if *n == 0 { t!("checks_never").to_owned() } else { plural!("checks_times", *n as usize) })).collect();
    out.push(card(
        p,
        "checks-card",
        None,
        None,
        vec![
            crate::botpage::parts::block("commands", crate::botpage::labelled(p, "checks-commands", t!("checks_commands"), Some(t!("checks_commands_hint"))).child(field)),
            chips(p, "checks-each", t!("checks_each"), None, &minutes(&EACH), c.each, |c, n| c.each = Some(n)),
            chips(p, "checks-total", t!("checks_total"), None, &minutes(&TOTAL), Some(c.total), |c, n| c.total = n),
            chips(p, "checks-fixes", t!("checks_fixes"), Some(t!("checks_fixes_hint")), &fixes, Some(c.fixes), |c, n| c.fixes = n),
            crate::botpage::parts::block("save", row().key("checks-save-row").w_full().child(spacer()).child(save)),
        ],
    ));
    out.extend(own);
    Some(out)
}

fn state_words(run: &TaskCheckRun) -> &'static str {
    match run.state {
        CheckState::Running => t!("checks_running"),
        CheckState::Passed => t!("checks_passed"),
        CheckState::Failed => t!("checks_failed"),
        CheckState::Stopped => t!("checks_stopped"),
        CheckState::CouldNotRun | CheckState::Unknown => t!("checks_could_not_run"),
    }
}

fn result_words(r: &CheckResult) -> String {
    let time = match r.ms {
        ms if ms < 60_000 => t!("checks_seconds", seconds = format!("{:.1}", ms as f64 / 1000.0)),
        ms => plural!("checks_minutes", (ms / 60_000) as usize),
    };
    match (r.timed_out, r.code) {
        (true, _) => t!("checks_timed_out", time = time),
        (_, Some(0)) => time,
        (_, Some(code)) => t!("checks_code", code = code, time = time),
        (_, None) => t!("checks_signal", time = time),
    }
}

/// An open task's checks: how the last run went, each command, and what the one that did not pass printed.
pub(crate) fn section(s: &Host, p: &Pal, t: &Task) -> Option<El> {
    let run = t.check.as_ref()?;
    let id = t.id.clone();
    // A guest is shown how it went; the server runs nothing at their word.
    let act = if s.is_guest() {
        None
    } else if run.state == CheckState::Running {
        Some(button(p, "checks-stop", t!("checks_stop"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.stop_checks(&id)))
    } else if matches!(t.status, TaskStatus::Blocked | TaskStatus::InReview) {
        Some(button(p, "checks-again", t!("checks_again"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.run_checks(&id)))
    } else {
        None
    };
    let mut out = col()
        .key("task-checks")
        .w_full()
        .gap(8.0)
        .child(row().key("checks-head").w_full().gap(8.0).center_y().child(crate::board::small_heading(p, t!("checks_title"))).child(spacer()).children(act))
        .child(text(format!("{} · {}", state_words(run), shell::day_label(run.ended_at.unwrap_or(run.at), s.now_ms))).font(type_::LABEL).color(if run.state == CheckState::Failed { p.danger } else { p.muted }));
    if let Some(note) = &run.note {
        out = out.child(text(note.clone()).font(type_::LABEL).color(p.muted).wrap());
    }
    if run.overridden_at.is_some() {
        out = out.child(text(t!("checks_overridden")).font(type_::LABEL).color(p.muted).wrap());
    }
    for (i, r) in run.results.iter().enumerate() {
        let mark = if r.code == Some(0) { icon(&shell::CHECK, 14.0).color(p.muted) } else { icon(&shell::X, 14.0).color(p.danger) };
        out = out.child(
            row()
                .key(format!("check-{i}"))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(mark)
                .child(text(r.command.clone()).font(TextStyle::new(12.0, 500.0).mono()).color(p.text).truncate().shrink().min_w(0.0))
                .child(spacer())
                .child(text(result_words(r)).font(type_::LABEL).color(p.faint)),
        );
        if r.code != Some(0) && !r.output.is_empty() {
            out = out.child(
                el().key(format!("check-{i}-output"))
                    .w_full()
                    .px(12.0)
                    .py(10.0)
                    .radius(12.0)
                    .fill(p.layer1)
                    .border(1.0, p.border_muted)
                    .child(text(r.output.clone()).font(TextStyle::new(12.0, 400.0).mono()).color(p.muted).selectable(true).wrap_anywhere()),
            );
        }
    }
    Some(out)
}

impl Host {
    pub(crate) fn load_checks(&mut self, bot: &str) {
        self.bot_rules.checks = Page { bot: bot.to_owned(), ..Default::default() };
        self.load_own_branch(bot);
        let (api, bot) = (self.api.clone(), bot.to_owned());
        self.spawn(async move { api.task_checks(&bot).await.ok().map(|page| Incoming::TaskChecks(bot, page)) });
    }

    fn save_checks(&mut self) {
        let c = &self.bot_rules.checks;
        let (api, bot, rule) = (self.api.clone(), c.bot.clone(), c.rule());
        self.spawn(async move {
            Some(match api.set_task_checks(&bot, &rule).await {
                Ok(page) => Incoming::TaskChecks(bot, page),
                Err(e) => Incoming::Panel(Loaded::Failed(t!("ui_failed", error = format!("{e:#}")))),
            })
        });
    }

    pub(crate) fn checks_read(&mut self, bot: String, read: TaskChecksPage) {
        if self.bot_rules.checks.bot == bot {
            self.bot_rules.checks = Page::of(bot, read);
        }
    }

    fn run_checks(&mut self, task: &str) {
        let (api, id) = (self.api.clone(), task.to_owned());
        self.act(async move { Ok(Loaded::TaskSaved(api.run_task_checks(&id).await?)) });
    }

    /// The task's own news shows that they ended.
    fn stop_checks(&mut self, task: &str) {
        let (api, id) = (self.api.clone(), task.to_owned());
        self.spawn(async move { api.stop_task_checks(&id).await.err().map(|e| Incoming::Panel(Loaded::Failed(t!("ui_failed", error = format!("{e:#}"))))) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(checks: &[(&str, u32)]) -> Page {
        let checks = checks.iter().map(|(c, seconds)| TaskCheck { command: (*c).into(), seconds: *seconds }).collect();
        Page::of("b".into(), TaskChecksPage { rule: TaskChecks { checks, ..Default::default() }, why_not: None })
    }

    #[test]
    fn commands_given_different_times_keep_them_until_one_is_picked_for_all() {
        let mut page = read(&[("make", 60), ("make test", 1800)]);
        assert_eq!(page.rule(), page.page.as_ref().unwrap().rule, "opened, nothing is changed");
        page.commands = TextEdit::new("make test\n\n  make lint ");
        assert_eq!(page.rule().checks.iter().map(|c| (c.command.as_str(), c.seconds)).collect::<Vec<_>>(), [("make test", 1800), ("make lint", USUAL)]);
        page.each = Some(300);
        assert!(page.rule().checks.iter().all(|c| c.seconds == 300));
    }
}
