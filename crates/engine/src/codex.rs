//! The `codex` agent over its app-server protocol (`codex app-server`, JSON-RPC lines on standard input and
//! output), one process per chat, for people signed in to Codex with their ChatGPT account or an OpenAI key.
//!
//! **Home and login.** Each chat's process gets a Codex home of its own (`CODEX_HOME`) inside the chat's private
//! folder. The person's own `~/.codex` is never used as the home, because it holds their `config.toml` (servers,
//! hooks, overrides), their global `AGENTS.md` and their plugins, none of which may reach bots, and no `-c` switch
//! or thread parameter turns those off. Only the login comes from outside: `auth.json` in the home is a link to the
//! login home's (the server user's `~/.codex` unless configured), so there is one login and a token Codex renews
//! is renewed for everyone. Should Codex ever replace the link with a file of its own, that file holds the newest
//! token and is moved back over the login before the link is made again, so renewing in a bot's home does not sign
//! the person out of their own Codex. The home's `config.toml` is written by the server at every start: no
//! plugins, apps, browser or computer tools, no memories, no project-root search above the bot's folder (so a
//! `.git` and an `AGENTS.md` further up never apply), no history file, and the server's key kept out of the
//! commands a bot runs. The person's own skills (`~/.agents/skills`, found through `HOME`) are switched off in that
//! config when the process starts; the bot's own skills live in its folder and stay.
//!
//! **Tools without asking.** Threads run with the `workspace-write` sandbox on the bot's folder (network on) and
//! approval policy `never`: what fits in the sandbox runs, what would need leaving it is refused by Codex itself.
//! A chat that reaches the whole computer ([`crate::reach`]) runs with no sandbox, and the steps Codex asks about
//! (commands it does not know to be harmless, changes to files) are refused when they name the server's own data or
//! are never run. Commands Codex knows only read (`cat`, `ls`) run unasked, as they read anywhere in its sandbox too.
//! The server's MCP tools are approved in their server's configuration. Whatever still asks (a command that wants
//! out of the sandbox, a patch outside the folder, a permission grant, a question) is answered with a refusal,
//! since nobody is there to answer; the turn then goes on without it and never waits on a request.
//!
//! **Commands never run.** Where the container rather than Codex is the sandbox, a bot with full access would run
//! whatever it is told unseen, beside the server's own data. Its turns ask before every command Codex does not know to
//! be harmless, and the driver answers at once: yes, except to a command no access lets run (`safety::catastrophic`).
//!
//! **MCP and its key.** The server's tools (and the person's connections) are given in the thread's `config` as
//! HTTP servers whose bearer token Codex reads from the `ORB_MCP_KEY` environment variable of the process: the
//! key is neither on a command line nor in a file.
//!
//! Codex names a thread itself. The chat keeps that name in its private folder and resumes the thread with it in
//! the next process; a thread that is gone is started again.

use crate::{ChatSetup, Decision, End, Event, MCP_TOOL_TIMEOUT, ModelUsage, PASSED_ENV, PermissionRequest, Usage, answer_later, write_private};
use serde_json::{Value, json};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::process::Child;
use tokio::sync::mpsc;
use tokio::time::Instant;

/// How the server starts `codex`. Shared by every chat.
#[derive(Debug, Clone)]
pub struct CodexConfig {
    pub bin: PathBuf,
    /// Where the login is: a folder with Codex's `auth.json`. The server user's `~/.codex` when not set.
    pub login_home: Option<PathBuf>,
    /// When set, every line read from the agent and written to it is appended here as JSON
    /// (`{"dir":"in"|"out","line":…}`), for recording fixtures.
    pub transcript: Option<PathBuf>,
    /// Whether Codex holds a bot's commands in its own sandbox. On Linux that needs bubblewrap, which a container's
    /// default limits do not let run, and every command then fails; where something else is the boundary, as the
    /// container is in the Docker image, Codex is told the sandbox is outside it and runs commands as they are. A bot
    /// that may only look is then held by asking (and refusing) before every command Codex does not know to be harmless.
    pub own_sandbox: bool,
}

impl Default for CodexConfig {
    fn default() -> Self {
        CodexConfig { bin: "codex".into(), login_home: None, transcript: None, own_sandbox: true }
    }
}

impl CodexConfig {
    pub fn login_home(&self) -> PathBuf {
        self.login_home.clone().unwrap_or_else(|| crate::platform::home().unwrap_or_default().join(".codex"))
    }
}

/// The environment variable the MCP servers' bearer token is read from.
const KEY_VAR: &str = "ORB_MCP_KEY";

/// How long a new process may take to start and open its thread.
const SETUP_TIMEOUT: Duration = Duration::from_secs(60);

/// How long a turn that was asked to stop may take to end before the process is closed instead.
const STOP_TIMEOUT: Duration = Duration::from_secs(20);

/// Times a turn may sum up its history in a row without writing or taking a step before it is ended.
const COMPACTIONS_WITHOUT_PROGRESS: u32 = 3;

/// The home's `config.toml`: see the module comment.
const HOME_CONFIG: &str = r#"# Written by the server at every start; the person's own Codex settings do not apply to bots.
project_root_markers = []
check_for_update_on_startup = false

[history]
persistence = "none"

[features]
plugins = false
apps = false
browser_use = false
computer_use = false
memories = false

[shell_environment_policy]
inherit = "all"
exclude = ["ORB_*"]
"#;

/// Where a process is on its way to the first turn.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Initialize(u64),
    /// Reading the skills the person has of their own, to switch them off.
    Skills(u64),
    /// Switching them off: answers still to come.
    Switching(usize),
    /// `thread/resume` (with `resuming`) or `thread/start`.
    Thread { id: u64, resuming: bool },
    /// Turns can be sent; the id of the running turn's `turn/start`, until it is answered.
    Ready { start: Option<u64> },
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Deadline {
    Setup,
    Stop,
}

/// Token counts as Codex adds them up for a thread. Input includes what was read from and written to the cache.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Totals {
    input: u64,
    cached: u64,
    cache_write: u64,
    output: u64,
}

impl Totals {
    fn of(v: &Value) -> Totals {
        let n = |k: &str| v[k].as_u64().unwrap_or(0);
        Totals { input: n("inputTokens"), cached: n("cachedInputTokens"), cache_write: n("cacheWriteInputTokens"), output: n("outputTokens") }
    }

    fn since(self, before: Totals) -> Totals {
        Totals {
            input: self.input.saturating_sub(before.input),
            cached: self.cached.saturating_sub(before.cached),
            cache_write: self.cache_write.saturating_sub(before.cache_write),
            output: self.output.saturating_sub(before.output),
        }
    }
}

