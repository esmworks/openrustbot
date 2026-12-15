//! A manager bot's team: the bots that report to it. A question one of them asks its person on a card, the manager
//! may answer in their place, so the routine ones do not wait for the person. Only plain questions: a step's
//! approval, a secret and a confirmation stay the person's, and so does a form, which asks for what only they know.
//! The person sees the answer on the card, with a note in the chat that the manager gave it.

use crate::App;
use crate::mcp::{Caller, Tool};
use anyhow::{Context, bail};
use protocol::{CardSpec, CardValue};
use serde_json::{Value, json};

pub fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "team_cards",
            description: "List the questions the bots that report to you ask the person you work for and wait on. \
                          You may answer one with team_card_answer when you know what the person would say; leave \
                          to them what only they can decide.",
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        Tool {
            name: "team_card_answer",
            description: "Answer a question one of your team's bots waits on, in the person's place. Give each \
                          question's id with the option ids chosen, or the words for a question without options.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "card": { "type": "string", "description": "The card's id, from team_cards." },
                    "answers": {
                        "type": "object",
                        "description": "By question id: a list of option ids, or a string for a question answered in words.",
                        "additionalProperties": { "anyOf": [{ "type": "array", "items": { "type": "string" } }, { "type": "string" }] }
                    }
                },
                "required": ["card", "answers"]
            }),
        },
    ]
}

pub fn is_tool(name: &str) -> bool {
    matches!(name, "team_cards" | "team_card_answer")
}

/// Whether `manager` has a bot that reports to it.
pub async fn has_team(app: &App, manager: &str) -> bool {
    sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM bots WHERE reports_to = ? AND archived_at IS NULL")
        .bind(manager)
        .fetch_one(&app.hub.read)
        .await
        .is_ok_and(|n| n > 0)
}

/// A card a manager may answer: plain questions, none of them a step's approval, a secret or a confirmation.
pub fn answerable(card: &protocol::Card) -> bool {
    matches!(&card.spec, CardSpec::Question { questions } if !questions.is_empty() && questions.iter().all(|q| !q.secret && q.id != crate::cards::APPROVAL && q.id != "confirm"))
}

/// The cards the team waits on in the person's own chats that the manager may answer, with the bot asking.
async fn waiting(app: &App, caller: &Caller) -> anyhow::Result<Vec<(protocol::Card, String)>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT c.id, b.name FROM cards c
           JOIN turns t ON t.id = c.turn AND t.status = 'running'
           JOIN chats ch ON ch.id = c.chat
           JOIN bots b ON b.id = ch.bot
         WHERE c.state = 'pending' AND ch.owner = ? AND ch.group_chat = 0 AND b.reports_to = ? AND b.archived_at IS NULL
         ORDER BY c.created_at",
    )
    .bind(&caller.person)
    .bind(&caller.bot)
    .fetch_all(&app.hub.read)
    .await?;
    let mut out = vec![];
    for (id, bot) in rows {
        if let Some(card) = app.hub.card(&id).await?.filter(answerable) {
            out.push((card, bot));
        }
    }
    Ok(out)
}

pub async fn call(app: &App, caller: &Caller, name: &str, args: &Value) -> anyhow::Result<String> {
    let (_, me) = app.hub.bot(&caller.bot).await?.context("this bot is gone")?;
    if me.manager != Some(true) {
        bail!("Only a manager bot answers for its team; the person can make this bot one.");
    }
    let cards = waiting(app, caller).await?;
    if name == "team_cards" {
        return Ok(list(&cards, crate::now_ms()));
    }
    let id = args["card"].as_str().context("card is needed")?;
    let Some((card, bot)) = cards.into_iter().find(|(c, _)| c.id == id) else {
        bail!("No question of your team waits under that id; team_cards lists those you may answer.");
    };
    let answers = args["answers"].as_object().context("answers are needed")?;
    let values: Vec<CardValue> = answers
        .iter()
        .map(|(question, given)| CardValue {
            id: question.clone(),
            values: match given {
                Value::String(words) => vec![words.clone()],
                other => other.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect(),
            },
        })
        .collect();
    match crate::cards::settle(app, &caller.person, &card.id, Some(&values)).await? {
        Ok(_) => {
            let note = format!("{} answered {bot}'s question in your place.", me.name.trim());
            app.hub.add_system_message(&card.chat, &note).await?;
            Ok(format!("Answered; {bot} goes on with it."))
        }
        Err(crate::cards::Refused::Invalid(why)) => bail!("The answer does not fit the question: {}", why.render(i18n::Locale::En)),
        Err(_) => bail!("The question is no longer waiting."),
    }
}

/// The waiting questions in words for the manager.
fn list(cards: &[(protocol::Card, String)], now: i64) -> String {
    if cards.is_empty() {
        return "None of your team waits on a question.".into();
    }
    let mut out = vec![];
    for (card, bot) in cards {
        let minutes = (now - card.created_at).max(0) / 60_000;
        let mut lines = vec![format!("- card {} from {bot}, waiting {minutes} min:", card.id)];
        if let CardSpec::Question { questions } = &card.spec {
            for q in questions {
                let options: Vec<String> = q.options.iter().map(|o| format!("{} = {}", o.id, o.label)).collect();
                let how = if options.is_empty() { "answer in words".to_owned() } else { format!("options {}", options.join("; ")) };
                let many = if q.multiple { ", several may be chosen" } else { "" };
                lines.push(format!("  question {}: {} ({how}{many})", q.id, q.question));
                if let Some(detail) = &q.detail {
                    lines.push(format!("    {detail}"));
                }
            }
        }
        out.push(lines.join("\n"));
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::{CardQuestion, CardState};

    fn card(id: &str, secret: bool) -> protocol::Card {
        protocol::Card {
            id: "c".into(),
            chat: "ch".into(),
            turn: "t".into(),
            bot: "b".into(),
            spec: CardSpec::Question { questions: vec![CardQuestion { id: id.into(), question: "Hangisi?".into(), secret, ..Default::default() }] },
            state: CardState::Pending,
            answer: None,
            created_at: 0,
            answered_at: None,
            review: None,
            shown_in: None,
        }
    }

    #[test]
    fn a_manager_answers_plain_questions_and_leaves_approvals_secrets_and_confirmations() {
        assert!(answerable(&card("q1", false)));
        assert!(!answerable(&card("q1", true)));
        assert!(!answerable(&card(crate::cards::APPROVAL, false)));
        assert!(!answerable(&card("confirm", false)));
    }
}
