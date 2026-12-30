//! Having an agent delete sessions whose chats are deleted. Each agent keeps them its own way (OpenCode in a database), so
//! it is asked to, and only when it says that it can (`sessionCapabilities.delete`).

use super::{Agent, AgentSpec, AgentsConfig};
use crate::ChatSetup;
use crate::acp::{self, Link, Msg, Recv};
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;
use tokio::time::Instant;

/// How long the agent may take to start and delete them all.
const LIMIT: Duration = Duration::from_secs(60);

/// Has the agent delete `sessions`; false when it cannot. It runs in `place`, a folder for this alone, behind the walls a
/// chat of its has in the server's data `server_dir`, and on the account the sessions were made on (`config`).
pub async fn sessions(config: AgentsConfig, spec: &'static AgentSpec, place: &Path, server_dir: &Path, sessions: &[String]) -> anyhow::Result<bool> {
    let setup = ChatSetup { workdir: place.join("work"), private_dir: place.to_path_buf(), server_dir: server_dir.to_path_buf(), ..Default::default() };
    let mut link = Agent::new(config, spec, setup).spawn(None)?;
    let done = delete(&mut link, sessions, Instant::now() + LIMIT).await;
    link.close().await;
    done
}

async fn delete(link: &mut Link, sessions: &[String], until: Instant) -> anyhow::Result<bool> {
    let hello = json!({ "protocolVersion": 1, "clientCapabilities": {}, "clientInfo": { "name": "openrustbot", "version": env!("CARGO_PKG_VERSION") } });
    let id = link.request("initialize", hello);
    let can = answer(link, id, until).await?.map_err(|e| anyhow::anyhow!("it did not start: {e}"))?;
    if can.pointer("/agentCapabilities/sessionCapabilities/delete").is_none_or(Value::is_null) {
        return Ok(false);
    }
    for session in sessions {
        let id = link.request("session/delete", json!({ "sessionId": session }));
        // One it no longer has is as good as deleted; another reason keeps only that one.
        if let Err(e) = answer(link, id, until).await? {
            tracing::info!(session, "the agent did not delete a session: {e}");
        }
    }
    Ok(true)
}

/// The agent's answer to the request `id`: its result, or its error in words.
async fn answer(link: &mut Link, id: u64, until: Instant) -> anyhow::Result<Result<Value, String>> {
    loop {
        match link.recv(Some(until)).await {
            Recv::Line(line) => match Msg::parse(&line) {
                Some(Msg::Response { id: of, value }) if of == id => {
                    return Ok(match acp::error_of(&value) {
                        Some(e) => Err(acp::error_text(e)),
                        None => Ok(value.get("result").cloned().unwrap_or(Value::Null)),
                    });
                }
                Some(Msg::Request { method, id, .. }) => link.send(acp::method_not_found(id, &method)),
                _ => {}
            },
            Recv::Closed => anyhow::bail!("it ended before it answered"),
            Recv::Timeout => anyhow::bail!("it did not answer in time"),
        }
    }
}