pub struct Codex {
    config: CodexConfig,
    setup: ChatSetup,
    pub(crate) process: Option<Process>,
    phase: Phase,
    deadline: Option<(Instant, Deadline)>,
    /// Codex's id of the chat's thread, once it is open.
    thread: Option<String>,
    /// The model the thread runs on, as Codex names it.
    model: Option<String>,
    next_id: u64,
    pub(crate) queue: VecDeque<Event>,
    running: bool,
    stop_requested: bool,
    /// The turn's text while the process gets ready for it.
    waiting: Option<String>,
    /// The running turn's id, once Codex names it, and whether a stop is to be sent when it does.
    turn: Option<String>,
    interrupt_due: bool,
    /// Tool items of the turn that began, so one that is only reported done is still shown.
    tools: HashSet<String>,
    /// Whether the turn wrote text, and whether the next text starts a paragraph (it follows a tool or opens
    /// another message).
    wrote: bool,
    separate_next: bool,
    /// The turn's own totals so far, and the totals before it: the last the thread had reached (its previous turn,
    /// or what Codex repeats when a thread is resumed).
    ours: Option<Totals>,
    before: Option<Totals>,
    carried: Option<Totals>,
    failure: Option<String>,
    /// The kind of trouble Codex named on the turn's error, which says it more surely than its words.
    named: Option<crate::trouble::Kind>,
    /// A retry of this turn was told; later ones are not.
    retry_told: bool,
    /// The turn's summed-up history was told.
    compaction_told: bool,
    tool_servers: crate::codex_tool_servers::ToolServers,
    /// Times the history was summed up since the turn last wrote or took a step, and which of Codex's two ways of
    /// telling it is counted (versions differ; one that tells both is counted once).
    compactions: (u32, Option<&'static str>),
    /// Why the turn was ended by the driver, which Codex then reports as interrupted.
    gave_up: Option<String>,
    /// The files a file change item names, by item, so its approval request can say which.
    edits: std::collections::HashMap<String, Vec<String>>,
    /// The chat's thread could not be resumed, so the one started in its place is told the recap with its first turn.
    lost: bool,
    /// The recent exchange, given by the server before a turn for a thread that may be lost.
    recap: Option<String>,
}

pub(crate) struct Process {
    child: Child,
    to_cli: mpsc::UnboundedSender<String>,
    pub(crate) lines: mpsc::Receiver<String>,
    stderr: Arc<Mutex<VecDeque<String>>>,
}

impl Codex {
    pub fn new(config: CodexConfig, setup: ChatSetup) -> Self {
        Codex {
            config,
            setup,
            process: None,
            phase: Phase::Ready { start: None },
            deadline: None,
            thread: None,
            model: None,
            next_id: 0,
            queue: VecDeque::new(),
            running: false,
            stop_requested: false,
            waiting: None,
            turn: None,
            interrupt_due: false,
            tools: HashSet::new(),
            wrote: false,
            separate_next: false,
            ours: None,
            before: None,
            carried: None,
            failure: None,
            named: None,
            retry_told: false,
            compaction_told: false,
            tool_servers: Default::default(),
            compactions: (0, None),
            gave_up: None,
            edits: Default::default(),
            lost: false,
            recap: None,
        }
    }

    /// Gives the recent exchange, for a thread started in place of a lost one.
    pub fn set_recap(&mut self, recap: Option<String>) {
        self.recap = recap;
    }

    pub fn is_open(&self) -> bool {
        self.process.is_some()
    }

    pub fn pid(&self) -> Option<u32> {
        self.process.as_ref().and_then(|p| p.child.id())
    }

    pub async fn start_turn(&mut self, text: &str) -> anyhow::Result<()> {
        anyhow::ensure!(!self.running, "a turn is already running");
        self.stop_requested = false;
        self.turn = None;
        self.interrupt_due = false;
        self.tools.clear();
        self.wrote = false;
        self.separate_next = false;
        self.ours = None;
        self.failure = None;
        self.named = None;
        self.retry_told = false;
        self.compaction_told = false;
        self.compactions = (0, None);
        self.gave_up = None;
        self.forget_exited();
        self.before = self.carried;
        if self.process.is_none() {
            self.process = Some(self.spawn()?);
            self.carried = None;
            self.before = None;
            self.deadline = Some((Instant::now() + SETUP_TIMEOUT, Deadline::Setup));
            let id = self.request(
                "initialize",
                json!({ "clientInfo": { "name": "openrustbot", "title": "OpenRustBot", "version": env!("CARGO_PKG_VERSION") }, "capabilities": { "experimentalApi": false } }),
            );
            self.phase = Phase::Initialize(id);
            self.waiting = Some(text.to_owned());
        } else {
            self.send_turn(text);
        }
        self.running = true;
        Ok(())
    }

    pub async fn next_event(&mut self) -> Option<Event> {
        loop {
            if let Some(event) = self.queue.pop_front() {
                if matches!(event, Event::Ended(_)) {
                    self.running = false;
                    self.waiting = None;
                    self.deadline = None;
                }
                return Some(event);
            }
            if !self.running {
                return std::future::pending().await;
            }
            let Some(process) = self.process.as_mut() else {
                self.queue.push_back(Event::Ended(End::Failed("The agent is not running.".into())));
                continue;
            };
            let line = match self.deadline {
                Some((at, kind)) => match tokio::time::timeout_at(at, process.lines.recv()).await {
                    Ok(line) => line,
                    Err(_) => {
                        match kind {
                            Deadline::Setup => self.fail_setup("Codex did not get ready in time.").await,
                            // The turn did not end after the stop: the process goes, and so does the turn.
                            Deadline::Stop => {
                                self.close_process().await;
                                let end = match self.gave_up.take() {
                                    Some(why) => End::Failed(why),
                                    None => End::Stopped,
                                };
                                self.queue.push_back(Event::Ended(end));
                            }
                        }
                        continue;
                    }
                },
                None => process.lines.recv().await,
            };
            match line {
                Some(line) => self.feed(&line).await,
                None => {
                    let Some(mut process) = self.process.take() else { continue };
                    self.phase = Phase::Ready { start: None };
                    self.carried = None;
                    let status = tokio::time::timeout(Duration::from_secs(5), process.child.wait()).await;
                    let tail: Vec<String> = process.stderr.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().cloned().collect();
                    tracing::warn!(?status, stderr = %crate::output::logged(&tail), "codex exited during a turn");
                    let signal = status.as_ref().ok().and_then(|s| s.as_ref().ok()).and_then(crate::output::signal_of);
                    let reason = crate::output::stopped_unexpectedly(&tail, signal);
                    self.queue.push_back(Event::Ended(if self.stop_requested { End::Stopped } else { End::Failed(reason) }));
                }
            }
        }
    }

    /// One line of output, in whatever phase the process is. Requests and notifications both carry a `method`;
    /// only a request carries an id of the server's own, which is echoed back as it came.
    pub(crate) async fn feed(&mut self, line: &str) {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            tracing::debug!(line, "codex printed a line that is not JSON");
            return;
        };
        match (v.get("method").and_then(Value::as_str), v.get("id")) {
            (Some(method), Some(id)) => self.answer(method, id.clone(), v.get("params").unwrap_or(&Value::Null)),
            (Some(method), None) => self.notification(method, v.get("params").unwrap_or(&Value::Null)),
            (None, Some(id)) => {
                let id = id.as_u64().unwrap_or(u64::MAX);
                self.response(id, &v).await;
            }
            (None, None) => {}
        }
    }

