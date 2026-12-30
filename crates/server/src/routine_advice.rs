//! What the chat of a routine's trials shows of the bot's advice. The bot answers with a JSON object, which the server
//! reads for the routine's page; a person who opens the chat would read keys, braces and escaped line breaks. So its
//! words are held back while it writes, and what the advice says goes out in their place as the turn ends.

use crate::App;
use crate::hub::ChatRow;
use crate::routines::PROMPT_MAX;
use engine::{End, Event};
use i18n::{Key, Locale, Text};
use protocol::{RoutineAdvice, RoutineStep, StepAdvice, StepKind};

/// The words of a running turn that gives advice, held back until it ends.
pub(crate) struct AdviceHold {
    trial: String,
    /// What each try of the turn wrote: one that failed may have been cut in the middle of its object.
    tries: Vec<String>,
}

impl AdviceHold {
    /// The hold of the turn that runs `trial`; none for a rehearsal, whose answer is for the person as it is.
    pub(crate) async fn of(app: &App, trial: &str) -> Option<Self> {
        let kind = sqlx::query_scalar::<_, String>("SELECT kind FROM routine_trials WHERE id = ?").bind(trial).fetch_optional(&app.hub.read).await;
        match kind {
            Ok(kind) => (kind.as_deref() == Some("advice")).then(|| AdviceHold { trial: trial.to_owned(), tries: vec![String::new()] }),
            Err(e) => {
                tracing::error!(trial, "cannot read what a routine's trial is: {e:#}");
                None
            }
        }
    }

    /// The turn failed and runs again.
    pub(crate) fn again(&mut self) {
        self.tries.push(String::new());
    }

    /// Takes an event of the turn: the words to show before it, and the event, unless it is held.
    pub(crate) async fn pass(&mut self, app: &App, chat: &ChatRow, event: Event) -> (Option<String>, Option<Event>) {
        match event {
            Event::Text(t) => {
                if let Some(said) = self.tries.last_mut() {
                    said.push_str(&t);
                }
                (None, None)
            }
            Event::TakenBack(t) => {
                if let Some(said) = self.tries.last_mut()
                    && let Some(kept) = said.strip_suffix(t.as_str()).map(str::len)
                {
                    said.truncate(kept);
                }
                (None, None)
            }
            Event::Ended(end) => (self.shown(app, chat, &end).await, Some(Event::Ended(end))),
            event => (None, Some(event)),
        }
    }

    /// What the chat shows as the turn ends. Advice is kept with its trial here, as the chat no longer holds it in a
    /// form that can be read back; an answer that is no advice is shown as it was written.
    async fn shown(&self, app: &App, chat: &ChatRow, end: &End) -> Option<String> {
        let last = self.tries.last().map(String::as_str).unwrap_or_default();
        if !matches!(end, End::Done) {
            // Half an object tells nobody anything.
            return (!last.trim().is_empty() && !last.contains('{')).then(|| last.to_owned());
        }
        let whole = self.tries.concat();
        let read = async {
            for said in [last, whole.as_str()] {
                if let Some(words) = keep(app, chat, &self.trial, said).await? {
                    return anyhow::Ok(Some(words));
                }
            }
            Ok(None)
        };
        let words = read.await.unwrap_or_else(|e| {
            tracing::error!(trial = self.trial, "cannot keep a routine's advice: {e:#}");
            None
        });
        words.or_else(|| (!whole.trim().is_empty()).then_some(whole))
    }
}

/// Keeps the advice in `said` with its trial, and gives it in words; none when there is no advice in it.
async fn keep(app: &App, chat: &ChatRow, trial: &str, said: &str) -> anyhow::Result<Option<String>> {
    let (prompt, steps): (String, String) =
        sqlx::query_as("SELECT o.prompt, o.steps FROM routine_trials t JOIN routines o ON o.id = t.routine WHERE t.id = ?").bind(trial).fetch_optional(&app.hub.read).await?.unwrap_or_default();
    let steps: Vec<RoutineStep> = serde_json::from_str(&steps).unwrap_or_default();
    // The chat's words lose the bot's private line as the turn ends (`canary`); what is kept beside them loses it here.
    let clean = crate::canary::taken_out(app, &chat.bot.id, said).await;
    let (Some(advice), Some(kept)) = (parse(said, &prompt, &steps), parse(&clean, &prompt, &steps)) else { return Ok(None) };
    sqlx::query("UPDATE routine_trials SET advice = ? WHERE id = ? AND status = 'running'")
        .bind(serde_json::to_string(&kept)?)
        .bind(trial)
        .execute(&mut *app.hub.writer().await)
        .await?;
    Ok(Some(words(&advice, &prompt, &steps, app.locale_of(&chat.owner))))
}

