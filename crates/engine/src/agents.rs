//! Other coding agents that speak the Agent Client Protocol (`<agent> acp`), one process per chat: OpenCode, Gemini
//! CLI, Kimi Code, Cursor, GitHub Copilot and Google's Antigravity, each an engine of its own (`opencode`, `gemini`,
//! `kimi`, `cursor`, `copilot`, `antigravity`).
//!
//! **Trust.** These agents run their own commands and change files as the server's user, without a sandbox: the
//! server cannot put them in one, and they are not held to the bot's folder by anything but their own rules and
//! the check below. That is the same trust as a Claude bot's, so only a bot's owner can choose such an engine.
//! The agents are not installed by the server, except Antigravity, which the server downloads at its pinned version
//! and is given the path of; one that is not on the PATH (or at the path the server was given) is reported as not
//! installed. Each uses its own login on the server, found where the agent keeps it.
//!
//! **Permissions.** Nobody is there to answer a card yet, so a request is answered at once: with the allow option
//! when every path it names is inside the bot's working folder, with the reject option when one is outside it,
//! or when the request is for something else than a step (a change of mode). A chat that reaches the whole computer
//! ([`crate::reach`]) is let through anywhere but the server's own data. Only the one-time options are chosen, so no
//! standing rule is left behind in the agent.
//!
//! **Environment.** Only [`crate::PASSED_ENV`] from the server's environment reaches an agent, plus what its
//! entry in the catalog adds (its auto-update turned off). The MCP key is given in the session's server
//! description over the agent's standard input, never on its command line. An agent that keeps its settings in a
//! folder of its own that can be moved would get one per chat; none of these can be moved without losing its
//! login or starting another background copy (OpenCode 2 talks to one shared background service), so the
//! person's own settings for it can still apply to bots. With OpenCode this weakens the check above: the rules the
//! driver gives it reach the service only when its own process is the one that starts it, so a service the person
//! started first lets steps outside the folder through without asking, and a service started for a bot keeps
//! running after the chat and the server stop. Accepted, because such a bot already has the trust of a Claude bot
//! (it runs shell commands, which name no path); the folder check is a guard against mistakes, not a sandbox.
//!
//! **Sessions.** The agent names a session; the chat keeps that name in its private folder and resumes the
//! session in the next process (`session/resume`, else `session/load`). An agent that can do neither loses it:
//! the next session is told the recent exchange, like any session that started again. Instructions have no place
//! in the protocol, so they go in an `<instructions>` block before the first message of a new session.

use crate::acp::{self, Launch, Link, Msg, Recv, Spend, Stream};
use crate::{ChatSetup, End, Event, ModelUsage, Usage, write_private};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;
use tokio::time::Instant;

/// One agent the server can run.
pub struct AgentSpec {
    /// The engine's name.
    pub id: &'static str,
    pub name: &'static str,
    /// The executable, looked up on the PATH, and its arguments for the protocol's mode.
    pub bin: &'static str,
    pub args: &'static [&'static str],
    /// Added to the agent's environment: its auto-update turned off, which an agent that updates itself while it
    /// runs would otherwise do under a turn.
    pub env: &'static [(&'static str, &'static str)],
    /// How a person signs the agent in on the server, for the error that says it is not signed in.
    pub login: &'static str,
    /// Whether the agent may be looked up on the PATH. Antigravity may not: the Antigravity editor installs another
    /// program of the same name.
    pub on_path: bool,
}

/// The agents, with their commands. Only OpenCode was run when this was written (`opencode acp`, 2.4.4). The others
/// were not run (they are not installed where this was written): their commands, variables and sign-in commands
/// are taken from each tool's published documentation as an index of it returned them, and are unverified.
pub const AGENTS: &[AgentSpec] = &[
    AgentSpec { id: "opencode", name: "OpenCode", bin: "opencode", args: &["acp"], env: &[("OPENCODE_DISABLE_AUTOUPDATE", "1")], login: "opencode auth login", on_path: true },
    // Unverified: `--acp` is Gemini CLI's switch for the protocol (older releases: `--experimental-acp`). Its sign-in
    // has no command of its own that was documented; it asks on the first interactive start, so `gemini` is the
    // login given, which is a guess.
    AgentSpec { id: "gemini", name: "Gemini CLI", bin: "gemini", args: &["--acp"], env: &[], login: "gemini", on_path: true },
    // Unverified. Kimi Code documents `kimi acp` and `kimi login`; it reads the first variable, the earlier Python
    // Kimi CLI the second.
    AgentSpec {
        id: "kimi",
        name: "Kimi Code",
        bin: "kimi",
        args: &["acp"],
        env: &[("KIMI_CODE_NO_AUTO_UPDATE", "1"), ("KIMI_CLI_NO_AUTO_UPDATE", "1")],
        login: "kimi login",
        on_path: true,
    },
    // Unverified: Cursor documents `agent acp` and `agent login`; `cursor-agent` is the same program under a name that
    // other tools do not use, and `--agent-bin cursor=<path>` points the server at either.
    AgentSpec { id: "cursor", name: "Cursor", bin: "cursor-agent", args: &["acp"], env: &[], login: "cursor-agent login", on_path: true },
    // Unverified: Copilot documents `copilot --acp` (a server for the protocol) and `copilot login`.
    AgentSpec { id: "copilot", name: "GitHub Copilot", bin: "copilot", args: &["--acp"], env: &[], login: "copilot login", on_path: true },
    // Its sign-in, a session without a login and a turn were run with 1.5.4. Its folders are given as flags
    // ([`agent_args`]); it signs in from the desktop app's settings.
    AgentSpec {
        id: "antigravity",
        name: "Gemini (Antigravity)",
        bin: "antigravity",
        args: &["acp"],
        env: crate::sign_in::ANTIGRAVITY_ENV,
        login: "Settings > Subscriptions in the desktop app",
        on_path: false,
    },
];

pub fn spec(id: &str) -> Option<&'static AgentSpec> {
    AGENTS.iter().find(|a| a.id == id)
}

/// How the server starts the agents. Shared by every chat.
#[derive(Debug, Clone, Default)]
pub struct AgentsConfig {
    /// Executables the server was told of, by engine name, over looking the agent up on the PATH.
    pub bins: HashMap<String, PathBuf>,
    /// When set, every line read from an agent, and written to it, is appended here as JSON
    /// (`{"dir":"in"|"out","line":…}`), for recording fixtures.
    pub transcript: Option<PathBuf>,
    /// How long an agent has to end a turn it was told to cancel before its process is ended; 15 seconds when not set.
    pub cancel_grace: Option<Duration>,
}

