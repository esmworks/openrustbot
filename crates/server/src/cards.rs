//! Cards: questions and forms a bot shows in its chat and waits on, and statuses it keeps up to date.
//!
//! The bot's tool call is the wait: it shows the card and returns the person's answer. A call returns after
//! [`Waits::each`] with "still waiting" so no single request stays open long; `wait_for_card` goes on waiting on
//! the same card. The card closes when its turn ends, after [`Waits::in_all`], or when the person answers or
//! skips it. What may be answered is decided here from the saved card, never from what the app sends along.

use crate::App;
use crate::mcp::Caller;
use anyhow::bail;
use i18n::{Key, Text};
use protocol::{CardAnswer, CardOption, CardQuestion, CardSpec, CardState, CardValue, FieldKind, FormField, StatusProgress};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::watch;

/// How long a bot waits on a card.
#[derive(Debug, Clone, Copy)]
pub struct Waits {
    /// One tool call, before it returns "still waiting".
    pub each: Duration,
    /// The card, before it closes as expired.
    pub in_all: Duration,
    /// A question whose bot said what it does without an answer, before it goes on so.
    pub assumed: Duration,
    /// An approval card, before it is refused as unanswered.
    pub approval: Duration,
    /// A step's second yes, before it is refused as unanswered: longer, as the second person is told by a notice and
    /// may be away from the chat.
    pub second: Duration,
}

impl Default for Waits {
    fn default() -> Self {
        Waits { each: Duration::from_secs(120), in_all: Duration::from_secs(60 * 60), assumed: Duration::from_secs(10 * 60), approval: Duration::from_secs(10 * 60), second: Duration::from_secs(60 * 60) }
    }
}
/// The longest answer to a question or a field.
pub const ANSWER_MAX: usize = 8000;
/// The farthest a counter counts, either way.
const COUNTER_MAX: i64 = 1_000_000;

/// The longest text of what a bot does without an answer.
const ASSUME_MAX: usize = 200;
const QUESTIONS_MAX: usize = 3;
const OPTIONS_MAX: usize = 10;
const FIELDS_MAX: usize = 20;
const SELECT_MAX: usize = 50;
const TITLE_MAX: usize = 200;
pub(crate) const QUESTION_MAX: usize = 500;
pub(crate) const DETAIL_MAX: usize = 1000;
/// The longest detail of a card the server itself asks with ([`confirm_always`]), as an approval card's; what a bot
/// would be told to do for good is shown whole past it ([`confirm_whole`]).
pub(crate) const CONFIRM_DETAIL_MAX: usize = crate::approval_words::DETAIL_MAX;
const LABEL_MAX: usize = 120;
const DESCRIPTION_MAX: usize = 300;
const STATUS_TEXT_MAX: usize = 2000;
const ID_MAX: usize = 64;

/// How a card that waited ended, as its bot learns it. An answer here still has its secret values.
#[derive(Debug, Clone)]
pub enum Outcome {
    Answered(CardAnswer),
    Skipped,
    Expired,
}

/// Who shows a card that waits. The server's own cards carry secrets and decisions meant for the server alone, so
/// no bot may wait on them; approval cards also wait side by side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asker {
    Bot,
    Server,
    Approval,
}

/// A waiting card's chat, whether the server asked it, and where its outcome goes.
type Waiter = (String, bool, watch::Sender<Option<Outcome>>);

/// The waiting cards, by id, and by the card what its bot does when nobody answers. In memory only; a restart ends
/// every turn.
#[derive(Default)]
pub struct Waiters(std::sync::Mutex<HashMap<String, Waiter>>, std::sync::Mutex<HashMap<String, String>>);

impl Waiters {
    pub(crate) fn open(&self, card: &str, chat: &str, by_server: bool) {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(card.into(), (chat.into(), by_server, watch::channel(None).0));
    }

    fn subscribe(&self, card: &str, chat: &str) -> Option<watch::Receiver<Option<Outcome>>> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(card).filter(|(c, ..)| c == chat).map(|(.., tx)| tx.subscribe())
    }

    /// Whether the server itself waits on the card: then its outcome, secrets included, is the server's alone.
    pub(crate) fn by_server(&self, card: &str) -> bool {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(card).is_some_and(|(_, by_server, _)| *by_server)
    }

    /// Gives the outcome to the bot; kept until it reads it or its turn ends.
    fn resolve(&self, card: &str, outcome: Outcome) {
        if let Some((.., tx)) = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(card) {
            tx.send_replace(Some(outcome));
        }
    }

    /// What the card's bot does when nobody answers it.
    fn assumed(&self, card: &str) -> Option<String> {
        self.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(card).cloned()
    }

    pub(crate) fn forget(&self, card: &str) {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(card);
        self.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(card);
    }

    /// The chat's turn ended: whoever still waits learns the card expired, and answers not read are dropped.
    pub(crate) fn expire_chat(&self, chat: &str) {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|card, (c, _, tx)| {
            if c != chat {
                return true;
            }
            self.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(card);
            tx.send_if_modified(|v| v.is_none().then(|| *v = Some(Outcome::Expired)).is_some());
            false
        });
    }
}

// ---- What a bot asks ------------------------------------------------------------------------------------------

fn text_arg(args: &Value, key: &str, what: &str, max: usize, needed: bool) -> anyhow::Result<Option<String>> {
    let value = match &args[key] {
        Value::Null => None,
        Value::String(s) => Some(s.trim().to_owned()).filter(|s| !s.is_empty()),
        _ => bail!("{what} must be text."),
    };
    match value {
        None if needed => bail!("{what} is needed."),
        Some(v) if v.chars().count() > max => bail!("{what} is at most {max} characters."),
        v => Ok(v),
    }
}

fn check_id(id: &str, seen: &mut Vec<String>) -> anyhow::Result<()> {
    let fits = !id.is_empty()
        && id.len() <= ID_MAX
        && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if !fits {
        bail!("The id {id:?} must be 1 to {ID_MAX} letters, digits, _, - or .");
    }
    if seen.iter().any(|s| s == id) {
        bail!("The id {id:?} is used twice.");
    }
    seen.push(id.into());
    Ok(())
}