/// The advice as a person reads it: why, then each new instruction whole under its heading.
fn words(advice: &RoutineAdvice, prompt: &str, steps: &[RoutineStep], locale: Locale) -> String {
    let mut out = vec![advice.why.trim().to_owned()];
    let mut give = |heading: Text, new: &str| out.push(format!("**{}**\n\n{}", heading.render(locale), new.trim()));
    let changed = advice.prompt.trim() != prompt.trim();
    if changed {
        give(Key::RoutineAdviceNew.into(), &advice.prompt);
    }
    for new in &advice.steps {
        if let Some(n) = steps.iter().position(|s| s.id == new.id) {
            give(Text::with(Key::RoutineAdviceStep, [("step", (n + 1).to_string())]), &new.prompt);
        }
    }
    let after = if changed || !advice.steps.is_empty() { Key::RoutineAdviceTake } else { Key::RoutineAdviceKeep };
    out.push(Text::from(after).render(locale));
    out.join("\n\n")
}

/// The advice in the bot's answer: one JSON object with `why` and a corrected `prompt` (or null to keep it).
fn parse(text: &str, current: &str, steps: &[RoutineStep]) -> Option<RoutineAdvice> {
    let v = crate::one_shot::json_in(text)?;
    let why = v.get("why")?.as_str()?.trim().to_owned();
    let prompt = v.get("prompt").and_then(serde_json::Value::as_str).map(str::trim).filter(|p| !p.is_empty() && p.chars().count() <= PROMPT_MAX).unwrap_or(current).to_owned();
    // Only the routine's own bot steps, and only where the words change.
    let steps = v
        .get("steps")
        .and_then(serde_json::Value::as_object)
        .map(|o| {
            o.iter()
                .filter_map(|(id, p)| {
                    let p = p.as_str()?.trim();
                    let step = steps.iter().find(|s| &s.id == id && s.kind == StepKind::Agent)?;
                    (!p.is_empty() && p.chars().count() <= PROMPT_MAX && p != step.prompt.trim()).then(|| StepAdvice { id: id.clone(), prompt: p.to_owned() })
                })
                .collect()
        })
        .unwrap_or_default();
    (!why.is_empty()).then_some(RoutineAdvice { why, prompt, steps })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advice_corrects_only_the_routines_own_bot_steps_where_their_words_change() {
        let steps = vec![
            RoutineStep { id: "draft".into(), kind: StepKind::Agent, prompt: "Taslak yaz".into(), ..Default::default() },
            RoutineStep { id: "tell".into(), kind: StepKind::Notify, text: "Bitti".into(), ..Default::default() },
        ];
        let answer = r#"Here: {"why":"Too long.","prompt":null,"steps":{"draft":"Kısa bir taslak yaz","tell":"x","gone":"y"}}"#;
        let a = parse(answer, "Bak", &steps).unwrap();
        assert_eq!(a.prompt, "Bak", "null keeps the instructions");
        assert_eq!(a.steps.len(), 1);
        assert_eq!((a.steps[0].id.as_str(), a.steps[0].prompt.as_str()), ("draft", "Kısa bir taslak yaz"));
        let same = parse(r#"{"why":"Fine.","prompt":null,"steps":{"draft":"Taslak yaz"}}"#, "Bak", &steps).unwrap();
        assert!(same.steps.is_empty(), "the same words are no change");
        assert!(parse(r#"{"why":"Fine."}"#, "Bak", &steps).unwrap().steps.is_empty(), "an answer without steps still reads");
    }

    #[test]
    fn advice_reads_as_words_with_each_new_instruction_whole_and_no_json() {
        let steps = [
            RoutineStep { id: "tell".into(), kind: StepKind::Notify, text: "Bitti".into(), ..Default::default() },
            RoutineStep { id: "draft".into(), kind: StepKind::Agent, prompt: "Taslak yaz".into(), ..Default::default() },
        ];
        let answer = r#"{"why":"Oturum \"kapalı\" idi.","prompt":"Bak.\n\n- Türkçe yaz.","steps":{"draft":"Kısa yaz"}}"#;
        let said = words(&parse(answer, "Bak", &steps).unwrap(), "Bak", &steps, Locale::En);
        assert_eq!(
            said,
            "Oturum \"kapalı\" idi.\n\n**New instructions**\n\nBak.\n\n- Türkçe yaz.\n\n**New instructions for step 2**\n\nKısa yaz\n\n\
             Nothing has changed yet. You can use this suggestion from the routine's page, under its trials."
        );
        let same = words(&parse(r#"{"why":"Fine.","prompt":null,"steps":{}}"#, "Bak", &steps).unwrap(), "Bak", &steps, Locale::En);
        assert_eq!(same, "Fine.\n\nThe instructions can stay as they are.");
    }
}