impl AgentsConfig {
    /// The executable of an agent, when it is there.
    pub fn find(&self, spec: &AgentSpec) -> Option<PathBuf> {
        let runs = |p: &Path| crate::platform::runs(p);
        match self.bins.get(spec.id) {
            Some(p) if p.components().count() > 1 => runs(p).then(|| p.clone()),
            Some(p) if spec.on_path => search_path(p.as_os_str(), runs),
            None if spec.on_path => search_path(spec.bin.as_ref(), runs),
            _ => None,
        }
    }

    pub fn installed(&self, spec: &AgentSpec) -> bool {
        self.find(spec).is_some()
    }

    fn cancel_grace(&self) -> Duration {
        self.cancel_grace.unwrap_or(Duration::from_secs(15))
    }
}

fn search_path(name: &std::ffi::OsStr, runs: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).flat_map(|d| crate::platform::program_files(&d, name)).find(|p| runs(p))
}

/// The arguments an agent is started with. Antigravity takes its folders as flags, and its Gemini folder must be an
/// absolute path, so it is made from the home folder.
fn agent_args(spec: &AgentSpec) -> Vec<String> {
    match (spec.id, crate::platform::home()) {
        ("antigravity", Some(home)) => crate::sign_in::antigravity_args(&home),
        _ => spec.args.iter().map(|a| (*a).to_owned()).collect(),
    }
}

/// What an agent is started with besides the passed environment.
///
/// A bot that asks first has its steps decided by the server's gate, which hears only of the steps the agent asks
/// about: OpenCode is then made to ask about its commands, edits and fetches too, or it would run them unasked.
fn agent_env(spec: &AgentSpec, asks: bool) -> Vec<(&'static str, OsString)> {
    let mut env: Vec<_> = spec.env.iter().map(|(k, v)| (*k, OsString::from(v))).collect();
    if spec.id == "opencode" {
        // OpenCode lets every step through unless its settings say to ask. What reaches outside the bot's folder
        // is made to ask, so the check in `allowed` sees it and refuses it; a person's own settings that allow it
        // do not apply when OpenCode is started with these. (OpenCode 2 reads `permissions`, 1 reads `permission`;
        // each ignores the other's spelling.) OpenCode 2 runs one background service for every client, and these
        // settings reach it only when this process is the one that starts it (and then they apply to the person's
        // own OpenCode as well); a service that already runs keeps the settings it has.
        let (old, new): (&[&str], &[&str]) = if asks {
            (&["external_directory", "bash", "edit", "webfetch"], &["external_directory", "shell", "edit", "webfetch"])
        } else {
            (&["external_directory"], &["external_directory"])
        };
        let rules = json!({
            "permission": old.iter().map(|k| ((*k).to_owned(), json!("ask"))).collect::<serde_json::Map<_, _>>(),
            "permissions": new.iter().map(|a| json!({ "action": a, "resource": "*", "effect": "ask" })).collect::<Vec<_>>(),
        });
        env.push(("OPENCODE_CONFIG_CONTENT", rules.to_string().into()));
    }
    env
}

/// How long a new process may take to start, connect the server's tools and open its session.
const SETUP_TIMEOUT: Duration = Duration::from_secs(60);

/// JSON-RPC's code for an error inside the agent, which a new process may not meet again.
const INTERNAL_ERROR: i64 = -32603;

/// How long an agent that was asked to authenticate has to do it.
const AUTHENTICATE_TIMEOUT: Duration = Duration::from_secs(15);

/// The JSON-RPC error code of an agent that needs its own login.
const AUTH_REQUIRED: i64 = -32000;

/// The note a person gets, once at a new session, when the agent cannot take the server's tools.
const NO_TOOLS_NOTE: &str = "(This agent cannot take the app's tools over HTTP, so this bot cannot take notes, send messages or ask with cards here.)\n\n";

#[derive(Debug, Clone, Copy, PartialEq)]
enum How {
    New,
    Resume,
    Load,
}

/// Where a process is on its way to the first turn, by the id of the request it waits on.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Initialize(u64),
    Authenticate(u64),
    Session { id: u64, how: How },
    /// `session/set_config_option` for the model (`required`) or the effort.
    Config { id: u64, required: bool },
    /// Turns can be sent; the running turn's prompt, if one runs.
    Ready { prompt: Option<u64> },
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Deadline {
    Setup,
    /// A cancelled turn has this long to end.
    Cancel,
}

/// What the agent said it can do in `initialize`.
#[derive(Debug, Default, Clone)]
struct Caps {
    load: bool,
    resume: bool,
    http: bool,
    /// The first way the agent offers to sign in, tried once when it says its login is missing.
    auth: Option<String>,
}

impl Caps {
    fn read(result: &Value) -> Caps {
        let c = result.get("agentCapabilities").unwrap_or(&Value::Null);
        Caps {
            load: c.get("loadSession").and_then(Value::as_bool).unwrap_or(false),
            resume: c.pointer("/sessionCapabilities/resume").is_some_and(Value::is_object),
            http: c.pointer("/mcpCapabilities/http").and_then(Value::as_bool).unwrap_or(false),
            auth: result["authMethods"].as_array().and_then(|m| m.first()).and_then(|m| m["id"].as_str()).map(str::to_owned),
        }
    }
}

pub struct Agent {
    config: AgentsConfig,
    spec: &'static AgentSpec,
    setup: ChatSetup,
    link: Option<Link>,
    phase: Phase,
    deadline: Option<(Instant, Deadline)>,
    /// The agent's id of the chat's session, once it is open.
    session: Option<String>,
    queue: VecDeque<Event>,
    running: bool,
    stop_requested: bool,
    /// The turn's text while the process gets ready for it.
    waiting: Option<String>,
    stream: Stream,
    /// The turn's tool calls, which a permission request may name by id alone.
    calls: acp::Calls,
    spend: Spend,
    caps: Caps,
    /// The session's options as the agent last listed them: its model, its thinking level.
    options: Vec<Value>,
    /// Options still to set before the turn: the option's id, the value, and whether the turn fails without it.
    todo: VecDeque<(String, String, bool)>,
    /// The session is new, so its first message carries the instructions.
    intro: bool,
    /// A session the chat had could not be opened again, so the new one is told the exchange so far.
    lost: bool,
    /// The process that could not get ready was started again once for this turn.
    setup_retried: bool,
    /// The recent exchange, given by the server before a turn for a session that may be lost.
    recap: Option<String>,
    authenticated: bool,
}