/// The questions of `ask_user`, checked.
pub fn question_spec(args: &Value) -> anyhow::Result<CardSpec> {
    let Some(list) = args["questions"].as_array().filter(|l| (1..=QUESTIONS_MAX).contains(&l.len())) else {
        bail!("Give 1 to {QUESTIONS_MAX} questions.");
    };
    let mut ids = vec![];
    let mut questions = vec![];
    for (n, q) in list.iter().enumerate() {
        let id = match text_arg(q, "id", "A question's id", ID_MAX, false)? {
            Some(id) => id,
            None => format!("q{}", n + 1),
        };
        check_id(&id, &mut ids)?;
        // The server tells its approval cards by this id; a bot's question with it would be answered as one.
        if id == APPROVAL {
            bail!("The id {APPROVAL:?} is kept for the server's own cards; choose another.");
        }
        let question = text_arg(q, "question", "The question", QUESTION_MAX, true)?.unwrap_or_default();
        let detail = text_arg(q, "detail", "A question's detail", DETAIL_MAX, false)?;
        let raw = match &q["options"] {
            Value::Null => vec![],
            Value::Array(o) if o.len() <= OPTIONS_MAX => o.clone(),
            _ => bail!("A question has at most {OPTIONS_MAX} options."),
        };
        let mut options = vec![];
        for (i, o) in raw.iter().enumerate() {
            // The card shows only these two: words given under another name would be left out without the bot knowing,
            // and the person would choose between "a" and "b".
            if let Some(other) = o.as_object().and_then(|o| o.keys().find(|k| !matches!(k.as_str(), "label" | "description"))) {
                bail!("An option has no {other:?}: put what the person reads in label, and what more there is to say in description.");
            }
            let label = text_arg(o, "label", "An option's label", LABEL_MAX, true)?.unwrap_or_default();
            if options.iter().any(|x: &CardOption| x.label == label) {
                bail!("The option {label:?} is given twice.");
            }
            let description = text_arg(o, "description", "An option's description", DESCRIPTION_MAX, false)?;
            options.push(CardOption { id: (i + 1).to_string(), label, description });
        }
        let multiple = q["multiple"].as_bool().unwrap_or(false);
        let secret = q["secret"].as_bool().unwrap_or(false);
        if secret && !options.is_empty() {
            bail!("A secret question is answered in words; it has no options.");
        }
        if secret && list.len() > 1 {
            bail!("A secret question is asked alone, in a card of its own.");
        }
        if multiple && options.is_empty() {
            bail!("Only a question with options can take more than one.");
        }
        questions.push(CardQuestion { id, question, detail, options, multiple, secret });
    }
    Ok(CardSpec::Question { questions })
}