    /// A request of the agent's. Every one is answered, so no turn waits on it; what asks for leaving the sandbox
    /// or for a person is refused.
    fn answer(&mut self, method: &str, id: Value, params: &Value) {
        // A change in a folder the person keeps as it is goes no further, whoever would have let it through.
        if self.changes_locked(method, params) {
            tracing::info!(method, "codex asked to change a folder kept as it is; refused");
            self.send(json!({ "jsonrpc": "2.0", "id": id, "result": { "decision": "decline" } }));
            return;
        }
        // A chat that reaches the whole computer is still kept from the server's own data (`crate::reach`).
        if self.reaches_data(method, params) {
            tracing::info!(method, "codex asked to reach the server's own data; refused");
            self.send(json!({ "jsonrpc": "2.0", "id": id, "result": { "decision": "decline" } }));
            return;
        }
        if self.ask_gate(method, &id, params) {
            return;
        }
        let result = match method {
            "item/commandExecution/requestApproval" if self.floor_only() => {
                let command = params["command"].as_str().unwrap_or_default();
                if crate::safety::catastrophic(command) {
                    tracing::warn!(command, "refused a command that is never run");
                    Ok(json!({ "decision": "decline" }))
                } else {
                    Ok(json!({ "decision": "accept" }))
                }
            }
            "item/fileChange/requestApproval" if self.floor_only() => Ok(json!({ "decision": "accept" })),
            "item/commandExecution/requestApproval" => {
                tracing::info!(command = %params["command"], "codex asked to run a command outside its sandbox; refused");
                Ok(json!({ "decision": "decline" }))
            }
            "item/fileChange/requestApproval" => {
                tracing::info!(root = %params["grantRoot"], "codex asked to change files outside its folder; refused");
                Ok(json!({ "decision": "decline" }))
            }
            "item/permissions/requestApproval" => {
                tracing::info!(reason = %params["reason"], "codex asked for more permissions; refused");
                Ok(json!({ "permissions": {}, "scope": "turn" }))
            }
            // Codex's own question reaches no one here; each is answered with where to ask it so the person sees it.
            "item/tool/requestUserInput" => Ok(unasked_questions(params)),
            // A tool of the server's own asking whether it may run is answered yes; anything else a server asks
            // is a form for a person.
            "mcpServer/elicitation/request" => {
                let ours = params["serverName"].as_str().is_some_and(|s| self.server_names().iter().any(|n| n == s));
                let approval = params.pointer("/_meta/codex_approval_kind").and_then(Value::as_str) == Some("mcp_tool_call");
                Ok(json!({ "action": if ours && approval { "accept" } else { "decline" } }))
            }
            "item/tool/call" => Ok(json!({ "success": false, "errorMessage": "This chat has no client tools." })),
            "applyPatchApproval" | "execCommandApproval" => Ok(json!({ "decision": "denied" })),
            _ => Err(json!({ "code": -32601, "message": format!("method not found: {method}") })),
        };
        let reply = match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
        };
        self.send(reply);
    }

    /// With a gate, the requests that ask whether a step may run are its to decide, whenever it decides; the rest
    /// are answered below as without one. Whether this was one of them.
    /// Whether this bot's commands have nothing around them but the container or the whole computer and nobody to
    /// ask: full access, no sandbox of Codex's own or one that reaches everywhere. Its commands are asked about so the
    /// ones never run, and those naming the server's own data, can be refused (see the module).
    fn floor_only(&self) -> bool {
        (!self.config.own_sandbox || self.setup.whole_computer) && !self.setup.read_only && self.setup.permissions.is_none()
    }

    fn ask_gate(&mut self, method: &str, id: &Value, params: &Value) -> bool {
        let (Some(gate), Some(process)) = (&self.setup.permissions, &self.process) else { return false };
        // A bot that may only look, with no sandbox of Codex's own, is held only by these being refused: a person
        // must not be able to let a command or a change through.
        let step = matches!(method, "item/commandExecution/requestApproval" | "item/fileChange/requestApproval");
        if step && self.setup.read_only && !self.config.own_sandbox {
            return false;
        }
        let (request, accept): (PermissionRequest, fn(&Decision) -> Value) = match method {
            "item/commandExecution/requestApproval" => (
                PermissionRequest {
                    tool: "Bash".into(),
                    command: params["command"].as_str().map(str::to_owned),
                    input: json!({ "cwd": params["cwd"] }),
                    summary: params["reason"].as_str().map(str::to_owned),
                },
                |d| json!({ "decision": if *d == Decision::Allow { "accept" } else { "decline" } }),
            ),
            "item/fileChange/requestApproval" => {
                let files = params["itemId"].as_str().and_then(|i| self.edits.get(i)).cloned().unwrap_or_default();
                let summary = params["reason"].as_str().map(str::to_owned).or_else(|| params["grantRoot"].as_str().map(|r| format!("Write access to {r}")));
                (
                    PermissionRequest { tool: "Edit".into(), command: None, input: json!({ "paths": files }), summary },
                    |d| json!({ "decision": if *d == Decision::Allow { "accept" } else { "decline" } }),
                )
            }
            // One of the server's own tools is allowed as always; any other server's tool is the person's to allow.
            "mcpServer/elicitation/request" if params.pointer("/_meta/codex_approval_kind").and_then(Value::as_str) == Some("mcp_tool_call") => {
                let server = params["serverName"].as_str().unwrap_or("mcp");
                if self.server_names().iter().any(|n| n == server) && server == crate::MCP_SERVER_NAME {
                    return false;
                }
                let tool = params.pointer("/_meta/tool_name").and_then(Value::as_str).or_else(|| params.pointer("/_meta/tool").and_then(Value::as_str)).unwrap_or("tool");
                let summary = params.get("message").and_then(Value::as_str).or_else(|| params.pointer("/_meta/tool_title").and_then(Value::as_str)).map(str::to_owned);
                (
                    PermissionRequest { tool: format!("mcp__{server}__{tool}"), command: None, input: params.pointer("/_meta/tool_params").cloned().unwrap_or_default(), summary },
                    |d| json!({ "action": if *d == Decision::Allow { "accept" } else { "decline" } }),
                )
            }
            _ => return false,
        };
        let id = id.clone();
        answer_later(gate, request, process.to_cli.clone(), move |d| json!({ "jsonrpc": "2.0", "id": id, "result": accept(&d) }));
        true
    }

    /// Whether a step of a chat that reaches the whole computer would reach the server's own data: a change to a
    /// file there, or a command naming it.
    fn reaches_data(&self, method: &str, params: &Value) -> bool {
        let Some(data) = crate::reach::ServerData::of(&self.setup) else { return false };
        match method {
            "item/fileChange/requestApproval" => {
                let files = params["itemId"].as_str().and_then(|i| self.edits.get(i)).cloned().unwrap_or_default();
                let cwd = params["cwd"].as_str().map(std::path::PathBuf::from).unwrap_or_else(|| self.setup.workdir.clone());
                files.iter().map(|f| cwd.join(f)).chain(params["grantRoot"].as_str().map(std::path::PathBuf::from)).any(|f| data.closes(&f.display().to_string()))
            }
            "item/commandExecution/requestApproval" => data.closes_command(params["command"].as_str().unwrap_or_default()) || data.closes_input(&params["cwd"]),
            _ => false,
        }
    }

    fn changes_locked(&self, method: &str, params: &Value) -> bool {
        let locked = &self.setup.locked_dirs;
        if locked.is_empty() {
            return false;
        }
        let cwd = params["cwd"].as_str().map(std::path::PathBuf::from).unwrap_or_else(|| self.setup.workdir.clone());
        match method {
            "item/fileChange/requestApproval" => {
                let files = params["itemId"].as_str().and_then(|i| self.edits.get(i)).cloned().unwrap_or_default();
                crate::locked::file_change_reaches(&cwd, locked, &files, params["grantRoot"].as_str())
            }
            "item/commandExecution/requestApproval" => {
                let command = params["command"].to_string();
                locked.iter().any(|d| crate::locked::named_in(&cwd, d, &command))
            }
            _ => false,
        }
    }

    fn server_names(&self) -> Vec<String> {
        self.setup.mcp.iter().flat_map(|m| m.servers().into_iter().map(|(name, _)| name)).collect()
    }

    /// What the running turn reports. Events of other turns (Codex repeats the last usage of a thread when it is
    /// resumed) are not this turn's.
    fn notification(&mut self, method: &str, p: &Value) {
        // The login's limits, as they change while it works: a part of them at a time, the rest kept as last heard.
        if method == "account/rateLimits/updated" {
            let windows = crate::codex_plan::from_snapshot(&p["rateLimits"]);
            if !windows.is_empty() {
                self.queue.push_back(Event::Plan(windows));
            }
            return;
        }
        if !matches!(self.phase, Phase::Ready { .. }) {
            return;
        }
        if method == "thread/tokenUsage/updated" {
            if p["threadId"].as_str() != self.thread.as_deref() {
                return;
            }
            let total = Totals::of(p.pointer("/tokenUsage/total").unwrap_or(&Value::Null));
            if self.turn.is_some() && p["turnId"].as_str() == self.turn.as_deref() {
                self.ours = Some(total);
                // What the running turn has used so far, so a limit on one turn can stop it as it goes.
                if let Some(usage) = self.usage() {
                    self.queue.push_back(Event::Spent(usage));
                }
            } else if self.ours.is_none() {
                self.before = Some(total);
            }
            return;
        }
        if method == "error" {
            if p["turnId"].as_str() == self.turn.as_deref() && p["willRetry"].as_bool() == Some(false) {
                self.failure = Some(error_text(&p["error"]));
                self.named = named_trouble(p.pointer("/error/codexErrorInfo").unwrap_or(&Value::Null));
            } else if p["turnId"].as_str() == self.turn.as_deref() && p["willRetry"].as_bool() == Some(true) && !self.retry_told {
                self.retry_told = true;
                self.queue.push_back(Event::Notice(crate::Notice::Retrying { tries: None, reachable: true }));
            }
            return;
        }
        // Codex tells of a summed-up history both ways, by version; one line in the chat is enough.
        let compacted = if method == "thread/compacted" {
            Some("thread")
        } else if method == "item/completed" && p.pointer("/item/type").and_then(Value::as_str) == Some("contextCompaction") {
            Some("item")
        } else {
            None
        };
        if let Some(way) = compacted {
            if p["threadId"].as_str() == self.thread.as_deref() {
                if !self.compaction_told {
                    self.compaction_told = true;
                    self.queue.push_back(Event::Notice(crate::Notice::Compacted));
                }
                self.count_compaction(way);
            }
            return;
        }
        // Words or a step are progress: summing up again after them is no loop. Its reasoning and the summing up
        // itself are not.
        let step = method == "item/started" && !matches!(p.pointer("/item/type").and_then(Value::as_str), Some("reasoning" | "contextCompaction" | "userMessage") | None);
        if method == "item/agentMessage/delta" || step {
            self.compactions.0 = 0;
        }
        if method == "turn/started" {
            if self.turn.is_none() && p["threadId"].as_str() == self.thread.as_deref() {
                self.turn_known(p.pointer("/turn/id").and_then(Value::as_str));
            }
            return;
        }
        if method == "mcpServer/startupStatus/updated" {
            self.tool_servers.heard(p);
            return;
        }
        let turn = p["turnId"].as_str().or_else(|| p.pointer("/turn/id").and_then(Value::as_str));
        if !self.running || self.turn.is_none() || turn != self.turn.as_deref() {
            return;
        }
        if let Some(told) = self.tool_servers.take() {
            self.queue.push_back(told);
        }
        match method {
            "item/agentMessage/delta" => {
                let Some(text) = p["delta"].as_str().filter(|t| !t.is_empty()) else { return };
                let text = if self.separate_next && self.wrote { format!("\n\n{text}") } else { text.to_owned() };
                self.separate_next = false;
                self.wrote = true;
                self.queue.push_back(Event::Text(text));
            }
            "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => {
                if let Some(text) = p["delta"].as_str().filter(|t| !t.is_empty()) {
                    self.queue.push_back(Event::Thought(text.to_owned()));
                }
            }
            "item/reasoning/summaryPartAdded" => {
                if p["summaryIndex"].as_i64().unwrap_or(0) > 0 {
                    self.queue.push_back(Event::Thought("\n\n".into()));
                }
            }
            "item/started" => self.item(&p["item"], false),
            "item/completed" => self.item(&p["item"], true),
            "turn/completed" => self.completed(&p["turn"]),
            _ => {}
        }
    }

    fn item(&mut self, item: &Value, done: bool) {
        let kind = item["type"].as_str().unwrap_or("");
        let id = item["id"].as_str().unwrap_or_default().to_owned();
        if kind == "agentMessage" {
            // A message after tools, or after another message, is a paragraph of its own.
            if !done {
                self.separate_next = true;
            }
            return;
        }
        if kind == "fileChange" && !done {
            let files = item["changes"].as_array().into_iter().flatten().filter_map(|c| c["path"].as_str()).map(str::to_owned).collect();
            self.edits.insert(id.clone(), files);
        }
        let name = match kind {
            "commandExecution" => "bash".to_owned(),
            "fileChange" => "edit".to_owned(),
            "webSearch" => "websearch".to_owned(),
            "imageView" => "read".to_owned(),
            "mcpToolCall" => format!("mcp__{}__{}", item["server"].as_str().unwrap_or("mcp"), item["tool"].as_str().unwrap_or("tool")),
            "dynamicToolCall" => item["tool"].as_str().unwrap_or("tool").to_owned(),
            "collabAgentToolCall" => "agent".to_owned(),
            _ => return,
        };
        if self.tools.insert(id.clone()) {
            self.separate_next = true;
            self.queue.push_back(Event::ToolStarted { id: id.clone(), name });
            if kind == "commandExecution" {
                let command = item["command"].as_str().unwrap_or_default();
                for (skill, path) in crate::skill_loads::in_command(command) {
                    self.queue.push_back(Event::SkillLoaded { skill, path: Some(path) });
                }
            }
        }
        if done {
            let failed = matches!(item["status"].as_str(), Some("failed" | "declined"));
            if failed && let Some(error) = crate::step_error::of_codex_item(item) {
                self.queue.push_back(Event::ToolError { id: id.clone(), error });
            }
            self.queue.push_back(Event::ToolEnded { id, failed });
        }
    }

    /// Notes that the history was summed up; a turn that keeps doing so without getting any further is ended, as
    /// each time leaves it no room to go on and it would loop until its time runs out.
    fn count_compaction(&mut self, way: &'static str) {
        if *self.compactions.1.get_or_insert(way) != way || self.gave_up.is_some() {
            return;
        }
        self.compactions.0 += 1;
        if self.compactions.0 >= COMPACTIONS_WITHOUT_PROGRESS {
            tracing::warn!(times = self.compactions.0, "codex keeps summing up its history without getting further; ending the turn");
            self.gave_up = Some(format!(
                "The agent summed up its conversation {} times without getting any further, so the turn was stopped. Send a message to carry on, or start a new chat if it happens again.",
                self.compactions.0
            ));
            self.deadline = Some((Instant::now() + STOP_TIMEOUT, Deadline::Stop));
            self.send_interrupt();
        }
    }

    /// The turn's end: its usage, then how it ended.
    fn completed(&mut self, turn: &Value) {
        let end = match turn["status"].as_str() {
            _ if self.gave_up.is_some() => End::Failed(self.gave_up.take().unwrap_or_default()),
            Some("interrupted") => End::Stopped,
            Some("failed") => {
                let named = named_trouble(turn.pointer("/error/codexErrorInfo").unwrap_or(&Value::Null)).or(self.named.take());
                let why = match turn["error"].as_object() {
                    Some(_) => error_text(&turn["error"]),
                    None => self.failure.take().unwrap_or_else(|| "The turn failed.".into()),
                };
                if let Some(kind) = named {
                    self.queue.push_back(Event::Trouble(crate::trouble::Trouble { kind, ..crate::trouble::classify(&why) }));
                }
                End::Failed(why)
            }
            _ if self.stop_requested => End::Stopped,
            _ => End::Done,
        };
        if let Some(usage) = self.usage() {
            self.queue.push_back(Event::Usage(usage));
        }
        self.carried = self.ours.or(self.carried);
        self.phase = Phase::Ready { start: None };
        self.deadline = None;
        self.queue.push_back(Event::Ended(end));
    }

    /// The turn's tokens: what the thread's totals rose by. Codex counts cached input inside `inputTokens`; here it
    /// is taken out, so the four counts do not overlap, as the other engines report them. Reasoning tokens are not
    /// added to the output: they are taken to be part of it.
    fn usage(&self) -> Option<Usage> {
        let now = self.ours?;
        let t = now.since(self.before.unwrap_or_default());
        let m = ModelUsage {
            model: self.setup.model.clone().filter(|m| !m.trim().is_empty()).or_else(|| self.model.clone()).unwrap_or_default(),
            input_tokens: t.input.saturating_sub(t.cached + t.cache_write),
            output_tokens: t.output,
            cache_read_tokens: t.cached,
            cache_write_tokens: t.cache_write,
            cost_usd: None,
        };
        (!m.is_empty()).then(|| Usage { models: vec![m] })
    }

    async fn response(&mut self, id: u64, v: &Value) {
        let error = v.get("error").filter(|e| !e.is_null());
        match self.phase {
            Phase::Initialize(want) if want == id => {
                if let Some(e) = error {
                    return self.fail_setup(&format!("Codex did not start: {}", error_text(e))).await;
                }
                self.send(json!({ "jsonrpc": "2.0", "method": "initialized" }));
                let next = self.request("skills/list", json!({ "cwds": [self.setup.workdir.display().to_string()], "forceReload": true }));
                self.phase = Phase::Skills(next);
            }
            Phase::Skills(want) if want == id => {
                let paths: Vec<String> = v.pointer("/result/data")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .flat_map(|d| d["skills"].as_array().into_iter().flatten())
                    .filter(|s| s["scope"].as_str() == Some("user") && s["enabled"].as_bool() != Some(false))
                    .filter_map(|s| s["path"].as_str().map(str::to_owned))
                    .collect();
                if let Some(e) = error {
                    tracing::warn!("cannot list codex's skills: {}", error_text(e));
                }
                if paths.is_empty() {
                    return self.open_thread();
                }
                for path in &paths {
                    self.request("skills/config/write", json!({ "path": path, "enabled": false }));
                }
                self.phase = Phase::Switching(paths.len());
            }
            Phase::Switching(left) => {
                if let Some(e) = error {
                    tracing::warn!("cannot switch off a skill: {}", error_text(e));
                }
                if left <= 1 {
                    self.open_thread();
                } else {
                    self.phase = Phase::Switching(left - 1);
                }
            }
            Phase::Thread { id: want, resuming } if want == id => {
                match error {
                    // The thread is gone (its files were removed): the chat starts a new one.
                    Some(e) if resuming && thread_gone(e) => {
                        tracing::info!("codex has no thread to resume ({}); starting a new one", error_text(e));
                        self.lost = true;
                        self.forget_thread();
                        return self.open_thread();
                    }
                    // Any other trouble may pass: the thread is kept for the next turn, as a new one would start
                    // without anything the chat said to Codex before.
                    Some(e) if resuming => return self.fail_setup(&format!("Codex could not open the chat's thread: {}", error_text(e))).await,
                    Some(e) => return self.fail_setup(&format!("Codex could not open the chat's thread: {}", error_text(e))).await,
                    None => {}
                }
                let Some(thread) = v.pointer("/result/thread/id").and_then(Value::as_str) else {
                    return self.fail_setup("Codex opened a thread without an id.").await;
                };
                self.model = v.pointer("/result/model").and_then(Value::as_str).map(str::to_owned);
                if (!resuming || self.thread.as_deref() != Some(thread)) && let Err(e) = self.keep_thread(thread) {
                    tracing::warn!("cannot keep the codex thread's id: {e}");
                }
                self.thread = Some(thread.to_owned());
                self.ready();
            }
            Phase::Ready { start: Some(want) } if want == id => {
                if let Some(e) = error {
                    self.phase = Phase::Ready { start: None };
                    self.queue.push_back(Event::Ended(End::Failed(error_text(e))));
                    return;
                }
                self.phase = Phase::Ready { start: None };
                if self.turn.is_none() {
                    self.turn_known(v.pointer("/result/turn/id").and_then(Value::as_str));
                }
            }
            _ => {}
        }
    }

    /// The running turn has its id: a stop asked for before is sent now.
    fn turn_known(&mut self, id: Option<&str>) {
        let Some(id) = id else { return };
        self.turn = Some(id.to_owned());
        if self.interrupt_due {
            self.interrupt_due = false;
            self.send_interrupt();
        }
    }

    fn send_interrupt(&mut self) {
        if let (Some(thread), Some(turn)) = (self.thread.clone(), self.turn.clone()) {
            self.request("turn/interrupt", json!({ "threadId": thread, "turnId": turn }));
        }
    }

    /// The thread is open: the turn waiting for it is sent.
    fn ready(&mut self) {
        self.deadline = None;
        self.phase = Phase::Ready { start: None };
        if self.stop_requested {
            self.queue.push_back(Event::Ended(End::Stopped));
        } else if let Some(text) = self.waiting.take() {
            self.send_turn(&text);
        }
    }

    /// Resumes the chat's thread when it has one, otherwise starts it. Either way with the bot's instructions and
    /// the server's tools, which a resumed thread does not keep.
    fn open_thread(&mut self) {
        let cwd = self.setup.workdir.display().to_string();
        let roots: Vec<String> = self.setup.extra_dirs.iter().map(|d| d.display().to_string()).collect();
        for dir in &self.setup.extra_dirs {
            if let Err(e) = std::fs::create_dir_all(dir) {
                tracing::warn!(dir = %dir.display(), "cannot make a folder for the agent: {e}");
            }
        }
        let mut mcp = serde_json::Map::new();
        for (name, url) in self.setup.mcp.iter().flat_map(|m| m.servers()) {
            let own = name == crate::MCP_SERVER_NAME;
            mcp.insert(
                name,
                json!({
                    "url": url,
                    "bearer_token_env_var": KEY_VAR,
                    "tool_timeout_sec": MCP_TOOL_TIMEOUT.as_secs(),
                    "startup_timeout_sec": 30,
                    // The bot's own tools run without asking, as in the other engines; with a gate the tools of the
                    // person's connections ask it.
                    "default_tools_approval_mode": if self.setup.permissions.is_some() && !own { "prompt" } else { "approve" },
                }),
            );
        }
        let mut params = json!({
            "cwd": cwd,
            // With a gate every step that is not known to be harmless is asked about (`untrusted`); without one nothing
            // is, and what would need leaving the sandbox is refused.
            "approvalPolicy": if self.setup.permissions.is_some() { "untrusted" } else { "never" },
            // An agent that may only look cannot write even where the gate is not asked (a command Codex trusts).
            "sandbox": if self.setup.read_only { "read-only" } else if self.setup.whole_computer && self.config.own_sandbox { "danger-full-access" } else { "workspace-write" },
            // The folders beside the working one are written in like it.
            "config": { "mcp_servers": mcp, "sandbox_workspace_write": { "network_access": true, "writable_roots": roots } },
        });
        if let Some(text) = self.setup.instructions.as_deref().filter(|t| !t.trim().is_empty()) {
            put(&mut params, "developerInstructions", json!(text));
        }
        if let Some(model) = self.setup.model.as_deref().filter(|m| !m.trim().is_empty()) {
            put(&mut params, "model", json!(model));
        }
        match self.thread.clone().or_else(|| self.kept_thread()) {
            Some(thread) => {
                self.thread = Some(thread.clone());
                put(&mut params, "threadId", json!(thread));
                // Only the thread, not its turns: they are not needed and Codex deprecates sending them.
                put(&mut params, "excludeTurns", json!(true));
                let id = self.request("thread/resume", params);
                self.phase = Phase::Thread { id, resuming: true };
            }
            None => {
                let id = self.request("thread/start", params);
                self.phase = Phase::Thread { id, resuming: false };
            }
        }
    }

    /// Where the chat keeps Codex's id of its thread, next to the server's id of the session it stands for: a chat
    /// started over gets a new server id, and so a new thread.
    fn thread_file(&self) -> PathBuf {
        self.setup.private_dir.join("codex-thread")
    }

    fn kept_thread(&self) -> Option<String> {
        let text = std::fs::read_to_string(self.thread_file()).ok()?;
        let (ours, theirs) = text.trim().split_once(' ')?;
        (ours == self.setup.session_id && !theirs.is_empty()).then(|| theirs.to_owned())
    }

    fn keep_thread(&self, thread: &str) -> std::io::Result<()> {
        write_private(&self.thread_file(), &format!("{} {thread}\n", self.setup.session_id))
    }

    fn forget_thread(&mut self) {
        self.thread = None;
        self.carried = None;
        let _ = std::fs::remove_file(self.thread_file());
    }

    /// The process could not get ready: it is closed and the turn fails.
    async fn fail_setup(&mut self, why: &str) {
        tracing::warn!("codex setup failed: {why}");
        self.close_process().await;
        self.queue.push_back(Event::Ended(End::Failed(why.into())));
    }

    /// Lets go of a process that ended between turns, so the turn starts a new one instead of writing to one that
    /// is gone. Nothing reads the process's output while no turn runs, so its end is seen only here.
    fn forget_exited(&mut self) {
        let Some(process) = self.process.as_mut() else { return };
        let Ok(Some(status)) = process.child.try_wait() else { return };
        let tail: Vec<String> = process.stderr.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().cloned().collect();
        tracing::warn!(?status, stderr = %crate::output::logged(&tail), "codex exited between turns; starting it again");
        self.process = None;
        self.phase = Phase::Ready { start: None };
        self.carried = None;
    }

    pub async fn stop(&mut self) -> anyhow::Result<()> {
        if !self.running {
            return Ok(());
        }
        self.stop_requested = true;
        match self.phase {
            Phase::Ready { .. } if self.waiting.is_none() => {
                // The process is given a while to end the turn itself; after it, it is closed.
                self.deadline = Some((Instant::now() + STOP_TIMEOUT, Deadline::Stop));
                if self.turn.is_some() {
                    self.send_interrupt();
                } else {
                    self.interrupt_due = true;
                }
            }
            _ => {
                // Still getting ready: the turn was never sent. The half-set-up process is not kept.
                self.close_process().await;
                self.queue.push_back(Event::Ended(End::Stopped));
            }
        }
        Ok(())
    }

    pub async fn close(&mut self) {
        self.close_process().await;
        if self.running {
            self.running = false;
            self.waiting = None;
            self.queue.clear();
        }
    }

    async fn close_process(&mut self) {
        self.phase = Phase::Ready { start: None };
        self.deadline = None;
        self.carried = None;
        let Some(mut process) = self.process.take() else { return };
        end_process(&mut process).await;
    }

    fn send_turn(&mut self, text: &str) {
        let Some(thread) = self.thread.clone() else {
            self.queue.push_back(Event::Ended(End::Failed("The agent has no thread.".into())));
            return;
        };
        // A thread started in place of a lost one has none of the chat: it is told it first.
        let said = match (std::mem::take(&mut self.lost), self.recap.take()) {
            (true, Some(recap)) => crate::handoff_text(&recap, text),
            _ => text.to_owned(),
        };
        let mut input = vec![json!({ "type": "text", "text": said })];
        // The pictures sent with the message, for the model to see, not only to open.
        for picture in crate::pictures::in_text(text, &self.setup.workdir) {
            if crate::pictures::givable(&picture) {
                input.push(json!({ "type": "localImage", "path": picture.path }));
            }
        }
        let mut params = json!({ "threadId": thread, "input": input });
        if let Some(effort) = self.setup.effort.as_deref().filter(|e| !e.is_empty()) {
            put(&mut params, "effort", json!(effort));
        }
        // Only a turn can be told the sandbox is outside Codex; the thread starts in its own.
        if !self.config.own_sandbox {
            put(&mut params, "sandboxPolicy", json!({ "type": "externalSandbox", "networkAccess": "enabled" }));
            if self.setup.read_only || self.floor_only() {
                put(&mut params, "approvalPolicy", json!("untrusted"));
            }
        } else if self.setup.whole_computer {
            // The whole computer: no sandbox, and each command not known to be harmless is asked about as above.
            put(&mut params, "sandboxPolicy", json!({ "type": "dangerFullAccess" }));
            if self.floor_only() {
                put(&mut params, "approvalPolicy", json!("untrusted"));
            }
        }
        let id = self.request("turn/start", params);
        self.phase = Phase::Ready { start: Some(id) };
    }

    fn request(&mut self, method: &str, params: Value) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        id
    }

    fn send(&mut self, value: Value) {
        if let Some(p) = &self.process {
            let _ = p.to_cli.send(value.to_string() + "\n");
        }
    }

    fn spawn(&self) -> anyhow::Result<Process> {
        let home = self.setup.private_dir.join("codex-home");
        std::fs::create_dir_all(&self.setup.workdir)?;
        spawn_process(&self.config, &home, &self.setup.workdir, self.setup.mcp.as_ref().map(|m| m.key.as_str()))
    }
}

