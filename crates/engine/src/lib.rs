//! Agent drivers. A chat owns one [`Driver`]; the driver keeps the agent process open between turns and
//! turns its output into [`Event`]s. Drivers are an enum rather than trait objects: there are few of them
//! and their methods are async.

pub mod acp;
pub mod agents;
pub mod antigravity_plan;
pub mod claude;
mod claude_models;
mod claude_question;
mod codex_tool_servers;
mod claude_words;
pub mod codex;
mod codex_home;
pub mod codex_plan;
pub mod codezal;
pub mod complete;
pub mod locked;
pub mod opencode_plan;
pub mod output;
pub mod pictures;
pub mod plan;
pub mod platform;
pub mod reach;
pub mod safety;
pub mod script;
pub mod seatbelt;
pub mod sign_in;
pub mod skill_loads;
pub mod step_paths;
mod step_error;
mod step_input;
mod step_unread;
pub use claude::unasked::Woke;
pub use step_error::step_error;
pub mod trouble;
pub mod unseen;
mod user_home;
pub mod voice_notes;

/// A turn that ended because the agent took as many steps as it may in one turn.
pub const OUT_OF_STEPS: &str = "The agent took as many steps as it may in one turn. Send \"continue\" to let it go on.";
pub mod walls;

use std::path::PathBuf;

/// What a running turn reports.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Text appended to the turn.
    Text(String),
    /// Text of the turn that no longer counts, exactly as it was sent last: the engine lost the message in the middle
    /// and writes it again from its start.
    TakenBack(String),
    /// What the model thinks before it answers or acts, appended to the thought it is writing. Shown apart from
    /// the answer, so the person sees the bot at work during the seconds before its first word.
    Thought(String),
    ToolStarted { id: String, name: String },
    /// What the model says it does with a tool call it started ("Checking the disk space"), in its own words.
    ToolTitled { id: String, title: String },
    /// How far a call that writes a file is, now and then while the model still writes it: the file's path, how many
    /// lines there are and the last of them.
    Writing { id: String, path: String, lines: u32, text: String },
    /// What a tool call was asked, as a digest of its input: the same call made again has the same one.
    ToolAsked { id: String, digest: u64 },
    /// Why a tool call failed, in its tool's words, sent just before the `ToolEnded` that says it failed.
    ToolError { id: String, error: String },
    ToolEnded { id: String, failed: bool },
    /// A step loaded a skill: by its name, with the `SKILL.md` it read when it names one.
    SkillLoaded { skill: String, path: Option<String> },
    /// What the turn used, sent once just before it ends when the engine reports it.
    Usage(Usage),
    /// What the turn has used so far, all of it each time, from an engine that reports it as the turn goes (Claude,
    /// Codex, and agents that name their cost);
    /// what keeps a turn to a spending limit. Not recorded: the turn's `Usage` holds it all.
    Spent(Usage),
    /// How much of the subscription's usage limits is used, as the turn's engine last heard it (Claude). Not part of
    /// the turn: what every bot on the same login runs against.
    Plan(Vec<plan::PlanWindow>),
    /// What the engine knows of why the turn is about to fail, sent just before `Ended(Failed)` when it knows more
    /// than the text says (Claude names the limit and when it resets).
    Trouble(trouble::Trouble),
    /// Something the person should know while the turn goes on, which is not part of the answer.
    Notice(Notice),
    /// The turn is over; no more events follow for it.
    Ended(End),
}

/// What an engine tells of itself during a turn, for the chat to show apart from the answer.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    /// The model's service did not answer and is asked again: `reachable` false when nothing came back at all. The
    /// try and how many there may be, when the engine says.
    Retrying { tries: Option<(u32, u32)>, reachable: bool },
    /// Tool servers the agent was given that did not start, by name: the bot works without their tools.
    ToolsFailed(Vec<String>),
    /// The agent summed up the earlier conversation to make room, so details from long ago may be missed.
    Compacted,
    /// The answer was cut short by the model's limit on one answer (`steps` false) or on a turn's steps (true); what
    /// was written stays, and "continue" lets the agent go on.
    CutShort { steps: bool },
    /// The model's service gave the turn to another model than the one chosen (Codex).
    Rerouted { from: String, to: String },
}

/// What one turn used, per model, as the engine reports it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Usage {
    pub models: Vec<ModelUsage>,
}

