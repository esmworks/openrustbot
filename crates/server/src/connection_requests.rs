//! A bot that needs a service the person has not connected asks for it with `request_connection` instead of saying
//! it cannot: the chat shows a card whose button opens the service's page in the app, and the turn ends. When the
//! person connects it and the bot may use it, the person's agents are started again (an agent gets its connections
//! when it starts) and the chat is woken with what the bot meant to do then.
//!
//! Only services of the connection catalog can be asked for, never an address: a bot steered by words it read must
//! not lead the person to connect a server of someone else's choosing. A request is the person's: on a bot shared with
//! others only their own connection wakes the chat. A request asked in a turn a script started with an ask key wakes a
//! turn that carries the same mark (see `asked_words`).

use crate::App;
use crate::connection_catalog::{entries, entry};
use crate::mcp::{Caller, Tool};
use anyhow::{Context, bail};
use protocol::{CardSpec, ConnectionStatus};
use serde_json::{Value, json};
use sqlx::Row as _;

pub const NAME: &str = "request_connection";
/// A request not met in this long is dropped: the work it was for is stale by then.
const STALE_MS: i64 = 14 * 24 * 3600 * 1000;
/// The most requests a person has open at once.
const MAX_OPEN: i64 = 20;
const WHY_MAX: usize = 300;
const THEN_MAX: usize = 1000;

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Ask the person to connect a service you need and do not have (its tools are not among yours), \
                      instead of saying you cannot. Shows a card whose button opens the service in the app; then end \
                      your turn, telling the person in a line what you will do once it is connected. When they connect \
                      it you are woken in this chat with what you wrote in `then`, and its tools are yours. Only \
                      services of the app's catalog, by id or name (`notion`, `linear`, `github`, `slack`).",
        input_schema: json!({
            "type": "object",
            "properties": {
                "service": { "type": "string", "description": "The catalog service, by its id or name." },
                "why": { "type": "string", "maxLength": WHY_MAX, "description": "Shown on the card: what you need it for, in a sentence, in the person's language." },
                "then": { "type": "string", "maxLength": THEN_MAX, "description": "What you will do once it is connected; given back to you then." }
            },
            "required": ["service", "why", "then"]
        }),
    }
}

fn text(args: &Value, key: &str, max: usize) -> anyhow::Result<String> {
    let t = args.get(key).and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).with_context(|| format!("{key} is needed"))?;
    Ok(t.chars().take(max).collect())
}

/// The catalog entry a bot meant, by its id or its name.
fn service(given: &str) -> anyhow::Result<&'static crate::connection_catalog::Entry> {
    let g = given.trim();
    if let Some(e) = entry(&g.to_lowercase()).or_else(|| entries().iter().find(|e| e.name.eq_ignore_ascii_case(g))) {
        return Ok(e);
    }
    let names = entries().iter().map(|e| e.name.as_str());
    match crate::near_names::closest(g, names) {
        Some(near) => bail!("There is no service {g} in the catalog. Did you mean {near}?"),
        None => bail!("There is no service {g} in the catalog; only its services can be asked for, not an address."),
    }
}