impl Agent {
    pub fn new(config: AgentsConfig, spec: &'static AgentSpec, setup: ChatSetup) -> Self {
        Agent {
            config,
            spec,
            setup,
            link: None,
            phase: Phase::Ready { prompt: None },
            deadline: None,
            session: None,
            queue: VecDeque::new(),
            running: false,
            stop_requested: false,
            waiting: None,
            stream: Stream::default(),
            calls: acp::Calls::default(),
            spend: Spend::default(),
            caps: Caps::default(),
            options: vec![],
            todo: VecDeque::new(),
            intro: false,
            lost: false,
            setup_retried: false,
            recap: None,
            authenticated: false,
        }
    }

    pub fn is_open(&self) -> bool {
        self.link.is_some()
    }

    pub fn pid(&self) -> Option<u32> {
        self.link.as_ref().and_then(Link::pid)
    }

    /// The recent exchange, for the case that the chat's session cannot be opened again and a new one starts. It is
    /// used only then.
    pub fn set_recap(&mut self, recap: Option<String>) {
        self.recap = recap;
    }

    pub async fn start_turn(&mut self, text: &str) -> anyhow::Result<()> {
        anyhow::ensure!(!self.running, "a turn is already running");
        self.stop_requested = false;
        self.stream.reset();
        self.calls.clear();
        self.forget_exited();
        if self.link.is_none() {
            self.link = Some(self.spawn()?);
            self.deadline = Some((Instant::now() + SETUP_TIMEOUT, Deadline::Setup));
            // No file system or terminal of the client's: the agent uses its own tools.
            let id = self.request(
                "initialize",
                json!({
                    "protocolVersion": 1,
                    "clientInfo": { "name": "openrustbot", "version": env!("CARGO_PKG_VERSION") },
                    "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
                }),
            );
            self.phase = Phase::Initialize(id);
            self.waiting = Some(text.to_owned());
        } else {
            self.send_prompt(text);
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
            let Some(link) = self.link.as_mut() else {
                self.queue.push_back(Event::Ended(End::Failed("The agent is not running.".into())));
                continue;
            };
            match link.recv(self.deadline.map(|d| d.0)).await {
                Recv::Line(line) => self.feed(&line).await,
                Recv::Timeout => match self.deadline.map(|d| d.1) {
                    Some(Deadline::Cancel) => {
                        // It did not end the turn it was told to cancel: its process is ended with what it started.
                        tracing::warn!(agent = self.spec.id, "did not stop when asked; ending its process");
                        self.close_process().await;
                        self.queue.push_back(Event::Ended(End::Stopped));
                    }
                    _ if matches!(self.phase, Phase::Authenticate(_)) => self.login_missing("it did not sign in").await,
                    _ => {
                        let doing = match self.phase {
                            Phase::Initialize(_) => " (it was starting up)",
                            Phase::Session { .. } => " (it was opening the chat's session)",
                            Phase::Config { .. } => " (it was setting the model)",
                            Phase::Authenticate(_) | Phase::Ready { .. } => "",
                        };
                        let why = format!("{} did not get ready in time{doing}.", self.spec.name);
                        if !self.retry_setup(&why).await {
                            self.fail_setup(&why).await;
                        }
                    }
                },
                Recv::Closed => {
                    let Some(link) = self.link.take() else { continue };
                    let exit = link.exited().await;
                    self.phase = Phase::Ready { prompt: None };
                    tracing::warn!(agent = self.spec.id, status = %exit.status, stderr = %crate::output::logged(&exit.stderr), "agent exited during a turn");
                    // A process that ends after it was told to stop has stopped as asked.
                    let end = if self.stop_requested { End::Stopped } else { End::Failed(exit.reason()) };
                    self.queue.push_back(Event::Ended(end));
                }
            }
        }
    }

    /// One line of output, in whatever phase the process is.
    async fn feed(&mut self, line: &str) {
        match Msg::parse(line) {
            Some(Msg::Request { method, id, params }) => self.answer(&method, id, &params),
            Some(Msg::Notification { method, params }) if method == "session/update" => {
                if params.get("sessionId").and_then(Value::as_str) != self.session.as_deref() {
                    return;
                }
                let u = params.get("update").unwrap_or(&Value::Null);
                if u["sessionUpdate"].as_str() == Some("usage_update") {
                    // Also sent when a session is opened again, so the total is known before a turn starts.
                    self.spend.update(u);
                    // What the running turn has cost so far, so a limit on one turn can stop it as it goes.
                    if matches!(self.phase, Phase::Ready { prompt: Some(_) })
                        && let Some(cost) = self.spend.turn()
                    {
                        let m = ModelUsage { model: self.model(), cost_usd: Some(cost), ..ModelUsage::default() };
                        self.queue.push_back(Event::Spent(Usage { models: vec![m] }));
                    }
                } else if matches!(self.phase, Phase::Ready { prompt: Some(_) }) {
                    self.calls.update(u);
                    self.stream.update(u, &mut self.queue);
                }
            }
            Some(Msg::Response { id, value }) => self.response(id, &value).await,
            Some(Msg::Notification { .. }) => {}
            None => tracing::debug!(agent = self.spec.id, line, "printed a line that is not JSON-RPC"),
        }
    }

    /// A request of the agent's. A permission request is decided here; nothing else is implemented.
    fn answer(&mut self, method: &str, id: Value, params: &Value) {
        let reply = if method == "session/request_permission" {
            let params = &self.calls.complete(params);
            // Inside the folders, and not a command no access lets run (one that names no path, `sh -c "rm -rf /"`, is
            // not caught by the folders alone).
            let never = acp::permission_request(params).command.as_deref().is_some_and(crate::safety::catastrophic);
            let reach = if self.setup.whole_computer { reaches(&self.setup, params) } else { allowed(&self.setup.workdir, &self.setup.extra_dirs, params) };
            let allow = !never && reach && !changes_locked(&self.setup.workdir, &self.setup.locked_dirs, params);
            let title = params.pointer("/toolCall/title").unwrap_or(&Value::Null);
            tracing::info!(agent = self.spec.id, title = %title, allow, "asked for permission");
            // What it may not reach stays refused. What it may is the gate's to decide when the chat has one.
            if allow && let (Some(gate), Some(link)) = (&self.setup.permissions, &self.link) {
                acp::ask_gate(gate, link.sender(), id, params);
                return;
            }
            acp::permission_answer(id, acp::pick_option(params, if allow { "allow" } else { "reject" }))
        } else {
            acp::method_not_found(id, method)
        };
        self.send(reply);
    }