/// One model's share of a turn. Input counts only what was not read from or written to the prompt cache, so the
/// four token counts add up to everything the model took and gave, whichever engine reported them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ModelUsage {
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    /// In US dollars at the provider's list prices; none when the engine could not price it.
    pub cost_usd: Option<f64>,
}

impl ModelUsage {
    pub fn is_empty(&self) -> bool {
        self.input_tokens == 0
            && self.output_tokens == 0
            && self.cache_read_tokens == 0
            && self.cache_write_tokens == 0
            && self.cost_usd.unwrap_or(0.0) <= 0.0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum End {
    Done,
    Stopped,
    Failed(String),
}

/// A step an agent asks leave for, as the engine reports it. What an engine carries differs, so every part but the
/// tool's name may be empty.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PermissionRequest {
    /// The tool, as one name across engines: `Bash` for any command, otherwise the tool's own name
    /// (`Edit`, `mcp__server__tool`).
    pub tool: String,
    /// The command line when the step runs one.
    pub command: Option<String>,
    /// What the engine gave as the tool's input (a file path, a pattern, a url), as it came.
    pub input: serde_json::Value,
    /// What the engine says in words about the step (a title, a reason), for an engine that gives no input.
    pub summary: Option<String>,
}

/// The answer to a [`PermissionRequest`].
#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    Allow,
    /// Refused, with the reason the agent is told.
    Deny(String),
}

pub type DecisionFuture = std::pin::Pin<Box<dyn std::future::Future<Output = Decision> + Send>>;

/// Decides the permission requests of an agent, possibly after asking a person. Its future may take long; the driver
/// never waits on it inside `next_event`, so a stop is never held up by it.
pub trait PermissionGate: Send + Sync {
    fn decide(&self, request: PermissionRequest) -> DecisionFuture;
}

/// A gate a chat's agent asks. Without one the agent has full access, as every request is answered yes.
#[derive(Clone)]
pub struct Gate(pub std::sync::Arc<dyn PermissionGate>);

impl std::fmt::Debug for Gate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Gate")
    }
}

/// Decides `request` on a task of its own and writes `reply(decision)` to the agent when it is decided.
pub(crate) fn answer_later(
    gate: &Gate,
    request: PermissionRequest,
    to_cli: tokio::sync::mpsc::UnboundedSender<String>,
    reply: impl FnOnce(Decision) -> serde_json::Value + Send + 'static,
) {
    // A command no access lets run is refused before anyone is asked about it, whatever the engine.
    if let Some(command) = request.command.as_deref().filter(|c| request.tool == "Bash" && safety::catastrophic(c)) {
        tracing::warn!(command, "refused a command that is never run");
        let _ = to_cli.send(reply(Decision::Deny(safety::REFUSED.to_owned())).to_string() + "\n");
        return;
    }
    let decide = gate.0.decide(request);
    tokio::spawn(async move {
        let decision = decide.await;
        let _ = to_cli.send(reply(decision).to_string() + "\n");
    });
}

