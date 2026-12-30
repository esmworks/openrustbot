//! A routine's trials on its page: a rehearsal of its instructions and a bot's advice on them. Each is started here,
//! runs on the server in a chat of its own, and shows as a card until it is put away. Nothing of the routine changes:
//! advice only fills the instructions on the page, and saving them stays the person's.

use protocol::{RoutineTrial, TrialKind, TrialStatus};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, icon, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::panels::Loaded;
use crate::text::t;
use crate::{Host, shell};

/// The most steps a rehearsal's card lists; its chat has all of them.
const STEPS_SHOWN: usize = 8;
/// What the card shows of the bot's answer.
const ANSWER_SHOWN: usize = 600;

impl Host {
    /// Rehearses what the page holds now: instructions not yet saved are tried as written.
    /// Its card is drawn on the page, so a rehearsal started from the canvas on the whole window goes back there.
    pub(crate) fn rehearse(&mut self) {
        self.routine_page.full = false;
        self.start_trial(TrialKind::Rehearsal);
    }

    /// Asks the routine's bot for better instructions, from its last runs.
    pub(crate) fn ask_advice(&mut self) {
        self.start_trial(TrialKind::Advice);
    }

    fn start_trial(&mut self, kind: TrialKind) {
        let f = &self.routine_page;
        let Some(saved) = &f.saved else { return };
        let prompt = (kind == TrialKind::Rehearsal && f.prompt.text != saved.prompt).then(|| f.prompt.text.clone());
        let (api, id) = (self.api.clone(), saved.id.clone());
        self.act(async move { Ok(Loaded::Trial(api.start_routine_trial(&id, kind, prompt).await?)) });
    }

    /// A trial the server gave: started, or read again with the routine's runs.
    pub(crate) fn trial_loaded(&mut self, trial: RoutineTrial) {
        let f = &mut self.routine_page;
        if f.saved.as_ref().is_some_and(|r| r.id == trial.routine) {
            f.trial_more.recent.retain(|t| t.id != trial.id);
            f.trial_more.recent.insert(0, trial.clone());
            f.trial = Some(trial);
        }
    }

    /// A message in a chat: when it is the running trial's, the trial may have ended, so it is read again.
    pub(crate) fn trial_chat_moved(&self, chat: &str) {
        let f = &self.routine_page;
        if let (Some(t), Some(r)) = (&f.trial, &f.saved)
            && t.chat == chat
            && t.status == TrialStatus::Running
        {
            self.ask_runs(&r.id);
        }
    }

    fn hide_trial(&mut self) {
        let f = &mut self.routine_page;
        f.trial_hidden = f.trial.as_ref().map(|t| t.id.clone());
    }

    /// The advice's instructions go into the page, to be saved or not.
    fn take_advice(&mut self) {
        let Some(advice) = self.routine_page.trial.as_ref().and_then(|t| t.advice.clone()) else { return };
        self.routine_page.prompt = TextEdit::new(&advice.prompt);
        // A step taken out since the advice was asked is left out of it.
        for a in &advice.steps {
            if let Some(step) = self.routine_page.steps.iter_mut().find(|s| s.id == a.id) {
                step.prompt = a.prompt.clone();
            }
        }
        self.hide_trial();
        self.say(t!("routine_trial_taken"), None);
    }
}