    async fn response(&mut self, id: u64, v: &Value) {
        let error = acp::error_of(v);
        let name = self.spec.name;
        // The agent's own login is missing: a person's to fix on the server, not a lost session.
        if let Some(e) = error.filter(|e| e["code"].as_i64() == Some(AUTH_REQUIRED))
            && self.waits_for(id)
        {
            return match (self.phase, self.caps.auth.clone()) {
                (Phase::Session { .. }, Some(method)) if !self.authenticated => {
                    tracing::info!(agent = self.spec.id, "needs its login; asking it to authenticate");
                    let id = self.request("authenticate", json!({ "methodId": method }));
                    self.phase = Phase::Authenticate(id);
                    // It may wait for a person at a browser, which nobody here is: it is not waited on for long.
                    self.deadline = Some((Instant::now() + AUTHENTICATE_TIMEOUT, Deadline::Setup));
                }
                _ => self.login_missing(&acp::error_text(e)).await,
            };
        }
        match self.phase {
            Phase::Initialize(want) if want == id => {
                if let Some(e) = error {
                    let why = format!("{name} did not start: {}", acp::error_text(e));
                    if e["code"].as_i64() == Some(INTERNAL_ERROR) && self.retry_setup(&why).await {
                        return;
                    }
                    return self.fail_setup(&why).await;
                }
                self.caps = Caps::read(&v["result"]);
                self.open_session();
            }
            Phase::Authenticate(want) if want == id => {
                if let Some(e) = error {
                    return self.login_missing(&acp::error_text(e)).await;
                }
                self.authenticated = true;
                self.open_session();
            }
            Phase::Session { id: want, how } if want == id => {
                match error {
                    // The session cannot be opened again (it is gone, or the agent cannot): a new one is started and
                    // told the exchange so far.
                    Some(e) if how != How::New => {
                        tracing::info!(agent = self.spec.id, "cannot open the chat's session again ({}); starting a new one", acp::error_text(e));
                        self.forget_session();
                        self.lost = true;
                        self.open_session();
                        return;
                    }
                    Some(e) => {
                        let why = format!("{name} could not open the chat's session: {}", acp::error_text(e));
                        if e["code"].as_i64() == Some(INTERNAL_ERROR) && self.retry_setup(&why).await {
                            return;
                        }
                        return self.fail_setup(&why).await;
                    }
                    None => {}
                }
                if how == How::New {
                    let Some(session) = v.pointer("/result/sessionId").and_then(Value::as_str) else {
                        return self.fail_setup(&format!("{name} opened a session without an id.")).await;
                    };
                    self.session = Some(session.to_owned());
                    self.intro = true;
                    if let Err(e) = self.keep_session(session) {
                        tracing::warn!("cannot keep the agent session's id: {e}");
                    }
                }
                self.spend.opened(how == How::New);
                if let Some(options) = v.pointer("/result/configOptions").and_then(Value::as_array) {
                    self.options = options.clone();
                }
                match self.plan_config() {
                    Ok(()) => self.next_config().await,
                    Err(why) => self.fail_setup(&why).await,
                }
            }
            Phase::Config { id: want, required } if want == id => {
                if let Some(e) = error {
                    let why = acp::error_text(e);
                    if required {
                        return self.fail_setup(&format!("{name} did not take the bot's model: {why}")).await;
                    }
                    // The turn still runs, at the agent's own effort.
                    tracing::warn!(agent = self.spec.id, "did not take the bot's effort: {why}");
                } else if let Some(options) = v.pointer("/result/configOptions").and_then(Value::as_array) {
                    self.options = options.clone();
                }
                // The model is set: its own levels decide the effort.
                if required && self.todo.is_empty() {
                    self.plan_effort();
                }
                self.next_config().await;
            }
            Phase::Ready { prompt: Some(want) } if want == id => {
                self.phase = Phase::Ready { prompt: None };
                self.deadline = None;
                let reason = v.pointer("/result/stopReason").and_then(Value::as_str);
                let end = acp::end_of(error, reason, self.stop_requested);
                if let Some(usage) = self.usage(v.pointer("/result/usage").unwrap_or(&Value::Null)) {
                    self.queue.push_back(Event::Usage(usage));
                }
                if end == End::Done
                    && let Some(notice) = acp::cut_short(reason)
                {
                    self.queue.push_back(Event::Notice(notice));
                }
                self.queue.push_back(Event::Ended(end));
            }
            _ => {}
        }
    }

    /// Whether `id` is the request the process is waiting on.
    fn waits_for(&self, id: u64) -> bool {
        match self.phase {
            Phase::Initialize(w) | Phase::Authenticate(w) => w == id,
            Phase::Session { id: w, .. } | Phase::Config { id: w, .. } => w == id,
            Phase::Ready { prompt } => prompt == Some(id),
        }
    }

    /// The agent says it is not signed in.
    async fn login_missing(&mut self, detail: &str) {
        let why = format!(
            "{} is not signed in on the server ({detail}). Sign it in as the server's user with `{}`.",
            self.spec.name, self.spec.login
        );
        if matches!(self.phase, Phase::Ready { .. }) {
            self.phase = Phase::Ready { prompt: None };
            self.queue.push_back(Event::Ended(End::Failed(why)));
        } else {
            self.fail_setup(&why).await;
        }
    }

    /// What is left to do when the session is open: its model and thinking level to the bot's. A model the agent
    /// does not list is a mistake that would otherwise run on another model, so it fails the turn.
    fn plan_config(&mut self) -> Result<(), String> {
        self.todo.clear();
        let find = |options: &[Value], category: &str| options.iter().find(|o| o["category"].as_str() == Some(category) || o["id"].as_str() == Some(category)).cloned();
        if let Some(model) = self.setup.model.clone().filter(|m| !m.is_empty()) {
            match find(&self.options, "model") {
                Some(option) => {
                    if option.get("currentValue").and_then(Value::as_str) != Some(&model) {
                        if !values(&option).iter().any(|(v, _)| *v == model) {
                            return Err(format!("{} has no model {model}.", self.spec.name));
                        }
                        self.todo.push_back((option.get("id").and_then(Value::as_str).unwrap_or("model").to_owned(), model, true));
                    }
                }
                // Options the agent did not list (a session opened again may not): the agent is asked, and says.
                None if self.options.is_empty() => self.todo.push_back(("model".into(), model, true)),
                None => return Err(format!("{} does not let a bot choose its model.", self.spec.name)),
            }
        }
        // A model to set first may offer other levels: the effort is planned once it is set.
        if self.todo.is_empty() {
            self.plan_effort();
        }
        Ok(())
    }

