//! Whom a bot may give work to, and the bot that gets its work when it cannot go on. A bot with no rule writes to any
//! of its person's bots, as ever.
//!
//! [`check`] is the one place that decides it, for the tools that write to a bot and those that give it a task. A rule
//! only ever takes away: it opens no bot the person does not have, and what the other bot may do is that bot's own, with
//! its own approvals, accounts and connections. Its owner alone changes it, on the bot's page; no tool of a bot does.
//!
//! Work is handed on once: a turn that another bot's message started is never handed on by itself, so bots cannot pass
//! work around, and it counts in the depth and budget of what led to it like any message between bots.

use crate::App;
use crate::api::{Body, Failure, bad, body, own_bot, who_is};
use crate::hub::ChatRow;
use crate::mcp::Caller;
use crate::runner::Origin;
use anyhow::bail;
use axum::Json;
use axum::extract::{Path, State};
use i18n::{Key, Text};
use protocol::{Bot, ChatMessage, DelegateTo, DelegateWay, Delegation, DelegationPage, EscalateOn, LabelledBot, MessageStatus, Person};
use std::sync::Arc;

const LABELS: usize = 8;
const LABEL_MAX: usize = 40;
const TO_MAX: usize = 50;

pub async fn of(app: &App, bot: &str) -> anyhow::Result<Delegation> {
    let rule: Option<String> = sqlx::query_scalar("SELECT rule FROM bot_delegation WHERE bot = ?").bind(bot).fetch_optional(&app.hub.read).await?;
    Ok(match rule {
        Some(rule) => serde_json::from_str(&rule)?,
        None => Delegation::default(),
    })
}

/// What decides whether work goes to a bot.
#[derive(Debug, PartialEq)]
pub(crate) enum Verdict {
    Yes,
    AskFirst,
    No,
}

/// Whether `rule` lets work go to `to`, which has `labels`; any way at all when `way` is none. The bot that takes over
/// can be handed work whether or not it is listed, since the bot is told to ([`told`]); its own line may still ask first.
pub(crate) fn verdict(rule: &Delegation, to: &str, labels: &[String], way: Option<DelegateWay>) -> Verdict {
    if !rule.limited {
        return Verdict::Yes;
    }
    let names = |t: &DelegateTo| t.bot.as_deref() == Some(to) || t.label.as_ref().is_some_and(|l| labels.iter().any(|have| same(have, l)));
    let open: Vec<&DelegateTo> = rule.to.iter().filter(|t| names(t) && (t.ways.is_empty() || way.is_none_or(|w| t.ways.contains(&w)))).collect();
    match open.as_slice() {
        [] if way.is_none_or(|w| w == DelegateWay::Send) && rule.escalate.as_ref().is_some_and(|e| e.bot == to) => Verdict::Yes,
        [] => Verdict::No,
        // A bot named for itself and by its label is asked about only when neither lets it go without.
        some if some.iter().all(|t| t.ask_first) => Verdict::AskFirst,
        _ => Verdict::Yes,
    }
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// The labels of `to` as the rule of `from` reads them: a bot of someone else's is not known by the labels they gave it.
async fn labels_for(app: &App, from: &str, to: &str) -> anyhow::Result<Vec<String>> {
    let same_owner: i64 = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM bots a JOIN bots b ON b.owner = a.owner WHERE a.id = ? AND b.id = ?)").bind(from).bind(to).fetch_one(&app.hub.read).await?;
    Ok(if same_owner != 0 { of(app, to).await?.labels } else { vec![] })
}

