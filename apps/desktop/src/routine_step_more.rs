//! What a step's window writes for a wait on something besides time (a mail, the person's reply, a call to the
//! routine's address), a condition's filter over the step's input, and a condition that sends the run to another
//! step rather than skipping. Kept apart from the rest of the step's draft, which lives with the window.

use protocol::{Otherwise, RoutineStep, StepKind, StepWhen, WaitOn};
use rune::{El, TextEdit, col, row};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::Host;
use crate::botpage::{input, labelled};
use crate::routine::StepDraft;
use crate::text::t;

/// The longest a wait on an event waits, in days, as the server takes it.
const DAYS_MAX: u32 = 30;
const DAYS_DEFAULT: u32 = 7;

/// The fields as they are being written.
#[derive(Default)]
pub struct More {
    /// What a wait step waits for besides time; none waits for time.
    pub on: Option<WaitOn>,
    pub wait_filter: TextEdit,
    pub wait_days: TextEdit,
    pub when_filter: TextEdit,
    /// The step a condition that does not hold sends the run to.
    pub goto: Option<String>,
}

fn draft(s: &mut Host) -> &mut StepDraft {
    &mut s.routine_page.editing.get_or_insert_with(Default::default).draft
}

impl More {
    pub fn of(step: &RoutineStep) -> More {
        let when = step.when.as_ref();
        More {
            on: step.on.filter(|_| step.kind == StepKind::Wait),
            wait_filter: TextEdit::new(&step.filter),
            wait_days: TextEdit::new(&step.days.unwrap_or(DAYS_DEFAULT).to_string()),
            when_filter: TextEdit::new(when.map_or("", |w| w.filter.as_str())),
            goto: when.filter(|w| w.otherwise == Otherwise::Goto).and_then(|w| w.goto.clone()),
        }
    }

    /// A wait on an event: what it waits for, which of them it takes, and the days it waits at most.
    pub fn write_wait(&self, step: &mut RoutineStep) -> Result<(), String> {
        let Some(on) = self.on else { return Ok(()) };
        step.on = Some(on);
        step.minutes = None;
        step.filter = self.wait_filter.text.trim().to_owned();
        let days = self.wait_days.text.trim().parse::<u32>().ok().filter(|d| (1..=DAYS_MAX).contains(d));
        step.days = Some(days.ok_or_else(|| t!("routine_wait_days_hint", max = DAYS_MAX))?);
        Ok(())
    }

    /// The condition's filter, empty for none.
    pub fn when_filter(&self) -> String {
        self.when_filter.text.trim().to_owned()
    }

    /// Writes where a condition that does not hold sends the run, over the skip or end the window chose.
    pub fn write_when(&self, when: &mut StepWhen) {
        when.filter = self.when_filter();
        if let Some(to) = &self.goto {
            when.otherwise = Otherwise::Goto;
            when.goto = Some(to.clone());
        }
    }
}

fn wait_label(on: Option<WaitOn>) -> &'static str {
    match on {
        None | Some(WaitOn::Unknown) => t!("routine_wait_on_time"),
        Some(WaitOn::Mail) => t!("routine_wait_on_mail"),
        Some(WaitOn::Reply) => t!("routine_wait_on_reply"),
        Some(WaitOn::Webhook) => t!("routine_wait_on_webhook"),
    }
}