    /// The bot's thinking level, when the agent offers one near it and the session is not on it yet.
    fn plan_effort(&mut self) {
        let find = |options: &[Value], category: &str| options.iter().find(|o| o["category"].as_str() == Some(category) || o["id"].as_str() == Some(category)).cloned();
        if let (Some(effort), Some(option)) = (self.setup.effort.clone(), find(&self.options, "thought_level")) {
            let offered = values(&option);
            if let Some(level) = thought_level(&effort, &offered.iter().map(|(v, _)| v.as_str()).collect::<Vec<_>>())
                && option.get("currentValue").and_then(Value::as_str) != Some(level)
            {
                self.todo.push_back((option.get("id").and_then(Value::as_str).unwrap_or("thought_level").to_owned(), level.to_owned(), false));
            }
        }
    }

    async fn next_config(&mut self) {
        let (Some((config, value, required)), Some(session)) = (self.todo.pop_front(), self.session.clone()) else {
            return self.ready();
        };
        let id = self.request("session/set_config_option", json!({ "sessionId": session, "configId": config, "value": value }));
        self.phase = Phase::Config { id, required };
    }

    /// The session is open: the turn waiting for it is sent.
    fn ready(&mut self) {
        self.deadline = None;
        self.setup_retried = false;
        self.phase = Phase::Ready { prompt: None };
        if self.stop_requested {
            self.queue.push_back(Event::Ended(End::Stopped));
        } else if let Some(text) = self.waiting.take() {
            self.send_prompt(&text);
        }
    }

    /// Resumes the chat's session when the agent can, otherwise loads it, otherwise starts a new one (told the
    /// exchange so far, as the old one is lost). Either way with the server's tools, which a resumed session does
    /// not keep.
    fn open_session(&mut self) {
        let cwd = self.setup.workdir.display().to_string();
        let mcp: Vec<Value> = match (&self.setup.mcp, self.caps.http) {
            (Some(m), true) => m
                .servers()
                .into_iter()
                .map(|(name, url)| json!({ "type": "http", "name": name, "url": url, "headers": [{ "name": "Authorization", "value": format!("Bearer {}", m.key) }] }))
                .collect(),
            _ => vec![],
        };
        let kept = self.session.clone().or_else(|| self.kept_session());
        let how = match (&kept, self.caps.resume, self.caps.load) {
            (Some(_), true, _) => How::Resume,
            (Some(_), false, true) => How::Load,
            (Some(_), false, false) => {
                tracing::info!(agent = self.spec.id, "cannot load a past session; starting a new one");
                self.forget_session();
                self.lost = true;
                How::New
            }
            (None, _, _) => How::New,
        };
        let id = match (how, kept) {
            // `how` is never `Resume` or `Load` without a kept session; a new one is the safe reading if it ever were.
            (How::New, _) | (_, None) => self.request("session/new", json!({ "cwd": cwd, "mcpServers": mcp })),
            (How::Resume | How::Load, Some(session)) => {
                self.session = Some(session.clone());
                let method = if how == How::Resume { "session/resume" } else { "session/load" };
                self.request(method, json!({ "sessionId": session, "cwd": cwd, "mcpServers": mcp }))
            }
        };
        self.phase = Phase::Session { id, how };
    }

    /// Where the chat keeps the agent's id of its session, next to the server's id of the session it stands for: a
    /// chat started over gets a new server id, and so a new agent session.
    fn session_file(&self) -> PathBuf {
        self.setup.private_dir.join(format!("acp-{}-session", self.spec.id))
    }

    fn kept_session(&self) -> Option<String> {
        let text = std::fs::read_to_string(self.session_file()).ok()?;
        let (ours, theirs) = text.trim().split_once(' ')?;
        (ours == self.setup.session_id && !theirs.is_empty()).then(|| theirs.to_owned())
    }

    fn keep_session(&self, session: &str) -> std::io::Result<()> {
        write_private(&self.session_file(), &format!("{} {session}\n", self.setup.session_id))
    }

    fn forget_session(&mut self) {
        self.session = None;
        self.spend.forget();
        let _ = std::fs::remove_file(self.session_file());
    }

    /// The process could not get ready: it is closed and the turn fails.
    /// Starts a process that could not get ready (it hung or failed inside) once more for the waiting turn, as a
    /// first start after an update or a busy moment often does; false when it was tried already.
    async fn retry_setup(&mut self, why: &str) -> bool {
        if self.setup_retried || self.stop_requested {
            return false;
        }
        let Some(text) = self.waiting.take() else { return false };
        tracing::warn!(agent = self.spec.id, "{why} Starting it once more.");
        self.setup_retried = true;
        self.close_process().await;
        self.running = false;
        if let Err(e) = self.start_turn(&text).await {
            self.running = true;
            self.queue.push_back(Event::Ended(End::Failed(format!("{e:#}"))));
        }
        true
    }

    async fn fail_setup(&mut self, why: &str) {
        self.setup_retried = false;
        tracing::warn!(agent = self.spec.id, "setup failed: {why}");
        self.close_process().await;
        self.queue.push_back(Event::Ended(End::Failed(why.into())));
    }

    /// The model the turn ran on: the bot's own, which the session was set to before the turn, else the one the
    /// agent last listed as the session's.
    fn model(&self) -> String {
        self.setup
            .model
            .clone()
            .filter(|m| !m.is_empty())
            .or_else(|| {
                let option = self.options.iter().find(|o| o["category"].as_str() == Some("model") || o["id"].as_str() == Some("model"))?;
                option["currentValue"].as_str().map(str::to_owned)
            })
            .unwrap_or_else(|| self.spec.id.to_owned())
    }

    /// The turn's tokens from the prompt's answer and its cost from the session's totals. An agent counts cached
    /// input inside `inputTokens`; here it is taken out, as the other engines report it.
    fn usage(&self, u: &Value) -> Option<Usage> {
        let n = |k: &str| u[k].as_u64().unwrap_or(0);
        let (cache_read, cache_write) = (n("cachedReadTokens"), n("cachedWriteTokens"));
        let m = ModelUsage {
            model: self.model(),
            input_tokens: n("inputTokens").saturating_sub(cache_read + cache_write),
            output_tokens: n("outputTokens"),
            cache_read_tokens: cache_read,
            cache_write_tokens: cache_write,
            cost_usd: self.spend.turn(),
        };
        (!m.is_empty()).then(|| Usage { models: vec![m] })
    }

