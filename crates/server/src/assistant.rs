//! The person's assistant: a bot of their own that everyone on the server has without making it, so there is always
//! one that knows their chats and connected apps and can follow their work (`work_finder`). It heads their list and
//! is theirs alone: it is not archived, shared, or put in a folder or a space, as others would then read what it
//! learned. All else about it is the person's to change, as with any bot.
//!
//! The first bot a new server makes becomes the assistant while nobody has made it something else, so a new person
//! does not start with two bots alike; anyone else gets one made, on the AI their other bots run on. It is given when
//! the person's app first reads its state, as their language is known only then.

use crate::App;
use i18n::{Key, Locale, Text};
use protocol::{Bot, CreateBot, Person, UpdateBot};

/// The face of the server's first bot, and of an assistant.
pub(crate) const FACE: &str = "object:mascot-forest";
/// The name the server's first bot is made with.
pub(crate) const FIRST_NAME: &str = "Claude";

/// Two apps of a person's reading the state at once would make two.
static GIVING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The person's assistant, given to them now if they have none.
pub async fn ensure(app: &App, me: &Person) -> anyhow::Result<Bot> {
    if let Some(bot) = of(app, &me.id).await? {
        return Ok(bot);
    }
    let _one = GIVING.lock().await;
    if let Some(bot) = of(app, &me.id).await? {
        return Ok(bot);
    }
    let locale = app.locale_of(&me.id);
    let (name, description) = (Text::from(Key::AssistantName).render(locale), Text::from(Key::AssistantDescription).render(locale));
    let bots = app.hub.bots(&me.id).await?;
    let mine: Vec<&Bot> = bots.iter().filter(|b| b.owner.as_deref() == Some(me.id.as_str())).collect();
    let mut first = None;
    for bot in &mine {
        if is_first(bot) && (bot.name != FIRST_NAME || !app.hub.talked_with(&bot.id).await?) {
            first = Some(bot.id.clone());
            break;
        }
    }
    let id = match first {
        Some(id) => {
            app.hub.make_assistant(&id, &name, &description).await?;
            id
        }
        None => {
            let like = like(app, &me.id, &mine).await?;
            let new = CreateBot {
                name,
                avatar: Some(FACE.into()),
                description: Some(description),
                engine: like.as_ref().and_then(|b| b.engine.clone()),
                model: like.as_ref().and_then(|b| b.model.clone()),
                ..Default::default()
            };
            let made = crate::api::make_assistant_bot(app, me, new).await?;
            if let Some(like) = like.filter(|b| b.account.is_some() || !b.backup_accounts.is_empty()) {
                let change = UpdateBot { account: like.account, backup_accounts: Some(like.backup_accounts), backup_at_left: like.backup_at_left, ..Default::default() };
                app.hub.update_bot(&made.bot.id, &change).await?;
            }
            made.bot.id
        }
    };
    // Before every other pinned bot. Where it stands among them is the person's from then on.
    let first = app.hub.places(&me.id).await?.iter().map(|p| p.position).min().map_or(0, |p| p.saturating_sub(1));
    app.hub.set_places(&me.id, &[protocol::BotPlace { bot: id.clone(), pinned: true, position: first }]).await?;
    of(app, &me.id).await?.ok_or_else(|| anyhow::anyhow!("the assistant {id} is gone"))
}

/// The person's assistant, when they have been given one.
async fn of(app: &App, person: &str) -> anyhow::Result<Option<Bot>> {
    let id: Option<String> = sqlx::query_scalar("SELECT id FROM bots WHERE owner = ? AND assistant = 1").bind(person).fetch_optional(&app.hub.read).await?;
    Ok(match id {
        Some(id) => app.hub.bot(&id).await?.map(|(_, bot)| bot),
        None => None,
    })
}

/// Whether this is the server's first bot as it was made, or as the desktop app's setup names it: nobody gave it work,
/// a face or people of its own. One still named as it was made is taken only before anyone has talked with it.
fn is_first(bot: &Bot) -> bool {
    let empty = |v: &Option<String>| v.as_deref().is_none_or(str::is_empty);
    let named = bot.name == FIRST_NAME || [Locale::En, Locale::Tr].iter().any(|l| Text::from(Key::AssistantName).render(*l) == bot.name);
    named
        && bot.avatar.as_deref() == Some(FACE)
        && empty(&bot.instructions)
        && empty(&bot.description)
        && bot.group.is_none()
        && bot.shares.is_empty()
        && bot.instructions_doc.is_none()
        && bot.archived != Some(true)
}

/// The bot whose AI a new assistant runs on, since it is known to answer: of the person's own bots on an engine that
/// can be held to reading, the one that sees the most of their connections, and the oldest among equals.
async fn like(app: &App, person: &str, mine: &[&Bot]) -> anyhow::Result<Option<Bot>> {
    let connections = crate::connections::of_person(app, person).await?;
    let mut best: Option<(usize, &Bot)> = None;
    for bot in mine {
        if bot.archived == Some(true) || !crate::approvals::can_ask(bot.engine.as_deref().unwrap_or_default()) {
            continue;
        }
        let sees = connections.iter().filter(|c| c.sees(&bot.id)).count();
        if best.is_none_or(|(most, _)| sees > most) {
            best = Some((sees, bot));
        }
    }
    Ok(best.map(|(_, bot)| bot.clone()))
}
