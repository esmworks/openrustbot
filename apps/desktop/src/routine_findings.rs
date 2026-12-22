//! What a routine's runs show could be mended, on its page and for all routines in Settings; when a failed run will
//! be tried again; how each saved version's runs went; and the words an approval's answer gives the bot step before
//! it to change.

use protocol::{HealthFinding, RoutineHealth, RoutineRun, RoutineVersion, RoutinesHealth, RunStatus};
use rune::{El, TextStyle, col, row, spacer, text};
use rune::tok::type_;
use session_view::palette::Pal;

use crate::Host;
use crate::botpage::{input, labelled};
use crate::panels::Loaded;
use crate::routine_settings::small_button;
use crate::shell;
use crate::text::{plural, t};

/// A finding in a person's words.
pub fn finding_words(f: &HealthFinding, step: Option<String>) -> String {
    let step = step.or_else(|| f.step.clone()).unwrap_or_default();
    match f.code.as_str() {
        "failing" => plural!("routine_finding_failing", f.count),
        "turned-off" => plural!("routine_finding_turned_off", f.count),
        "step-fails" => plural!("routine_finding_step_fails", f.count, step = step),
        "wait-times-out" => plural!("routine_finding_wait_times_out", f.count, step = step),
        "mostly-quiet" => plural!("routine_finding_mostly_quiet", f.count),
        "idle" => t!("routine_finding_idle").into(),
        "signed-out" => t!("routine_finding_signed_out").into(),
        other => other.to_owned(),
    }
}

/// The step a finding is about, by its place and title on the page.
fn step_name(s: &Host, f: &HealthFinding) -> Option<String> {
    let id = f.step.as_deref()?;
    let page = &s.routine_page;
    let (n, st) = page.steps.iter().enumerate().find(|(_, st)| st.id == id)?;
    Some(t!("routine_step_titled", n = n + 1, title = crate::routine_flow::step_title(s, st)))
}

/// What the person can send their routine's bot about a finding: the bot reads the routine and its runs and says why,
/// asking before it changes anything. None for a finding a button already settles.
pub fn question(f: &HealthFinding, name: &str, step: Option<String>) -> Option<String> {
    let step = step.or_else(|| f.step.clone()).unwrap_or_default();
    Some(match f.code.as_str() {
        "failing" => t!("routine_finding_ask_failing", name = name),
        "turned-off" => t!("routine_finding_ask_turned_off", name = name),
        "step-fails" => t!("routine_finding_ask_step_fails", name = name, step = step),
        "mostly-quiet" => t!("routine_finding_ask_mostly_quiet", name = name),
        "idle" => t!("routine_finding_ask_idle", name = name),
        _ => return None,
    })
}

/// The findings on a routine's page, each with what can be done about it.
pub fn lines(s: &Host, p: &Pal, h: &RoutineHealth) -> Vec<El> {
    let Some(saved) = s.routine_page.saved.as_ref() else { return vec![] };
    let (routine, bot, name) = (saved.id.clone(), saved.bot.clone(), saved.name.clone());
    h.findings
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let mut line = row()
                .key(format!("finding-{i}"))
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text(finding_words(f, step_name(s, f))).font(TextStyle::new(13.0, 400.0)).color(p.text).wrap().grow(1.0).min_w(0.0));
            if f.code == "wait-times-out" {
                let (r, a) = (routine.clone(), action(f, true));
                line = line.child(small_button(p, &format!("finding-{i}-apply"), t!("routine_finding_wait_longer"), &shell::CLOCK, true).on_press(move |s: &mut Host| s.act_on_finding(r.clone(), a.clone())));
            }
            if f.code == "turned-off" {
                let r = routine.clone();
                line = line.child(small_button(p, &format!("finding-{i}-on"), t!("routine_finding_turn_on"), &shell::HISTORY, true).on_press(move |s: &mut Host| s.routine(r.clone(), "toggle")));
            }
            if let Some(words) = question(f, &name, step_name(s, f)) {
                let bot = bot.clone();
                line = line.child(small_button(p, &format!("finding-{i}-ask"), t!("routine_finding_ask"), &shell::HISTORY, true).on_press(move |s: &mut Host| s.ask_bot(&bot, &words)));
            }
            let (r, a) = (routine.clone(), action(f, false));
            line.child(small_button(p, &format!("finding-{i}-hide"), t!("routine_finding_hide"), &shell::X, true).on_press(move |s: &mut Host| s.act_on_finding(r.clone(), a.clone())))
        })
        .collect()
}