/// Makes the home a bot's Codex runs in: the server's config, no global instructions, and the login.
fn prepare_home(config: &CodexConfig, home: &Path) -> anyhow::Result<()> {
    let login = config.login_home().join("auth.json");
    anyhow::ensure!(
        login.exists(),
        "Codex is not signed in: sign it in to ChatGPT in the desktop app's Settings > Subscriptions (the server has no {}).",
        login.display()
    );
    write_private(&home.join("config.toml"), HOME_CONFIG)?;
    // Found before anything of the person's, and empty, so no global instructions apply.
    write_private(&home.join("AGENTS.md"), "")?;
    if keep_renewed_login(config, home)? {
        return Ok(());
    }
    let link = home.join("auth.json");
    if let Err(e) = crate::platform::symlink(&login, &link) {
        // Windows makes links only for an administrator or in developer mode; a copy is put back the same way.
        if !cfg!(windows) {
            return Err(e.into());
        }
        std::fs::copy(&login, &link)?;
    }
    Ok(())
}

/// Puts the login back in place when Codex replaced the home's link to it with a file of its own, and leaves the
/// home without one; whether the link is there and right.
fn keep_renewed_login(config: &CodexConfig, home: &Path) -> anyhow::Result<bool> {
    let login = config.login_home().join("auth.json");
    let link = home.join("auth.json");
    if let Ok(meta) = std::fs::symlink_metadata(&link) {
        if meta.file_type().is_symlink() {
            if std::fs::read_link(&link).ok().as_deref() == Some(login.as_path()) {
                return Ok(true);
            }
        } else if newer(&link, &login) {
            // Codex replaced the link with a file when it renewed the token: that file is the newest login. One left
            // in a chat not opened for a while is older than a login made since, and is only dropped.
            tracing::warn!("codex replaced the login link; moving its login back");
            let temp = login.with_extension("json.tmp");
            std::fs::copy(&link, &temp)?;
            crate::platform::set_mode(&temp, 0o600)?;
            std::fs::rename(&temp, &login)?;
        }
        std::fs::remove_file(&link)?;
    }
    Ok(false)
}