/// Where and how a chat's agent runs.
#[derive(Debug, Clone, Default)]
pub struct ChatSetup {
    /// Asked for every step the agent wants leave for; none is full access.
    pub permissions: Option<Gate>,
    /// The agent's working folder.
    pub workdir: PathBuf,
    /// Folders the agent reaches beside its working folder, and may write in like in it.
    pub extra_dirs: Vec<PathBuf>,
    /// Folders the person keeps as they are: the agent reads them but changes nothing in them, though they lie in a
    /// folder it writes in.
    pub locked_dirs: Vec<PathBuf>,
    /// The agent reaches the whole computer rather than only its folders, all but the server's own data (see
    /// [`reach`]).
    pub whole_computer: bool,
    /// The working folder is a project of the person's, not one the server made: its own agent settings (hooks,
    /// permission rules) are not the bot's.
    pub project: bool,
    /// A folder only the server reads, for files the agent is started with (mode 0700).
    pub private_dir: PathBuf,
    /// The server's own data folder (its database, other chats' folders): where a sandbox lets the agent write, it
    /// writes there only in the folders it works in.
    pub server_dir: PathBuf,
    /// The agent's own session id. The first turn creates it, later processes resume it.
    pub session_id: String,
    /// Whether a turn already ran in this session, so a new process must resume rather than create it.
    pub resume: bool,
    /// The bot's model; the engine's default when none.
    pub model: Option<String>,
    /// How hard the model thinks (`low` … `max`); the model's default when none.
    pub effort: Option<String>,
    /// The bot's own instructions, added to the agent's system prompt.
    pub instructions: Option<String>,
    /// The server's tools for this process.
    pub mcp: Option<McpEndpoint>,
    /// The agent may only look: an engine with a sandbox of its own keeps it from writing, besides the gate.
    pub read_only: bool,
    /// Each turn starts with a plan the person approves before anything is changed (Claude's plan mode); the plan
    /// comes to the gate as an `ExitPlanMode` request.
    pub plan_first: bool,
    /// The account the agent runs as when it is not the server's default sign-in (Claude only).
    pub credential: Option<Credential>,
    /// A stronger Claude model the agent may consult mid-turn (Claude only); the CLI drops it when the agent's own
    /// model outranks it.
    pub advisor_model: Option<String>,
    /// Nothing is likely to read this process's prompt cache an hour on (a scheduled run whose next one is far off):
    /// Claude keeps it five minutes, which costs less to write than the hour a signed-in account gets otherwise.
    pub short_cache: bool,
    /// The server asks for the hour-long prompt cache on API keys too (`ServerSettings::prompt_cache_hour`), and
    /// this process is not one nothing reads an hour on.
    pub cache_hour: bool,
    /// The most context the chat builds up before it is summarised, in tokens ([`context_limit`]).
    pub context_limit: u64,
}

impl ChatSetup {
    /// The environment that sets how long the Claude CLI keeps its prompt cache: five minutes for a process nothing
    /// reads an hour on, the hour when the server asks for it (an API key gets five minutes unless asked; a signed-in
    /// account has the hour already), and the CLI's own choice otherwise.
    pub fn claude_cache_env(&self) -> &'static [(&'static str, &'static str)] {
        if self.short_cache {
            &[("CLAUDE_CODE_PROMPT_CACHE_TTL", "5m"), ("CLAUDE_CODE_SUBAGENT_PROMPT_CACHE_TTL", "5m")]
        } else if self.cache_hour {
            &[("ENABLE_PROMPT_CACHING_1H", "1")]
        } else {
            &[]
        }
    }
}

/// The context limit a chat has when the server sets none: every call pays for the whole context, and a turn after a
/// pause finds the provider's cache cold and writes all of it again, so a large window filled to the brim costs
/// several dollars a turn on the larger models before the bot does anything.
pub const DEFAULT_CONTEXT_LIMIT: u64 = 200_000;
/// The smallest context limit the server takes: below it a chat would be summarised every few turns.
pub const MIN_CONTEXT_LIMIT: u64 = 20_000;
pub const MAX_CONTEXT_LIMIT: u64 = 1_000_000;

/// The context limit for a setting of `tokens`: 0, or one out of range, is the default.
pub fn context_limit(tokens: u64) -> u64 {
    if (MIN_CONTEXT_LIMIT..=MAX_CONTEXT_LIMIT).contains(&tokens) { tokens } else { DEFAULT_CONTEXT_LIMIT }
}

/// A credential an agent CLI is started with, in its environment and nowhere else.
#[derive(Clone, PartialEq)]
pub struct Credential {
    pub kind: CredentialKind,
    pub secret: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialKind {
    /// A token from `claude setup-token`.
    Token,
    ApiKey,
}

impl CredentialKind {
    /// The environment variable the CLI reads it from.
    pub fn env(self) -> &'static str {
        match self {
            CredentialKind::Token => "CLAUDE_CODE_OAUTH_TOKEN",
            CredentialKind::ApiKey => "ANTHROPIC_API_KEY",
        }
    }
}

// A setup is logged and printed in test failures; the secret must never be in either.
impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credential").field("kind", &self.kind).field("secret", &"<hidden>").finish()
    }
}

/// Where the agent reaches the server's MCP tools, and the key that names its chat.
#[derive(Debug, Clone)]
pub struct McpEndpoint {
    pub url: String,
    pub key: String,
    /// The person's connections the server passes on, by slug: each is one more MCP server at `<url>/c/<slug>`,
    /// opened with the same key, whose tools the agent sees as `mcp__<slug>__<tool>`.
    pub connections: Vec<String>,
}