/// The form of `ask_form`, checked.
pub fn form_spec(args: &Value) -> anyhow::Result<CardSpec> {
    let title = text_arg(args, "title", "The form's title", TITLE_MAX, true)?.unwrap_or_default();
    let submit = text_arg(args, "submit", "The send button's label", LABEL_MAX, false)?;
    let Some(list) = args["fields"].as_array().filter(|l| (1..=FIELDS_MAX).contains(&l.len())) else {
        bail!("Give 1 to {FIELDS_MAX} fields.");
    };
    let mut ids = vec![];
    let mut fields = vec![];
    for f in list {
        let id = text_arg(f, "id", "A field's id", ID_MAX, true)?.unwrap_or_default();
        check_id(&id, &mut ids)?;
        let kind = match f["kind"].as_str().unwrap_or("text") {
            "text" => FieldKind::Text,
            "textarea" => FieldKind::Textarea,
            "select" => FieldKind::Select,
            "date" => FieldKind::Date,
            "number" => FieldKind::Number,
            "checkbox" => FieldKind::Checkbox,
            "counter" => FieldKind::Counter,
            other => bail!("A field is text, textarea, select, date, number, checkbox or counter, not {other:?}."),
        };
        let label = text_arg(f, "label", "A field's label", LABEL_MAX, true)?.unwrap_or_default();
        let placeholder = text_arg(f, "placeholder", "A field's placeholder", TITLE_MAX, false)?;
        let mut options: Vec<String> = vec![];
        if kind == FieldKind::Select {
            let Some(raw) = f["options"].as_array().filter(|o| (1..=SELECT_MAX).contains(&o.len())) else {
                bail!("A select field has 1 to {SELECT_MAX} options.");
            };
            for o in raw {
                let o = o.as_str().map(str::trim).filter(|o| !o.is_empty() && o.chars().count() <= LABEL_MAX);
                let Some(o) = o else { bail!("An option is text of 1 to {LABEL_MAX} characters.") };
                if options.iter().any(|x| x == o) {
                    bail!("The option {o:?} is given twice.");
                }
                options.push(o.into());
            }
        }
        let (min, max) = match kind {
            FieldKind::Counter => {
                let (min, max) = (f["min"].as_i64().unwrap_or(0), f["max"].as_i64().unwrap_or(COUNTER_MAX));
                if min > max || min < -COUNTER_MAX || max > COUNTER_MAX {
                    bail!("A counter's min is at most its max, both within ±{COUNTER_MAX}.");
                }
                (Some(min), Some(max))
            }
            _ => (None, None),
        };
        let field = FormField {
            id,
            kind,
            label,
            required: f["required"].as_bool().unwrap_or(false),
            placeholder,
            options,
            value: text_arg(f, "value", "A field's value", ANSWER_MAX, false)?,
            // A bot never asks a password on a form of its own: the server does, for a site's sign-in.
            secret: false,
            min,
            max,
        };
        if let Some(v) = &field.value
            && let Err(why) = check_field(&field, v)
        {
            bail!("The value of {:?} does not fit it: {}", field.id, why.render(i18n::Locale::En));
        }
        fields.push(field);
    }
    let total = match &args["total"] {
        Value::Null => None,
        t => {
            let label = text_arg(t, "label", "The total's label", LABEL_MAX, true)?.unwrap_or_default();
            let of: Vec<String> = t["of"].as_array().map(|l| l.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default();
            if of.is_empty() {
                bail!("A total names the number fields it adds in of.");
            }
            if let Some(bad) = of.iter().find(|id| !fields.iter().any(|f| &f.id == *id && f.kind == FieldKind::Number)) {
                bail!("A total adds number fields; {bad:?} is not one.");
            }
            Some(protocol::FormTotal { label, of })
        }
    };
    Ok(CardSpec::Form { title, fields, submit, total })
}

/// A number as written in a field (`1.250,5`, `1250,5` and `1250.5` alike), as the bot reads it: `1250.5`.
pub fn number_text(value: &str) -> Option<String> {
    let n = protocol::written_number(value)?;
    Some(if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") })
}

/// The status of `show_status`, checked.
pub fn status_spec(args: &Value) -> anyhow::Result<CardSpec> {
    let title = text_arg(args, "title", "The status's title", TITLE_MAX, true)?.unwrap_or_default();
    let text = text_arg(args, "text", "The status's text", STATUS_TEXT_MAX, false)?;
    let progress = match args["progress"].as_str().unwrap_or("working") {
        "working" => StatusProgress::Working,
        "done" => StatusProgress::Done,
        "failed" => StatusProgress::Failed,
        other => bail!("progress is working, done or failed, not {other:?}."),
    };
    Ok(CardSpec::Status { title, text, progress })
}

// ---- What a person answers ------------------------------------------------------------------------------------

fn label(key: Key, label: &str) -> Text {
    Text::with(key, [("label", label.to_owned())])
}

fn check_field(field: &FormField, value: &str) -> Result<(), Text> {
    match field.kind {
        FieldKind::Select if !field.options.iter().any(|o| o == value) => Err(label(Key::CardNoSuchOption, &field.label)),
        FieldKind::Date if value.len() != 10 || value.parse::<jiff::civil::Date>().is_err() => {
            Err(label(Key::CardDate, &field.label))
        }
        FieldKind::Number if number_text(value).is_none() => Err(label(Key::CardNumber, &field.label)),
        FieldKind::Checkbox if value != "yes" && value != "no" => Err(label(Key::CardNoSuchOption, &field.label)),
        FieldKind::Checkbox if field.required && value != "yes" => Err(label(Key::CardRequired, &field.label)),
        FieldKind::Counter
            if value.parse::<i64>().map_or(true, |n| n < field.min.unwrap_or(i64::MIN) || n > field.max.unwrap_or(i64::MAX)) =>
        {
            Err(label(Key::CardNumber, &field.label))
        }
        _ if value.chars().count() > ANSWER_MAX => Err(Text::with(
            Key::CardTooLong,
            [("label", field.label.clone()), ("max", ANSWER_MAX.to_string())],
        )),
        _ => Ok(()),
    }
}

/// Checks an answer against the saved card; gives it cleaned (trimmed, each id once).
pub fn check(spec: &CardSpec, given: &[CardValue]) -> Result<CardAnswer, Text> {
    let known: Vec<&str> = match spec {
        CardSpec::Question { questions } => questions.iter().map(|q| q.id.as_str()).collect(),
        CardSpec::Form { fields, .. } => fields.iter().map(|f| f.id.as_str()).collect(),
        _ => return Err(Key::CardClosed.into()),
    };
    let mut by_id: HashMap<&str, Vec<String>> = HashMap::new();
    for v in given {
        if !known.contains(&v.id.as_str()) || by_id.contains_key(v.id.as_str()) {
            return Err(Text::with(Key::CardNoSuchField, [("id", v.id.chars().take(ID_MAX).collect())]));
        }
        let mut values: Vec<String> = vec![];
        for x in &v.values {
            let x = x.trim();
            if !x.is_empty() && !values.iter().any(|y| y == x) {
                values.push(x.to_owned());
            }
        }
        by_id.insert(v.id.as_str(), values);
    }
    let mut out = vec![];
    match spec {
        CardSpec::Question { questions } => {
            for q in questions {
                let values = by_id.remove(q.id.as_str()).unwrap_or_default();
                if values.is_empty() {
                    return Err(label(Key::CardRequired, &q.question));
                }
                if q.options.is_empty() {
                    if values.len() > 1 {
                        return Err(label(Key::CardOneOption, &q.question));
                    }
                    if values.first().is_some_and(|v| v.chars().count() > ANSWER_MAX) {
                        return Err(Text::with(Key::CardTooLong, [("label", q.question.clone()), ("max", ANSWER_MAX.to_string())]));
                    }
                } else {
                    if !q.multiple && values.len() > 1 {
                        return Err(label(Key::CardOneOption, &q.question));
                    }
                    if values.iter().any(|v| !q.options.iter().any(|o| &o.id == v)) {
                        return Err(label(Key::CardNoSuchOption, &q.question));
                    }
                }
                out.push(CardValue { id: q.id.clone(), values });
            }
        }
        CardSpec::Form { fields, .. } => {
            for f in fields {
                let values = by_id.remove(f.id.as_str()).unwrap_or_default();
                match values.as_slice() {
                    [] if f.required => return Err(label(Key::CardRequired, &f.label)),
                    [] => {}
                    [one] => {
                        check_field(f, one)?;
                        let values = if f.kind == FieldKind::Number { number_text(one).into_iter().collect() } else { values };
                        out.push(CardValue { id: f.id.clone(), values });
                    }
                    _ => return Err(label(Key::CardOneOption, &f.label)),
                }
            }
        }
        _ => unreachable!("refused above"),
    }
    Ok(CardAnswer { values: out, text: None })
}

/// The card of a permission request an engine made (see `approvals`): one question with the id `approval`, whose
/// options are `allow`, `deny` and `always`.
pub fn is_approval(card: &protocol::Card) -> bool {
    matches!(&card.spec, CardSpec::Question { questions } if matches!(questions.as_slice(), [only] if only.id == APPROVAL))
}

/// Whether the card is its chat's owner's alone to answer: an approval, and in a shared chat also what the server
/// itself asks before it acts for the owner (a change of their bots, a mail from their account, a saved password), and
/// every card shown there from another chat, which the others do not see.
pub(crate) fn owners_alone(app: &App, card: &protocol::Card) -> bool {
    is_approval(card) || (card.by_server && app.hub.is_together(&card.chat)) || card.shown_in.as_deref().is_some_and(|c| app.hub.is_together(c))
}

/// The id of an approval card's one question.
pub const APPROVAL: &str = "approval";

/// A card asking a secret (a question or a form's password field), answered on the card only.
pub fn is_secret(card: &protocol::Card) -> bool {
    has_secret(&card.spec)
}

fn has_secret(spec: &CardSpec) -> bool {
    match spec {
        CardSpec::Question { questions } => questions.iter().any(|q| q.secret),
        CardSpec::Form { fields, .. } => fields.iter().any(|f| f.secret),
        _ => false,
    }
}

/// What of an answer is kept and shown: all but the secret values.
pub fn kept(spec: &CardSpec, answer: &CardAnswer) -> CardAnswer {
    let secret = |id: &str| match spec {
        CardSpec::Question { questions } => questions.iter().any(|q| q.id == id && q.secret),
        CardSpec::Form { fields, .. } => fields.iter().any(|f| f.id == id && f.secret),
        _ => false,
    };
    let has_secret = has_secret(spec);
    CardAnswer {
        values: answer.values.iter().filter(|v| !secret(&v.id)).cloned().collect(),
        // Words written in the chat for a card with a secret might be the secret.
        text: answer.text.clone().filter(|_| !has_secret),
    }
}

pub enum Refused {
    NotFound,
    /// The card is answered by the person the chat belongs to alone ([`owners_alone`], and any card of a group chat).
    NotYours,
    Closed,
    Invalid(Text),
}

/// A person answers or skips a card of one of their chats. `None` skips it.
pub async fn settle(app: &App, person: &str, id: &str, values: Option<&[CardValue]>) -> anyhow::Result<Result<protocol::Card, Refused>> {
    let Some(card) = app.hub.card(id).await? else { return Ok(Err(Refused::NotFound)) };
    if !app.hub.can_see(person, &card.chat).await {
        return Ok(Err(Refused::NotFound));
    }
    if card.state != CardState::Pending {
        return Ok(Err(Refused::Closed));
    }
    // What a bot may do is the owner's to allow: a member of a group chat sees the card but cannot answer it. There
    // that holds for every card, as a mail to send or a post to make is one of the owner's account.
    if (owners_alone(app, &card) || app.hub.is_group_chat(&card.chat)) && app.hub.chat(&card.chat).await?.is_none_or(|c| c.owner != person) {
        return Ok(Err(Refused::NotYours));
    }
    let (state, outcome) = match values {
        None => (CardState::Skipped, Outcome::Skipped),
        Some(values) => match check(&card.spec, values) {
            Ok(answer) => (CardState::Answered, Outcome::Answered(answer)),
            Err(why) => return Ok(Err(Refused::Invalid(why))),
        },
    };
    finish(app, &card, state, outcome).await
}

/// Words the person wrote in the chat while `card` waited answer it. `about`, what they were looking at as they wrote,
/// goes before the words for whoever waits, and not into the card's saved answer.
pub async fn answer_with_text(app: &App, card: &protocol::Card, chat: &str, text: &str, about: Option<&str>) -> anyhow::Result<bool> {
    // A plain yes or no answers an approval as its buttons would, where nothing else is in doubt (`word_answer`).
    if let Some(choice) = crate::word_answer::approval_choice(app, card, chat, text).await {
        let answer = CardAnswer { values: vec![CardValue { id: APPROVAL.into(), values: vec![choice.into()] }], text: None };
        return Ok(finish(app, card, CardState::Answered, Outcome::Answered(answer)).await?.is_ok());
    }
    let words: String = text.chars().take(ANSWER_MAX).collect();
    let saved = CardAnswer { values: vec![], text: Some(words.clone()) };
    let told = CardAnswer { values: vec![], text: Some(format!("{}{words}", about.unwrap_or_default())) };
    Ok(finish_as(app, card, CardState::Answered, Some(&saved), Outcome::Answered(told)).await?.is_ok())
}

async fn finish(app: &App, card: &protocol::Card, state: CardState, outcome: Outcome) -> anyhow::Result<Result<protocol::Card, Refused>> {
    let answer = match &outcome {
        Outcome::Answered(a) => Some(a.clone()),
        _ => None,
    };
    finish_as(app, card, state, answer.as_ref(), outcome).await
}

/// Closes the card with `answer` saved on it, less its secrets, and gives `outcome` to whoever waits.
async fn finish_as(app: &App, card: &protocol::Card, state: CardState, answer: Option<&CardAnswer>, outcome: Outcome) -> anyhow::Result<Result<protocol::Card, Refused>> {
    let keep = answer.map(|a| kept(&card.spec, a));
    match app.hub.settle_card(&card.id, state, keep.as_ref()).await? {
        Some(saved) => {
            app.hub.cards.resolve(&card.id, outcome);
            Ok(Ok(saved))
        }
        None => Ok(Err(Refused::Closed)),
    }
}

// ---- What the bot learns --------------------------------------------------------------------------------------

/// Shows the questions of `ask_user` and waits for them. With `if_unanswered`, what the bot does without an answer, the
/// card says so to the person, and closes after [`Waits::assumed`] for the bot to go on: an hour of waiting for a
/// person who left is no help where a wrong choice is easy to undo.
pub async fn ask_user(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let mut spec = question_spec(args)?;
    let Some(assume) = text_arg(args, "if_unanswered", "What you do without an answer", ASSUME_MAX, false)? else {
        return ask(app, caller, spec).await;
    };
    let CardSpec::Question { questions } = &mut spec else { return ask(app, caller, spec).await };
    if questions.iter().any(|q| q.secret) {
        bail!("Nothing stands in for a secret; ask for it without if_unanswered.");
    }
    if let Some(last) = questions.last_mut() {
        let minutes = app.config.card_waits.assumed.as_secs().div_ceil(60).to_string();
        let told = Text::with(Key::CardIfUnanswered, [("minutes", minutes), ("what", assume.clone())]).render(app.locale_of(&caller.person));
        last.detail = Some(last.detail.take().map_or_else(|| told.clone(), |d| format!("{d}\n{told}")));
    }
    shown(app, caller, spec, Some(assume)).await
}

/// Shows a card that waits and waits for it.
pub async fn ask(app: &App, caller: &Caller, spec: CardSpec) -> anyhow::Result<String> {
    shown(app, caller, spec, None).await
}

async fn shown(app: &App, caller: &Caller, spec: CardSpec, assume: Option<String>) -> anyhow::Result<String> {
    if !app.runners.card_answerable(&caller.chat) {
        bail!("No person reads this chat during this turn (a routine or a task started it). Put the question in your reply instead.");
    }
    let card = app.hub.add_card(&caller.chat, spec).await?;
    if let Some(assume) = assume {
        app.hub.cards.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(card.id.clone(), assume);
    }
    wait(app, caller, &card.id).await
}

/// Waits for a card's outcome, at most [`Waits::each`].
pub async fn wait(app: &App, caller: &Caller, id: &str) -> anyhow::Result<String> {
    // A card the server asked itself is not the bot's to wait on: its answer may hold a password or a decision.
    let Some(card) = app.hub.card(id).await?.filter(|c| c.chat == caller.chat && !app.hub.cards.by_server(&c.id)) else {
        bail!("No card {id} in this chat.");
    };
    let Some(mut rx) = app.hub.cards.subscribe(id, &caller.chat) else {
        // Read already, or closed while no call waited. One still pending has nobody waiting on it.
        if card.state == CardState::Pending {
            app.hub.settle_card(id, CardState::Expired, None).await?;
        }
        return Ok(result(&card, card_outcome(&card), None));
    };
    let waits = app.config.card_waits;
    let assume = app.hub.cards.assumed(id);
    let in_all = if assume.is_some() { waits.assumed.min(waits.in_all) } else { waits.in_all };
    let outcome = match wait_within(app, &mut rx, waits.each).await? {
        Ok(Some(outcome)) => outcome,
        Ok(None) => Outcome::Expired,
        Err(_) if crate::now_ms() - card.created_at < in_all.as_millis() as i64 => {
            return Ok(json!({
                "status": "waiting",
                "card": id,
                "next": "The card still waits for the person. Call wait_for_card with this card now to keep waiting; it \
                         shows no new card. Do not end your turn: the card closes when the turn ends.",
            })
            .to_string());
        }
        Err(_) => match app.hub.settle_card(id, CardState::Expired, None).await? {
            Some(_) => Outcome::Expired,
            // The answer came just now.
            None => rx.borrow().clone().unwrap_or(Outcome::Expired),
        },
    };
    app.hub.cards.forget(id);
    Ok(result(&card, outcome, assume.as_deref()))
}

/// Waits at most `limit` for the card's outcome; `None` when the card closed without one. A tool call waiting here
/// is an open request, which the server waits for when it stops, so the wait ends when the server stops. The card
/// is left pending and closed as expired when the server starts again.
async fn wait_within(
    app: &App,
    rx: &mut watch::Receiver<Option<Outcome>>,
    limit: Duration,
) -> anyhow::Result<Result<Option<Outcome>, tokio::time::error::Elapsed>> {
    let mut stopping = app.stopping.subscribe();
    tokio::select! {
        got = tokio::time::timeout(limit, rx.wait_for(Option::is_some)) => Ok(got.map(|r| r.ok().and_then(|v| v.clone()))),
        _ = crate::stopped(&mut stopping) => bail!("The server is stopping, so the card closes unanswered."),
    }
}

// ---- Cards the server asks itself -----------------------------------------------------------------------------

/// The longest the server waits on a card it asked itself: under what every agent gives one tool call (11 minutes for
/// Claude and Codex, 10 for codezal), so the bot learns that nobody answered rather than that its call timed out.
const SERVER_WAIT_MAX: Duration = Duration::from_secs(9 * 60);

/// Shows a card the server itself needs answered (a confirmation, a secret to keep) and waits for it in one go.
/// Its outcome, secrets included, goes to the caller here only and is never given to the bot. Needs a turn whose
/// card a person can answer ([`crate::runner::Runners::card_answerable`]).
pub(crate) async fn ask_here(app: &App, caller: &Caller, spec: CardSpec) -> anyhow::Result<Outcome> {
    ask_here_within(app, caller, spec, server_wait(app)).await
}

/// How long the server waits on its own cards within one tool call.
pub(crate) fn server_wait(app: &App) -> Duration {
    app.config.card_waits.in_all.min(SERVER_WAIT_MAX)
}

/// [`ask_here`] for at most `limit`: a tool that asks twice in one call shares the call's time between them.
pub(crate) async fn ask_here_within(app: &App, caller: &Caller, spec: CardSpec, limit: Duration) -> anyhow::Result<Outcome> {
    if !app.runners.card_answerable(&caller.chat) {
        bail!("No person reads this chat during this turn (a routine or a task started it), so nobody can answer.");
    }
    let card = app.hub.add_card_in(&caller.chat, spec, Asker::Server).await?;
    let Some(mut rx) = app.hub.cards.subscribe(&card.id, &caller.chat) else { return Ok(Outcome::Expired) };
    let outcome = match wait_within(app, &mut rx, limit).await? {
        Ok(Some(outcome)) => outcome,
        Ok(None) => Outcome::Expired,
        Err(_) => match app.hub.settle_card(&card.id, CardState::Expired, None).await? {
            Some(_) => Outcome::Expired,
            None => rx.borrow().clone().unwrap_or(Outcome::Expired),
        },
    };
    app.hub.cards.forget(&card.id);
    Ok(outcome)
}

/// How a confirmation ended.
pub enum Confirmed {
    Yes,
    No,
    /// The person wrote in the chat rather than pressing a button; their words, which do not count as yes.
    Wrote(String),
    /// Nobody answered in time.
    Expired,
}

/// Asks the person to allow something the bot wants done, on a card with two buttons, when the bot asks before its
/// steps (`approval` is `ask` or `plan`). A bot with full access, the default, does it without a card: it may run any
/// command already, so a card for sending a mail or removing a task guards nothing and only stops the person, and
/// a routine or a task with nobody to answer could not do it at all. What only a card guards, the vault's secrets,
/// asks through [`confirm_always`].
pub async fn confirm(app: &App, caller: &Caller, question: &str, detail: &str, yes: Text, no: Text) -> anyhow::Result<Confirmed> {
    if full_access(app, &caller.bot).await {
        return Ok(Confirmed::Yes);
    }
    confirm_always(app, caller, question, detail, yes, no).await
}

/// Whether the bot does its steps without asking.
pub(crate) async fn full_access(app: &App, bot: &str) -> bool {
    matches!(app.hub.bot(bot).await, Ok(Some((_, b))) if b.approval.is_none())
}

/// Asks the person on a card with two buttons, whatever the bot's mode. Only the first button is a yes: words written
/// in the chat are not, since a bot's message could have put them there.
pub async fn confirm_always(app: &App, caller: &Caller, question: &str, detail: &str, yes: Text, no: Text) -> anyhow::Result<Confirmed> {
    // A longer detail says how much it leaves out, so a card does not look whole when it is not.
    let detail = crate::approval_words::cut_told(detail, CONFIRM_DETAIL_MAX, app.locale_of(&caller.person));
    confirm_whole(app, caller, question, &detail, yes, no).await
}

/// [`confirm_always`] with the whole detail however long, for what a bot is told to do for good (instructions, a
/// skill), which has a limit of its own: the person reads all they approve.
pub async fn confirm_whole(app: &App, caller: &Caller, question: &str, detail: &str, yes: Text, no: Text) -> anyhow::Result<Confirmed> {
    let locale = app.locale_of(&caller.person);
    let spec = CardSpec::Question {
        questions: vec![CardQuestion {
            id: "confirm".into(),
            question: question.chars().take(QUESTION_MAX).collect(),
            detail: Some(detail.trim().to_owned()).filter(|d| !d.is_empty()),
            options: vec![
                CardOption { id: "yes".into(), label: yes.render(locale), ..Default::default() },
                CardOption { id: "no".into(), label: no.render(locale), ..Default::default() },
            ],
            multiple: false,
            secret: false,
        }],
    };
    Ok(match ask_here(app, caller, spec).await? {
        Outcome::Answered(a) => match a.text {
            Some(t) => Confirmed::Wrote(t),
            None if a.values.iter().any(|v| v.id == "confirm" && v.values.iter().any(|x| x == "yes")) => Confirmed::Yes,
            None => Confirmed::No,
        },
        Outcome::Skipped => Confirmed::No,
        Outcome::Expired => Confirmed::Expired,
    })
}

/// What the person said to something a bot wants to do on a site.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allowed {
    Once,
    /// On this site from now on, without asking again.
    Always,
    No,
    Expired,
}

/// Whether the person reads the chat now: a turn runs in it and their own message started it. A tool call that comes
/// between turns (an agent's background work) or in a routine's or another bot's turn is not read by them, which
/// matters most where an agreed site shows no card at all.
pub async fn person_here(app: &App, caller: &Caller) -> bool {
    app.hub.running(&caller.chat).await && app.runners.asked_by_person(&caller.chat)
}

/// Asks the person whether a bot may do something on a site, this once or from now on, on a card with three buttons.
/// As with [`confirm`], only a button is a yes.
pub async fn allow_on_site(app: &App, caller: &Caller, question: &str, detail: &str) -> anyhow::Result<Allowed> {
    allow(app, caller, question, detail, Key::VaultAllowAlways).await
}

/// Asks the person whether a bot may do something, this once or from now on, on a card with three buttons; `always`
/// names the from-now-on button. Only a button is a yes.
pub async fn allow(app: &App, caller: &Caller, question: &str, detail: &str, always: Key) -> anyhow::Result<Allowed> {
    let locale = app.locales.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&caller.person).copied().unwrap_or_default();
    let option = |id: &str, label: Key| CardOption { id: id.into(), label: Text::from(label).render(locale), ..Default::default() };
    let spec = CardSpec::Question {
        questions: vec![CardQuestion {
            id: "allow".into(),
            question: question.chars().take(QUESTION_MAX).collect(),
            // "Always" allows it for good, so a longer detail says how much it leaves out, as `confirm_always` does.
            detail: Some(crate::approval_words::cut_told(detail, CONFIRM_DETAIL_MAX, locale)).filter(|d| !d.is_empty()),
            options: vec![option("once", Key::VaultAllowOnce), option("always", always), option("no", Key::VaultDeny)],
            multiple: false,
            secret: false,
        }],
    };
    Ok(match ask_here(app, caller, spec).await? {
        Outcome::Answered(a) if a.text.is_none() => match a.values.iter().find(|v| v.id == "allow").and_then(|v| v.values.first()).map(String::as_str) {
            Some("once") => Allowed::Once,
            Some("always") => Allowed::Always,
            _ => Allowed::No,
        },
        Outcome::Answered(_) | Outcome::Skipped => Allowed::No,
        Outcome::Expired => Allowed::Expired,
    })
}

