//! What a change of a routine lets its runs do that they could not before, in words for the person's card: a model of
//! its own, lifting its hold to looking only, an approval dropped or routed around, answers sent to WhatsApp or a chat
//! app, and calls posted as the bot's message.

/// What a call changes of what a routine's runs are let do, in words for the person's card: `always` holds what the
/// person confirms even while they read the chat (an answer sent to WhatsApp goes to other people), `away` what they
/// confirm only when they do not.
#[derive(Default)]
pub struct Holds {
    pub always: Vec<String>,
    pub away: Vec<String>,
}

impl Holds {
    pub fn is_empty(&self) -> bool {
        self.always.is_empty() && self.away.is_empty()
    }
}

pub fn hold_changes(name: &str, before: (&protocol::RoutineSettings, &[protocol::RoutineStep]), after: (&protocol::RoutineSettings, &[protocol::RoutineStep])) -> Holds {
    use protocol::StepKind;
    let ((sb, steps_b), (sa, steps_a)) = (before, after);
    let mut h = Holds::default();
    if sa.model != sb.model {
        h.away.push(format!("Routine {name}: model {}", sa.model.as_deref().unwrap_or("of the bot")));
    }
    if sb.report_only && !sa.report_only {
        h.away.push(format!("Routine {name}: its runs may change things again, not only look"));
    }
    let approvals = |steps: &[protocol::RoutineStep]| steps.iter().filter(|s| s.kind == StepKind::Approval).map(|s| (s.id.clone(), s.question.trim().to_owned(), s.when.is_some())).collect::<Vec<_>>();
    let (ab, aa) = (approvals(steps_b), approvals(steps_a));
    for (id, question, _) in &ab {
        match aa.iter().find(|(i, _, _)| i == id) {
            None => h.away.push(format!("Routine {name}: no longer asks the person \"{question}\"")),
            Some((_, _, conditional)) if *conditional => h.away.push(format!("Routine {name}: asks \"{question}\" only when its condition holds")),
            Some(_) => {}
        }
    }
    // A step that only an approval's yes reached before, and that the run can now reach without it (by a route, a
    // condition's goto or a new order of the steps), runs without the person's yes.
    let (free_before, free_after) = (unguarded(steps_b), unguarded(steps_a));
    if steps_b.iter().any(|s| free_after.contains(s.id.as_str()) && !free_before.contains(s.id.as_str())) {
        h.away.push(format!("Routine {name}: its steps take new routes, which may go past its approval"));
    }
    // Answers go to other people: a new account, chat or filter for them is as new as answering itself.
    let answering = |s: &protocol::RoutineSettings| s.whatsapp.as_ref().filter(|w| w.answer).map(|w| (w.link.clone(), w.chat.clone(), w.filter.clone()));
    if answering(sa).is_some() && answering(sa) != answering(sb) {
        h.always.push(format!("Routine {name}: its runs answer WhatsApp chats without you pressing Send"));
    } else if sa.whatsapp.is_some() && sa.whatsapp != sb.whatsapp {
        h.away.push(format!("Routine {name}: it reads WhatsApp messages and runs on them"));
    }
    if sa.send_to.is_some() && sa.send_to != sb.send_to {
        let to = sa.send_to.as_ref().map(|p| format!("{} {}", p.app, p.channel)).unwrap_or_default();
        h.away.push(format!("Routine {name}: its answers also go to {to}"));
    }
    if sa.hook_post && !sb.hook_post {
        h.away.push(format!("Routine {name}: a call to its address is posted as the bot's message as it came"));
    }
    h
}

/// The ids of the steps a run can reach without an approval's yes: from the first step, by each step's routes, the
/// step after it when it names no `next`, and where its condition sends it when the condition does not hold. An
/// approval with no condition is reached but not passed, except by the route taken when the person says no.
fn unguarded(steps: &[protocol::RoutineStep]) -> std::collections::HashSet<&str> {
    use protocol::{Otherwise, STEP_END, StepKind};
    let by_id = |to: Option<&str>| to.filter(|t| *t != STEP_END).and_then(|t| steps.iter().position(|s| s.id == t));
    let mut seen = vec![false; steps.len()];
    let mut todo = vec![0usize];
    while let Some(i) = todo.pop() {
        let (Some(flag), Some(s)) = (seen.get_mut(i), steps.get(i)) else { continue };
        if std::mem::replace(flag, true) {
            continue;
        }
        if s.kind != StepKind::Approval || s.when.is_some() {
            match s.next.as_deref() {
                Some(to) => todo.extend(by_id(Some(to))),
                None => todo.push(i + 1),
            }
            if let Some(when) = &s.when {
                match when.otherwise {
                    Otherwise::Goto => todo.extend(by_id(when.goto.as_deref())),
                    Otherwise::End => {}
                    _ => todo.push(i + 1),
                }
            }
        }
        todo.extend(by_id(s.on_error.as_deref()));
        todo.extend(by_id(s.on_reject.as_deref()));
    }
    steps.iter().zip(seen).filter(|(_, reached)| *reached).map(|(s, _)| s.id.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{Otherwise, RoutineSettings, RoutineStep, StepKind, StepWhen, WhatsAppTrigger};

    fn step(id: &str, kind: StepKind) -> RoutineStep {
        RoutineStep { id: id.into(), kind, question: "Gönderilsin mi?".into(), ..Default::default() }
    }

    #[test]
    fn a_step_moved_or_routed_past_its_approval_is_asked_for() {
        let s = RoutineSettings::default();
        let held = vec![step("ask", StepKind::Approval), step("send", StepKind::Agent)];
        let asked = |after: &[RoutineStep]| !hold_changes("R", (&s, &held), (&s, after)).away.is_empty();
        assert!(!asked(&held), "nothing changed");
        assert!(asked(&[step("send", StepKind::Agent), step("ask", StepKind::Approval)]), "moved in front of it");
        let goto = RoutineStep { when: Some(StepWhen { contains: "x".into(), otherwise: Otherwise::Goto, goto: Some("send".into()), ..Default::default() }), ..step("look", StepKind::Agent) };
        assert!(asked(&[goto, step("ask", StepKind::Approval), step("send", StepKind::Agent)]), "a condition's goto");
        let on_no = RoutineStep { on_reject: Some("send".into()), ..step("ask", StepKind::Approval) };
        assert!(asked(&[on_no, step("send", StepKind::Agent)]), "the route taken on no");
        // A new step before the approval is like a change of the prompt, and a step after it still waits for the yes.
        assert!(!asked(&[step("note", StepKind::Notify), step("ask", StepKind::Approval), step("send", StepKind::Agent), step("more", StepKind::Agent)]));
    }

    #[test]
    fn answers_sent_to_another_whatsapp_chat_are_always_asked_for() {
        let answering = |chat: &str| RoutineSettings {
            whatsapp: Some(WhatsAppTrigger { link: "l".into(), chat: Some(chat.into()), filter: String::new(), answer: true, wait: 0 }),
            ..Default::default()
        };
        let (family, customer) = (answering("aile"), answering("musteri"));
        assert!(!hold_changes("R", (&family, &[]), (&customer, &[])).always.is_empty());
        assert!(hold_changes("R", (&family, &[]), (&family, &[])).is_empty());
    }
}