impl McpEndpoint {
    /// Every server the agent is given, by name: the server's own tools first.
    pub fn servers(&self) -> Vec<(String, String)> {
        let mut out = vec![(MCP_SERVER_NAME.to_owned(), self.url.clone())];
        for slug in &self.connections {
            if slug != MCP_SERVER_NAME {
                out.push((slug.clone(), format!("{}/c/{slug}", self.url.trim_end_matches('/'))));
            }
        }
        out
    }
}

/// The MCP server's name as the agents see it; tool names become `mcp__openrustbot__<tool>`.
pub const MCP_SERVER_NAME: &str = "openrustbot";
/// The server's tool that leaves an emoji on the person's message; a turn may end with it and no words.
pub const REACT_TOOL: &str = "react";

/// How long an agent waits for one of the server's tools. Claude stops at a minute by default, and a bot asking
/// another bot waits for its answer up to ten minutes.
pub const MCP_TOOL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(11 * 60);

/// The only variables an agent CLI gets from the server's environment. Everything else, the server's access
/// key and secrets included, stays out. The network's proxy and the certificates it trusts go along: behind a
/// company proxy an agent reaches its provider only through them.
/// On Windows a program also needs the system's folder, the user's profile folders and the extensions it may start.
#[cfg(not(windows))]
pub(crate) const PASSED_ENV: &[&str] = &[
    "PATH", "HOME", "USER", "LOGNAME", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE", "TERM", "HTTPS_PROXY", "https_proxy", "HTTP_PROXY",
    "http_proxy", "ALL_PROXY", "all_proxy", "NO_PROXY", "no_proxy", "SSL_CERT_FILE", "SSL_CERT_DIR", "NODE_EXTRA_CA_CERTS",
    "REQUESTS_CA_BUNDLE", "CURL_CA_BUNDLE",
];
#[cfg(windows)]
pub(crate) const PASSED_ENV: &[&str] = &[
    "PATH", "HOME", "USER", "LOGNAME", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE", "TERM", "HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY",
    "NO_PROXY", "SSL_CERT_FILE", "SSL_CERT_DIR", "NODE_EXTRA_CA_CERTS", "REQUESTS_CA_BUNDLE", "CURL_CA_BUNDLE", "SystemRoot", "SystemDrive", "windir",
    "ComSpec", "PATHEXT", "TEMP", "TMP", "USERPROFILE", "USERNAME", "APPDATA", "LOCALAPPDATA", "ProgramData", "ProgramFiles",
    "ProgramFiles(x86)", "HOMEDRIVE", "HOMEPATH",
];

pub(crate) use platform::{replace_private, write_private};

/// Work an agent started that goes on with no turn running: a command, or a sub-agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundWork {
    /// As the agent names it, to stop it by.
    pub id: String,
    /// What it does, in the agent's words.
    pub what: String,
    /// When it began, in milliseconds since the epoch.
    pub since: Option<i64>,
}

pub enum Driver {
    Claude(Box<claude::Claude>),
    Codezal(Box<codezal::Codezal>),
    Codex(Box<codex::Codex>),
    /// Any other agent that speaks the Agent Client Protocol.
    Agent(Box<agents::Agent>),
    Script(script::Script),
    /// The chat's agent cannot run, for the reason given (no key for its model provider, say). Every turn
    /// fails with it.
    Unavailable(String),
}

/// The tokens an agent's session holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// The provider keeps them ready for an hour (Claude on a signed-in account).
    ForAnHour(u64),
    /// Of the `window` the model can take in (Codex).
    Of { tokens: u64, window: u64 },
}

impl Held {
    pub fn tokens(self) -> u64 {
        match self {
            Held::ForAnHour(tokens) | Held::Of { tokens, .. } => tokens,
        }
    }
}

impl Driver {
    /// Starts a turn with a person's text. The process is started first if it is not running.
    /// Starts a turn with `text`, without the characters in it that show as nothing ([`unseen`]): the words of a
    /// guest, a chat app or a script reach the agent here, and the person sees them as written.
    pub async fn start_turn(&mut self, text: &str) -> anyhow::Result<()> {
        let text = &*unseen::clean(text);
        match self {
            Driver::Claude(d) => d.start_turn(text).await,
            Driver::Codezal(d) => d.start_turn(text).await,
            Driver::Codex(d) => d.start_turn(text).await,
            Driver::Agent(d) => d.start_turn(text).await,
            Driver::Script(d) => d.start_turn(text).await,
            Driver::Unavailable(why) => Err(anyhow::anyhow!("{why}")),
        }
    }