/// Whether `a` was written after `b`.
fn newer(a: &Path, b: &Path) -> bool {
    let at = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    matches!((at(a), at(b)), (Some(a), Some(b)) if a > b)
}

/// Starts `codex app-server` with the given home and working folder. The key, when given, is the only secret the
/// process is given, in its environment.
fn spawn_process(config: &CodexConfig, home: &Path, workdir: &Path, key: Option<&str>) -> anyhow::Result<Process> {
    prepare_home(config, home)?;
    let mut cmd = crate::platform::command(config.bin.as_ref());
    cmd.env_clear();
    for name in PASSED_ENV {
        if let Some(v) = std::env::var_os(name) {
            cmd.env(name, v);
        }
    }
    cmd.env("CODEX_HOME", home);
    if let Some(key) = key {
        cmd.env(KEY_VAR, key);
    }
    cmd.arg("app-server")
        .current_dir(workdir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    crate::platform::own_group(&mut cmd);
    let mut child = crate::start(&mut cmd, &config.bin)?;
    tracing::info!(pid = child.id(), "codex started");

    let record = Recorder::open(config.transcript.as_deref());
    let mut stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("the Codex process has no piped stdin"))?;
    let (to_cli, mut from_driver) = mpsc::unbounded_channel::<String>();
    let rec = record.clone();
    tokio::spawn(async move {
        while let Some(line) = from_driver.recv().await {
            rec.write("in", line.trim_end());
            if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                break;
            }
        }
    });
    let (line_tx, lines) = mpsc::channel(1024);
    let stdout = child.stdout.take().ok_or_else(|| anyhow::anyhow!("the Codex process has no piped stdout"))?;
    tokio::spawn(async move {
        let mut reader = BufReader::new(stdout);
        let mut buf = Vec::new();
        while let Some(line) = crate::output::next_line(&mut reader, &mut buf).await {
            record.write("out", &line);
            if line_tx.send(line).await.is_err() {
                break;
            }
        }
    });
    let stderr = Arc::new(Mutex::new(VecDeque::new()));
    let tail = stderr.clone();
    let err = child.stderr.take().ok_or_else(|| anyhow::anyhow!("the Codex process has no piped stderr"))?;
    tokio::spawn(async move {
        let mut reader = BufReader::new(err);
        let mut buf = Vec::new();
        while let Some(line) = crate::output::next_line(&mut reader, &mut buf).await {
            let mut t = tail.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if t.len() == 20 {
                t.pop_front();
            }
            t.push_back(line);
        }
    });
    Ok(Process { child, to_cli, lines, stderr })
}