/// Asks the person for a secret on a masked card; the secret comes back here only. `None` when they did not give it.
pub async fn ask_secret(app: &App, caller: &Caller, question: &str, detail: &str) -> anyhow::Result<Option<String>> {
    let spec = CardSpec::Question {
        questions: vec![CardQuestion {
            id: "secret".into(),
            question: question.chars().take(QUESTION_MAX).collect(),
            detail: Some(detail.chars().take(DETAIL_MAX).collect::<String>()).filter(|d| !d.is_empty()),
            options: vec![],
            multiple: false,
            secret: true,
        }],
    };
    Ok(match ask_here(app, caller, spec).await? {
        Outcome::Answered(a) => a.values.into_iter().find(|v| v.id == "secret").and_then(|v| v.values.into_iter().next()).filter(|s| !s.trim().is_empty()),
        _ => None,
    })
}

/// What a sign-in card shows: its title, the labels of its two fields and its button.
pub struct LoginCard {
    pub title: String,
    pub username: String,
    pub password: String,
    pub submit: String,
}

/// Asks the person for a username and its password on one card, the password in a masked field; both come back
/// here only. `account` fills the username in beforehand. `None` when they did not give both on the card: words
/// written in the chat are not taken, since they might be the password.
/// How a sign-in card ended: the agent is told which, since one the person skipped is not asked again as one that
/// timed out may be.
pub enum Login {
    Filled(String, String),
    Skipped,
    Expired,
    /// Sent without a name or a password.
    Empty,
}