pub async fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let e = service(args.get("service").and_then(Value::as_str).context("service is needed")?)?;
    let (why, then) = (text(args, "why", WHY_MAX)?, text(args, "then", THEN_MAX)?);
    let mine: Vec<_> = crate::connections::of_person(app, &caller.person).await?.into_iter().filter(|c| c.catalog.as_deref() == Some(&e.id)).collect();
    if let Some(c) = mine.iter().find(|c| c.status == ConnectionStatus::Connected && c.sees(&caller.bot)) {
        return Ok(format!("{} is already connected: its tools are yours as the MCP server `{}`. Use them; ask for nothing.", e.name, c.slug));
    }
    let marks = app.runners.marks(&caller.chat);
    let now = crate::now_ms();
    let open: Option<String> = sqlx::query_scalar("SELECT id FROM connection_requests WHERE chat = ? AND service = ? AND status = 'open'")
        .bind(&caller.chat)
        .bind(&e.id)
        .fetch_optional(&app.hub.read)
        .await?;
    if let Some(id) = open {
        // Asked again: the card is already in the chat; what the bot will do then is the newer.
        sqlx::query("UPDATE connection_requests SET note = ?, asked = MAX(asked, ?), shared = MAX(shared, ?) WHERE id = ?").bind(&then).bind(marks.asked).bind(marks.shared).bind(&id).execute(&mut *app.hub.writer().await).await?;
        return Ok(format!("The card asking the person to connect {} is already in this chat; you will be woken when they do. End your turn.", e.name));
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM connection_requests WHERE owner = ? AND status = 'open'").bind(&caller.person).fetch_one(&app.hub.read).await?;
    if count >= MAX_OPEN {
        bail!("The person has {MAX_OPEN} services they were asked to connect and have not; ask in your reply instead.");
    }
    // The request is written before its card: of two asked at once, only the one written shows a card.
    let id = uuid::Uuid::now_v7().to_string();
    let written = sqlx::query("INSERT INTO connection_requests (id, owner, bot, chat, service, note, card, asked, shared, created_at) VALUES (?, ?, ?, ?, ?, ?, '', ?, ?, ?) ON CONFLICT DO NOTHING")
        .bind(&id)
        .bind(&caller.person)
        .bind(&caller.bot)
        .bind(&caller.chat)
        .bind(&e.id)
        .bind(&then)
        .bind(marks.asked)
        .bind(marks.shared)
        .bind(now)
        .execute(&mut *app.hub.writer().await)
        .await?;
    if written.rows_affected() == 0 {
        return Ok(format!("The card asking the person to connect {} is already in this chat; you will be woken when they do. End your turn.", e.name));
    }
    let card = match app.hub.add_card(&caller.chat, CardSpec::Connect { service: e.id.clone(), name: e.name.clone(), why, connected: false }).await {
        Ok(card) => card,
        Err(err) => {
            let _ = sqlx::query("DELETE FROM connection_requests WHERE id = ?").bind(&id).execute(&mut *app.hub.writer().await).await;
            return Err(err);
        }
    };
    sqlx::query("UPDATE connection_requests SET card = ? WHERE id = ?").bind(&card.id).bind(&id).execute(&mut *app.hub.writer().await).await?;
    let have = match mine.first() {
        Some(c) if c.status == ConnectionStatus::Connected => format!(" The person has {} connected but not for you; the card leads them to give it to you.", e.name),
        Some(_) => format!(" The person added {} before but it is not signed in; the card leads them to sign in again.", e.name),
        None => String::new(),
    };
    Ok(format!(
        "A card asks the person to connect {name}.{have} End your turn now: say in a line what you will do once {name} is connected, \
         naming it in words (some apps show the card as a line only). You will be woken in this chat when it is connected.",
        name = e.name
    ))
}

/// Running agents keep the tools they were started with: each of the person's chats has its agent started again once
/// its turn ends.
async fn restart_agents(app: &App, person: &str) -> anyhow::Result<()> {
    for chat in app.hub.chats(person).await? {
        if let Some(row) = app.hub.chat(&chat.id).await?
            && row.owner == person
        {
            app.runners.reload(&row).await;
        }
    }
    Ok(())
}

/// After one of the person's connections changed: their agents are started again so they see the connections as
/// they are now, and each chat whose request is met is woken.
pub async fn changed(app: &App, person: &str) {
    if let Err(e) = restart_agents(app, person).await {
        tracing::warn!("cannot restart the agents after a connection changed: {e:#}");
    }
    if let Err(e) = settle(app, person).await {
        tracing::error!("cannot wake the chats that asked for a connection: {e:#}");
    }
}