/// Closes a process: its input first, then its process group, which also ends the commands it started.
async fn end_process(process: &mut Process) {
    process.to_cli = mpsc::unbounded_channel().0;
    crate::platform::close_led(&mut process.child).await;
}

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
    std::fs::create_dir_all(scratch)?;
    let mut process = spawn_process(config, &scratch.join("codex-home"), scratch, None)?;
    let read = tokio::time::timeout(Duration::from_secs(30), async {
        let send = |process: &Process, id: u64, method: &str, params: Value| {
            let _ = process.to_cli.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string() + "\n");
        };
        send(&process, 1, "initialize", json!({ "clientInfo": { "name": "openrustbot", "version": env!("CARGO_PKG_VERSION") } }));
        loop {
            let line = process.lines.recv().await.ok_or_else(|| anyhow::anyhow!("Codex ended before it answered"))?;
            let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
            if v.get("method").is_some() {
                continue;
            }
            if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
                anyhow::bail!("{}", error_text(e));
            }
            match v.get("id").and_then(Value::as_u64) {
                Some(1) => {
                    let _ = process.to_cli.send(json!({ "jsonrpc": "2.0", "method": "initialized" }).to_string() + "\n");
                    send(&process, 2, method, params.clone());
                }
                Some(2) => return Ok(v.get("result").cloned().unwrap_or(Value::Null)),
                _ => {}
            }
        }
    })
    .await;
    end_process(&mut process).await;
    // The caller removes this home; a login Codex renewed in it goes back first, or it would be lost with it.
    if let Err(e) = keep_renewed_login(config, &scratch.join("codex-home")) {
        tracing::warn!("cannot keep Codex's renewed login: {e:#}");
    }
    read.map_err(|_| anyhow::anyhow!("Codex did not {what} in time"))?
}