    fn forget_exited(&mut self) {
        let Some(link) = self.link.as_mut() else { return };
        let Some(exit) = link.try_exited() else { return };
        tracing::warn!(agent = self.spec.id, status = %exit.status, stderr = %crate::output::logged(&exit.stderr), "agent exited between turns; starting it again");
        self.link = None;
        self.phase = Phase::Ready { prompt: None };
    }

    pub async fn stop(&mut self) -> anyhow::Result<()> {
        if !self.running {
            return Ok(());
        }
        self.stop_requested = true;
        match self.phase {
            Phase::Ready { prompt: Some(_) } => {
                if let Some(session) = self.session.clone() {
                    self.send(json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": session } }));
                }
                self.deadline = Some((Instant::now() + self.config.cancel_grace(), Deadline::Cancel));
            }
            Phase::Ready { prompt: None } => {}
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
        self.phase = Phase::Ready { prompt: None };
        self.deadline = None;
        if let Some(link) = self.link.take() {
            link.close().await;
        }
    }

    fn send_prompt(&mut self, text: &str) {
        let Some(session) = self.session.clone() else {
            self.queue.push_back(Event::Ended(End::Failed("The agent has no session.".into())));
            return;
        };
        let mut said = String::new();
        if std::mem::take(&mut self.intro) {
            if let Some(i) = self.setup.instructions.as_deref().filter(|t| !t.trim().is_empty()) {
                said.push_str(&format!("<instructions>\n{i}\n</instructions>\n\n"));
            }
            if !self.caps.http && self.setup.mcp.is_some() {
                self.queue.push_back(Event::Text(NO_TOOLS_NOTE.into()));
            }
        }
        match (std::mem::take(&mut self.lost), self.recap.take()) {
            (true, Some(recap)) => said.push_str(&crate::handoff_text(&recap, text)),
            _ => said.push_str(text),
        }
        self.spend.prompt();
        let id = self.request("session/prompt", json!({ "sessionId": session, "prompt": [{ "type": "text", "text": said }] }));
        self.phase = Phase::Ready { prompt: Some(id) };
    }

    fn request(&mut self, method: &str, params: Value) -> u64 {
        self.link.as_mut().map_or(0, |l| l.request(method, params))
    }

    fn send(&mut self, value: Value) {
        if let Some(l) = &self.link {
            l.send(value);
        }
    }

    fn spawn(&self) -> anyhow::Result<Link> {
        std::fs::create_dir_all(&self.setup.workdir)?;
        let bin = self.config.find(self.spec).ok_or_else(|| anyhow::anyhow!("{} is not installed on the server", self.spec.name))?;
        let env = agent_env(self.spec, self.setup.permissions.is_some());
        let args = agent_args(self.spec);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let (bin, args) = crate::seatbelt::wrap(self.spec.id, &bin, &args, &self.setup);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let link = Link::spawn(Launch {
            bin: &bin,
            args: &args,
            cwd: &self.setup.workdir,
            env: &env,
            transcript: self.config.transcript.as_deref(),
            hide: None,
            walls: None,
        })?;
        tracing::info!(agent = self.spec.id, pid = link.pid(), "agent started");
        Ok(link)
    }
}

/// Whether a permission request is for a step inside the bot's working folder or one of the `extra` folders it is
/// given beside it. It is refused when any path it names is outside them, when it is a request to change the agent's mode, and when it is the agent's own
/// outside-the-folder question (`external_directory`) with no path to show it is not. A request that names no path
/// is a command or a tool of the agent's, which runs in the working folder: the one thing this cannot see is a
/// command that names a path inside its own text.
pub fn allowed(workdir: &Path, extra: &[PathBuf], params: &Value) -> bool {
    let call = &params["toolCall"];
    if call["kind"].as_str() == Some("switch_mode") {
        return false;
    }
    let paths = request_paths(params);
    if paths.is_empty() && params.to_string().contains("external_directory") {
        return false;
    }
    paths.iter().all(|p| inside(workdir, workdir, p) || extra.iter().any(|dir| inside(workdir, dir, p)))
}

/// Whether a permission request of a chat that reaches the whole computer may be let through: anything but a change
/// of the agent's mode and a path in the server's data outside the chat's own folders (see [`crate::reach`]).
pub fn reaches(setup: &ChatSetup, params: &Value) -> bool {
    params.pointer("/toolCall/kind").and_then(Value::as_str) != Some("switch_mode") && crate::reach::ServerData::of(setup).is_none_or(|data| !data.closes_request(params))
}

/// Whether a request would change something in a folder the person keeps as it is: any step but one that only
/// looks, naming a path in such a folder (a command naming it by its place in the working folder too).
pub fn changes_locked(workdir: &Path, locked: &[PathBuf], params: &Value) -> bool {
    if locked.is_empty() || matches!(params.pointer("/toolCall/kind").and_then(Value::as_str), Some("read" | "search" | "fetch" | "think")) {
        return false;
    }
    if request_paths(params).iter().any(|p| locked.iter().any(|dir| inside(workdir, dir, p))) {
        return true;
    }
    let text = params.get("toolCall").map(Value::to_string).unwrap_or_default();
    locked.iter().any(|dir| crate::locked::named_in(workdir, dir, &text))
}

/// The paths a permission request names: the tool call's locations, the path-like fields of its input, and any
/// string anywhere in the request that is written as an absolute, home or parent path (an agent may put the paths it
/// asks about in a pattern or a list).
pub(crate) fn request_paths(params: &Value) -> Vec<String> {
    let call = &params["toolCall"];
    let mut out = vec![];
    for l in call["locations"].as_array().into_iter().flatten() {
        out.extend(l["path"].as_str().map(str::to_owned));
    }
    let input = &call["rawInput"];
    for key in ["path", "filePath", "file_path", "filepath", "directory", "dir", "cwd", "workdir", "workingDirectory", "parentDir"] {
        out.extend(input[key].as_str().filter(|p| !p.is_empty()).map(str::to_owned));
    }
    fn leaves(v: &Value, depth: usize, out: &mut Vec<String>) {
        match v {
            Value::String(s) if s.starts_with('/') || s.starts_with('~') || s.starts_with("../") || s == ".." => out.push(s.clone()),
            Value::Array(a) if depth < 8 => a.iter().for_each(|x| leaves(x, depth + 1, out)),
            Value::Object(m) if depth < 8 => m.values().for_each(|x| leaves(x, depth + 1, out)),
            _ => {}
        }
    }
    leaves(input, 0, &mut out);
    for key in ["patterns", "paths", "metadata"] {
        leaves(&params[key], 0, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

/// Whether `path` (relative to the working folder when it is not absolute) is `folder` or inside it, with
/// `..` and links resolved as far as the path exists.
pub(crate) fn inside(workdir: &Path, folder: &Path, path: &str) -> bool {
    let base = resolve(folder);
    let home = || crate::platform::home().unwrap_or_default();
    let p = match path.strip_prefix('~') {
        Some("") => home(),
        Some(rest) if rest.starts_with('/') => home().join(&rest[1..]),
        // `~name` is another user's home: not the folder.
        Some(_) => return false,
        None => PathBuf::from(path),
    };
    let full = if p.is_absolute() { p } else { workdir.join(p) };
    resolve(&full).starts_with(base)
}

/// The path with `.` and `..` taken out and its links followed, in order: a link is followed before a `..` after it
/// is applied, so `link/../x` is read where the link really goes (`ln -s / link` makes it `/x`), not as `x` beside it.
fn resolve(path: &Path) -> PathBuf {
    let mut real = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                real.pop();
            }
            Component::CurDir => {}
            other => {
                real.push(other);
                // A part that does not exist is no link, and is kept as written.
                if let Ok(r) = real.canonicalize() {
                    real = r;
                }
            }
        }
    }
    real
}

/// The choices of a select option as (value, name), whether the agent lists them flat or in groups.
fn values(option: &Value) -> Vec<(String, String)> {
    let mut out = vec![];
    for o in option["options"].as_array().into_iter().flatten() {
        if let Some(group) = o["options"].as_array() {
            for g in group {
                out.extend(g["value"].as_str().map(|v| (v.to_owned(), g["name"].as_str().unwrap_or(v).to_owned())));
            }
        } else if let Some(v) = o["value"].as_str() {
            out.push((v.to_owned(), o["name"].as_str().unwrap_or(v).to_owned()));
        }
    }
    out
}

/// The level of those an agent offers that is nearest to the bot's effort; none when it offers none this app knows.
fn thought_level<'a>(effort: &str, offered: &[&'a str]) -> Option<&'a str> {
    const RANK: [&str; 6] = ["minimal", "low", "medium", "high", "xhigh", "max"];
    if let Some(same) = offered.iter().find(|o| **o == effort) {
        return Some(same);
    }
    let want = RANK.iter().position(|r| *r == effort)? as i32;
    offered.iter().filter_map(|o| RANK.iter().position(|r| r == o).map(|i| (*o, (i as i32 - want).abs()))).min_by_key(|(_, d)| *d).map(|(o, _)| o)
}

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
    let env = agent_env(spec, false);
    let args = agent_args(spec);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let mut link = Link::spawn(Launch { bin: &bin, args: &args, cwd: scratch, env: &env, transcript: None, hide: None, walls: None })?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_link_inside_the_folder_does_not_lead_out_through_dot_dot() {
        let dir = std::env::temp_dir().join(format!("agents-link-{}", std::process::id()));
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        std::os::unix::fs::symlink("/", work.join("evil")).unwrap();
        assert!(!inside(&work, &work, "evil/../etc/x"), "the link goes to /, so this is /etc/x");
        assert!(!inside(&work, &work, "evil/etc/x"));
        assert!(inside(&work, &work, "sub/../notes.txt"));
        assert!(inside(&work, &work, "new/deeper/file.txt"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn opencode_asks_about_its_commands_and_edits_only_for_a_bot_that_asks_first() {
        let opencode = AGENTS.iter().find(|s| s.id == "opencode").expect("opencode is an agent");
        let rules = |asks| {
            let env = agent_env(opencode, asks);
            let (_, v) = env.iter().find(|(k, _)| *k == "OPENCODE_CONFIG_CONTENT").expect("rules are given").clone();
            serde_json::from_str::<Value>(v.to_str().unwrap()).unwrap()
        };
        let asking = rules(true);
        assert_eq!(asking["permission"], json!({ "external_directory": "ask", "bash": "ask", "edit": "ask", "webfetch": "ask" }));
        let actions: Vec<&str> = asking["permissions"].as_array().unwrap().iter().map(|r| r["action"].as_str().unwrap()).collect();
        assert_eq!(actions, ["external_directory", "shell", "edit", "webfetch"]);
        assert!(asking["permissions"].as_array().unwrap().iter().all(|r| r["effect"] == "ask" && r["resource"] == "*"));
        let free = rules(false);
        assert_eq!(free["permission"], json!({ "external_directory": "ask" }));
        assert_eq!(free["permissions"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_permission_that_names_its_call_by_id_alone_is_judged_by_what_the_call_said() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("bot");
        std::fs::create_dir_all(&work).unwrap();
        let mut calls = acp::Calls::default();
        calls.update(&json!({ "sessionUpdate": "tool_call", "toolCallId": "c1", "kind": "edit", "title": "Write", "locations": [{ "path": "/etc/hosts" }] }));
        calls.update(&json!({ "sessionUpdate": "tool_call", "toolCallId": "c2", "kind": "edit", "rawInput": { "filePath": "notes.md" } }));
        calls.update(&json!({ "sessionUpdate": "agent_message_chunk", "toolCallId": "c3", "locations": [{ "path": "/etc/x" }] }));
        let bare = |id: &str| json!({ "toolCall": { "toolCallId": id, "title": "Write" }, "options": [] });
        assert!(allowed(&work, &[], &bare("c1")), "alone, the request names no path");
        assert!(!allowed(&work, &[], &calls.complete(&bare("c1"))), "the call it names writes outside the folder");
        assert!(allowed(&work, &[], &calls.complete(&bare("c2"))));
        assert!(allowed(&work, &[], &calls.complete(&bare("c3"))), "only tool call updates are kept");
        let own = json!({ "toolCall": { "toolCallId": "c1", "locations": [{ "path": "notes.md" }] } });
        assert_eq!(calls.complete(&own)["toolCall"]["locations"], json!([{ "path": "notes.md" }]), "the request's own fields come first");
        assert_eq!(calls.complete(&own)["toolCall"]["kind"], "edit");
        calls.clear();
        assert!(allowed(&work, &[], &calls.complete(&bare("c1"))));
    }

    #[cfg(unix)]
    #[test]
    fn a_step_is_allowed_inside_the_folder_and_refused_outside_it() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("bot");
        std::fs::create_dir_all(work.join("notes")).unwrap();
        let outside = dir.path().join("elsewhere");
        std::fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, work.join("link")).unwrap();
        let call = |input: Value, locations: Value| json!({ "toolCall": { "kind": "edit", "rawInput": input, "locations": locations } });
        assert!(allowed(&work, &[], &call(json!({ "filePath": "notes/a.md" }), json!([]))));
        assert!(allowed(&work, &[], &call(json!({ "filePath": work.join("new/b.md").display().to_string() }), json!([]))));
        assert!(allowed(&work, &[], &json!({ "toolCall": { "kind": "execute", "rawInput": { "command": "ls" } } })));
        assert!(!allowed(&work, &[], &call(json!({ "filePath": "../elsewhere/x" }), json!([]))));
        assert!(!allowed(&work, &[], &call(json!({}), json!([{ "path": outside.join("x").display().to_string() }]))));
        assert!(!allowed(&work, &[], &call(json!({ "paths": ["notes", "/etc/passwd"] }), json!([]))));
        assert!(!allowed(&work, &[], &call(json!({ "path": "link/secret" }), json!([]))));
        assert!(!allowed(&work, &[], &json!({ "toolCall": { "kind": "switch_mode" } })));
        // A folder given beside the working one is as inside: the outside one becomes reachable, only by its full path.
        assert!(allowed(&work, std::slice::from_ref(&outside), &call(json!({}), json!([{ "path": outside.join("x").display().to_string() }]))));
        assert!(!allowed(&work, std::slice::from_ref(&outside), &call(json!({ "paths": ["/etc/passwd"] }), json!([]))));
        // Paths may be anywhere in the request, written as an absolute, home or parent path.
        assert!(!allowed(&work, &[], &json!({ "toolCall": { "kind": "other", "rawInput": { "patterns": ["/etc/*"] } } })));
        assert!(!allowed(&work, &[], &json!({ "toolCall": { "kind": "other", "rawInput": { "args": { "target": "~/.ssh/id_rsa" } } } })));
        assert!(!allowed(&work, &[], &json!({ "toolCall": { "kind": "other", "rawInput": { "list": ["notes", "../x"] } } })));
        assert!(!allowed(&work, &[], &json!({ "toolCall": { "kind": "other" }, "patterns": ["/var/log/*"] })));
        assert!(!allowed(&work, &[], &call(json!({ "path": "~root/x" }), json!([]))));
        // An outside-the-folder question with nothing to show where it is stays refused; with a path inside, not.
        assert!(!allowed(&work, &[], &json!({ "toolCall": { "kind": "other", "title": "external_directory" } })));
        assert!(allowed(&work, &[], &json!({ "toolCall": { "kind": "other", "title": "external_directory", "rawInput": { "path": "notes" } } })));
    }

    #[test]
    fn a_chat_that_reaches_the_whole_computer_is_kept_only_from_the_server_s_data() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data");
        let setup = ChatSetup { workdir: data.join("workspaces/b"), server_dir: data.clone(), whole_computer: true, ..Default::default() };
        let read = |path: String| json!({ "toolCall": { "kind": "read", "rawInput": { "filePath": path } } });
        let documents = dir.path().join("Documents/site/src/page.tsx").display().to_string();
        assert!(reaches(&setup, &read(documents.clone())), "a project elsewhere is reached");
        assert!(!allowed(&setup.workdir, &[], &read(documents)), "in its folders it is not");
        assert!(reaches(&setup, &json!({ "toolCall": { "kind": "other", "title": "external_directory" } })));
        assert!(reaches(&setup, &read(data.join("workspaces/b/notes.md").display().to_string())), "its own folder in the data is open");
        assert!(!reaches(&setup, &read(data.join("openrustbot.sqlite").display().to_string())), "the server's database is not");
        assert!(!reaches(&setup, &read("../other/notes.md".into())), "nor another bot's folder");
        assert!(!reaches(&setup, &json!({ "toolCall": { "kind": "switch_mode" } })), "nor a change of the agent's mode");
    }

    #[test]
    fn effort_goes_to_the_nearest_level_the_agent_offers() {
        let offered = ["default", "low", "high", "max"];
        assert_eq!(thought_level("low", &offered), Some("low"));
        assert_eq!(thought_level("medium", &offered), Some("low"));
        assert_eq!(thought_level("xhigh", &offered), Some("high"));
        assert_eq!(thought_level("max", &offered), Some("max"));
        assert_eq!(thought_level("nonsense", &offered), None);
        assert_eq!(thought_level("high", &["default"]), None);
    }

    #[test]
    fn model_choices_are_read_flat_or_in_groups() {
        let flat = json!({ "options": [{ "value": "a/x", "name": "A X" }, { "value": "b/y", "name": "B Y" }] });
        assert_eq!(values(&flat), [("a/x".into(), "A X".into()), ("b/y".into(), "B Y".into())]);
        let grouped = json!({ "options": [{ "group": "g", "name": "G", "options": [{ "value": "a/x", "name": "A X" }] }] });
        assert_eq!(values(&grouped), [("a/x".into(), "A X".into())]);
    }

    #[test]
    fn the_catalog_names_each_engine_once() {
        let mut ids: Vec<_> = AGENTS.iter().map(|a| a.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), AGENTS.len());
        assert!(spec("opencode").is_some() && spec("nope").is_none());
    }

    #[test]
    fn a_step_that_would_change_a_folder_kept_as_it_is_is_refused() {
        let (work, locked) = (Path::new("/w"), vec![PathBuf::from("/w/docs")]);
        let ask = |kind: &str, input: Value| json!({ "toolCall": { "kind": kind, "rawInput": input } });
        assert!(changes_locked(work, &locked, &ask("edit", json!({ "path": "/w/docs/a.md" }))));
        assert!(changes_locked(work, &locked, &ask("execute", json!({ "command": "rm -rf docs" }))));
        assert!(!changes_locked(work, &locked, &ask("read", json!({ "path": "/w/docs/a.md" }))), "reading is free");
        assert!(!changes_locked(work, &locked, &ask("edit", json!({ "path": "/w/src/a.rs" }))));
        assert!(!changes_locked(work, &[], &ask("edit", json!({ "path": "/w/docs/a.md" }))));
    }
}
