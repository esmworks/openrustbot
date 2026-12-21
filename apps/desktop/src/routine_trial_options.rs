//! More ways to rehearse a routine: on another model, with the words a past run was given, or one bot step alone;
//! and the last rehearsals side by side, so what each choice made of the same instructions can be compared.

use protocol::{RoutineTrial, StepKind, TrialKind, TrialStatus};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::Host;
use crate::botpage::{input, labelled};
use crate::panels::Loaded;
use crate::shell;
use crate::text::t;

/// How many past runs and earlier rehearsals are offered and shown.
const RUNS_OFFERED: usize = 5;
/// As many as one ask can rehearse, so all of a batch sit side by side.
const COMPARED: usize = RUNS_OFFERED;
/// What a compared rehearsal shows of its answer.
const ANSWER_SHOWN: usize = 280;

/// The choices as they are being made, and the routine's latest rehearsals.
#[derive(Default)]
pub struct Options {
    pub open: bool,
    pub model: TextEdit,
    pub replay: Option<String>,
    /// Rehearse with every past run offered, one after another, instead of one.
    pub replay_all: bool,
    pub step: Option<String>,
    pub recent: Vec<RoutineTrial>,
}

/// What a rehearsal was made with, in a few words.
fn made_with(s: &Host, t: &RoutineTrial) -> String {
    let mut parts = vec![];
    if let Some(m) = &t.model {
        parts.push(t!("routine_trial_on_model", model = m));
    }
    if t.replay.is_some() {
        parts.push(t!("routine_trial_on_past_run").to_owned());
    }
    if let Some(id) = &t.step {
        let page = &s.routine_page;
        let name = page.steps.iter().enumerate().find(|(_, st)| &st.id == id).map(|(n, st)| t!("routine_step_titled", n = n + 1, title = crate::routine_flow::step_title(s, st)));
        parts.push(name.unwrap_or_else(|| id.clone()));
    }
    if parts.is_empty() { t!("routine_trial_as_written").to_owned() } else { parts.join(" · ") }
}

/// The past runs a rehearsal may take words from: the latest ones that ran, newest first.
fn offered_runs(s: &Host) -> Vec<String> {
    s.routine_page.runs.iter().flatten().filter(|r| r.status != protocol::RunStatus::Skipped).take(RUNS_OFFERED).map(|r| r.id.clone()).collect()
}

fn chip(p: &Pal, key: String, words: &str, on: bool) -> El {
    button(p, &key, words, if on { Variant::Neutral } else { Variant::Ghost }, None, true)
}