pub async fn ask_login(app: &App, caller: &Caller, card: LoginCard, account: Option<&str>) -> anyhow::Result<Login> {
    let field = |id: &str, label: String, secret: bool, value: Option<String>| FormField {
        id: id.into(),
        kind: FieldKind::Text,
        label: label.chars().take(LABEL_MAX).collect(),
        required: true,
        placeholder: None,
        options: vec![],
        value,
        secret,
        min: None,
        max: None,
    };
    let spec = CardSpec::Form {
        title: card.title.chars().take(TITLE_MAX).collect(),
        fields: vec![
            field("username", card.username, false, account.map(|a| a.chars().take(ANSWER_MAX).collect())),
            field("password", card.password, true, None),
        ],
        submit: Some(card.submit.chars().take(LABEL_MAX).collect()),
        total: None,
    };
    let a = match ask_here(app, caller, spec).await? {
        Outcome::Answered(a) => a,
        Outcome::Skipped => return Ok(Login::Skipped),
        Outcome::Expired => return Ok(Login::Expired),
    };
    let value = |id: &str| a.values.iter().find(|v| v.id == id).and_then(|v| v.values.first().cloned()).filter(|v| !v.trim().is_empty());
    Ok(value("username").zip(value("password")).map_or(Login::Empty, |(u, p)| Login::Filled(u, p)))
}