/// The kind of trouble a turn error's `codexErrorInfo` names: a name, or an object holding one with its details.
fn named_trouble(info: &Value) -> Option<crate::trouble::Kind> {
    use crate::trouble::Kind;
    let name = info.as_str().or_else(|| info.as_object().and_then(|o| o.keys().next()).map(String::as_str))?;
    Some(match name {
        "usageLimitExceeded" => Kind::Limit,
        "unauthorized" => Kind::Auth,
        "serverOverloaded" | "internalServerError" => Kind::Overloaded,
        _ => return None,
    })
}

/// A JSON-RPC error or a turn's error in words: its details when Codex gives them.
/// Whether Codex's answer to resuming a thread says it has no such thread: none kept under that id, or an id it cannot
/// read. Both come with the code of any bad request, so the words tell them.
fn thread_gone(e: &Value) -> bool {
    let message = e["message"].as_str().unwrap_or_default();
    message.starts_with("no rollout found") || message.starts_with("invalid session id")
}

fn error_text(e: &Value) -> String {
    let message = e["message"].as_str().unwrap_or("error");
    match e["additionalDetails"].as_str().filter(|d| !d.is_empty()) {
        Some(details) => format!("{message}: {details}"),
        None => message.to_owned(),
    }
}

/// Appends the lines of an agent conversation to a file, for fixtures.
#[derive(Clone)]
struct Recorder(Option<Arc<Mutex<std::fs::File>>>);

impl Recorder {
    fn open(path: Option<&Path>) -> Self {
        let file = path.and_then(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).ok());
        Recorder(file.map(|f| Arc::new(Mutex::new(f))))
    }

    fn write(&self, dir: &str, line: &str) {
        if let Some(f) = &self.0 {
            let entry = json!({ "dir": dir, "line": serde_json::from_str::<Value>(line).unwrap_or_else(|_| Value::String(line.into())) });
            let _ = std::io::Write::write_all(&mut *f.lock().unwrap_or_else(std::sync::PoisonError::into_inner), format!("{entry}\n").as_bytes());
        }
    }
}

/// Sets one field of request params, which are always built as an object.
fn put(params: &mut Value, key: &str, value: Value) {
    if let Some(fields) = params.as_object_mut() {
        fields.insert(key.to_owned(), value);
    }
}


/// What a question Codex asks through its own tool is answered with: no one sees it here, so the answer says where to
/// ask instead, the server's `ask_user` tool, which shows it to the person, or the answer itself.
const UNASKED: &str = "No one sees this question here. Ask it with the ask_user tool of openrustbot if you have it, which shows it \
to the person; otherwise ask it in your answer, or decide yourself and say what you chose.";