/// What a wait step waits for, as buttons, and the fields an event needs. `time` is the minutes field a wait for
/// time shows.
pub fn wait_fields(p: &Pal, d: &StepDraft, time: El) -> El {
    let m = &d.more;
    let mut kinds = row().key("step-wait-on").gap(8.0).flex_wrap();
    for on in [None, Some(WaitOn::Mail), Some(WaitOn::Reply), Some(WaitOn::Webhook)] {
        let picked = m.on == on;
        let key = format!("step-wait-on-{}", on.map_or("time", |o| match o {
            WaitOn::Mail => "mail",
            WaitOn::Reply => "reply",
            _ => "webhook",
        }));
        kinds = kinds.child(button(p, &key, wait_label(on), if picked { Variant::Neutral } else { Variant::Ghost }, None, true).on_press(move |s: &mut Host| draft(s).more.on = on));
    }
    let mut out = col().key("step-wait").w_full().gap(12.0).child(labelled(p, "step-wait-on-field", t!("routine_wait_on"), None).child(kinds));
    let Some(on) = m.on else { return out.child(time) };
    let (hint, example) = match on {
        WaitOn::Mail => (t!("routine_wait_filter_mail_hint"), "subject~=fatura"),
        WaitOn::Reply => (t!("routine_wait_filter_reply_hint"), "text~=tamam"),
        _ => (t!("routine_wait_filter_webhook_hint"), "action=opened"),
    };
    out = out
        .child(labelled(p, "step-wait-filter", t!("routine_wait_filter"), Some(hint)).child(input(p, "step-wait-filter", t!("routine_wait_filter"), example, &m.wait_filter, true, |s| &mut draft(s).more.wait_filter)))
        .child(
            labelled(p, "step-wait-days", t!("routine_wait_days"), Some(&t!("routine_wait_days_hint", max = DAYS_MAX)))
                .w(240.0)
                .child(input(p, "step-wait-days", t!("routine_wait_days"), "7", &m.wait_days, false, |s| &mut draft(s).more.wait_days)),
        );
    out
}

/// A wait on an event in a few words: what it waits for, and for how many days at most.
pub fn wait_summary(step: &RoutineStep) -> String {
    crate::text::plural!("routine_wait_on_summary", step.days.unwrap_or(DAYS_DEFAULT), what = wait_label(step.on))
}

/// The condition's filter over the step's input, under the word it looks for.
pub fn when_filter_field(p: &Pal, d: &StepDraft) -> El {
    labelled(p, "step-when-filter", t!("routine_when_filter"), Some(&t!("routine_when_filter_hint", example = "{{ad}}"))).child(input(
        p,
        "step-when-filter",
        t!("routine_when_filter"),
        "fiyat<100",
        &d.more.when_filter,
        true,
        |s| &mut draft(s).more.when_filter,
    ))
}

/// The steps a route may lead to: every step but this one, an earlier one named as a way back.
pub fn targets(s: &Host, i: usize) -> Vec<(String, String)> {
    s.routine_page
        .steps
        .iter()
        .enumerate()
        .filter(|(j, _)| *j != i)
        .map(|(j, st)| {
            let title = t!("routine_step_titled", n = j + 1, title = crate::routine_flow::step_title(s, st));
            (st.id.clone(), if j < i { t!("routine_step_back_to", step = title) } else { title })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_on_an_event_and_a_condition_that_goes_elsewhere_are_written_as_the_server_takes_them() {
        let step = RoutineStep {
            id: "s2".into(),
            kind: StepKind::Wait,
            on: Some(WaitOn::Mail),
            filter: "subject~=fatura".into(),
            days: Some(3),
            when: Some(StepWhen { filter: "fiyat<100".into(), otherwise: Otherwise::Goto, goto: Some("s1".into()), ..Default::default() }),
            ..Default::default()
        };
        let m = More::of(&step);
        let mut out = RoutineStep { id: "s2".into(), kind: StepKind::Wait, minutes: Some(60), ..Default::default() };
        m.write_wait(&mut out).unwrap();
        assert_eq!((out.on, out.filter.as_str(), out.days, out.minutes), (Some(WaitOn::Mail), "subject~=fatura", Some(3), None));
        let mut when = StepWhen::default();
        m.write_when(&mut when);
        assert_eq!(Some(when), step.when);

        let mut m = More::of(&RoutineStep { kind: StepKind::Wait, minutes: Some(30), ..Default::default() });
        assert_eq!(m.on, None, "a wait for time stays one");
        m.on = Some(WaitOn::Reply);
        m.wait_days = TextEdit::new("31");
        assert!(m.write_wait(&mut RoutineStep::default()).is_err());
    }
}