fn action(f: &HealthFinding, apply: bool) -> protocol::FindingAction {
    protocol::FindingAction { code: f.code.clone(), step: f.step.clone(), apply }
}

/// When a failed run is tried again by itself, under its line.
pub fn retry_line(p: &Pal, r: &RoutineRun) -> Option<El> {
    let at = r.resume_at.filter(|_| r.status == RunStatus::Failed)?;
    Some(text(t!("routine_run_retries_at", time = crate::routine::when_words(at))).font(type_::LABEL).color(p.muted).wrap())
}

/// How the runs made with a saved version went, for its line.
pub fn version_words(v: &RoutineVersion) -> Option<String> {
    let st = v.stats.as_ref().filter(|st| st.runs > 0)?;
    Some(plural!("routine_version_runs", st.runs, ok = st.ok, failed = st.failed))
}

/// The person's routines that need a look, in Settings › Routines; none while it is read or when none does.
pub fn all(s: &Host, p: &Pal) -> Option<El> {
    let list = s.settings.routines_health.as_ref()?;
    if list.routines.is_empty() {
        return None;
    }
    let rows: Vec<El> = list
        .routines
        .iter()
        .filter_map(|a| {
            let r = s.store.routines().iter().find(|r| r.id == a.routine && !r.follows_work)?;
            let said = a.findings.iter().map(|f| finding_words(f, None)).collect::<Vec<_>>().join(" · ");
            let (routine, bot) = (r.id.clone(), r.bot.clone());
            Some(crate::settings::item(p, &format!("needs-look-{}", a.routine), None, r.name.clone(), Some(said), vec![])
                .role("button")
                .label(t!("settings_routine_open", name = r.name))
                .hover(p.layer2)
                .on_press(move |s: &mut Host| s.open_routine(Some(&routine), &bot)))
        })
        .collect();
    if rows.is_empty() {
        return None;
    }
    Some(crate::settings::card(p, "routines-needs-look", Some(t!("routine_needs_look")), Some(t!("routine_needs_look_hint").into()), rows))
}

/// What to change, under an approval's question: the bot step before it does its work again with these words.
pub fn change_field(p: &Pal, change: &rune::TextEdit) -> El {
    col().key("waiting-change").w_full().gap(8.0).child(
        labelled(p, "waiting-change-field", t!("routine_change"), Some(t!("routine_change_hint")))
            .child(input(p, "waiting-change", t!("routine_change"), t!("routine_change_example"), change, true, |s| &mut s.routine_page.change)),
    )
}

/// The button that sends what to change, beside yes and no.
pub fn change_button(p: &Pal, live: bool) -> El {
    row().key("waiting-change-send").child(small_button(p, "waiting-change-button", t!("routine_change_send"), &shell::HISTORY, live).on_press(|s: &mut Host| s.ask_change())).child(spacer())
}

impl Host {
    pub(crate) fn act_on_finding(&mut self, routine: String, action: protocol::FindingAction) {
        let api = self.api.clone();
        let id = routine.clone();
        self.act(async move {
            let health = api.act_on_finding(&id, &action).await?;
            Ok(Loaded::FindingDone(id, health, action))
        });
    }

    pub(crate) fn finding_done(&mut self, routine: String, health: RoutineHealth, action: protocol::FindingAction) {
        let f = &mut self.routine_page;
        if f.saved.as_ref().is_some_and(|r| r.id == routine) {
            f.health = Some(health);
            // The server made the wait twice as long; the page takes the same days, so a later save keeps them.
            if action.apply && action.code == "wait-times-out" {
                let longer = |steps: &mut Vec<protocol::RoutineStep>| {
                    if let Some(st) = steps.iter_mut().find(|st| Some(&st.id) == action.step.as_ref()) {
                        st.days = st.days.map(|d| (d * 2).min(30));
                    }
                };
                longer(&mut f.steps);
                if let Some(saved) = f.saved.as_mut() {
                    longer(&mut saved.steps);
                }
            }
        }
        self.load_routines_health();
    }