fn unasked_questions(params: &Value) -> Value {
    let answers: serde_json::Map<String, Value> = params
        .get("questions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|q| q.get("id").and_then(Value::as_str))
        .map(|id| (id.to_owned(), json!({ "answers": [UNASKED] })))
        .collect();
    json!({ "answers": answers })
}

#[cfg(test)]
mod tests {
    #[test]
    fn codex_s_own_questions_are_each_told_where_to_ask_instead() {
        let params = json!({ "isBlocking": true, "itemId": "i", "threadId": "t", "turnId": "u",
            "questions": [{ "id": "q1", "header": "H", "question": "Which?" }, { "id": "q2", "header": "H", "question": "Why?" }] });
        let answer = super::unasked_questions(&params);
        assert_eq!(answer["answers"]["q1"]["answers"][0], super::UNASKED);
        assert_eq!(answer["answers"].as_object().unwrap().len(), 2);
        assert_eq!(super::unasked_questions(&json!({})), json!({ "answers": {} }));
    }

    use super::*;

    #[test]
    fn a_renewed_login_goes_back_only_when_it_is_newer() {
        let dir = std::env::temp_dir().join(format!("codex-login-{}", std::process::id()));
        let (login_dir, home) = (dir.join("login"), dir.join("home"));
        std::fs::create_dir_all(&login_dir).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        let config = CodexConfig { login_home: Some(login_dir.clone()), ..Default::default() };
        let login = login_dir.join("auth.json");
        let set = |path: &Path, text: &str, secs: u64| {
            std::fs::write(path, text).unwrap();
            let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs);
            std::fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
        };

        // A file left in a chat's home from before the person signed in again is dropped.
        set(&login, "signed in again", 2_000_000_000);
        set(&home.join("auth.json"), "old", 1_000_000_000);
        prepare_home(&config, &home).unwrap();
        assert_eq!(std::fs::read_to_string(&login).unwrap(), "signed in again");
        assert!(std::fs::symlink_metadata(home.join("auth.json")).unwrap().file_type().is_symlink());

        // One Codex renewed since is the login now.
        std::fs::remove_file(home.join("auth.json")).unwrap();
        set(&home.join("auth.json"), "renewed", 2_100_000_000);
        prepare_home(&config, &home).unwrap();
        assert_eq!(std::fs::read_to_string(&login).unwrap(), "renewed");
        assert!(std::fs::symlink_metadata(home.join("auth.json")).unwrap().file_type().is_symlink());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_turn_is_charged_what_the_thread_total_rose_by_and_cached_input_is_taken_out() {
        let mut c = Codex::new(CodexConfig::default(), ChatSetup { model: Some("gpt-x".into()), ..Default::default() });
        c.phase = Phase::Ready { start: None };
        c.thread = Some("t".into());
        c.running = true;
        let usage = |turn: &str, input: u64, cached: u64, output: u64| {
            json!({ "threadId": "t", "turnId": turn, "tokenUsage": { "total": { "inputTokens": input, "cachedInputTokens": cached, "cacheWriteInputTokens": 0, "outputTokens": output, "totalTokens": input + output, "reasoningOutputTokens": 0 } } })
        };
        // A resumed thread repeats its last usage, under the turn that made it, before this turn has an id.
        c.notification("thread/tokenUsage/updated", &usage("old", 13728, 10368, 5));
        c.turn_known(Some("new"));
        c.notification("thread/tokenUsage/updated", &usage("new", 27474, 20736, 10));
        let m = &c.usage().unwrap().models[0];
        assert_eq!(m.model, "gpt-x");
        assert_eq!((m.input_tokens, m.output_tokens, m.cache_read_tokens, m.cache_write_tokens), (3_378, 5, 10_368, 0));
    }

    /// The lines Codex 0.174 sent for a turn in a resumed thread, as recorded: the previous turn's usage repeated
    /// before the turn is answered, `idle` before `turn/completed`, answers without a `jsonrpc` field.
    #[tokio::test]
    async fn a_recorded_turn_of_a_resumed_thread_gives_its_text_and_its_own_usage() {
        let mut c = Codex::new(CodexConfig::default(), ChatSetup::default());
        c.thread = Some("01a2470e-596c-7801-a41e-d518da63482c".into());
        c.running = true;
        c.phase = Phase::Ready { start: Some(3) };
        for line in include_str!("../tests/fixtures/codex-resumed-turn.jsonl").lines() {
            c.feed(line).await;
        }
        let events: Vec<_> = c.queue.drain(..).collect();
        // What the turn has spent is told as it goes, then all of it once at its end.
        let spent: Vec<_> = events.iter().filter(|e| matches!(e, Event::Spent(_))).collect();
        assert!(!spent.is_empty(), "{events:?}");
        let events: Vec<_> = events.into_iter().filter(|e| !matches!(e, Event::Spent(_))).collect();
        let [Event::Text(text), Event::Usage(usage), Event::Ended(End::Done)] = events.as_slice() else { panic!("{events:?}") };
        assert_eq!(text, "ok");
        let m = &usage.models[0];
        assert_eq!((m.input_tokens, m.output_tokens, m.cache_read_tokens, m.cache_write_tokens), (3_378, 5, 10_368, 0));
    }


    #[test]
    fn the_kind_codex_names_on_a_failed_turn_decides_its_trouble() {
        assert_eq!(named_trouble(&json!("usageLimitExceeded")), Some(crate::trouble::Kind::Limit));
        assert_eq!(named_trouble(&json!({ "httpConnectionFailed": { "httpStatusCode": 502 } })), None);
        assert_eq!(named_trouble(&json!({ "unauthorized": null })), Some(crate::trouble::Kind::Auth));
        let mut c = Codex::new(CodexConfig::default(), ChatSetup::default());
        c.completed(&json!({ "status": "failed", "error": { "message": "Something odd", "codexErrorInfo": "usageLimitExceeded" } }));
        let events: Vec<_> = c.queue.drain(..).collect();
        let [Event::Trouble(t), Event::Ended(End::Failed(why))] = events.as_slice() else { panic!("{events:?}") };
        assert_eq!((t.kind, why.as_str()), (crate::trouble::Kind::Limit, "Something odd"));
    }

    #[test]
    fn tools_are_named_and_a_message_after_a_tool_starts_a_paragraph() {
        let mut c = Codex::new(CodexConfig::default(), ChatSetup::default());
        c.phase = Phase::Ready { start: None };
        c.thread = Some("t".into());
        c.running = true;
        c.turn_known(Some("u"));
        let at = |method: &str, params: Value| (method.to_owned(), json!({ "threadId": "t", "turnId": "u" }).as_object().unwrap().clone().into_iter().chain(params.as_object().unwrap().clone()).collect::<serde_json::Map<_, _>>());
        for (method, params) in [
            at("item/agentMessage/delta", json!({ "delta": "Looking." })),
            at("item/started", json!({ "item": { "type": "mcpToolCall", "id": "i1", "server": "openrustbot", "tool": "ask", "status": "inProgress" } })),
            at("item/completed", json!({ "item": { "type": "mcpToolCall", "id": "i1", "server": "openrustbot", "tool": "ask", "status": "failed" } })),
            at("item/agentMessage/delta", json!({ "delta": "Done." })),
        ] {
            c.notification(&method, &Value::Object(params));
        }
        let events: Vec<_> = c.queue.drain(..).collect();
        assert_eq!(
            events,
            [
                Event::Text("Looking.".into()),
                Event::ToolStarted { id: "i1".into(), name: "mcp__openrustbot__ask".into() },
                Event::ToolEnded { id: "i1".into(), failed: true },
                Event::Text("\n\nDone.".into()),
            ]
        );
    }

    #[test]
    fn a_tool_server_codex_could_not_start_is_told_with_the_turn_once() {
        let mut c = Codex::new(CodexConfig::default(), ChatSetup::default());
        c.phase = Phase::Ready { start: None };
        // Said before the thread is known, with no thread.
        let status = |status: &str| json!({ "threadId": null, "name": "github", "status": status, "error": "401" });
        c.notification("mcpServer/startupStatus/updated", &status("starting"));
        c.notification("mcpServer/startupStatus/updated", &status("failed"));
        c.thread = Some("t".into());
        c.notification("mcpServer/startupStatus/updated", &status("failed"));
        assert!(c.queue.is_empty(), "told with the turn");
        c.running = true;
        c.turn_known(Some("u"));
        c.notification("item/agentMessage/delta", &json!({ "threadId": "t", "turnId": "u", "delta": "Hi" }));
        let events: Vec<_> = c.queue.drain(..).collect();
        assert_eq!(events, [Event::Notice(crate::Notice::ToolsFailed(vec!["github".into()])), Event::Text("Hi".into())]);
    }

    #[test]
    fn a_retry_codex_makes_is_told_once_and_the_one_it_gives_up_on_fails_the_turn() {
        let mut c = Codex::new(CodexConfig::default(), ChatSetup::default());
        c.phase = Phase::Ready { start: None };
        c.thread = Some("t".into());
        c.running = true;
        c.turn_known(Some("u"));
        let error = |retry: bool| json!({ "threadId": "t", "turnId": "u", "willRetry": retry, "error": { "message": "stream disconnected" } });
        c.notification("error", &error(true));
        c.notification("error", &error(true));
        let events: Vec<_> = c.queue.drain(..).collect();
        assert_eq!(events, [Event::Notice(crate::Notice::Retrying { tries: None, reachable: true })]);
        c.notification("error", &error(false));
        assert_eq!(c.failure.as_deref(), Some("stream disconnected"));
        c.notification("thread/compacted", &json!({ "threadId": "t", "turnId": "u" }));
        c.notification("item/completed", &json!({ "threadId": "t", "turnId": "u", "item": { "type": "contextCompaction", "id": "c" } }));
        let events: Vec<_> = c.queue.drain(..).collect();
        assert_eq!(events, [Event::Notice(crate::Notice::Compacted)]);
    }

    #[test]
    fn a_turn_that_keeps_summing_up_without_getting_further_is_ended() {
        let mut c = Codex::new(CodexConfig::default(), ChatSetup::default());
        c.phase = Phase::Ready { start: None };
        c.thread = Some("t".into());
        c.running = true;
        c.turn_known(Some("u"));
        let compact = |c: &mut Codex| {
            c.notification("thread/compacted", &json!({ "threadId": "t", "turnId": "u" }));
            c.notification("item/completed", &json!({ "threadId": "t", "turnId": "u", "item": { "type": "contextCompaction", "id": "c" } }));
        };
        compact(&mut c);
        // Its reasoning is no progress.
        c.notification("item/started", &json!({ "threadId": "t", "turnId": "u", "item": { "type": "reasoning", "id": "r" } }));
        compact(&mut c);
        // Words written between are progress.
        c.notification("item/agentMessage/delta", &json!({ "threadId": "t", "turnId": "u", "delta": "Still here." }));
        compact(&mut c);
        compact(&mut c);
        assert!(c.gave_up.is_none(), "told both ways, each summing up counts once");
        compact(&mut c);
        assert!(c.gave_up.is_some());
        c.completed(&json!({ "id": "u", "status": "interrupted" }));
        let end = c.queue.drain(..).find_map(|e| if let Event::Ended(end) = e { Some(end) } else { None });
        assert!(matches!(&end, Some(End::Failed(why)) if why.contains("3 times")), "{end:?}");
    }

    #[test]
    fn a_file_change_reaching_a_kept_folder_by_a_detour_or_a_wider_root_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().to_path_buf();
        let docs = work.join("docs");
        std::fs::create_dir_all(work.join("src")).unwrap();
        std::fs::create_dir_all(&docs).unwrap();
        let mut c = Codex::new(CodexConfig::default(), ChatSetup { workdir: work.clone(), locked_dirs: vec![docs.clone()], ..Default::default() });
        let change = |c: &mut Codex, files: &[&str], root: Option<&str>| {
            c.edits.insert("i".into(), files.iter().map(|f| (*f).to_owned()).collect());
            let mut params = json!({ "itemId": "i", "cwd": work.display().to_string() });
            if let Some(r) = root {
                params["grantRoot"] = json!(r);
            }
            c.changes_locked("item/fileChange/requestApproval", &params)
        };
        assert!(change(&mut c, &["src/../docs/a.md"], None));
        assert!(change(&mut c, &["docs/a.md"], None));
        assert!(!change(&mut c, &["src/a.rs"], None));
        assert!(change(&mut c, &["src/a.rs"], Some(&work.display().to_string())), "a root around the kept folder");
        assert!(change(&mut c, &["src/a.rs"], Some(&docs.join("sub").display().to_string())), "a root inside it");
        assert!(!change(&mut c, &["src/a.rs"], Some(&work.join("src").display().to_string())));
    }
}