/// Waits for an approval card to be answered, at most [`Waits::approval`]; a card not answered by then is closed as
/// expired. Its outcome goes to the caller here only. The wait ends when the server stops, as [`wait_within`] says.
pub async fn wait_approval(app: &App, card: &protocol::Card) -> anyhow::Result<Outcome> {
    let Some(mut rx) = app.hub.cards.subscribe(&card.id, &card.chat) else { return Ok(Outcome::Expired) };
    let outcome = match wait_within(app, &mut rx, app.config.card_waits.approval).await? {
        Ok(Some(outcome)) => outcome,
        Ok(None) => Outcome::Expired,
        Err(_) => match app.hub.settle_card(&card.id, CardState::Expired, None).await? {
            Some(_) => Outcome::Expired,
            // The answer came just now.
            None => rx.borrow().clone().unwrap_or(Outcome::Expired),
        },
    };
    app.hub.cards.forget(&card.id);
    Ok(outcome)
}

/// Closes the approval cards that wait in the chat as refused, for a stopped turn: the agent is told no.
pub async fn skip_approvals(app: &App, chat: &str) {
    let waiting = match app.hub.waiting_cards(chat).await {
        Ok(w) => w,
        Err(e) => return tracing::error!(chat, "cannot list the approvals that wait: {e:#}"),
    };
    for card in waiting.iter().filter(|c| is_approval(c)) {
        if let Err(e) = finish(app, card, CardState::Skipped, Outcome::Skipped).await {
            tracing::error!(card = card.id, "cannot refuse an approval: {e:#}");
        }
    }
}