/// Lets the calling bot give work to `to`, or says why not; asks the person first where the rule wants it.
pub(crate) async fn check(app: &App, caller: &Caller, to: &Bot, way: DelegateWay) -> anyhow::Result<()> {
    if to.id == caller.bot {
        return Ok(());
    }
    let rule = of(app, &caller.bot).await?;
    match verdict(&rule, &to.id, &labels_for(app, &caller.bot, &to.id).await?, Some(way)) {
        Verdict::Yes => Ok(()),
        Verdict::No => bail!(
            "The person does not let you give this kind of work to {}. {} Do not look for a way around it; when only {} can do it, tell the person.",
            to.name,
            open_to(app, caller, &rule).await?,
            to.name
        ),
        Verdict::AskFirst => {
            let locale = app.locale_of(&caller.person);
            let me = app.hub.bot(&caller.bot).await?.map(|(_, b)| b.name).unwrap_or_else(|| "The bot".into());
            let question = Text::with(Key::DelegationAsk, [("bot", me), ("to", to.name.clone())]).render(locale);
            match crate::cards::confirm_always(app, caller, &question, "", Key::VaultAllowOnce.into(), Key::VaultDeny.into()).await? {
                crate::cards::Confirmed::Yes => Ok(()),
                crate::cards::Confirmed::No => bail!("The person did not let you give this to {}.", to.name),
                crate::cards::Confirmed::Expired => bail!("Nobody answered the card in time, so nothing was given to {}.", to.name),
                crate::cards::Confirmed::Wrote(w) => bail!("The person wrote in the chat instead of pressing: {w:?}. Nothing was given to {}.", to.name),
            }
        }
    }
}

/// The bots a limited one may give work to, for its refusal.
async fn open_to(app: &App, caller: &Caller, rule: &Delegation) -> anyhow::Result<String> {
    let mut names = vec![];
    for b in app.hub.bots(&caller.person).await?.into_iter().filter(|b| b.id != caller.bot && b.archived != Some(true)) {
        if verdict(rule, &b.id, &labels_for(app, &caller.bot, &b.id).await?, None) != Verdict::No {
            names.push(b.name);
        }
    }
    Ok(if names.is_empty() { "You may give work to no other bot.".to_owned() } else { format!("You may give work to: {}.", names.join(", ")) })
}

/// What `bots_list` says of `to` beside its name: its labels, and whether the calling bot may give it work.
pub(crate) async fn list_marks(app: &App, caller: &Caller, rule: &Delegation, to: &Bot) -> anyhow::Result<String> {
    let labels = labels_for(app, &caller.bot, &to.id).await?;
    let mut marks = String::new();
    if !labels.is_empty() {
        marks.push_str(&format!(" · {}", labels.join(", ")));
    }
    match verdict(rule, &to.id, &labels, None) {
        Verdict::Yes => {}
        Verdict::AskFirst => marks.push_str(" · the person is asked before you give it work"),
        Verdict::No => marks.push_str(" · you may not give it work"),
    }
    Ok(marks)
}

/// The bot that gets the work of `bot`, when there is one that takes work.
async fn escalates_to(app: &App, person: &str, bot: &str, rule: &Delegation) -> anyhow::Result<Option<Bot>> {
    let Some(to) = rule.escalate.as_ref().filter(|e| e.bot != bot) else { return Ok(None) };
    Ok(app.hub.bots(person).await?.into_iter().find(|b| b.id == to.bot && b.archived != Some(true) && b.paused != Some(true)))
}

/// What the bot is told of its part among the person's bots; none without a rule.
pub(crate) async fn told(app: &App, person: &str, bot: &str) -> anyhow::Result<Option<String>> {
    let rule = of(app, bot).await?;
    let mut said = vec![];
    if !rule.labels.is_empty() {
        said.push(format!("Your part among the person's bots: {}.", rule.labels.join(", ")));
    }
    if let Some(to) = escalates_to(app, person, bot, &rule).await? {
        said.push(format!(
            "What you cannot do, or may not decide, goes to {0}: hand it over with bot_send, with everything {0} needs and what you did already, and tell the person that you did.",
            to.name
        ));
    }
    Ok((!said.is_empty()).then(|| said.join(" ")))
}