/// The latest trial, until it is put away.
pub fn card(s: &Host, p: &Pal) -> Option<El> {
    let f = &s.routine_page;
    let trial = f.trial.as_ref().filter(|t| f.trial_hidden.as_deref() != Some(&t.id))?;
    let advice = trial.kind == TrialKind::Advice;
    let running = trial.status == TrialStatus::Running;
    let title = match (advice, running) {
        (false, true) => t!("routine_trial_rehearsing"),
        (true, true) => t!("routine_trial_advising"),
        (false, false) => t!("routine_trial_rehearsed"),
        (true, false) => t!("routine_trial_advice"),
    };
    let line = |key: &str, words: String| text(words).key(key.to_owned()).font(TextStyle::new(13.0, 400.0)).color(p.text).wrap();
    let mut card = col().key("routine-trial").w_full().px(16.0).py(12.0).gap(8.0).radius(16.0).fill(shell::soft(p)).child(
        row()
            .key("trial-head")
            .gap(8.0)
            .center_y()
            .child(icon(if advice { &shell::SPARKLES } else { &shell::FLASK }, 16.0).color(p.accent))
            .child(text(title).font(TextStyle::new(14.0, 600.0)).color(p.text))
            .child(spacer())
            .child(text(shell::short_time(trial.started_at, s.now_ms)).font(type_::LABEL).color(p.muted)),
    );
    let current = f.saved.as_ref().map(|r| r.prompt.as_str()).unwrap_or_default();
    let mut take = false;
    match trial.status {
        TrialStatus::Running => {}
        TrialStatus::Failed | TrialStatus::Unknown => {
            card = card.children(rehearsed(p, trial));
        }
        TrialStatus::Done if advice => {
            if let Some(a) = &trial.advice {
                card = card.child(line("trial-why", a.why.clone()));
                let boxed = |key: String, words: String| {
                    col()
                        .key(key)
                        .w_full()
                        .px(12.0)
                        .py(10.0)
                        .radius(12.0)
                        .fill(p.layer1)
                        .border(1.0, p.border_muted)
                        .child(text(words).font(TextStyle::new(13.0, 400.0)).color(p.text).wrap())
                };
                let prompt_changed = a.prompt.trim() != current.trim();
                if !prompt_changed && a.steps.is_empty() {
                    card = card.child(line("trial-keep", t!("routine_trial_keep").to_owned()).color(p.muted));
                } else {
                    take = true;
                    if prompt_changed {
                        card = card.child(boxed("trial-prompt".into(), a.prompt.clone()));
                    }
                    for st in &a.steps {
                        let Some((n, step)) = f.steps.iter().enumerate().find(|(_, x)| x.id == st.id) else { continue };
                        let title = t!("routine_step_titled", n = n + 1, title = crate::routine_flow::step_title(s, step));
                        card = card
                            .child(line(&format!("trial-advice-step-{}-title", st.id), t!("routine_trial_advice_step", step = title)).color(p.muted))
                            .child(boxed(format!("trial-advice-step-{}", st.id), st.prompt.clone()));
                    }
                }
            }
        }
        TrialStatus::Done => card = card.children(rehearsed(p, trial)),
    }
    let chat = trial.chat.clone();
    let mut buttons = row().key("trial-buttons").gap(8.0);
    if take {
        buttons = buttons.child(button(p, "trial-take", t!("routine_trial_take"), Variant::Submit, None, true).on_press(|s: &mut Host| s.take_advice()));
    }
    buttons = buttons.child(button(p, "trial-chat", t!("routine_trial_open_chat"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.select(&chat)));
    if !running {
        buttons = buttons.child(button(p, "trial-close", t!("routine_trial_close"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.hide_trial()));
    }
    Some(card.child(buttons.child(spacer())))
}

/// What came of a rehearsal that ended: each step it took or would take and what the bot answered, or why it failed.
pub(crate) fn rehearsed(p: &Pal, trial: &RoutineTrial) -> Vec<El> {
    let line = |key: &str, words: String| text(words).key(key.to_owned()).font(TextStyle::new(13.0, 400.0)).color(p.text).wrap();
    if trial.status != TrialStatus::Done {
        return vec![line("trial-failed", t!("routine_trial_failed", why = trial.error.clone().unwrap_or_default())).color(p.danger)];
    }
    let mut out = vec![line("trial-hint", t!("routine_trial_hint").to_owned()).color(p.muted)];
    if trial.steps.is_empty() {
        out.push(line("trial-none", t!("routine_trial_no_changes").to_owned()));
    }
    for (i, step) in trial.steps.iter().take(STEPS_SHOWN).enumerate() {
        let words = if step.done { t!("routine_trial_looked", what = step.summary.clone()) } else { t!("routine_trial_would", what = step.summary.clone()) };
        out.push(line(&format!("trial-step-{i}"), words).color(if step.done { p.muted } else { p.text }));
    }
    if let Some(answer) = trial.answer.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        let mut shown: String = answer.chars().take(ANSWER_SHOWN).collect();
        if answer.chars().count() > ANSWER_SHOWN {
            shown.push('…');
        }
        out.push(
            col()
                .key("trial-answer")
                .w_full()
                .px(12.0)
                .py(10.0)
                .radius(12.0)
                .fill(p.layer1)
                .border(1.0, p.border_muted)
                .child(text(shown).font(TextStyle::new(13.0, 400.0)).color(p.text).wrap()),
        );
    }
    out
}
