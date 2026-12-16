//! A connection's tool call whose link broke after it went out (a reset, a stream cut short) is asked again once,
//! and only for a tool that only reads: reading twice harms nothing, while a tool that sends or changes something may
//! have done it already, so asking again could do it twice. Such a call fails with words that say it may have been
//! done. A refused sign-in and a call that took too long are never asked again here.

use crate::connections::StoredTool;
use crate::mcp_client::{self, Failure, Remote, Session};
use serde_json::Value;
use std::time::Duration;

/// How long to wait before asking again: a server or tunnel that dropped is often back within a moment.
const PAUSE: Duration = Duration::from_millis(500);

/// Calls `tool` of a remote server, once more if the link broke and it only reads.
pub async fn call_tool(client: &reqwest::Client, remote: &Remote, session: &Session, tool: &StoredTool, args: Value) -> Result<Value, Failure> {
    match mcp_client::call_tool(client, remote, session, &tool.name, args.clone()).await {
        Err(Failure::Dropped(_)) if tool.only_reads() => {
            tokio::time::sleep(PAUSE).await;
            mcp_client::call_tool(client, remote, session, &tool.name, args).await
        }
        Err(Failure::Dropped(why)) => Err(Failure::Other(format!(
            "{why}. The link broke after the call went out, so it may have been done: check before calling it again."
        ))),
        other => other,
    }
}
