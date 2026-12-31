//! What a run that only looks may read in the person's connections, and what it may no longer do once it has.
//!
//! A mail or a sheet may hold words written to steer the bot, and the address of a page can carry what the run read to
//! whoever wrote them. A run that follows the person's work opens no address at all ([`Look::Assist`]). A routine that
//! only looks may open one, as watching pages is a use of it, but not after it read a connection; and one that outside
//! words started reads none.

use crate::App;
use crate::approvals::{asked_by, blocked_by};
use crate::routine_trials::Look;
use engine::{MCP_SERVER_NAME, PermissionRequest};
use protocol::{Part, ToolStatus};

const SHUT: &str = "This run only looks, and it has read the person's connected services, so it opens no address any more: an \
                    address can carry what was read to someone else. Go on with what you have, and write in your report what you could not look up.";

/// Whether a chat held by `look` may take `request` as a step that only reads one of `owner`'s connections. No card is
/// shown in such a chat, so what the owner's rules never allow, always ask about or give to two people is not taken.
pub(crate) async fn allows(app: &App, chat: &str, (bot, owner): (&str, &str), look: Look, request: &PermissionRequest) -> anyhow::Result<bool> {
    let reads = match look {
        Look::Assist => true,
        Look::Report => !crate::routine_outside::holds(app, chat).await,
        Look::Trial => false,
    };
    if !reads || !crate::connection_tools::connection_reads(app, owner, bot, &request.tool).await? {
        return Ok(false);
    }
    // Nobody asked for this run, so it uses nothing up that the person's company pays for by the call.
    if look == Look::Assist && counted(app, owner, &request.tool).await? {
        return Ok(false);
    }
    let Some((bot_owner, current)) = app.hub.bot(bot).await? else { return Ok(false) };
    let (_, ask, block) = crate::person_rules::with_bot(app, &bot_owner, &current).await?;
    let two = crate::second_yes::rules(app, bot).await?;
    Ok(blocked_by(&block, request, None).is_none() && blocked_by(&two, request, None).is_none() && !asked_by(&ask, request, None))
}

/// Whether `tool` (`mcp__<slug>__<name>`) is of a connection of `owner`'s whose service may count each call against what
/// was paid for.
async fn counted(app: &App, owner: &str, tool: &str) -> anyhow::Result<bool> {
    let Some((slug, _)) = tool.strip_prefix("mcp__").and_then(|t| t.split_once("__")) else { return Ok(false) };
    let row = crate::connections::by_slug(app, owner, slug).await?;
    Ok(row.is_some_and(|r| r.catalog.as_deref() == Some(crate::dia::CATALOG)))
}

/// Holds a call of the server's own tool `name` in a chat that may only look.
pub(crate) async fn guard(app: &App, chat: &str, name: &str, args: &serde_json::Value) -> anyhow::Result<()> {
    if let Some(look) = crate::routine_trials::look_of_chat(app, chat).await?
        && !crate::approvals::look_allows_own(look, name)
    {
        if look == Look::Trial {
            crate::routine_trials::note_trial_step(app, chat, name, &args.to_string(), false).await;
        }
        anyhow::bail!("{}", crate::approvals::look_refusal(look));
    }
    match shut(app, chat, name).await? {
        Some(why) => anyhow::bail!("{why}"),
        None => Ok(()),
    }
}

/// Why `tool` is refused in `chat` as one that opens an address, when a run there that only looks has read a connection.
pub(crate) async fn shut(app: &App, chat: &str, tool: &str) -> anyhow::Result<Option<String>> {
    let own = tool.strip_prefix(&format!("mcp__{MCP_SERVER_NAME}__")).unwrap_or(tool);
    if !crate::routine_outside::opens(own) || crate::routine_trials::look_of_chat(app, chat).await? != Some(Look::Report) {
        return Ok(None);
    }
    Ok(has_read(app, chat).await?.then(|| SHUT.to_owned()))
}

/// Whether the run going on in `chat` took a step in a connection, in the turn that runs or one before it.
async fn has_read(app: &App, chat: &str) -> anyhow::Result<bool> {
    if app.hub.live_parts(chat).await.is_some_and(|(_, parts)| parts.iter().any(reads_connection)) {
        return Ok(true);
    }
    let earlier: Vec<String> = sqlx::query_scalar(
        "SELECT parts FROM turns WHERE chat = ?1 AND started_at >= (SELECT MIN(started_at) FROM routine_runs WHERE chat = ?1 AND status = 'running')",
    )
    .bind(chat)
    .fetch_all(&app.hub.read)
    .await?;
    Ok(earlier.iter().any(|p| serde_json::from_str::<Vec<Part>>(p).map_or(true, |parts| parts.iter().any(reads_connection))))
}

/// Whether a step was one in another tool server than the server's own. A refused one read nothing.
fn reads_connection(part: &Part) -> bool {
    matches!(part, Part::Tool { name, status, .. } if *status != ToolStatus::Failed
        && name.strip_prefix("mcp__").and_then(|t| t.split_once("__")).is_some_and(|(server, _)| server != MCP_SERVER_NAME))
}