/// What about a turn that ended lets its work be handed on.
async fn reason(app: &App, message: &ChatMessage) -> anyhow::Result<Option<EscalateOn>> {
    match message.status {
        MessageStatus::Failed => {
            let kind = engine::trouble::classify(message.error.as_deref().unwrap_or_default()).kind;
            Ok(Some(if kind.is_about_account() { EscalateOn::Limit } else { EscalateOn::Failed }))
        }
        MessageStatus::Done => {
            for part in &message.parts {
                if let protocol::Part::Card { id } = part
                    && app.hub.card(id).await?.is_some_and(|c| c.state == protocol::CardState::Expired)
                {
                    return Ok(Some(EscalateOn::Timeout));
                }
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

/// After a turn no other bot began: when it could not go on and the bot's rule says so, its work goes to the bot named
/// there, which answers to the person in its own chat with them.
pub(crate) async fn turn_ended(app: &App, chat: &ChatRow, origin: &Origin, message: Option<&ChatMessage>) {
    if matches!(origin, Origin::Bot(_) | Origin::Report(_) | Origin::Reaction | Origin::Trial(_)) {
        return;
    }
    let by_person = matches!(origin, Origin::Person);
    let Some(message) = message.filter(|_| !chat.group && chat.guest.is_none()) else { return };
    if let Err(e) = hand_on(app, chat, by_person, message).await {
        tracing::error!(chat = chat.id, "cannot hand a bot's work on: {e:#}");
    }
}

async fn hand_on(app: &App, chat: &ChatRow, by_person: bool, message: &ChatMessage) -> anyhow::Result<()> {
    let rule = of(app, &chat.bot.id).await?;
    let Some(escalate) = &rule.escalate else { return Ok(()) };
    let Some(why) = reason(app, message).await? else {
        if message.status == MessageStatus::Done {
            sqlx::query("DELETE FROM bot_escalations WHERE chat = ?").bind(&chat.id).execute(&mut *app.hub.writer().await).await?;
        }
        return Ok(());
    };
    if !escalate.on.contains(&why) {
        return Ok(());
    }
    // A stored row may be older than the bot it names was paused.
    let Some(to) = escalates_to(app, &chat.owner, &chat.bot.id, &rule).await? else { return Ok(()) };
    let depth = app.runners.depth(&chat.id) + 1;
    if depth > crate::tools::MAX_DEPTH {
        return Ok(());
    }
    let asked: Option<(String, String)> = match by_person {
        true => {
            sqlx::query_as("SELECT id, text FROM messages WHERE chat = ? AND author_kind = 'person' ORDER BY created_at DESC, rowid DESC LIMIT 1")
                .bind(&chat.id)
                .fetch_optional(&app.hub.read)
                .await?
        }
        false => None,
    };
    // Each message of the person's is work of its own; one tried again, and what starts by itself again and again, is
    // handed on once.
    let first = sqlx::query(
        "INSERT INTO bot_escalations (chat, asked, at) VALUES (?1, ?2, ?3)
         ON CONFLICT (chat) DO UPDATE SET asked = ?2, at = ?3 WHERE ?2 IS NOT NULL AND asked IS NOT ?2",
    )
    .bind(&chat.id)
    .bind(asked.as_ref().map(|(id, _)| id))
    .bind(crate::now_ms())
    .execute(&mut *app.hub.writer().await)
    .await?;
    if first.rows_affected() == 0 {
        return Ok(());
    }
    let Ok(budget) = app.runners.count_sent(&chat.id, crate::tools::SENDS_PER_TURN) else { return Ok(()) };
    let asked = asked.map_or_else(|| "(A routine, a task or an event started it, not a message.)".to_owned(), |(_, text)| text);
    let what = match why {
        EscalateOn::Limit => "none of its AI accounts or models could answer",
        EscalateOn::Timeout => "it needed an answer on a card and nobody gave one in time",
        _ => "its turn failed",
    };
    let text = format!(
        "{0} could not finish its work, as {what}. The person wants you to take it over then.\n\nWhat it was asked:\n\n{1}\n\nWhat it wrote and did:\n\n{2}\n\n\
         First see what is done already (bot_chats_read with bot set to {0} shows its chat) and take no step a second time. {0} may go on by itself once it can. \
         You decide nothing in the person's place: what waits for their yes still does.",
        chat.bot.name,
        crate::hub::excerpt(&asked, 6000),
        crate::hub::excerpt(&crate::runner::answer_text(message), 6000)
    );
    let exchange = app.hub.exchange_chat(&chat.owner, &to, &chat.bot).await?;
    let marks = crate::turn_info::passed_on(app, &chat.id).await;
    let from = crate::runner::FromBot { bot: Bot::default(), chat: chat.id.clone(), depth, budget, reply: crate::runner::Reply::None, owed: vec![], marks };
    crate::tools::post_to_bot(app, &exchange, chat.bot.clone(), &text, from).await?;
    app.hub.mark_bot_message(&chat.owner, &chat.id, &chat.bot, &to, &exchange.id).await;
    Ok(())
}

/// The rule as it is kept: labels without blanks and repeats, and only bots the person has.
fn label(l: &str) -> String {
    l.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The labels as they are kept, each once.
pub(crate) fn check_labels(given: &[String]) -> Result<Vec<String>, Failure> {
    let mut labels: Vec<String> = vec![];
    for l in given.iter().map(|l| label(l)).filter(|l| !l.is_empty()) {
        if !labels.iter().any(|have| same(have, &l)) {
            labels.push(l);
        }
    }
    if labels.len() > LABELS || labels.iter().any(|l| l.chars().count() > LABEL_MAX) {
        return Err(bad(Text::with(Key::DelegationLabels, [("count", LABELS.to_string()), ("max", LABEL_MAX.to_string())])));
    }
    Ok(labels)
}

async fn cleaned(app: &App, me: &Person, bot: &str, mut rule: Delegation) -> Result<Delegation, Failure> {
    rule.labels = check_labels(&rule.labels)?;
    let known: Vec<String> = app.hub.bots(&me.id).await?.into_iter().map(|b| b.id).collect();
    let theirs = |id: &str| id != bot && known.iter().any(|k| k == id);
    for t in &mut rule.to {
        t.label = t.label.as_deref().map(label).filter(|l| !l.is_empty());
        t.ways.retain(|w| *w != DelegateWay::Unknown);
    }
    let fits = |t: &DelegateTo| match (&t.bot, &t.label) {
        (Some(id), None) => theirs(id),
        (None, Some(l)) => l.chars().count() <= LABEL_MAX,
        _ => false,
    };
    if rule.to.len() > TO_MAX || !rule.to.iter().all(fits) || rule.escalate.as_ref().is_some_and(|e| !theirs(&e.bot)) {
        return Err(bad(Key::DelegationUnknownBot));
    }
    if let Some(e) = &mut rule.escalate {
        e.on.retain(|o| *o != EscalateOn::Unknown);
    }
    Ok(rule)
}

async fn page(app: &App, me: &Person, bot: &str) -> anyhow::Result<DelegationPage> {
    let mut known: Vec<String> = vec![];
    let rules: Vec<(String, String)> =
        sqlx::query_as("SELECT d.bot, d.rule FROM bot_delegation d JOIN bots b ON b.id = d.bot WHERE b.owner = ? AND b.id <> ?").bind(&me.id).bind(bot).fetch_all(&app.hub.read).await?;
    let labelled: Vec<LabelledBot> = rules
        .into_iter()
        .filter_map(|(bot, r)| Some(LabelledBot { bot, labels: serde_json::from_str::<Delegation>(&r).ok()?.labels }))
        .filter(|b| !b.labels.is_empty())
        .collect();
    for l in labelled.iter().flat_map(|b| &b.labels) {
        if !known.iter().any(|have| same(have, l)) {
            known.push(l.clone());
        }
    }
    known.sort_by_key(|l| l.to_lowercase());
    let mut rule = of(app, bot).await?;
    // A bot deleted since is no longer named; the limit stays, so nothing opens by a deletion.
    let bots: Vec<String> = app.hub.bots(&me.id).await?.into_iter().map(|b| b.id).collect();
    rule.to.retain(|t| t.bot.as_ref().is_none_or(|id| bots.contains(id)));
    rule.escalate = rule.escalate.filter(|e| bots.contains(&e.bot));
    Ok(DelegationPage { rule, known_labels: known, labelled })
}

async fn read(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<DelegationPage>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    Ok(Json(page(&app, &me, &bot.id).await?))
}

async fn write(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>, b: Body<Delegation>) -> Result<Json<DelegationPage>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    crate::bot_versions::by(crate::bot_versions::By::person(&me.id), save(&app, &me, &bot, body(b)?)).await?;
    Ok(Json(page(&app, &me, &bot.id).await?))
}

/// Checks the bot's whole rule and puts it in place of the one before.
pub(crate) async fn save(app: &App, me: &Person, bot: &Bot, rule: Delegation) -> Result<(), Failure> {
    let rule = cleaned(app, me, &bot.id, rule).await?;
    let before = of(app, &bot.id).await?;
    if rule != before {
        let text = serde_json::to_string(&rule).map_err(anyhow::Error::from)?;
        put(app, &bot.id, &text).await?;
        crate::access_log::record(app, Some(&who_is(me)), "bot.delegation", &bot.id, Some(&bot.name), &[]).await;
    }
    Ok(())
}

async fn put(app: &App, bot: &str, rule: &str) -> anyhow::Result<()> {
    let mut w = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *w).await?;
    sqlx::query("INSERT OR REPLACE INTO bot_delegation (bot, rule, updated_at) VALUES (?, ?, ?)").bind(bot).bind(rule).bind(crate::now_ms()).execute(&mut *tx).await?;
    crate::bot_versions::keep(&mut tx, bot).await?;
    tx.commit().await?;
    Ok(())
}

pub fn routes() -> axum::Router<Arc<App>> {
    axum::Router::new().route("/api/bots/{bot}/delegation", axum::routing::get(read).put(write))
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::Escalation;

    fn to(bot: Option<&str>, label: Option<&str>, ways: &[DelegateWay], ask_first: bool) -> DelegateTo {
        DelegateTo { bot: bot.map(Into::into), label: label.map(Into::into), ways: ways.to_vec(), ask_first }
    }

    #[test]
    fn a_rule_takes_away_only_once_the_bot_is_limited() {
        let mut rule = Delegation { to: vec![to(Some("a"), None, &[], false)], ..Default::default() };
        assert_eq!(verdict(&rule, "b", &[], Some(DelegateWay::Ask)), Verdict::Yes, "a list alone limits nothing");
        rule.limited = true;
        assert_eq!(verdict(&rule, "a", &[], Some(DelegateWay::Task)), Verdict::Yes);
        assert_eq!(verdict(&rule, "b", &[], Some(DelegateWay::Ask)), Verdict::No);
        assert_eq!(verdict(&Delegation { limited: true, ..Default::default() }, "a", &[], None), Verdict::No);
    }

    #[test]
    fn a_label_a_way_and_asking_first_are_held() {
        let rule = Delegation { limited: true, to: vec![to(None, Some("Review"), &[DelegateWay::Ask], false), to(Some("a"), None, &[], true)], ..Default::default() };
        let review = ["review".to_owned()];
        assert_eq!(verdict(&rule, "b", &review, Some(DelegateWay::Ask)), Verdict::Yes);
        assert_eq!(verdict(&rule, "b", &review, Some(DelegateWay::Send)), Verdict::No);
        assert_eq!(verdict(&rule, "b", &review, None), Verdict::Yes, "some way is open");
        assert_eq!(verdict(&rule, "a", &[], Some(DelegateWay::Send)), Verdict::AskFirst);
        assert_eq!(verdict(&rule, "a", &review, Some(DelegateWay::Ask)), Verdict::Yes, "its label lets it go unasked");
    }

    #[test]
    fn the_bot_that_takes_over_can_be_handed_work_and_nothing_else() {
        let escalate = |bot: &str| Some(Escalation { bot: bot.into(), on: vec![] });
        let mut rule = Delegation { limited: true, escalate: escalate("a"), ..Default::default() };
        assert_eq!(verdict(&rule, "a", &[], Some(DelegateWay::Send)), Verdict::Yes);
        assert_eq!(verdict(&rule, "a", &[], None), Verdict::Yes, "the list does not say that it may not");
        assert_eq!(verdict(&rule, "a", &[], Some(DelegateWay::Task)), Verdict::No);
        assert_eq!(verdict(&rule, "b", &[], Some(DelegateWay::Send)), Verdict::No);
        rule.to = vec![to(Some("a"), None, &[], true)];
        assert_eq!(verdict(&rule, "a", &[], Some(DelegateWay::Send)), Verdict::AskFirst, "the person wants to be asked");
    }
}