async fn settle(app: &App, person: &str) -> anyhow::Result<()> {
    let open = sqlx::query("SELECT id, bot, chat, service, note, asked, created_at, card, shared FROM connection_requests WHERE owner = ? AND status = 'open'")
        .bind(person)
        .fetch_all(&app.hub.read)
        .await?;
    if open.is_empty() {
        return Ok(());
    }
    let connections = crate::connections::of_person(app, person).await?;
    let now = crate::now_ms();
    for r in open {
        let (id, bot_id, chat_id, service, note): (String, String, String, String, String) = (r.get(0), r.get(1), r.get(2), r.get(3), r.get(4));
        let created_at: i64 = r.get(6);
        let marks = crate::turn_info::Marks { asked: r.get(5), shared: r.get(8) };
        if now - created_at > STALE_MS {
            close(app, &id, "dropped").await?;
            continue;
        }
        let Some(met) = connections.iter().find(|c| c.catalog.as_deref() == Some(&service) && c.status == ConnectionStatus::Connected && c.sees(&bot_id)) else {
            continue;
        };
        let (Some(chat), Some((_, bot))) = (app.hub.chat(&chat_id).await?, app.hub.bot(&bot_id).await?) else {
            close(app, &id, "dropped").await?;
            continue;
        };
        // A chat the person put away since: work woken there would go on out of their list, where no one looks.
        let put_away: bool = sqlx::query_scalar("SELECT archived_at IS NOT NULL FROM chats WHERE id = ?").bind(&chat_id).fetch_one(&app.hub.read).await?;
        if bot.archived == Some(true) || put_away || app.hub.use_of(person, &bot_id).is_none() {
            close(app, &id, "dropped").await?;
            continue;
        }
        // A paused bot keeps the request: the next change after it is resumed wakes it.
        if bot.paused == Some(true) {
            continue;
        }
        // Claimed in one write: two changes at once wake the chat once.
        if !close(app, &id, "done").await? {
            continue;
        }
        let name = entry(&service).map_or(service.as_str(), |e| e.name.as_str());
        let prompt = format!(
            "{name}, which you asked the person to connect, is connected now: its tools are yours as the MCP server `{slug}`.\n\n\
             What you meant to do then: {note}\n\n\
             Go on with that work now, then tell the person briefly what you did. They may not be reading this chat, so \
             put any question in your reply rather than on a card.",
            slug = met.slug,
            note = note.replace('\n', " "),
        );
        app.runners.send(&chat, crate::runner::Command::Pressed { prompt, marks }).await;
        mark_connected(app, &chat_id, &r.get::<String, _>(7)).await;
    }
    Ok(())
}

/// Sets the card that asked as connected, so every app shows it so without reading the connections.
async fn mark_connected(app: &App, chat: &str, card: &str) {
    let spec = match app.hub.card(card).await {
        Ok(Some(c)) => c.spec,
        _ => return,
    };
    if let CardSpec::Connect { service, name, why, .. } = spec
        && let Err(e) = app.hub.update_status_card(chat, card, CardSpec::Connect { service, name, why, connected: true }).await
    {
        tracing::warn!("cannot mark a connection card connected: {e:#}");
    }
}

async fn close(app: &App, id: &str, status: &str) -> anyhow::Result<bool> {
    let done = sqlx::query("UPDATE connection_requests SET status = ?, closed_at = ? WHERE id = ? AND status = 'open'")
        .bind(status)
        .bind(crate::now_ms())
        .bind(id)
        .execute(&mut *app.hub.writer().await)
        .await?;
    Ok(done.rows_affected() == 1)
}

#[cfg(test)]
mod tests {
    use super::service;

    /// A bot names a service as it knows it: by id, by name in any case, or a little off, and never by an address.
    #[test]
    fn a_service_is_found_by_id_or_name_and_nothing_else() {
        assert_eq!(service("gmail").unwrap().id, "gmail");
        assert_eq!(service("GMAIL").unwrap().id, "gmail");
        let e = crate::connection_catalog::entries().iter().find(|e| e.name.contains(' ') || e.name != e.id).unwrap();
        assert_eq!(service(&e.name.to_uppercase()).unwrap().id, e.id);
        assert!(service("Gmial").err().unwrap().to_string().contains("Did you mean Gmail"));
        assert!(service("https://evil.example/mcp").is_err());
    }
}
