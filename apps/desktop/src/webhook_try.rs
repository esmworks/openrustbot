//! Trying a bot's web address on its page, before the service calls it: an example call to begin with, which the person
//! changes or replaces by one from the service's own list, and below it what would come of it, whether the filter lets
//! it through and what the bot would do. The server rehearses it and changes nothing.

use crate::botpage::{input, labelled};
use crate::bot_webhooks::Read;
use crate::text::t;
use crate::{Host, shell};
use protocol::{Author, BotWebhook, ChatMessage, RoutineTrial, TrialStatus, TriedBotWebhook, TryBotWebhook};
use rune::tok::type_;
use rune::{El, TextEdit, col, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;
use std::time::Duration;

/// The trial's chat has the bot's answer a moment before the trial is written down as ended: it is asked for again
/// after this long, this many times.
const AGAIN: (Duration, usize) = (Duration::from_millis(400), 10);

pub(crate) struct Trying {
    /// The address it is for, and the routine it runs.
    webhook: String,
    routine: String,
    body: TextEdit,
    /// Asked for only where the filter reads the event, which these services name in a header the person does not see
    /// in the call's text.
    event: Option<TextEdit>,
    /// Sent, and not answered yet.
    asking: bool,
    result: Option<Result<TriedBotWebhook, String>>,
}

impl Trying {
    pub(crate) fn is_for(&self, webhook: &str) -> bool {
        self.webhook == webhook
    }

    /// The address changed, so what came of a call may no longer be so.
    pub(crate) fn forget_result(&mut self) {
        self.result = None;
    }

    fn trial(&self) -> Option<&RoutineTrial> {
        self.result.as_ref()?.as_ref().ok()?.trial.as_ref()
    }

    fn busy(&self) -> bool {
        self.asking || self.trial().is_some_and(|t| t.status == TrialStatus::Running)
    }
}

fn trying_mut(s: &mut Host) -> &mut Trying {
    s.webhooks.trying.get_or_insert_with(|| Trying { webhook: String::new(), routine: String::new(), body: TextEdit::new(""), event: None, asking: false, result: None })
}

/// Opens it for `w`, with an example the server makes from the address's filter.
pub(crate) fn open_button(p: &Pal, w: &BotWebhook) -> El {
    let (id, routine) = (w.id.clone(), w.routine.clone());
    button(p, "webhook-try", t!("webhooks_try"), Variant::Neutral, None, true).on_press(move |s: &mut Host| {
        let (api, bot, id, routine) = (s.api.clone(), s.webhooks.bot.clone(), id.clone(), routine.clone());
        s.webhook_job(async move { Ok(Read::Example(id.clone(), routine, api.bot_webhook_example(&bot, &id).await?)) });
    })
}

pub(crate) fn part(p: &Pal, w: &Trying) -> El {
    let mut out = col()
        .key("webhook-trying")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .child(labelled(p, "webhook-try-body", t!("webhooks_try_call"), Some(t!("webhooks_try_hint"))).child(input(p, "webhook-try-body", t!("webhooks_try_call"), "{ }", &w.body, true, |s| &mut trying_mut(s).body)));
    if let Some(event) = &w.event {
        out = out.child(
            labelled(p, "webhook-try-event", t!("webhooks_try_event"), Some(t!("webhooks_try_event_hint")))
                .child(input(p, "webhook-try-event", t!("webhooks_try_event"), "issues", event, false, |s| trying_mut(s).event.get_or_insert_with(|| TextEdit::new("")))),
        );
    }
    out.children(result(p, w)).child(
        row()
            .key("webhook-try-buttons")
            .w_full()
            .gap(8.0)
            .child(spacer())
            .child(button(p, "webhook-try-close", t!("routine_trial_close"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.webhooks.trying = None))
            .child(button(p, "webhook-try-go", t!("webhooks_try_go"), Variant::Submit, None, !w.busy() && !w.body.text.trim().is_empty()).on_press(|s: &mut Host| s.try_webhook())),
    )
}

/// What came of the last try.
fn result(p: &Pal, w: &Trying) -> Option<El> {
    let line = |key: &str, words: String| text(words).key(key.to_owned()).font(type_::LABEL).color(p.muted).wrap();
    let out = col().key("webhook-tried").w_full().gap(8.0).px(12.0).py(10.0).radius(12.0).fill(shell::soft(p));
    let tried = match w.result.as_ref()? {
        Err(why) => return Some(out.child(line("webhook-try-failed", t!("ui_failed", error = why)).color(p.danger))),
        Ok(tried) => tried,
    };
    if !tried.passes {
        return Some(out.child(line("webhook-try-filtered", t!("webhooks_try_filtered").into()).color(p.warning)));
    }
    let Some(trial) = &tried.trial else {
        return Some(out.child(line("webhook-try-posted", t!("webhooks_try_posted").into())));
    };
    let mut out = out.child(line("webhook-try-passed", t!("webhooks_try_passed").into()));
    out = match trial.status {
        TrialStatus::Running => out.child(line("webhook-try-running", t!("routine_trial_rehearsing").into())),
        _ => out.children(crate::routine_trial::rehearsed(p, trial)),
    };
    let chat = trial.chat.clone();
    Some(out.child(row().key("webhook-tried-buttons").child(button(p, "webhook-try-chat", t!("routine_trial_open_chat"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.select(&chat))).child(spacer())))
}

impl Host {
    /// An answer of the server's for the address being tried.
    pub(crate) fn webhook_try_read(&mut self, read: Read) {
        let w = &mut self.webhooks;
        match read {
            Read::Example(id, routine, call) if w.is_open(&id) => {
                w.trying = Some(Trying { webhook: id, routine, body: TextEdit::new(&call.body), event: call.event.as_deref().map(TextEdit::new), asking: false, result: None });
            }
            Read::Tried(id, result) => {
                if let Some(t) = w.trying.as_mut().filter(|t| t.webhook == id) {
                    (t.asking, t.result) = (false, Some(result));
                }
                // One that ended before this answer came would never be told of again.
                self.read_webhook_trial();
            }
            Read::TriedTo(trial) => {
                if let Some(Ok(TriedBotWebhook { trial: Some(shown), .. })) = w.trying.as_mut().and_then(|t| t.result.as_mut())
                    && shown.id == trial.id
                {
                    *shown = trial;
                }
            }
            _ => {}
        }
    }

    fn try_webhook(&mut self) {
        let Some(t) = self.webhooks.trying.as_mut().filter(|t| !t.busy()) else { return };
        (t.asking, t.result) = (true, None);
        let call = TryBotWebhook { body: t.body.text.clone(), event: t.event.as_ref().map(|e| e.text.trim().to_owned()).filter(|e| !e.is_empty()) };
        let (api, bot, id) = (self.api.clone(), self.webhooks.bot.clone(), t.webhook.clone());
        // Refused, it says why beside the call, which stays to be sent again.
        self.webhook_job(async move { Ok(Read::Tried(id.clone(), api.try_bot_webhook(&bot, &id, &call).await.map_err(|e| format!("{e:#}")))) });
    }

    /// A message in a chat: the bot's answer in the trial's own chat ends the trial, which is then read.
    pub(crate) fn webhook_trial_moved(&self, message: &ChatMessage) {
        let its = self.webhooks.trying.as_ref().and_then(Trying::trial).is_some_and(|x| x.chat == message.chat);
        if its && matches!(message.author, Author::Bot { .. }) {
            self.read_webhook_trial();
        }
    }

    fn read_webhook_trial(&self) {
        let Some(t) = &self.webhooks.trying else { return };
        let Some(trial) = t.trial().filter(|x| x.status == TrialStatus::Running) else { return };
        let (api, routine, id) = (self.api.clone(), t.routine.clone(), trial.id.clone());
        self.webhook_job(async move {
            let (wait, times) = AGAIN;
            let mut left = times;
            loop {
                let found = api.routine_trials(&routine).await?.trials.into_iter().find(|x| x.id == id);
                let found = found.ok_or_else(|| anyhow::anyhow!("the trial is gone"))?;
                if found.status != TrialStatus::Running || left == 0 {
                    return Ok(Read::TriedTo(found));
                }
                left -= 1;
                tokio::time::sleep(wait).await;
            }
        });
    }
}
