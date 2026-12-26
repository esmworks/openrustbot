//! A connection's tools as this server keeps them, and which of them only read: those a routine may call with nobody
//! looking, and a dropped call of which is sent again.

use crate::App;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A tool as kept: the server's listing, with whether it is on.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StoredTool {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub input_schema: Value,
    #[serde(default)]
    pub annotations: Option<Value>,
    pub enabled: bool,
    /// Run by this server, not passed on.
    #[serde(default)]
    pub here: bool,
}

/// Whether a routine of `owner` on `bot` may call `tool` of the connection `slug` on its own at each of its times, to
/// see whether its answer changed: a tool the bot sees and that is on, and that may be called with no one looking.
pub async fn watchable(app: &App, owner: &str, bot: &str, slug: &str, tool: &str) -> anyhow::Result<bool> {
    let Some(row) = crate::connections::by_slug(app, owner, slug).await?.filter(|r| r.sees(bot)) else { return Ok(false) };
    Ok(row.tools.iter().any(|t| t.name == tool && t.enabled && t.reads_unasked()))
}

/// Whether `tool` (`mcp__<slug>__<name>`) is one of `owner`'s connections' that `bot` sees and that only reads.
pub(crate) async fn connection_reads(app: &App, owner: &str, bot: &str, tool: &str) -> anyhow::Result<bool> {
    match tool.strip_prefix("mcp__").and_then(|t| t.split_once("__")) {
        Some((slug, name)) if slug != engine::MCP_SERVER_NAME => watchable(app, owner, bot, slug, name).await,
        _ => Ok(false),
    }
}

impl StoredTool {
    /// Whether it only reads: as the service says (`readOnlyHint`), or else as its name begins.
    pub(crate) fn only_reads(&self) -> bool {
        let hinted = self.annotations.as_ref().and_then(|a| a.get("readOnlyHint")).and_then(Value::as_bool);
        hinted.unwrap_or_else(|| name_reads(&self.name))
    }

    /// Whether it may be called with no one looking: it only reads, and a call spends none of the person's credits.
    pub(crate) fn reads_unasked(&self) -> bool {
        self.only_reads() && !self.description.as_deref().is_some_and(crate::credits::says_so)
    }
}

/// Whether a tool's name says it only reads. Routines call such a tool with nobody looking and a dropped call is
/// sent again, so a doubtful name is not one: it begins with a reading verb, and no later word joins a second step
/// ("get_or_create", "find_and_delete") or names a write. A bare "query" is left out, as SQL tools take writes by it.
fn name_reads(name: &str) -> bool {
    const READS: &[&str] = &["get", "list", "search", "read", "fetch", "query", "find", "describe", "show", "lookup", "count"];
    const NOT: &[&str] = &[
        "and", "or", "then", "create", "update", "upsert", "insert", "delete", "remove", "drop", "send", "write", "set", "modify",
        "edit", "move", "archive", "trash", "execute", "exec", "run", "sql", "mutate", "post", "put", "patch", "clear", "reset", "mark",
    ];
    let n = name.to_lowercase();
    let mut words = n.split(['_', '-']);
    let Some(first) = words.next() else { return false };
    let rest: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
    READS.contains(&first) && !(first == "query" && rest.is_empty()) && !rest.iter().any(|w| NOT.contains(w))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_name_says_a_tool_only_reads_only_when_nothing_in_it_writes() {
        for name in ["search_threads", "list-events", "get_user", "count", "query_database", "read_file"] {
            assert!(super::name_reads(name), "{name}");
        }
        for name in ["query", "get_or_create_user", "find_and_delete", "query_sql", "list_delete_candidates", "send_message", "getUser", "execute_query"] {
            assert!(!super::name_reads(name), "{name}");
        }
    }
}
