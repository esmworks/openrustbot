//! What the server asks Codex beside its chats, each by a process of its own that ends with the answer: the models it
//! offers, the limits of its plan, and one question to a model with one answer (`complete`).
//!
//! A question's words may hold anything a chat holds, so it goes to a model that can only answer: the thread is not
//! kept, it has no environment to act in (`environments`, which Codex takes only from a client that asked for its
//! experimental API), the tools that run commands, look at the web or start other agents are off, and no tool server is
//! given. A Codex that starts a step all the same is ended and gives no answer.

use super::spending::Totals;
use super::{CodexConfig, Process, end_process, error_text, spawn_process};
use crate::Usage;
use crate::complete::Completion;
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

/// A model Codex offers.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub efforts: Vec<String>,
}

/// The models Codex offers this login, from `model/list`, read by a process of its own in `scratch` (a folder the
/// caller removes afterwards).
pub async fn models(config: &CodexConfig, scratch: &Path) -> anyhow::Result<Vec<Model>> {
    let result = ask_once(config, scratch, "model/list", json!({ "includeHidden": false }), "list its models").await?;
    Ok(result
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = m["model"].as_str().or_else(|| m["id"].as_str())?.to_owned();
            Some(Model {
                name: m["displayName"].as_str().filter(|n| !n.is_empty()).unwrap_or(&id).to_owned(),
                is_default: m["isDefault"].as_bool().unwrap_or(false),
                efforts: m["supportedReasoningEfforts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|e| e["reasoningEffort"].as_str().or_else(|| e.as_str()).map(str::to_owned))
                    .collect(),
                id,
            })
        })
        .collect())
}

/// The result of one request to Codex, asked by a process of its own in `scratch` (a folder the caller removes
/// afterwards) that starts no thread, so no model runs. `what` says what it was asked, for the error when it is late.
pub(crate) async fn ask_once(config: &CodexConfig, scratch: &Path, method: &str, params: Value, what: &str) -> anyhow::Result<Value> {
    let mut aside = Aside::start(config, scratch)?;
    let read = tokio::time::timeout(Duration::from_secs(30), async {
        aside.begin(false).await?;
        aside.request(method, params).await
    })
    .await;
    aside.end().await;
    read.map_err(|_| crate::plan::Unread::Slow(format!("Codex did not {what} in time")))?
}

/// Asks a model once, with low effort when it takes one: `model` is Codex's id of it, its default when none. Runs in
/// `scratch`, an empty folder the caller removes. `system` and `user` both go over the process's input, so neither
/// shows on a command line.
pub async fn complete(config: &CodexConfig, scratch: &Path, model: Option<&str>, effort: Option<&str>, system: &str, user: &str, wait: Duration) -> anyhow::Result<Completion> {
    let mut aside = Aside::start(config, scratch)?;
    let answered = tokio::time::timeout(wait, async {
        aside.begin(true).await?;
        aside.answer(scratch, model, effort, system, user).await
    })
    .await;
    aside.end().await;
    answered.map_err(|_| anyhow::anyhow!("Codex did not answer in time"))?
}

/// A process with no chat, and the id of its last request.
struct Aside {
    config: CodexConfig,
    process: Process,
    id: u64,
}

impl Aside {
    fn start(config: &CodexConfig, scratch: &Path) -> anyhow::Result<Aside> {
        // Its folder is one inside the scratch folder, so the home with the login is not in it.
        let workdir = scratch.join("work");
        std::fs::create_dir_all(&workdir)?;
        // No command runs: no walls are needed.
        Ok(Aside { config: config.clone(), process: spawn_process(config, &scratch.join("codex-home"), &workdir, None, None)?, id: 0 })
    }

    /// The caller removes the home; a login Codex renewed in it goes back as the process ends, or it would be lost
    /// with it.
    async fn end(mut self) {
        end_process(&self.config, &mut self.process).await;
    }

    async fn begin(&mut self, experimental: bool) -> anyhow::Result<()> {
        let mut hello = json!({ "clientInfo": { "name": "openrustbot", "version": env!("CARGO_PKG_VERSION") } });
        if experimental {
            super::put(&mut hello, "capabilities", json!({ "experimentalApi": true }));
        }
        self.request("initialize", hello).await?;
        self.write(&json!({ "jsonrpc": "2.0", "method": "initialized" }));
        Ok(())
    }

    fn write(&self, v: &Value) {
        let _ = self.process.to_cli.send(v.to_string() + "\n");
    }

    fn send(&mut self, method: &str, params: Value) -> u64 {
        self.id += 1;
        self.write(&json!({ "jsonrpc": "2.0", "id": self.id, "method": method, "params": params }));
        self.id
    }

