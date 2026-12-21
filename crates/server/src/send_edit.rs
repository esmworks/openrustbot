//! A message the bot sends for the person is shown on a card with Send, Don't send and "Edit first". The last opens
//! the parts the person may change, filled in, and what they leave is what goes. The server names those parts (a
//! mail's subject, words and Bcc), never who it goes to, from which account or what it forwards: a change there would
//! be another message than the one the bot was asked about. A bot with full access sends without a card, as before.

use crate::App;
use crate::cards::{self, Outcome};
use crate::mcp::Caller;
use i18n::{Key, Text};
use protocol::{CardOption, CardQuestion, CardSpec, FieldKind, FormField};

/// A part of the message the person may change.
pub(crate) struct Field {
    pub id: &'static str,
    pub label: String,
    pub value: String,
    /// Several lines (a mail's words) rather than one.
    pub lines: bool,
    pub required: bool,
}

/// What the person chose.
pub(crate) enum Choice {
    /// Send it, with the parts they changed (id and new value); none when they changed nothing.
    Send(Vec<(&'static str, String)>),
    No,
    Expired,
    /// Words written in the chat instead: not a yes, as a bot's message could have put them there.
    Wrote(String),
}

/// Asks before the message goes; `fields` are the parts that may be changed first.
pub(crate) async fn confirm(app: &App, caller: &Caller, question: &str, detail: &str, yes: Text, no: Text, fields: Vec<Field>) -> anyhow::Result<Choice> {
    if cards::full_access(app, &caller.bot).await {
        return Ok(Choice::Send(vec![]));
    }
    // Both cards wait within the one call the agent waits on, so the form gets what the first left.
    let until = std::time::Instant::now() + cards::server_wait(app);
    let locale = app.locale_of(&caller.person);
    let send = yes.render(locale);
    // A part longer than a card's answer may be could not come back whole, so such a message is sent or not, as is.
    let editable = !fields.is_empty() && fields.iter().all(|f| f.value.chars().count() <= cards::ANSWER_MAX);
    let mut options = vec![
        CardOption { id: "yes".into(), label: send.clone(), ..Default::default() },
        CardOption { id: "no".into(), label: no.render(locale), ..Default::default() },
    ];
    if editable {
        options.push(CardOption { id: "edit".into(), label: Text::from(Key::SendEditFirst).render(locale), ..Default::default() });
    }
    let detail: String = if detail.chars().count() > cards::DETAIL_MAX { format!("{}…", detail.chars().take(cards::DETAIL_MAX - 1).collect::<String>()) } else { detail.to_owned() };
    let spec = CardSpec::Question {
        questions: vec![CardQuestion {
            id: "confirm".into(),
            question: question.chars().take(cards::QUESTION_MAX).collect(),
            detail: Some(detail).filter(|d| !d.is_empty()),
            options,
            multiple: false,
            secret: false,
        }],
    };
    let chose = match cards::ask_here(app, caller, spec).await? {
        Outcome::Answered(a) => match a.text {
            Some(t) => return Ok(Choice::Wrote(t)),
            None => a.values.into_iter().find(|v| v.id == "confirm").and_then(|v| v.values.into_iter().next()).unwrap_or_default(),
        },
        Outcome::Skipped => return Ok(Choice::No),
        Outcome::Expired => return Ok(Choice::Expired),
    };
    match chose.as_str() {
        "yes" => return Ok(Choice::Send(vec![])),
        "edit" if editable => {}
        _ => return Ok(Choice::No),
    }
    let form = CardSpec::Form {
        title: question.chars().take(cards::QUESTION_MAX).collect(),
        fields: fields
            .iter()
            .map(|f| FormField {
                id: f.id.into(),
                kind: if f.lines { FieldKind::Textarea } else { FieldKind::Text },
                label: f.label.clone(),
                required: f.required,
                placeholder: None,
                options: vec![],
                value: Some(f.value.clone()),
                secret: false,
                min: None,
                max: None,
            })
            .collect(),
        submit: Some(send),
        total: None,
    };
    let left = until.saturating_duration_since(std::time::Instant::now());
    Ok(match cards::ask_here_within(app, caller, form, left).await? {
        Outcome::Answered(a) => match a.text {
            Some(t) => Choice::Wrote(t),
            None => {
                let mut changed = vec![];
                for f in &fields {
                    let given = a.values.iter().find(|v| v.id == f.id).and_then(|v| v.values.first()).cloned().unwrap_or_default();
                    if given == f.value {
                        continue;
                    }
                    // The message's own words, not its subject or who gets a copy: they show how the person writes.
                    if f.lines {
                        crate::writing_voice::edited(app, caller, &f.value, &given).await;
                    }
                    changed.push((f.id, given));
                }
                Choice::Send(changed)
            }
        },
        Outcome::Skipped => Choice::No,
        Outcome::Expired => Choice::Expired,
    })
}
