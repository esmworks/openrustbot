//! The connections a group chat's owner opened to it. With other people in the chat its bots reach nothing of the
//! owner's (`group_chats`), so work on a shared table could not be done there at all. The owner opens the connections
//! that work needs, one by one, in the chat's settings; the others stay out of reach, and so do the owner's notes and
//! the server's own tools.
//!
//! Everyone in the chat can have a bot read what an opened connection holds; that is what opening it means. A call
//! that may change something is the owner's to allow, whatever the bot's mode: another member's words, or a page the
//! bot read, would otherwise write in the owner's name. It is asked about here, as the call comes, since a bot with
//! full access has no gate that would ask. Only what the owner allowed always on a card of this same chat goes on
//! unasked: a rule made where they are alone with the bot, or one of the owner of a bot shared with them, was not made
//! with the people here in mind. Whether a connection is open is read at each call, so one closed again is
//! closed at once.

use crate::App;
use crate::api::{Failure, bad};
use crate::connections::Row;
use crate::hub::ChatRow;
use crate::mcp::Caller;
use protocol::ConnectionStatus;
use serde_json::Value;

/// `PUT /api/chats/{chat}/connections`: only the chat's owner, and only connections of theirs.
pub async fn set(app: &App, me: &protocol::Person, chat: &ChatRow, set: protocol::SetGroupConnections) -> Result<protocol::Chat, Failure> {
    if !chat.group {
        return Err(bad(i18n::Key::NotAGroupChat));
    }
    if chat.owner != me.id {
        return Err(Failure(axum::http::StatusCode::FORBIDDEN, protocol::ErrorCode::Forbidden, i18n::Key::GroupChatOwnerOnly.into()));
    }
    for id in &set.connections {
        crate::connections::mine(app, me, id).await?;
    }
    let mut closed = vec![];
    for row in crate::connections::of_person(app, &me.id).await? {
        if !set.connections.contains(&row.id) && app.hub.group_connection_open(&chat.id, &row.id).await? {
            closed.push(row.slug);
        }
    }
    let made = app.hub.set_group_connections(&chat.id, &set.connections).await?;
    // What a closed one answered at length lies in the chat's folder, where its bots and people would still read it.
    for slug in closed {
        crate::big_results::forget_in_group(app, &chat.id, &me.id, &slug).await;
    }
    Ok(made)
}

/// The connections open to the group chat `chat` that `bot` sees and that are signed in. None when they cannot be
/// read.
pub(crate) async fn open_to(app: &App, chat: &str, owner: &str, bot: &str) -> Vec<Row> {
    let read = async {
        let mut open = vec![];
        for row in crate::connections::of_person(app, owner).await? {
            if row.status == ConnectionStatus::Connected && row.sees(bot) && app.hub.group_connection_open(chat, &row.id).await? {
                open.push(row);
            }
        }
        anyhow::Ok(open)
    };
    read.await.unwrap_or_else(|e| {
        tracing::error!(chat, "cannot read the connections open to a group chat: {e:#}");
        vec![]
    })
}

/// What a bot is told of the accounts it has in the chat, after [`super::RULES`]; when it changes, the agent is opened
/// again with the new words and connections.
pub(crate) fn rules(open: &[Row]) -> String {
    if open.is_empty() {
        return "You have no accounts here either. The owner of the chat can open their connected accounts, such as Google \
Sheets, to it: in the chat's settings on the desktop app, under Connections. When a request needs one, say that."
            .to_owned();
    }
    let names: Vec<String> = open.iter().map(|r| format!("{:?} (its tools begin with mcp__{}__)", r.name, r.slug)).collect();
    format!(
        "The owner of the chat opened these connected accounts of theirs to it: {}. Use them for what the people here ask, and \
tell only what was asked for. A call that may change something waits until the owner allows it on a card in the chat. You \
have no other accounts here; the owner can open more in the chat's settings on the desktop app, under Connections.",
        names.join(", ")
    )
}

/// Keeps the owner's "always allow" of `tool` for the chat it was given in.
pub(crate) async fn allow_always(app: &App, chat: &str, tool: &str) -> anyhow::Result<()> {
    match tool.strip_prefix("mcp__").and_then(|t| t.split_once("__")) {
        Some((slug, _)) => app.hub.allow_in_group(chat, slug, tool).await,
        None => Ok(()),
    }
}

/// `prompt` with what holds of the accounts now, for an agent that is given its instructions only when its session
/// begins: one that was told it has none would go on saying so after the owner opened one.
pub(crate) fn as_now(prompt: &str, rules: &str) -> String {
    format!("[Your accounts in this chat as they are now, whatever you were told before: {rules}]\n\n{prompt}")
}

/// Whether [`guard`] asks the owner of the caller's group chat about a call of `tool` (`mcp__<slug>__<name>`): it is
/// of a connection open to the chat, and may change something. One that only reads is decided as the bot's mode says.
pub(crate) async fn asks(app: &App, caller: &Caller, tool: &str) -> bool {
    if !app.hub.is_group_chat(&caller.chat) {
        return false;
    }
    let Some((slug, _)) = tool.strip_prefix("mcp__").and_then(|t| t.split_once("__")).filter(|(slug, _)| *slug != engine::MCP_SERVER_NAME) else { return false };
    crate::connections::for_caller(app, caller, slug).await.is_ok() && !crate::connection_tools::connection_reads(app, &caller.person, &caller.bot, tool).await.unwrap_or(false)
}

/// Holds a connection's call until the owner allowed it, when it needs that: in a group chat one that may change
/// something, elsewhere one that spends credits (`credits::guard`).
pub(crate) async fn guard(app: &App, caller: &Caller, slug: &str, name: &str, args: &Value) -> anyhow::Result<()> {
    if !app.hub.is_group_chat(&caller.chat) {
        return crate::credits::guard(app, caller, slug, name, args).await;
    }
    let row = crate::connections::for_caller(app, caller, slug).await?;
    let called = format!("mcp__{slug}__{name}");
    // Of a connection given as three tools, the one a run names; its search only reads what the server keeps.
    let Some((tool, input)) = crate::tool_catalog::run_by(app, caller, &called, args).await else { return Ok(()) };
    let wanted = tool.strip_prefix(&format!("mcp__{slug}__")).unwrap_or(&tool);
    // A tool the connection does not have, or has off, is refused by the call itself.
    let Some(found) = row.tools.iter().find(|t| t.enabled && (t.name == wanted || engine::unseen::clean(&t.name) == wanted)) else { return Ok(()) };
    if found.reads_unasked() {
        return Ok(());
    }
    if let engine::Decision::Deny(why) = crate::approvals::ask_in_group(app, caller, &tool, &input).await? {
        anyhow::bail!("{why}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_bot_with_no_account_here_is_told_how_the_owner_opens_one() {
        let told = super::rules(&[]);
        assert!(told.contains("no accounts") && told.contains("chat's settings"), "{told}");
    }
}