    /// The next turn answers another bot: it does not stop to have a plan approved, as no person is there to. Only
    /// Claude plans first.
    pub fn plain_next(&mut self) {
        if let Driver::Claude(d) = self {
            d.plain_next();
        }
    }

    /// What the agent's session holds, when summing it up while the chat rests may be worth it.
    pub fn held(&self) -> Option<Held> {
        match self {
            Driver::Claude(d) => d.kept_an_hour().map(Held::ForAnHour),
            Driver::Codex(d) => d.held(),
            _ => None,
        }
    }

    /// Starts a turn that only sums the session up, when the agent can; false when it cannot.
    pub async fn sum_up(&mut self) -> anyhow::Result<bool> {
        match self {
            Driver::Claude(d) => d.sum_up().await.map(|()| true),
            Driver::Codex(d) => d.sum_up(),
            _ => Ok(false),
        }
    }

    /// Ends a turn that sums the session up before it is done, and says what it used. The session is as it was.
    pub async fn leave_summary(&mut self) -> Option<Usage> {
        if let Driver::Codex(d) = self {
            return d.leave_summary().await;
        }
        self.close().await;
        None
    }

    /// Waits, while no turn runs, until the agent starts answering on its own (only Claude does, about background
    /// work that ended), which the driver then runs as a turn, or until what runs in the background changes. Never
    /// ends for the other agents.
    pub async fn unasked(&mut self) -> Woke {
        match self {
            Driver::Claude(d) => d.unasked().await,
            _ => std::future::pending().await,
        }
    }

    /// Takes up, before a turn starts, an answer the agent began (or is about to begin) on its own: true when the
    /// driver now runs it.
    pub async fn adopt_waiting(&mut self) -> bool {
        match self {
            Driver::Claude(d) => d.adopt_waiting().await,
            _ => false,
        }
    }

    /// Whether work the agent started in the background still runs, so its process is not closed for being idle.
    pub fn works_in_background(&self) -> bool {
        match self {
            Driver::Claude(d) => d.works_in_background(),
            _ => false,
        }
    }

    /// The work the agent started in the background that still runs; only Claude tells of it.
    pub fn background(&self) -> &[BackgroundWork] {
        match self {
            Driver::Claude(d) => d.background(),
            _ => &[],
        }
    }

    /// Ends the work `id` of the background; false when no such work runs.
    pub fn stop_background(&mut self, id: &str) -> bool {
        if let Driver::Claude(d) = self { d.stop_background(id) } else { false }
    }

    /// Lets go of an answer taken up that could not be opened as a turn.
    pub fn abandon_unasked(&mut self) {
        if let Driver::Claude(d) = self {
            d.abandon_unasked();
        }
    }

    /// Whether a step of the running turn began that [`Driver::next_event`] has not handed on yet, as the engine's
    /// output stands now. Only engines that tell of a step before they run it can say; the others say false.
    pub async fn step_begun_unread(&mut self) -> bool {
        match self {
            Driver::Claude(d) => d.step_begun_unread(),
            Driver::Codex(d) => d.step_begun_unread().await,
            _ => false,
        }
    }

    /// The next event of the running turn. `None` when no turn runs. Cancel-safe.
    pub async fn next_event(&mut self) -> Option<Event> {
        match self {
            Driver::Claude(d) => d.next_event().await,
            Driver::Codezal(d) => d.next_event().await,
            Driver::Codex(d) => d.next_event().await,
            Driver::Agent(d) => d.next_event().await,
            Driver::Script(d) => d.next_event().await,
            Driver::Unavailable(_) => std::future::pending().await,
        }
    }

    /// Asks the running turn to stop. The turn then ends with [`End::Stopped`].
    pub async fn stop(&mut self) -> anyhow::Result<()> {
        match self {
            Driver::Claude(d) => d.stop().await,
            Driver::Codezal(d) => d.stop().await,
            Driver::Codex(d) => d.stop().await,
            Driver::Agent(d) => d.stop().await,
            Driver::Script(d) => d.stop().await,
            Driver::Unavailable(_) => Ok(()),
        }
    }

