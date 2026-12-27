//! What models an agent offers, asked of it outside any chat.

use super::{AUTH_REQUIRED, AgentSpec, AgentsConfig, agent_args, agent_env, values, walls};
use crate::ChatSetup;
use crate::acp::{self, Launch, Link, Msg, Recv};
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;
use tokio::time::Instant;

/// What an agent reports of its models in a new session's options.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentModels {
    /// Each model's id and its name.
    pub models: Vec<(String, String)>,
    pub current: Option<String>,
}

/// The models an agent offers, read from the model option of a session opened in `scratch` (and deleted again where
/// the agent can). Empty when the agent reports none.
pub async fn models(config: &AgentsConfig, spec: &'static AgentSpec, scratch: &Path) -> anyhow::Result<AgentModels> {
    std::fs::create_dir_all(scratch)?;
    let bin = config.find(spec).ok_or_else(|| anyhow::anyhow!("{} is not installed on the server", spec.name))?;
    // Behind the walls its chats have: it reads settings that a chat's commands can change.
    let setup = ChatSetup { workdir: scratch.to_path_buf(), private_dir: scratch.join("private"), ..Default::default() };
    let (walls, home) = walls::walls(config, spec.id, &bin, &setup)?.unzip();
    let mut env = agent_env(config, spec, None);
    env.extend(home.into_iter().flatten());
    let args = agent_args(config, spec);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut link = Link::spawn(Launch { bin: &bin, args: &args, cwd: scratch, env: &env, transcript: None, hide: None, walls: walls.as_ref() })?;
    let result = read_models(&mut link, spec, scratch).await;
    link.close().await;
    result
}

async fn read_models(link: &mut Link, spec: &AgentSpec, scratch: &Path) -> anyhow::Result<AgentModels> {
    let deadline = Instant::now() + Duration::from_secs(40);
    let init = call(link, spec, "initialize", json!({ "protocolVersion": 1, "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false } }), deadline).await?;
    let made = call(link, spec, "session/new", json!({ "cwd": scratch.display().to_string(), "mcpServers": [] }), deadline).await?;
    let options = made.get("configOptions").and_then(Value::as_array).cloned().unwrap_or_default();
    let option = options.iter().find(|o| o["category"].as_str() == Some("model") || o["id"].as_str() == Some("model"));
    let read = AgentModels { models: option.map(values).unwrap_or_default(), current: option.and_then(|o| o["currentValue"].as_str().map(str::to_owned)) };
    // The session was only for reading: it is deleted, or closed, where the agent can, so models listed again do
    // not fill the agent's session list.
    let caps = init.pointer("/agentCapabilities/sessionCapabilities").unwrap_or(&Value::Null);
    if let (Some(method), Some(session)) = (["delete", "close"].into_iter().find(|m| caps.get(m).is_some_and(Value::is_object)), made.get("sessionId").and_then(Value::as_str)) {
        let _ = call(link, spec, &format!("session/{method}"), json!({ "sessionId": session }), Instant::now() + Duration::from_secs(3)).await;
    }
    Ok(read)
}

/// One request and its answer, outside a chat: what the agent asks meanwhile is declined.
async fn call(link: &mut Link, spec: &AgentSpec, method: &str, params: Value, deadline: Instant) -> anyhow::Result<Value> {
    let want = link.request(method, params);
    loop {
        match link.recv(Some(deadline)).await {
            Recv::Line(line) => match Msg::parse(&line) {
                Some(Msg::Request { method, id, .. }) => link.send(acp::method_not_found(id, &method)),
                Some(Msg::Response { id, value }) if id == want => {
                    if let Some(e) = acp::error_of(&value) {
                        if e["code"].as_i64() == Some(AUTH_REQUIRED) {
                            anyhow::bail!("{} is not signed in on the server; sign it in with `{}`", spec.name, spec.login);
                        }
                        anyhow::bail!("{}", acp::error_text(e));
                    }
                    return Ok(value.get("result").cloned().unwrap_or_default());
                }
                _ => {}
            },
            Recv::Closed => anyhow::bail!("{} ended before it answered", spec.name),
            Recv::Timeout => anyhow::bail!("{} did not answer {method} in time", spec.name),
        }
    }
}