    async fn next(&mut self) -> anyhow::Result<Value> {
        loop {
            let line = self.process.lines.recv().await.ok_or_else(|| anyhow::anyhow!("Codex ended before it answered"))?;
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                return Ok(v);
            }
        }
    }

    /// Sends a request and reads up to its answer, passing over what Codex tells in between.
    async fn request(&mut self, method: &str, params: Value) -> anyhow::Result<Value> {
        let id = self.send(method, params);
        loop {
            let v = self.next().await?;
            if v.get("method").is_none() && v.get("id").and_then(Value::as_u64) == Some(id) {
                return result(&v);
            }
        }
    }

    async fn answer(&mut self, scratch: &Path, model: Option<&str>, effort: Option<&str>, system: &str, user: &str) -> anyhow::Result<Completion> {
        let opened = self.request("thread/start", thread(scratch, model, system)).await?;
        let thread = opened.pointer("/thread/id").and_then(Value::as_str).ok_or_else(|| anyhow::anyhow!("Codex opened a thread without an id"))?;
        let ran = opened.get("model").and_then(Value::as_str).or(model).unwrap_or("codex").to_owned();
        let mut turn = json!({ "threadId": thread, "input": [{ "type": "text", "text": user }] });
        if let Some(effort) = effort {
            super::put(&mut turn, "effort", json!(effort));
        }
        let asked = self.send("turn/start", turn);
        let (mut text, mut used) = (None, Totals::default());
        loop {
            let v = self.next().await?;
            let Some(method) = v.get("method").and_then(Value::as_str) else {
                if v.get("id").and_then(Value::as_u64) == Some(asked) {
                    result(&v)?;
                }
                continue;
            };
            // Only a step that wants leave asks the server anything, and nothing here may take one.
            anyhow::ensure!(v.get("id").is_none(), "Codex asked for leave to act ({method}) where it may only answer");
            let p = v.get("params").unwrap_or(&Value::Null);
            match method {
                "item/started" | "item/completed" => {
                    let kind = p.pointer("/item/type").and_then(Value::as_str).unwrap_or_default();
                    anyhow::ensure!(!STEPS.contains(&kind), "Codex started a step ({kind}) where it may only answer");
                    if method == "item/completed" && kind == "agentMessage" {
                        text = p.pointer("/item/text").and_then(Value::as_str).map(str::to_owned);
                    }
                }
                "thread/tokenUsage/updated" => used = Totals::of(p.pointer("/tokenUsage/total").unwrap_or(&Value::Null)),
                "turn/completed" => {
                    let status = p.pointer("/turn/status").and_then(Value::as_str).unwrap_or_default();
                    if status != "completed" {
                        anyhow::bail!("Codex gave no answer: {}", p.pointer("/turn/error").filter(|e| !e.is_null()).map_or(status.to_owned(), error_text));
                    }
                    let text = text.ok_or_else(|| anyhow::anyhow!("Codex ended without an answer"))?;
                    return Ok(Completion { text, usage: Usage { models: vec![used.on(ran)] } });
                }
                _ => {}
            }
        }
    }
}

/// One let go of before its end (who asked is gone, or the server stops) gives a renewed login back too: the one it
/// replaced is no longer taken, so every Codex bot would be signed out.
impl Drop for Aside {
    fn drop(&mut self) {
        // One that ended has no id, and its login went back then.
        let Some(pid) = self.process.child.id() else { return };
        crate::platform::kill_group(pid);
        // Waited for a moment, so a login is not read while it is being written.
        for _ in 0..50 {
            if !matches!(self.process.child.try_wait(), Ok(None)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        super::give_back_login(&self.config, &self.process);
    }
}

/// The items of a turn that do something beyond the model's own words.
const STEPS: &[&str] = &["commandExecution", "fileChange", "mcpToolCall", "dynamicToolCall", "collabAgentToolCall", "webSearch", "imageView", "imageGeneration"];

/// What a question's thread is opened with.
fn thread(scratch: &Path, model: Option<&str>, system: &str) -> Value {
    let mut params = json!({
        "cwd": scratch.join("work").display().to_string(),
        "ephemeral": true,
        "approvalPolicy": "never",
        "sandbox": "read-only",
        "baseInstructions": system,
        "environments": [],
        // The rest of what a model is offered by default is switched off too, as each tool's words are paid for.
        "config": {
            "web_search": "disabled",
            "agents.enabled": false,
            "skills.include_instructions": false,
            "features.shell_tool": false,
            "features.unified_exec": false,
            "features.view_image": false,
            "features.image_generation": false,
            "features.sleep_tool": false,
            "features.goals": false,
            "features.tool_suggest": false,
        },
    });
    if let Some(model) = model {
        super::put(&mut params, "model", json!(model));
    }
    params
}

/// The result of an answer, or the error it holds.
fn result(v: &Value) -> anyhow::Result<Value> {
    match v.get("error").filter(|e| !e.is_null()) {
        Some(e) => anyhow::bail!("{}", error_text(e)),
        None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
    }
}