/// The choices, under the trial card; none for a routine not saved yet.
pub fn panel(s: &Host, p: &Pal) -> Option<El> {
    let f = &s.routine_page;
    f.saved.as_ref()?;
    let o = &f.trial_more;
    let mut out = col().key("trial-options").w_full().gap(10.0);
    let toggle = row().key("trial-options-head").w_full().child(
        button(p, "trial-options-toggle", if o.open { t!("routine_trial_options_close") } else { t!("routine_trial_options") }, Variant::Ghost, None, true)
            .on_press(|s: &mut Host| s.routine_page.trial_more.open = !s.routine_page.trial_more.open),
    );
    out = out.child(toggle.child(spacer()));
    if o.open {
        let none = o.replay.is_none() && !o.replay_all;
        let mut runs = row().key("trial-runs").gap(6.0).flex_wrap().child(chip(p, "trial-run-none".into(), t!("routine_trial_no_past_run"), none).on_press(|s: &mut Host| {
            let o = &mut s.routine_page.trial_more;
            (o.replay, o.replay_all) = (None, false);
        }));
        let offered = offered_runs(s);
        for id in &offered {
            let Some(r) = f.runs.iter().flatten().find(|r| &r.id == id) else { continue };
            let id = r.id.clone();
            runs = runs.child(chip(p, format!("trial-run-{}", r.id), &shell::short_time(r.started_at, s.now_ms), !o.replay_all && o.replay.as_deref() == Some(&r.id)).on_press(move |s: &mut Host| {
                let o = &mut s.routine_page.trial_more;
                (o.replay, o.replay_all) = (Some(id.clone()), false);
            }));
        }
        if offered.len() >= 2 {
            runs = runs.child(chip(p, "trial-run-all".into(), &t!("routine_trial_all_past_runs", count = offered.len()), o.replay_all).on_press(|s: &mut Host| {
                let o = &mut s.routine_page.trial_more;
                (o.replay, o.replay_all) = (None, true);
            }));
        }
        let mut steps = row().key("trial-steps").gap(6.0).flex_wrap().child(chip(p, "trial-step-none".into(), t!("routine_trial_whole"), o.step.is_none()).on_press(|s: &mut Host| s.routine_page.trial_more.step = None));
        for (n, st) in f.steps.iter().enumerate().filter(|(_, st)| st.kind == StepKind::Agent) {
            let id = st.id.clone();
            let name = t!("routine_step_titled", n = n + 1, title = crate::routine_flow::step_title(s, st));
            steps = steps.child(chip(p, format!("trial-step-{}", st.id), &name, o.step.as_deref() == Some(&st.id)).on_press(move |s: &mut Host| s.routine_page.trial_more.step = Some(id.clone())));
        }
        out = out
            .child(labelled(p, "trial-model", t!("routine_trial_model"), Some(t!("routine_trial_model_hint"))).child(input(
                p,
                "trial-model",
                t!("routine_trial_model"),
                t!("routine_steps_model_example"),
                &o.model,
                false,
                |s| &mut s.routine_page.trial_more.model,
            )))
            .child(labelled(p, "trial-replay", t!("routine_trial_past_run"), Some(t!("routine_trial_past_run_hint"))).child(runs))
            .child(labelled(p, "trial-step", t!("routine_trial_step"), None).child(steps))
            .child(row().key("trial-options-go").child(button(p, "trial-options-go-button", t!("routine_trial_rehearse_with"), Variant::Submit, None, true).on_press(|s: &mut Host| s.rehearse_with())).child(spacer()));
    }
    let done: Vec<&RoutineTrial> = o.recent.iter().filter(|t| t.kind == TrialKind::Rehearsal && t.status == TrialStatus::Done).take(COMPARED).collect();
    if done.len() >= 2 {
        let mut side = row().key("trial-compare").w_full().gap(8.0).flex_wrap().items_start();
        for t in done {
            let answer = t.answer.as_deref().unwrap_or_default().trim();
            let mut shown: String = answer.chars().take(ANSWER_SHOWN).collect();
            if answer.chars().count() > ANSWER_SHOWN {
                shown.push('…');
            }
            let chat = t.chat.clone();
            side = side.child(
                col()
                    .key(format!("trial-compare-{}", t.id))
                    .role("button")
                    .label(t!("routine_trial_open_chat"))
                    .grow(1.0).flex_basis(0.0)
                    .min_w(220.0)
                    .gap(4.0)
                    .px(12.0)
                    .py(10.0)
                    .radius(12.0)
                    .fill(p.layer1)
                    .border(1.0, p.border_muted)
                    .hover(p.layer2)
                    .child(text(made_with(s, t)).font(TextStyle::new(13.0, 500.0)).color(p.text).wrap())
                    .child(text(shell::short_time(t.started_at, s.now_ms)).font(type_::LABEL).color(p.muted))
                    .child(text(shown).font(TextStyle::new(13.0, 400.0)).color(p.text).wrap())
                    .on_press(move |s: &mut Host| s.select(&chat)),
            );
        }
        out = out.child(labelled(p, "trial-compare-field", t!("routine_trial_compare"), None).child(side));
    }
    Some(out)
}

impl Host {
    /// Rehearses with the choices made; instructions not yet saved are tried as written, unless one step is.
    fn rehearse_with(&mut self) {
        let f = &self.routine_page;
        let Some(saved) = &f.saved else { return };
        let o = &f.trial_more;
        let model = Some(o.model.text.trim().to_owned()).filter(|m| !m.is_empty());
        let prompt = (o.step.is_none() && f.prompt.text != saved.prompt).then(|| f.prompt.text.clone());
        let replays = if o.replay_all { offered_runs(self) } else { vec![] };
        let replay = if o.replay_all { None } else { o.replay.clone() };
        let start = protocol::StartTrial { kind: TrialKind::Rehearsal, prompt, replay, replays, model, step: o.step.clone() };
        let (api, id) = (self.api.clone(), saved.id.clone());
        self.routine_page.full = false;
        self.act(async move { Ok(Loaded::Trial(api.start_routine_trial_with(&id, &start).await?)) });
    }
}
