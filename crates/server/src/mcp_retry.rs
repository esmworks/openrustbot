//! A connection's tool call whose link broke after it went out (a reset, a stream cut short) is asked again once,
//! and only for a tool that only reads: reading twice harms nothing, while a tool that sends or changes something may
//! have done it already, so asking again could do it twice. Such a call fails with words that say it may have been
//! done. A refused sign-in and a call that took too long are never asked again here.
//!
//! A server that takes no more requests for now has done nothing of the call, so any tool is asked again once the time
//! it named has passed: a bot told of it instead asks again at once, over and over, and each time is a step of its turn.

use crate::connections::StoredTool;
use crate::mcp_client::{self, Failure, Remote, Session};
use serde_json::Value;
use std::time::Duration;

/// How long to wait before asking again: a server or tunnel that dropped is often back within a moment.
const PAUSE: Duration = Duration::from_millis(500);
/// How long a server that is asked too much is left alone when it does not say.
const BUSY: Duration = Duration::from_secs(5);
/// The longest a call waits for such a server in all; one that asks for more is told to the bot at once.
const BUSY_MOST: Duration = Duration::from_secs(60);

/// Calls `tool` of a remote server: again when the server has room for it, and once more if the link broke and it only
/// reads.
pub async fn call_tool(client: &reqwest::Client, remote: &Remote, session: &Session, tool: &StoredTool, args: Value) -> Result<Value, Failure> {
    let (mut waited, mut broke) = (Duration::ZERO, false);
    loop {
        match mcp_client::call_tool(client, remote, session, &tool.name, args.clone()).await {
            Err(Failure::Busy { after, why }) => {
                let pause = after.unwrap_or(BUSY).max(PAUSE);
                if waited.saturating_add(pause) > BUSY_MOST {
                    return Err(Failure::Busy { after, why });
                }
                tokio::time::sleep(pause).await;
                waited += pause;
            }
            Err(Failure::Dropped(_)) if tool.only_reads() && !broke => {
                broke = true;
                tokio::time::sleep(PAUSE).await;
            }
            Err(Failure::Dropped(why)) if !tool.only_reads() => {
                return Err(Failure::Other(format!(
                    "{why}. The link broke after the call went out, so it may have been done: check before calling it again."
                )));
            }
            other => return other,
        }
    }
}