    /// Reads which of the person's routines need a look.
    pub(crate) fn load_routines_health(&mut self) {
        self.settings.routines_health_at = self.now_ms;
        let api = self.api.clone();
        // A server from before this list has none to give, which is no failure to show.
        self.job(async move { Ok(Loaded::RoutinesHealth(api.routines_health().await.unwrap_or_default())) });
        let api = self.api.clone();
        // So does a server from before "Pause all".
        self.job(async move { Ok(Loaded::RoutinesHeld(api.paused_routines().await.unwrap_or_default())) });
    }

    pub(crate) fn routines_health_loaded(&mut self, list: RoutinesHealth) {
        self.settings.routines_looked.retain(|id| list.routines.iter().any(|a| &a.routine == id));
        self.settings.routines_health = Some(list);
    }

    /// Asks again for the routines that need a look when a routine moved, at most once a minute: a run that failed or
    /// came right is what changes the list.
    pub(crate) fn routine_health_moved(&mut self) {
        if self.now_ms - self.settings.routines_health_at >= 60_000 {
            self.load_routines_health();
        }
    }

    /// How much a routine needs a look: 2 when it fails or switched itself off, 1 for another finding, 0 for none.
    pub(crate) fn routine_trouble(&self, routine: &str) -> u8 {
        let Some(a) = self.settings.routines_health.as_ref().and_then(|l| l.routines.iter().find(|a| a.routine == routine)) else { return 0 };
        if a.findings.iter().any(|f| matches!(f.code.as_str(), "failing" | "turned-off" | "step-fails" | "signed-out")) {
            2
        } else {
            u8::from(!a.findings.is_empty())
        }
    }

    /// Whether one of the bot's routines failed and was not opened since: the bot's face in the sidebar shows it.
    pub(crate) fn bot_routine_failing(&self, bot: &str) -> bool {
        let Some(list) = self.settings.routines_health.as_ref() else { return false };
        list.routines.iter().any(|a| {
            !self.settings.routines_looked.contains(&a.routine)
                && a.findings.iter().any(|f| matches!(f.code.as_str(), "failing" | "turned-off" | "step-fails" | "signed-out"))
                && self.store.routines().iter().any(|r| r.id == a.routine && r.bot == bot && !r.follows_work)
        })
    }

    /// Opens the bot's chat with the words in its text box, for the person to read and send; nothing goes until they
    /// do.
    pub(crate) fn ask_bot(&mut self, bot: &str, words: &str) {
        self.ask_draft = Some((bot.to_owned(), words.to_owned()));
        self.open_bot_chat(bot);
    }

    /// Answers the approval the run waits at with what to change.
    fn ask_change(&mut self) {
        let words = self.routine_page.change.text.trim().to_owned();
        let Some(id) = self.routine_page.saved.as_ref().map(|r| r.id.clone()) else { return };
        if words.is_empty() {
            return;
        }
        self.routine_page.change = rune::TextEdit::default();
        let api = self.api.clone();
        self.act(async move {
            api.answer_routine_with(&id, &protocol::AnswerRun { yes: false, change: Some(words) }).await?;
            Ok(Loaded::Told(t!("routine_change_sent").into(), None))
        });
    }
}

/// The text box of a chat a bot is asked something in: the words alone when nothing was written there, or when what
/// was written is an earlier such ask that starts the same way, which the newer one replaces; else what the person was
/// writing stays, with the words under it.
pub(crate) fn with_draft(written: &str, words: &str) -> String {
    let first = words.lines().next().unwrap_or_default().trim();
    if written.trim().is_empty() || (!first.is_empty() && written.contains(first)) {
        words.to_owned()
    } else {
        format!("{}\n\n{words}", written.trim_end())
    }
}

#[cfg(test)]
mod tests {
    use super::with_draft;

    #[test]
    fn an_ask_keeps_what_the_person_was_writing_and_replaces_an_earlier_ask() {
        let ask = "Set up the server.\n\nSSH address: ";
        assert_eq!(with_draft("", ask), ask);
        assert_eq!(with_draft("  \n", ask), ask);
        assert_eq!(with_draft("half a thought\n", ask), format!("half a thought\n\n{ask}"));
        assert_eq!(with_draft("Set up the server.\n\nSSH address: root@old", ask), ask);
    }
}
