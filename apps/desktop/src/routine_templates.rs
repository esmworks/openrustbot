//! Ready-made routines a new one can start from, by what they are for: mail, meetings and reports. Picking one
//! writes its name, instructions, time, steps and triggers into the page, to be changed and saved as the person likes;
//! nothing is saved until they do.

use protocol::{
    CalendarTrigger, CalendarWhen, CheckKind, RoutineCheck, RoutineSettings, RoutineStep, Schedule, StepKind, WaitOn,
};
use rune::{El, TextEdit, TextStyle, col, row, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::Host;
use crate::routine_settings::{Draft, card, card_head};
use crate::text::t;

/// A ready-made routine.
pub struct Template {
    pub key: &'static str,
    pub name: &'static str,
    pub prompt: &'static str,
    pub schedule: Schedule,
    pub steps: Vec<RoutineStep>,
    pub settings: RoutineSettings,
}

fn step(n: usize, kind: StepKind) -> RoutineStep {
    RoutineStep { id: format!("s{n}"), kind, ..Default::default() }
}

fn agent(n: usize, prompt: &str) -> RoutineStep {
    RoutineStep { prompt: prompt.to_owned(), ..step(n, StepKind::Agent) }
}

fn approval(n: usize, question: &str) -> RoutineStep {
    RoutineStep { question: question.to_owned(), days: Some(2), ..step(n, StepKind::Approval) }
}

fn weekdays(time: &str) -> Schedule {
    Schedule::Weekdays { time: time.to_owned() }
}

/// The templates, in their groups.
pub fn groups() -> Vec<(&'static str, Vec<Template>)> {
    vec![
        (
            t!("routine_template_group_mail"),
            vec![
                Template {
                    key: "reply",
                    name: t!("routine_template_reply_name"),
                    prompt: t!("routine_template_reply_prompt"),
                    schedule: weekdays("09:00"),
                    steps: vec![approval(1, t!("routine_template_reply_ask")), agent(2, t!("routine_template_reply_send"))],
                    settings: RoutineSettings::default(),
                },
                Template {
                    key: "followup",
                    name: t!("routine_template_followup_name"),
                    prompt: t!("routine_template_followup_prompt"),
                    schedule: weekdays("10:00"),
                    steps: vec![approval(1, t!("routine_template_followup_ask")), agent(2, t!("routine_template_followup_send"))],
                    settings: RoutineSettings::default(),
                },
                // Looked at every hour with no AI; a small model reads the new mail, and the bot runs only for one
                // that needs the person today.
                Template {
                    key: "urgent",
                    name: t!("routine_template_urgent_name"),
                    prompt: t!("routine_template_urgent_prompt"),
                    schedule: Schedule::Hourly { minute: 0 },
                    steps: vec![],
                    settings: RoutineSettings {
                        checks: vec![RoutineCheck { kind: CheckKind::Mail, hours: Some(1), ask: t!("routine_template_urgent_ask").to_owned(), ..Default::default() }],
                        ..Default::default()
                    },
                },
            ],
        ),
        (
            t!("routine_template_group_meetings"),
            vec![
                Template {
                    key: "before",
                    name: t!("routine_template_before_name"),
                    prompt: t!("routine_template_before_prompt"),
                    schedule: Schedule::Manual {},
                    steps: vec![],
                    settings: RoutineSettings {
                        calendar: Some(CalendarTrigger { when: CalendarWhen::Before, minutes: 15, filter: String::new() }),
                        ..Default::default()
                    },
                },
                Template {
                    key: "after",
                    name: t!("routine_template_after_name"),
                    prompt: t!("routine_template_after_prompt"),
                    schedule: Schedule::Manual {},
                    steps: vec![approval(1, t!("routine_template_after_ask")), agent(2, t!("routine_template_after_send"))],
                    settings: RoutineSettings {
                        calendar: Some(CalendarTrigger { when: CalendarWhen::After, minutes: 0, filter: String::new() }),
                        ..Default::default()
                    },
                },
            ],
        ),
        (
            t!("routine_template_group_reports"),
            vec![
                Template {
                    key: "brief",
                    name: t!("routine_template_brief_name"),
                    prompt: t!("routine_template_brief_prompt"),
                    schedule: weekdays("08:00"),
                    steps: vec![],
                    settings: RoutineSettings::default(),
                },
                Template {
                    key: "weekly",
                    name: t!("routine_template_weekly_name"),
                    prompt: t!("routine_template_weekly_prompt"),
                    schedule: Schedule::Weekly { days: vec![1], time: "09:00".into() },
                    steps: vec![RoutineStep { text: t!("routine_template_weekly_notify").to_owned(), ..step(1, StepKind::Notify) }],
                    settings: RoutineSettings::default(),
                },
                // Started by GitHub's call when a bug report comes, it waits for the issue to close, then answers.
                Template {
                    key: "issue",
                    name: t!("routine_template_issue_name"),
                    prompt: t!("routine_template_issue_prompt"),
                    schedule: Schedule::Manual {},
                    steps: vec![
                        RoutineStep {
                            on: Some(WaitOn::Webhook),
                            filter: "event=issues\naction=closed".into(),
                            days: Some(30),
                            ..step(1, StepKind::Wait)
                        },
                        agent(2, t!("routine_template_issue_draft")),
                        approval(3, t!("routine_template_issue_ask")),
                        agent(4, t!("routine_template_issue_send")),
                    ],
                    settings: RoutineSettings::default(),
                },
            ],
        ),
    ]
}

/// "Bir şablondan başla", on a routine not saved yet.
pub fn picker(s: &Host, p: &Pal) -> Option<El> {
    if s.routine_page.saved.is_some() {
        return None;
    }
    let mut c = card("routine-templates", p).child(card_head(p, t!("routine_templates"), t!("routine_templates_hint")));
    for (group, list) in groups() {
        let mut names = row().key(format!("templates-{group}")).w_full().gap(6.0).wrap();
        for tpl in list {
            let key = tpl.key;
            names = names.child(button(p, &format!("template-{key}"), tpl.name, Variant::Neutral, None, true).on_press(move |s: &mut Host| s.take_template(key)));
        }
        c = c.child(col().key(format!("templates-group-{group}")).w_full().gap(6.0).child(text(group).font(TextStyle::new(13.0, 500.0)).color(p.muted)).child(names));
    }
    Some(c)
}

impl Host {
    /// Writes a template into the new routine's page.
    fn take_template(&mut self, key: &str) {
        let Some(tpl) = groups().into_iter().flat_map(|(_, l)| l).find(|t| t.key == key) else { return };
        let f = &mut self.routine_page;
        f.name = TextEdit::new(tpl.name);
        f.prompt = TextEdit::new(tpl.prompt);
        f.take_schedule(&tpl.schedule);
        f.steps = tpl.steps;
        f.set = Draft::of(&tpl.settings);
        self.said = Some(t!("routine_template_taken").into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_has_words_steps_with_their_own_ids_and_a_schedule_the_page_writes() {
        for (_, list) in groups() {
            for tpl in list {
                assert!(!tpl.name.is_empty() && !tpl.prompt.is_empty(), "{}", tpl.key);
                let mut ids: Vec<&str> = tpl.steps.iter().map(|s| s.id.as_str()).collect();
                ids.dedup();
                assert_eq!(ids.len(), tpl.steps.len(), "{}", tpl.key);
                let mut page = crate::routine::RoutinePage::default();
                page.take_schedule(&tpl.schedule);
                assert!(page.kind.is_some(), "{}", tpl.key);
                assert_eq!(Draft::of(&tpl.settings).settings().unwrap(), tpl.settings, "{}", tpl.key);
            }
        }
    }
}