    /// Sends a person's words into the running turn; false when this agent cannot take words in the middle of a
    /// turn, or none runs, and they wait for a turn of their own. The words lose what shows as nothing, as a turn's
    /// do ([`Driver::start_turn`]).
    pub fn steer(&mut self, text: &str) -> bool {
        let text = &*unseen::clean(text);
        match self {
            Driver::Claude(d) => d.steer(text),
            _ => false,
        }
    }

    /// [`Driver::steer`] with the saved message the words are, by which [`Driver::unread`] names them.
    pub fn steer_message(&mut self, text: &str, message: &str) -> bool {
        let text = &*unseen::clean(text);
        match self {
            Driver::Claude(d) => d.steer_message(text, Some(message)),
            _ => false,
        }
    }

    /// The saved messages sent into the running turn that wait for the step it is on to end, oldest first.
    pub fn unread(&self) -> Vec<&str> {
        match self {
            Driver::Claude(d) => d.unread().collect(),
            _ => vec![],
        }
    }

    /// Takes the saved messages the agent has not read out of the running turn, each with its words, for a turn of
    /// their own. To be followed by [`Driver::stop`].
    pub fn take_unread(&mut self) -> Vec<(String, String)> {
        match self {
            Driver::Claude(d) => d.take_unread(),
            _ => vec![],
        }
    }

    /// Closes the agent process, if any. The next turn starts it again and resumes the session.
    pub async fn close(&mut self) {
        match self {
            Driver::Claude(d) => d.close().await,
            Driver::Codezal(d) => d.close().await,
            Driver::Codex(d) => d.close().await,
            Driver::Agent(d) => d.close().await,
            Driver::Script(d) => d.close().await,
            Driver::Unavailable(_) => {}
        }
    }

    /// Says whether the coming turn is a person's: codezal keeps the cache of such a turn alive for a while, and
    /// Claude gives up a short-lived one.
    pub fn set_person(&mut self, person: bool) {
        match self {
            Driver::Codezal(d) => d.set_person(person),
            Driver::Claude(d) => d.set_person(person),
            _ => {}
        }
    }

    /// How long the agent may stay open with no turn before it is closed, `idle` unless it says longer.
    pub fn idle_close(&self, idle: std::time::Duration) -> std::time::Duration {
        match self {
            Driver::Codezal(d) => d.idle_close(idle),
            Driver::Claude(d) => d.idle_close(idle),
            _ => idle,
        }
    }

    /// Gives an agent whose session may be lost the recent exchange, to tell the new session it starts in its place.
    /// Claude's lost session is renewed by the server instead, and a script has none.
    pub fn set_recap(&mut self, recap: Option<String>) {
        match self {
            Driver::Agent(d) => d.set_recap(recap),
            Driver::Codex(d) => d.set_recap(recap),
            Driver::Codezal(d) => d.set_recap(recap),
            Driver::Claude(_) | Driver::Script(_) | Driver::Unavailable(_) => {}
        }
    }

    /// Whether the agent's session exists, so a new process must resume it. A script has no session.
    pub fn session_started(&self) -> bool {
        match self {
            Driver::Claude(d) => d.session_started(),
            // Codezal and Codex keep their session's id themselves and start a new one when it is gone.
            Driver::Codezal(_) | Driver::Codex(_) | Driver::Agent(_) | Driver::Script(_) | Driver::Unavailable(_) => true,
        }
    }

    pub fn is_open(&self) -> bool {
        match self {
            Driver::Claude(d) => d.is_open(),
            Driver::Codezal(d) => d.is_open(),
            Driver::Codex(d) => d.is_open(),
            Driver::Agent(d) => d.is_open(),
            Driver::Script(_) | Driver::Unavailable(_) => false,
        }
    }
}

/// How the line that tells a turn what time it is begins, ahead of everything else the turn is sent.
pub const NOW: &str = "[Now: ";

/// How a run's answer is written. Nobody watches a run as it goes, so the short notes an agent writes between its
/// steps only stand in the chat above the report; and a report that reads like a form or a work log (labels, ids,
/// what was looked at and found empty) is harder for the person to take in than one a colleague would write. An answer
/// given while a helper still works ends the run without what the helper finds, and one that only says the work could
/// not be done leaves the run shown as done. It stands here for the scripted agent, which only names it in what it says
/// it was asked.
pub const REPORT_NOTE: &str = "Nobody watches this run as it goes: write nothing between your steps, only your \
    answer once the work is done. That answer is a message the person reads, so write it as a colleague would tell \
    them: plain sentences, what matters to them first, a short paragraph for each thing (who, what, what it needs \
    from them). Leave out headings, field labels, tables and ids unless the routine asks for them, and leave out how \
    you worked: what you looked at, what was empty, what you did not do or change. Say how you worked only where \
    something could not be done. This is about your answer here; what you send elsewhere (a mail, another bot) \
    follows the routine's words. The run ends with your answer, so have the result of a helper you gave part of the work \
    before you answer: later it reaches no one. If you could not do what the routine asks, also call routine_failed with \
    the reason, or the run is shown as done.";