/// The outcome of a card no call waits on, from what was saved.
fn card_outcome(card: &protocol::Card) -> Outcome {
    match card.state {
        CardState::Answered => Outcome::Answered(card.answer.clone().unwrap_or_default()),
        CardState::Skipped => Outcome::Skipped,
        _ => Outcome::Expired,
    }
}

/// What the bot is told of how its card ended; `assume` is what it said it does without an answer.
fn result(card: &protocol::Card, outcome: Outcome, assume: Option<&str>) -> String {
    let id = &card.id;
    let out = match outcome {
        Outcome::Skipped => json!({
            "status": "skipped",
            "card": id,
            "note": "The person closed the card without answering. Go on without it, or ask in your reply.",
        }),
        Outcome::Expired => json!({
            "status": "expired",
            "card": id,
            "note": match assume {
                Some(assume) => format!("Nobody answered in time. Go on as you said: {assume}. Say in your reply that nobody answered and what you assumed; if the person answers later, change it."),
                None => "The card closed without an answer. Where a wrong choice is easy to undo, take the most sensible one, go on, \
                         and say in your reply what you assumed. Where it is not (it sends, pays, publishes or deletes something), \
                         leave that step, do the rest and ask in your reply.".to_owned(),
            },
        }),
        Outcome::Answered(a) if a.text.is_some() => json!({
            "status": "answered",
            "card": id,
            "text": a.text,
            "note": "The person wrote this in the chat instead of using the card.",
        }),
        Outcome::Answered(a) => {
            let of = |id: &str| a.values.iter().find(|v| v.id == id).map(|v| v.values.clone()).unwrap_or_default();
            match &card.spec {
                CardSpec::Question { questions } => {
                    let answers: Vec<Value> = questions
                        .iter()
                        .map(|q| {
                            let given = of(&q.id);
                            let answer: Vec<String> = if q.options.is_empty() {
                                given
                            } else {
                                given.iter().filter_map(|v| q.options.iter().find(|o| &o.id == v)).map(|o| o.label.clone()).collect()
                            };
                            // A secret read back after the call that waited ended is not kept.
                            if q.secret && answer.is_empty() {
                                json!({ "id": q.id, "question": q.question, "answer": null, "note": "The secret answer was given to an earlier call." })
                            } else {
                                json!({ "id": q.id, "question": q.question, "answer": answer })
                            }
                        })
                        .collect();
                    json!({ "status": "answered", "card": id, "answers": answers })
                }
                CardSpec::Form { fields, .. } => {
                    let values: serde_json::Map<String, Value> = fields
                        .iter()
                        .filter_map(|f| of(&f.id).into_iter().next().map(|v| (f.id.clone(), Value::String(v))))
                        .collect();
                    json!({ "status": "answered", "card": id, "values": values })
                }
                _ => json!({ "status": "answered", "card": id }),
            }
        }
    };
    out.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(id: &str, v: &[&str]) -> CardValue {
        CardValue { id: id.into(), values: v.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn an_answer_fits_the_card_or_says_why_not() {
        let spec = question_spec(&json!({ "questions": [
            { "question": "Which day?", "options": [{ "label": "Monday" }, { "label": "Friday" }] },
            { "id": "note", "question": "A note?" },
        ]}))
        .unwrap();
        let ok = check(&spec, &[value("q1", &["2"]), value("note", &[" none "])]).unwrap();
        assert_eq!(ok.values, [value("q1", &["2"]), value("note", &["none"])]);
        let why = |v: &[CardValue]| check(&spec, v).unwrap_err().render(i18n::Locale::En);
        assert!(why(&[value("q1", &["3"]), value("note", &["1"])]).contains("no such option"));
        assert!(why(&[value("q1", &["1", "2"]), value("note", &["1"])]).contains("one option"));
        assert!(why(&[value("q1", &["1"])]).contains("needs an answer"));
        assert!(why(&[value("q1", &["1"]), value("note", &["1"]), value("x", &["1"])]).contains("“x”"));

        let secret = question_spec(&json!({ "questions": [{ "id": "code", "question": "The code?", "secret": true }] })).unwrap();
        let given = check(&secret, &[value("code", &["1234"])]).unwrap();
        assert_eq!(kept(&secret, &given).values, [], "the secret is not kept");
        let typed = CardAnswer { values: vec![], text: Some("1234".into()) };
        assert_eq!(kept(&secret, &typed).text, None);

        let form = form_spec(&json!({ "title": "Trip", "fields": [
            { "id": "city", "kind": "select", "label": "City", "options": ["İzmir", "Ankara"], "required": true },
            { "id": "on", "kind": "date", "label": "Day" },
        ]}))
        .unwrap();
        assert!(check(&form, &[value("city", &["İzmir"])]).is_ok());
        let why = |v: &[CardValue]| check(&form, v).unwrap_err().render(i18n::Locale::En);
        assert!(why(&[value("city", &["Paris"])]).contains("no such option"));
        assert!(why(&[value("city", &["Ankara"]), value("on", &["31.12.2026"])]).contains("2026-12-31"));
        assert!(why(&[value("on", &["2026-12-31"])]).contains("needs an answer"));

        // A bot's form never has a password field; the server's sign-in form has one, which is never kept.
        let asked = form_spec(&json!({ "title": "Sign in", "fields": [{ "id": "pw", "kind": "text", "label": "Password", "secret": true }] })).unwrap();
        assert!(matches!(&asked, CardSpec::Form { fields, .. } if !fields[0].secret));
        let CardSpec::Form { title, mut fields, submit, total } = form_spec(&json!({ "title": "Sign in", "fields": [
            { "id": "username", "kind": "text", "label": "Username" },
            { "id": "password", "kind": "text", "label": "Password" },
        ]}))
        .unwrap() else { unreachable!() };
        fields[1].secret = true;
        let sign_in = CardSpec::Form { title, fields, submit, total };
        let given = check(&sign_in, &[value("username", &["ada"]), value("password", &["S3cret"])]).unwrap();
        assert_eq!(kept(&sign_in, &given).values, [value("username", &["ada"])], "the password is not kept");
        assert_eq!(kept(&sign_in, &CardAnswer { values: vec![], text: Some("S3cret".into()) }).text, None);
        assert!(has_secret(&sign_in) && !has_secret(&form));
    }

    #[test]
    fn a_bot_cannot_ask_what_no_card_can_show() {
        let bad = [
            json!({ "questions": [] }),
            json!({ "questions": [{ "question": "a" }, { "question": "b" }, { "question": "c" }, { "question": "d" }] }),
            json!({ "questions": [{ "question": "a", "secret": true, "options": [{ "label": "x" }] }] }),
            json!({ "questions": [{ "question": "a", "options": [{ "label": "x" }, { "label": "x" }] }] }),
            json!({ "questions": [{ "id": "../x", "question": "a" }] }),
            json!({ "questions": [{ "id": "a", "question": "a" }, { "id": "a", "question": "b" }] }),
            json!({ "questions": [{ "question": "a" }, { "question": "b", "secret": true }] }),
            json!({ "questions": [{ "id": "approval", "question": "Do you approve?", "options": [{ "label": "Yes" }] }] }),
        ];
        for args in bad {
            assert!(question_spec(&args).is_err(), "{args}");
        }
        let misplaced = json!({ "questions": [{ "question": "Which?", "options": [{ "label": "a", "text": "Keep the cloud copy" }] }] });
        let why = question_spec(&misplaced).unwrap_err().to_string();
        assert!(why.contains("\"text\"") && why.contains("label") && why.contains("description"), "it is told where the words go: {why}");
        assert!(form_spec(&json!({ "title": "t", "fields": [{ "id": "a", "kind": "select", "label": "A" }] })).is_err());
        let sum = json!({ "title": "t", "fields": [{ "id": "a", "kind": "number", "label": "A" }, { "id": "b", "kind": "text", "label": "B" }], "total": { "label": "Toplam", "of": ["a"] } });
        let form = form_spec(&sum).unwrap();
        assert!(matches!(&form, CardSpec::Form { total: Some(t), .. } if t.of == ["a"]));
        assert_eq!(check(&form, &[value("a", &["1250,5"])]).unwrap().values[0].values, ["1250.5"]);
        assert_eq!(check(&form, &[value("a", &["1.250,5"])]).unwrap().values[0].values, ["1250.5"]);
        assert!(check(&form, &[value("a", &["çok"])]).is_err());
        let mut wrong = sum.clone();
        wrong["total"]["of"] = json!(["b"]);
        assert!(form_spec(&wrong).is_err(), "a total adds number fields only");
        assert!(form_spec(&json!({ "title": "t", "fields": [{ "id": "a", "kind": "date", "label": "A", "value": "soon" }] })).is_err());
        assert!(status_spec(&json!({ "title": "t", "progress": "maybe" })).is_err());
    }

    #[test]
    fn a_checkbox_is_yes_or_no_and_a_counter_stays_in_its_bounds() {
        let form = form_spec(&json!({ "title": "Booking", "fields": [
            { "id": "terms", "kind": "checkbox", "label": "I agree", "required": true },
            { "id": "news", "kind": "checkbox", "label": "Mail me" },
            { "id": "guests", "kind": "counter", "label": "Guests", "min": 1, "max": 8 },
        ]}))
        .unwrap();
        let CardSpec::Form { fields, .. } = &form else { unreachable!() };
        assert_eq!((fields[2].min, fields[2].max), (Some(1), Some(8)));
        assert!(check(&form, &[value("terms", &["yes"]), value("news", &["no"]), value("guests", &["3"])]).is_ok());
        assert!(check(&form, &[value("terms", &["no"]), value("guests", &["3"])]).is_err(), "a required one must be ticked");
        assert!(check(&form, &[value("terms", &["maybe"])]).is_err());
        assert!(check(&form, &[value("terms", &["yes"]), value("guests", &["9"])]).is_err(), "over its max");
        assert!(check(&form, &[value("terms", &["yes"]), value("guests", &["2.5"])]).is_err(), "a whole number");
        assert!(form_spec(&json!({ "title": "t", "fields": [{ "id": "a", "kind": "counter", "label": "A", "min": 5, "max": 1 }] })).is_err());
    }
}