/// `text` with what was said so far before it, for an agent session that started again and remembers nothing of the
/// chat. `said` is the exchange, oldest first.
/// Ends what a new session is told of what came before, ahead of the words it is asked: what follows is the turn.
pub const TOLD_END: &str = "--- End of what came before; the words for this turn follow ---";

pub fn handoff_text(said: &str, text: &str) -> String {
    format!("This chat continues in a new session, which has none of it. What was said so far, oldest first:\n\n{said}\n\nThe person now writes:\n{text}")
}

/// Starts `cmd`, the CLI at `bin`, trying again for a moment while Linux refuses because the file is busy: a process
/// forked elsewhere while the CLI was being written (an install, a test's script) holds the file open for writing until
/// it runs its own program, which takes moments. A short pause on this thread, and only then.
pub(crate) fn start(cmd: &mut tokio::process::Command, bin: &std::path::Path) -> anyhow::Result<tokio::process::Child> {
    const BUSY_TRIES: u32 = 20;
    const BUSY_PAUSE: std::time::Duration = std::time::Duration::from_millis(50);
    let mut busy = 0;
    loop {
        match platform::spawn_tied(cmd) {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && busy < BUSY_TRIES => {
                busy += 1;
                std::thread::sleep(BUSY_PAUSE);
            }
            started => return started.map_err(|e| cannot_start(bin, e)),
        }
    }
}

/// Why a CLI did not start, saying what to do when it is not there: the server installs the CLIs it was not given
/// in the background, and a turn may come before that is done.
pub(crate) fn cannot_start(bin: &std::path::Path, e: std::io::Error) -> anyhow::Error {
    if e.kind() == std::io::ErrorKind::NotFound {
        anyhow::anyhow!("{} is not there; if the server installs it, it is still downloading (see the server log)", bin.display())
    } else {
        anyhow::anyhow!("cannot start {}: {e}", bin.display())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Counts what it is asked and allows it.
    struct Counting(std::sync::atomic::AtomicUsize);
    impl PermissionGate for Counting {
        fn decide(&self, _: PermissionRequest) -> DecisionFuture {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async { Decision::Allow })
        }
    }

    fn bash(command: &str) -> PermissionRequest {
        PermissionRequest { tool: "Bash".into(), command: Some(command.into()), input: serde_json::Value::Null, summary: None }
    }

    #[tokio::test]
    async fn a_command_that_is_never_run_is_refused_before_the_gate_is_asked() {
        let counting = std::sync::Arc::new(Counting(Default::default()));
        let gate = Gate(counting.clone());
        let (to_cli, mut from) = tokio::sync::mpsc::unbounded_channel();
        let reply = |d: Decision| serde_json::json!({ "allowed": d == Decision::Allow });
        answer_later(&gate, bash("sh -c 'rm -rf /'"), to_cli.clone(), reply);
        assert_eq!(from.recv().await.unwrap().trim(), r#"{"allowed":false}"#);
        assert_eq!(counting.0.load(std::sync::atomic::Ordering::SeqCst), 0, "no card for it");
        answer_later(&gate, bash("rm -rf ./build"), to_cli, reply);
        assert_eq!(from.recv().await.unwrap().trim(), r#"{"allowed":true}"#);
        assert_eq!(counting.0.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn an_agent_gets_the_networks_proxy_and_certificates_and_none_of_the_servers_secrets() {
        for name in ["HTTPS_PROXY", "NO_PROXY", "SSL_CERT_FILE", "NODE_EXTRA_CA_CERTS"] {
            assert!(PASSED_ENV.contains(&name), "{name}");
        }
        assert!(!PASSED_ENV.iter().any(|n| n.starts_with("ORB_") || n.starts_with("OPENRUSTBOT_") || n.contains("KEY") || n.contains("TOKEN")));
    }
}
