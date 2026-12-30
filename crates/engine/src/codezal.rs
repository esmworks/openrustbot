//! The `codezal` agent over the Agent Client Protocol (`codezal acp`), one process per chat, for models reached
//! with an API key.
//!
//! The key goes to the process over its standard input (`providers/set`), never on its command line, in its
//! environment or in a file. Each chat's process gets a home of its own (`CODEZAL_HOME`) inside the chat's private
//! folder, so the person's own codezal settings, saved keys and servers do not apply to bots; an empty `AGENTS.md`
//! there keeps the person's own global instructions out of the bots' prompts, and its `config.json` holds the
//! history to the chat's context limit ([`crate::context_limit`]). Without a gate codezal runs its tools without
//! asking; what it still asks about (a removal outside the bot's folder, its key file) is refused, since nobody
//! is there to answer, unless the chat reaches the whole computer ([`crate::reach`]): then it is let through but for
//! the server's own data, a folder kept as it is and a command no access lets run. With a gate (a bot that asks
//! first, a routine that only looks, a run that outside words started) its sessions start in codezal's asking mode;
//! a resumed session that is not in it is left for a new one, and a new one that is not is not used. That mode asks
//! about each command, file change, web fetch and search, MCP tool and step outside the folder; what reaches past
//! the bot's folders (or, in a chat that reaches the whole computer, the server's data), changes a kept folder or
//! the chat's codezal home, or changes codezal's mode is refused, and the gate decides the rest. What it does not
//! ask about reads, keeps the session's own state (a wakeup, a background command's output) or hands work to a
//! subagent, whose own steps ask in the same mode.
//!
//! **Walls.** Codezal runs its tools in its own process, as the server's user, so the whole process is put behind
//! [`crate::walls`] when the server names folders to hide (its data): the bot's own folders, the chat's codezal home
//! and codezal's program are opened again, and nothing else there, neither the database, the access key, nor the
//! other chats' and people's folders, is read or written. Where the home is inside a hidden folder (the container's
//! is the data folder) the tools get one of the chat's own, so what they keep in it (caches, settings) still works.
//!
//! Codezal names a session itself. The chat keeps that name in its private folder and resumes the session with it
//! in the next process; a session that is gone is started again.

use crate::acp::{self, Launch, Link, Msg, Recv, Spend, Stream};
use crate::walls::moved_home;
use crate::{ChatSetup, End, Event, ModelUsage, Usage, replace_private, write_private};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Duration;
use tokio::time::Instant;

/// Minutes codezal keeps the provider's cache of a person's turn alive after it, so an answer within them reads the
/// conversation from the cache rather than writing it all again. A turn nobody waits on (a routine's, a task's)
/// keeps none: nobody answers it soon.
pub const KEEP_WARM_MINUTES: u64 = 30;

/// A `session/prompt` for `text`, asking codezal to keep the cache alive `keep` minutes after it, or with `hour` to
/// write it for an hour; a codezal from before either ignores the ask.
fn prompt_params(session: &str, text: &str, keep: u64, hour: bool) -> Value {
    json!({
        "sessionId": session,
        "prompt": [{ "type": "text", "text": text }],
        "_meta": { "codezal": { "keepCacheWarm": keep, "cacheTtl": if hour { "1h" } else { "5m" } } },
    })
}

/// Whether the session a `session/new` or `session/resume` response opened asks before each step that is not a read:
/// codezal's asking mode, or its plan mode, which asks about the rest as well.
fn asks_in(response: &Value) -> bool {
    matches!(response.pointer("/result/modes/currentModeId").and_then(Value::as_str), Some("ask" | "plan"))
}

/// Where codezal keeps the rules an "always allow" answer leaves, in its home.
const PERMISSIONS_FILE: &str = "permissions.json";

/// Codezal's settings for a chat's home: the file is codezal's own `config.json`, which nothing else writes there.
/// `asks` starts its sessions in the asking mode, so each step that is not a read reaches the chat's gate; a
/// project's own file may ask more, never less.
fn home_config(limit: u64, asks: bool) -> String {
    let compaction = json!({ "limitTokens": crate::context_limit(limit) });
    if asks { json!({ "compaction": compaction, "defaultMode": "ask" }) } else { json!({ "compaction": compaction }) }.to_string()
}

/// How the server starts `codezal`. Shared by every chat.
#[derive(Debug, Clone)]
pub struct CodezalConfig {
    pub bin: PathBuf,
    /// When set, every line read from the agent, and the lines written to it apart from the provider's key, are
    /// appended here as JSON (`{"dir":"in"|"out","line":…}`), for recording fixtures.
    pub transcript: Option<PathBuf>,
    /// Folders a chat's process may not open, such as the server's data, which holds every person's chats and the
    /// owner's key; the chat's own folders inside them are opened again. Empty runs codezal as the server's user is,
    /// for tests and for a place where something else is the boundary.
    pub hidden: Vec<PathBuf>,
}

impl Default for CodezalConfig {
    fn default() -> Self {
        CodezalConfig { bin: "codezal".into(), transcript: None, hidden: vec![] }
    }
}

/// The model providers a person can give a key for. `custom` is the person's own OpenAI-compatible endpoint
/// (Ollama, a gateway).
pub const PROVIDERS: &[(&str, &str)] = &[
    ("anthropic", "Anthropic"),
    ("openai", "OpenAI"),
    ("openrouter", "OpenRouter"),
    ("xai", "xAI"),
    ("gemini", "Google Gemini"),
    ("deepseek", "DeepSeek"),
    // A subscription, not pay-per-use; codezal sends the per-conversation header it requires.
    ("opencode-go", "OpenCode Go"),
    ("venice", "Venice"),
    ("custom", "Own endpoint (OpenAI-compatible)"),
];

/// How each provider is reached: the API codezal speaks to it and its address.
fn wire(provider: &str) -> (&'static str, &'static str) {
    match provider {
        "anthropic" => ("anthropic", "https://api.anthropic.com"),
        "openai" => ("_openai-responses", "https://api.openai.com/v1"),
        "openrouter" => ("openai", "https://openrouter.ai/api/v1"),
        "xai" => ("_openai-responses", "https://api.x.ai/v1"),
        // Google's OpenAI-compatible address; its own API, which makes pictures and videos, is one level up.
        "gemini" => ("openai", "https://generativelanguage.googleapis.com/v1beta/openai"),
        "deepseek" => ("openai", "https://api.deepseek.com"),
        "opencode-go" => ("openai", "https://opencode.ai/inference/go/openai/v1"),
        "venice" => ("openai", "https://api.venice.ai/api/v1"),
        _ => ("openai", ""),
    }
}

/// How a provider is reached: the API codezal speaks to it, its address, and the header that carries its key.
pub fn endpoint(p: &Provider) -> (&'static str, String, Vec<(String, String)>) {
    let (api, address) = wire(&p.id);
    let base = p.base_url.clone().filter(|u| !u.trim().is_empty()).unwrap_or_else(|| address.to_owned());
    // An own endpoint that is OpenAI's own address is spoken to as OpenAI is: its newer models answer only there.
    let api = if p.id == "custom" && host_of(&base) == "api.openai.com" { "_openai-responses" } else { api };
    let mut headers = vec![];
    if !p.api_key.is_empty() {
        if api == "anthropic" {
            headers.push(("x-api-key".to_owned(), p.api_key.clone()));
        } else {
            headers.push(("Authorization".to_owned(), format!("Bearer {}", p.api_key)));
        }
    }
    (api, base.trim().trim_end_matches('/').to_owned(), headers)
}

/// The model id a provider is sent for `id`. Venice puts a system prompt of its own before the bot's instructions
/// unless told not to, and takes that in the model's name from a client that cannot add fields to the request.
pub fn sent_id<'a>(provider: &str, id: &'a str) -> std::borrow::Cow<'a, str> {
    if provider == "venice" && !id.contains("include_venice_system_prompt=") {
        let joint = if id.contains(':') { '&' } else { ':' };
        return format!("{id}{joint}include_venice_system_prompt=false").into();
    }
    id.into()
}

/// Codezal names a model with its provider as `provider::model`, so a model id with slashes in it
/// (`moonshotai/kimi-k2` on OpenRouter) is never read as another provider's.
const MODEL_SEPARATOR: &str = "::";

/// A bot's model, `provider/model` (`openrouter/moonshotai/kimi-k2`): the provider and the model id.
pub fn split_model(model: &str) -> Option<(&str, &str)> {
    let (provider, id) = model.split_once('/')?;
    (PROVIDERS.iter().any(|(p, _)| *p == provider) && !id.is_empty()).then_some((provider, id))
}

/// Why `model` is not one a codezal bot can use, in words for the person; `None` when it is.
pub fn model_problem(model: &str) -> Option<String> {
    let providers = PROVIDERS.iter().map(|(p, _)| *p).collect::<Vec<_>>().join(", ");
    match model.split_once('/') {
        _ if split_model(model).is_some() => None,
        Some((provider, id)) if !provider.is_empty() && !id.is_empty() => {
            Some(format!("This server has no provider {provider}; a codezal bot's model starts with one of: {providers}."))
        }
        _ => Some(format!("Choose this bot's model as provider/model, for example openrouter/moonshotai/kimi-k2 (providers: {providers}).")),
    }
}

/// The provider a codezal process uses, with the key the bot's owner gave for it.
#[derive(Clone)]
pub struct Provider {
    pub id: String,
    pub api_key: String,
    /// The endpoint: required for `custom`, otherwise the provider's own address is used.
    pub base_url: Option<String>,
}

impl std::fmt::Debug for Provider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Provider").field("id", &self.id).field("base_url", &self.base_url).finish_non_exhaustive()
    }
}

/// How long a new process may take to start, connect the server's tools and open its session.
const SETUP_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a turn told to stop has to end before its process is ended with it.
const STOP_GRACE: Duration = Duration::from_secs(15);

/// The JSON-RPC error code codezal answers a session it does not have with.
const NOT_FOUND: i64 = -32002;

/// Where a process is on its way to the first turn, by the id of the request it waits on.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Phase {
    Initialize(u64),
    Provider(u64),
    /// `session/resume` (with `resuming`) or `session/new`.
    Session { id: u64, resuming: bool },
    /// `session/set_config_option` with the bot's effort, which a session does not keep.
    Thinking(u64),
    /// Turns can be sent; the running turn's prompt, if one runs.
    Ready { prompt: Option<u64> },
}

pub struct Codezal {
    config: CodezalConfig,
    setup: ChatSetup,
    provider: Provider,
    link: Option<Link>,
    phase: Phase,
    deadline: Option<Instant>,
    /// Codezal's id of the chat's session, once it is open.
    session: Option<String>,
    queue: VecDeque<Event>,
    running: bool,
    stop_requested: bool,
    /// The turn's text while the process gets ready for it.
    waiting: Option<String>,
    stream: Stream,
    /// The session's cost as codezal reports it: its total, so a turn's cost is the difference.
    spend: Spend,
    /// The coming or last turn is a person's, whose cache is kept alive after it ([`KEEP_WARM_MINUTES`]).
    person: bool,
    /// The chat's session could not be resumed, so the one started in its place is told the recap with its first
    /// turn.
    lost: bool,
    /// The recent exchange, given by the server before a turn for a session that may be lost.
    recap: Option<String>,
    /// Whether the running turn has told the session its conversation was summed up: codezal may sum it up more than
    /// once in a turn, and once is what the person needs to know.
    summed_up: bool,
    /// The turn's tool calls, which a permission request may name by id alone.
    calls: acp::Calls,
}

/// How codezal tells, as a thought, that it summed the conversation up. Its other notes about the context (output of
/// older tool calls cleared) lose nothing the model cannot get again, and are not told.
const SUMMED_UP: &str = "[Earlier conversation summarised to free context";

impl Codezal {
    pub fn new(config: CodezalConfig, setup: ChatSetup, provider: Provider) -> Self {
        Codezal {
            config,
            setup,
            provider,
            link: None,
            phase: Phase::Ready { prompt: None },
            deadline: None,
            session: None,
            queue: VecDeque::new(),
            running: false,
            stop_requested: false,
            waiting: None,
            stream: Stream::failing_by_exit(),
            spend: Spend::default(),
            person: false,
            lost: false,
            recap: None,
            summed_up: false,
            calls: acp::Calls::default(),
        }
    }

    /// Gives the recent exchange, for a session started in place of a lost one.
    pub fn set_recap(&mut self, recap: Option<String>) {
        self.recap = recap;
    }

    /// Says whether the coming turn is a person's.
    pub fn set_person(&mut self, person: bool) {
        self.person = person;
    }

    /// How long the process may stay open with no turn: past the time its cache is kept alive after a person's
    /// turn, which it does, and `idle` otherwise.
    pub fn idle_close(&self, idle: Duration) -> Duration {
        if self.person && !self.cache_hour() { idle.max(Duration::from_secs((KEEP_WARM_MINUTES + 1) * 60)) } else { idle }
    }

    /// Whether the prompt is cached for an hour: asked by the server, and on Anthropic's own API, as an endpoint that
    /// relays its API may refuse the lifetime. Such a cache needs no keeping alive after a turn.
    fn cache_hour(&self) -> bool {
        self.setup.cache_hour && self.provider.id == "anthropic" && self.provider.base_url.is_none()
    }

    pub fn is_open(&self) -> bool {
        self.link.is_some()
    }

    pub fn pid(&self) -> Option<u32> {
        self.link.as_ref().and_then(Link::pid)
    }

    pub async fn start_turn(&mut self, text: &str) -> anyhow::Result<()> {
        anyhow::ensure!(!self.running, "a turn is already running");
        let model = self.setup.model.clone().unwrap_or_default();
        if let Some(why) = model_problem(&model) {
            anyhow::bail!("{why}");
        }
        let Some((provider, _)) = split_model(&model) else {
            anyhow::bail!("The model {model} is not a provider/model pair.");
        };
        anyhow::ensure!(provider == self.provider.id, "The model's provider is {provider}, but the key given is for {}.", self.provider.id);
        self.stop_requested = false;
        self.stream.reset();
        self.calls.clear();
        self.forget_exited();
        if self.link.is_none() {
            self.link = Some(self.spawn()?);
            self.deadline = Some(Instant::now() + SETUP_TIMEOUT);
            // No file system or terminal of the client's: codezal uses its own tools.
            let id = self.request("initialize", json!({ "protocolVersion": 1, "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false } }));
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
            match link.recv(self.deadline).await {
                Recv::Line(line) => self.feed(&line).await,
                Recv::Timeout if self.stop_requested && matches!(self.phase, Phase::Ready { prompt: Some(_) }) => {
                    tracing::warn!("codezal did not stop when asked; ending its process");
                    self.close_process().await;
                    self.queue.push_back(Event::Ended(End::Stopped));
                }
                Recv::Timeout => self.fail_setup("Codezal did not get ready in time.").await,
                Recv::Closed => {
                    let Some(link) = self.link.take() else { continue };
                    let exit = link.exited().await;
                    self.phase = Phase::Ready { prompt: None };
                    tracing::warn!(status = %exit.status, stderr = %crate::output::logged(&exit.stderr), "codezal exited during a turn");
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
                let ours = params.get("sessionId").and_then(Value::as_str) == self.session.as_deref();
                let update = params.get("update").unwrap_or(&Value::Null);
                if ours && matches!(self.phase, Phase::Ready { prompt: Some(_) }) {
                    self.update(update);
                } else if ours && update["sessionUpdate"] == "usage_update" {
                    // The total a session opened again tells before its response: without it the first turn of a
                    // new process has nothing to compare with, and the price list counts only the turn's own calls,
                    // leaving out a summary of the conversation and the advisor's and reviewer's calls.
                    self.spend.update(update);
                }
            }
            Some(Msg::Response { id, value }) => self.response(id, &value).await,
            Some(Msg::Notification { .. }) => {}
            None => tracing::debug!(line, "codezal printed a line that is not JSON-RPC"),
        }
    }

    /// A request of the agent's: a permission request goes to the chat's gate when it has one; without one nobody
    /// is there to answer, so what codezal asks about is refused.
    fn answer(&mut self, method: &str, id: Value, params: &Value) {
        let reply = if method == "session/request_permission" {
            // A request may name its call by id alone, with what it does told in the call before it.
            let params = &self.calls.complete(params);
            let title = params.pointer("/toolCall/title").unwrap_or(&Value::Null);
            let refused = self.refused(params);
            if refused.is_none() && let (Some(gate), Some(link)) = (&self.setup.permissions, &self.link) {
                acp::ask_gate(gate, link.sender(), id, params);
                return;
            }
            // Without a gate only a chat that reaches the whole computer is let through.
            let allow = self.setup.whole_computer && refused.is_none();
            tracing::info!(title = %title, allow, "codezal asked for permission");
            if allow {
                acp::permission_answer(id, acp::pick_option(params, "allow"))
            } else {
                acp::refusal(id, params, refused.as_deref().unwrap_or("It needs someone's yes, and nobody is there to ask in this chat."))
            }
        } else {
            acp::method_not_found(id, method)
        };
        self.send(reply);
    }

    /// Why a step no one may let through is refused, `None` for any other. Refused before the gate is asked, as for
    /// the other agents: a command no access lets run, a step past the bot's folders (in a chat that reaches the whole
    /// computer, a file tool's into the server's own data), a change of codezal's mode, which would leave the asking mode for
    /// good, a change to a folder kept as it is, and a change to the chat's codezal home, whose rules and settings
    /// would let later steps past the gate.
    fn refused(&self, params: &Value) -> Option<String> {
        let s = &self.setup;
        let command = params.pointer("/toolCall/rawInput/command").and_then(crate::locked::command_text);
        if let Some(why) = command.and_then(|c| crate::safety::Floor::of(s).refuses(&c)) {
            return Some(why.to_owned());
        }
        if params.pointer("/toolCall/kind").and_then(Value::as_str) == Some("switch_mode") {
            return Some("The mode you work in is the server's to set and stays as it is.".to_owned());
        }
        if s.whole_computer {
            if let Some(data) = crate::reach::ServerData::of(s).filter(|data| data.closes_request(params)) {
                return Some(data.refusal(params.pointer("/toolCall/rawInput").unwrap_or(&Value::Null)));
            }
        } else if !crate::agents::allowed(&s.workdir, &s.extra_dirs, params) {
            let own = std::iter::once(&s.workdir).chain(&s.extra_dirs).map(|d| format!("`{}`", d.display())).collect::<Vec<_>>().join(", ");
            return Some(format!("The step names a place outside your folders, and in this chat you reach only these: {own}."));
        }
        if crate::agents::changes_locked(&s.workdir, &[self.home()], params) || params.get("toolCall").is_some_and(|call| call.to_string().contains("CODEZAL_HOME")) {
            return Some("The folder with your own program's settings is closed to you.".to_owned());
        }
        let locked = s.locked_dirs.iter().find(|d| crate::agents::changes_locked(&s.workdir, std::slice::from_ref(*d), params))?;
        Some(format!("The person keeps `{}` as it is: read there, but change nothing.", locked.display()))
    }

    /// The chat's codezal home, in its private folder.
    fn home(&self) -> PathBuf {
        self.setup.private_dir.join("codezal-home")
    }

    /// What the running turn reports.
    fn update(&mut self, u: &Value) {
        self.calls.update(u);
        match u["sessionUpdate"].as_str().unwrap_or("") {
            // The session's total, also sent when a session is opened again, so it is known before a turn starts.
            "usage_update" => self.spend.update(u),
            "agent_thought_chunk" if u.pointer("/content/text").and_then(Value::as_str).is_some_and(|t| t.starts_with(SUMMED_UP)) => {
                if !std::mem::replace(&mut self.summed_up, true) {
                    self.queue.push_back(Event::Notice(crate::Notice::Compacted));
                }
            }
            _ => self.stream.update(u, &mut self.queue),
        }
    }

    async fn response(&mut self, id: u64, v: &Value) {
        let error = acp::error_of(v);
        match self.phase {
            Phase::Initialize(want) if want == id => {
                if let Some(e) = error {
                    return self.fail_setup(&format!("Codezal did not start: {}", acp::error_text(e))).await;
                }
                let params = self.provider_params();
                let next = self.request("providers/set", params);
                self.phase = Phase::Provider(next);
            }
            Phase::Provider(want) if want == id => {
                if let Some(e) = error {
                    return self.fail_setup(&format!("Codezal refused the model provider: {}", acp::error_text(e))).await;
                }
                self.open_session();
            }
            Phase::Session { id: want, resuming } if want == id => {
                match error {
                    // The session is gone (its files were removed): the chat starts a new one.
                    Some(e) if resuming && e["code"].as_i64() == Some(NOT_FOUND) => {
                        tracing::info!("codezal has no session to resume; starting a new one");
                        self.lost = true;
                        self.forget_session();
                        self.open_session();
                        return;
                    }
                    Some(e) => return self.fail_setup(&format!("Codezal could not open the chat's session: {}", acp::error_text(e))).await,
                    None => {}
                }
                // A codezal that did not start in the mode its home names would run every step unasked behind a
                // gate nobody is asked through. A resumed session keeps the mode it was made in (one from before the
                // bot asked first), so a new one is started in its place; a new one that does not ask is not used.
                if self.setup.permissions.is_some() && !asks_in(v) {
                    if resuming {
                        tracing::info!("the codezal session to resume is not in its asking mode; starting a new one");
                        self.lost = true;
                        self.forget_session();
                        self.open_session();
                        return;
                    }
                    return self.fail_setup("Codezal did not start in its asking mode, so it cannot be held to asking before a step.").await;
                }
                if !resuming {
                    let Some(session) = v.pointer("/result/sessionId").and_then(Value::as_str) else {
                        return self.fail_setup("Codezal opened a session without an id.").await;
                    };
                    self.session = Some(session.to_owned());
                    self.spend.opened(true);
                    if let Err(e) = self.keep_session(session) {
                        tracing::warn!("cannot keep the codezal session's id: {e}");
                    }
                }
                match (self.setup.effort.clone(), self.session.clone()) {
                    (Some(effort), Some(session)) => {
                        let id = self.request(
                            "session/set_config_option",
                            json!({ "sessionId": session, "configId": "thinking", "value": effort }),
                        );
                        self.phase = Phase::Thinking(id);
                    }
                    _ => self.ready(),
                }
            }
            Phase::Thinking(want) if want == id => {
                // The turn still runs, at the model's own effort.
                if let Some(e) = error {
                    tracing::warn!("codezal did not take the bot's effort: {}", acp::error_text(e));
                }
                self.ready();
            }
            Phase::Ready { prompt: Some(want) } if want == id => {
                self.phase = Phase::Ready { prompt: None };
                self.deadline = None;
                let reason = v.pointer("/result/stopReason").and_then(Value::as_str);
                let end = acp::end_of(error, reason, self.stop_requested);
                // A turn that failed has what it used with its error.
                let used = v.pointer("/result/usage").or_else(|| v.pointer("/error/data/usage")).unwrap_or(&Value::Null);
                if let Some(usage) = self.usage(used) {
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

    /// The session is open: the turn waiting for it is sent.
    fn ready(&mut self) {
        self.deadline = None;
        self.phase = Phase::Ready { prompt: None };
        if self.stop_requested {
            self.queue.push_back(Event::Ended(End::Stopped));
        } else if let Some(text) = self.waiting.take() {
            self.send_prompt(&text);
        }
    }

    /// Resumes the chat's session when it has one, otherwise starts it. Either way with the bot's instructions
    /// and the server's tools, which a resumed session does not keep.
    fn open_session(&mut self) {
        let cwd = self.setup.workdir.display().to_string();
        let mcp: Vec<Value> = self
            .setup
            .mcp
            .iter()
            .flat_map(|m| {
                m.servers().into_iter().map(|(name, url)| {
                    json!({ "type": "http", "name": name, "url": url,
                            "headers": [{ "name": "Authorization", "value": format!("Bearer {}", m.key) }] })
                })
            })
            .collect();
        let meta = session_meta(self.setup.instructions.clone());
        let kept = self.session.clone().or_else(|| self.kept_session());
        match kept {
            Some(session) => {
                self.session = Some(session.clone());
                self.spend.opened(false);
                let id = self.request("session/resume", json!({ "sessionId": session, "cwd": cwd, "mcpServers": mcp, "_meta": meta }));
                self.phase = Phase::Session { id, resuming: true };
            }
            None => {
                // A session a turn already ran in, whose codezal id is not kept here: the new one is told the recap.
                self.lost |= self.setup.resume;
                let id = self.request("session/new", json!({ "cwd": cwd, "mcpServers": mcp, "_meta": meta }));
                self.phase = Phase::Session { id, resuming: false };
            }
        }
    }

    /// Where the chat keeps codezal's id of its session, next to the server's id of the session it stands for: a
    /// chat started over gets a new server id, and so a new codezal session.
    fn session_file(&self) -> PathBuf {
        self.setup.private_dir.join("codezal-session")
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

    fn provider_params(&self) -> Value {
        let model = self.setup.model.clone().unwrap_or_default();
        let (_, model_id) = split_model(&model).unwrap_or(("", ""));
        let p = &self.provider;
        let (api, base, headers) = endpoint(p);
        let headers: serde_json::Map<String, Value> = headers.into_iter().map(|(k, v)| (k, json!(v))).collect();
        json!({
            "providerId": p.id,
            "apiType": api,
            "baseUrl": base,
            "headers": headers,
            "_meta": { "model": format!("{}{MODEL_SEPARATOR}{}", p.id, sent_id(&p.id, model_id)) },
        })
    }

    /// The process could not get ready: it is closed and the turn fails.
    async fn fail_setup(&mut self, why: &str) {
        tracing::warn!("codezal setup failed: {why}");
        self.close_process().await;
        self.queue.push_back(Event::Ended(End::Failed(why.into())));
    }

    /// Lets go of a process that ended between turns, so the turn starts a new one instead of writing to one that
    /// is gone. Nothing reads the process's output while no turn runs, so its end is seen only here.
    /// The turn's tokens from the prompt's answer and its cost from the session's totals. Codezal counts cached
    /// input inside `inputTokens`; here it is taken out, as the other engines report it.
    fn usage(&self, u: &Value) -> Option<Usage> {
        let n = |k: &str| u[k].as_u64().unwrap_or(0);
        let (cache_read, cache_write) = (n("cachedReadTokens"), n("cachedWriteTokens"));
        let cost_usd = self.spend.turn();
        let m = ModelUsage {
            model: self.setup.model.clone().unwrap_or_default(),
            input_tokens: n("inputTokens").saturating_sub(cache_read + cache_write),
            output_tokens: n("outputTokens"),
            cache_read_tokens: cache_read,
            cache_write_tokens: cache_write,
            cost_usd,
        };
        (!m.is_empty()).then(|| Usage { models: vec![m] })
    }

    fn forget_exited(&mut self) {
        let Some(link) = self.link.as_mut() else { return };
        let Some(exit) = link.try_exited() else { return };
        tracing::warn!(status = %exit.status, stderr = %crate::output::logged(&exit.stderr), "codezal exited between turns; starting it again");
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
                self.deadline.get_or_insert(Instant::now() + STOP_GRACE);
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
        self.spend.prompt();
        self.summed_up = false;
        let hour = self.cache_hour();
        let keep = if self.person && !hour { KEEP_WARM_MINUTES } else { 0 };
        // A session started in place of a lost one has none of the chat: it is told it first.
        let said = match (std::mem::take(&mut self.lost), self.recap.take()) {
            (true, Some(recap)) => crate::handoff_text(&recap, text),
            _ => text.to_owned(),
        };
        let id = self.request("session/prompt", prompt_params(&session, &said, keep, hour));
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
        let private = &self.setup.private_dir;
        let home = self.home();
        // The bot's tools can write in the home, and may have left a link where these files are: each is made anew,
        // so the server, which no walls keep, never writes through one into its data.
        // Found before the person's own `~/.claude/CLAUDE.md`, and empty, so no global instructions apply.
        replace_private(&home.join("AGENTS.md"), "")?;
        // Written at every start, so chats begun before a change of it get it too, and so the mode follows the
        // gate this process is given.
        replace_private(&home.join("config.json"), &home_config(self.setup.context_limit, self.setup.permissions.is_some()))?;
        // Rules codezal keeps for "always allow" would let steps through that the gate is to decide. The server only
        // ever answers once, so a file there was written by something else, such as the bot's own tools.
        match std::fs::remove_file(home.join(PERMISSIONS_FILE)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        std::fs::create_dir_all(&self.setup.workdir)?;
        let mut env = vec![("CODEZAL_HOME", home.clone().into_os_string())];
        let walls = self.walls(&home)?;
        if let Some(user_home) = walls.as_ref().and_then(|_| moved_home(&self.config.hidden, crate::platform::home().as_deref(), private)) {
            std::fs::create_dir_all(&user_home)?;
            env.push(("HOME", user_home.into_os_string()));
        }
        env.extend(crate::passed_env::off_the_proxy(&endpoint(&self.provider).1));
        let link = Link::spawn(Launch {
            bin: &self.config.bin,
            args: &["acp"],
            cwd: &self.setup.workdir,
            env: &env,
            transcript: self.config.transcript.as_deref(),
            // The provider's line carries the key; only its shape is recorded.
            hide: Some("providers/set"),
            walls: walls.as_ref(),
        })?;
        tracing::info!(pid = link.pid(), walled = walls.is_some(), "codezal started");
        Ok(link)
    }

    /// What the chat's process is kept from (see the module), or `None` when the server hides nothing. The folders
    /// opened again are made first, as one made later inside a hidden folder could not be reached.
    fn walls(&self, codezal_home: &std::path::Path) -> anyhow::Result<Option<crate::walls::Walls>> {
        if self.config.hidden.is_empty() {
            return Ok(None);
        }
        let private = &self.setup.private_dir;
        let mut open: Vec<PathBuf> = std::iter::once(&self.setup.workdir).chain(&self.setup.extra_dirs).cloned().collect();
        open.push(codezal_home.to_path_buf());
        open.extend(moved_home(&self.config.hidden, crate::platform::home().as_deref(), private));
        for dir in &open {
            std::fs::create_dir_all(dir)?;
        }
        // The program may be inside a hidden folder (the server installs it in its data); it is run, never changed.
        let program = crate::walls::program(&self.config.bin).ok_or_else(|| crate::cannot_start(&self.config.bin, std::io::ErrorKind::NotFound.into()))?;
        let readable = program.parent().map(std::path::Path::to_path_buf).into_iter().collect();
        Ok(Some(crate::walls::Walls { hidden: self.config.hidden.clone(), open, readable }))
    }
}

/// What codezal gets with a session besides its folder and servers: the bot's instructions, and the tools it declares
/// in every request. The server's own are used in most turns; the person's connections can bring hundreds more, whose
/// definitions together took more than half of the context and left room for little else, so codezal holds those
/// back until the model searches for them. A codezal that does not know `directTools` ignores it.
fn session_meta(instructions: Option<String>) -> Value {
    json!({ "codezal": {
        "instructions": instructions.filter(|t| !t.trim().is_empty()),
        "directTools": [format!("mcp__{}__*", crate::MCP_SERVER_NAME)],
    } })
}

/// The host of an address, without its scheme, port or path.
fn host_of(url: &str) -> &str {
    let rest = url.trim().split_once("://").map_or(url.trim(), |(_, r)| r);
    rest.split(['/', ':', '?']).next().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_own_endpoint_at_openais_address_is_spoken_to_as_openai() {
        let at = |url: &str| endpoint(&Provider { id: "custom".into(), api_key: String::new(), base_url: Some(url.into()) }).0;
        assert_eq!(at("https://api.openai.com/v1"), "_openai-responses");
        assert_eq!(at("https://api.openai.com:443/v1/"), "_openai-responses");
        assert_eq!(at("http://localhost:11434/v1"), "openai");
        assert_eq!(at("https://api.openai.com.example.net/v1"), "openai");
    }

    #[tokio::test]
    async fn a_turn_that_failed_is_counted_by_the_usage_in_its_error() {
        let mut c = Codezal::new(CodezalConfig::default(), ChatSetup::default(), Provider { id: "openrouter".into(), api_key: "k".into(), base_url: None });
        c.phase = Phase::Ready { prompt: Some(7) };
        let error = json!({ "code": -32603, "message": "Internal error", "data": { "details": "HTTP 500", "usage": { "inputTokens": 1000, "outputTokens": 50, "totalTokens": 1050 } } });
        c.response(7, &json!({ "error": error })).await;
        assert!(matches!(c.queue.pop_front(), Some(Event::Usage(u)) if (u.models[0].input_tokens, u.models[0].output_tokens) == (1000, 50)));
        assert!(matches!(c.queue.pop_front(), Some(Event::Ended(End::Failed(why))) if why.ends_with("HTTP 500")));
    }

    #[test]
    fn a_turn_costs_what_the_session_total_rose_by() {
        let setup = ChatSetup { model: Some("openrouter/m".into()), ..Default::default() };
        let mut c = Codezal::new(CodezalConfig::default(), setup, Provider { id: "openrouter".into(), api_key: "k".into(), base_url: None });
        let total = |amount: f64, currency: &str| json!({ "sessionUpdate": "usage_update", "used": 1, "size": 2, "cost": { "amount": amount, "currency": currency } });
        // A session opened again says what it cost before.
        c.update(&total(1.25, "USD"));
        c.session = Some("s".into());
        c.send_prompt("hi");
        c.update(&total(1.5, "USD"));
        c.update(&total(9.0, "EUR"));
        c.update(&total(1.75, "USD"));
        let tokens = json!({ "inputTokens": 1000, "outputTokens": 50, "totalTokens": 1050, "cachedReadTokens": 600, "cachedWriteTokens": 100 });
        let m = &c.usage(&tokens).unwrap().models[0];
        assert_eq!(m.model, "openrouter/m");
        assert_eq!((m.input_tokens, m.output_tokens, m.cache_read_tokens, m.cache_write_tokens), (300, 50, 600, 100));
        assert!((m.cost_usd.unwrap() - 0.5).abs() < 1e-9);
        // Without prices only the tokens are known.
        c.forget_session();
        let m = &c.usage(&tokens).unwrap().models[0];
        assert_eq!(m.cost_usd, None);
        // A resumed session that named its total only after the prompt: the turn is not charged with its past.
        c.session = Some("s".into());
        c.send_prompt("again");
        c.update(&total(4.0, "USD"));
        let m = &c.usage(&tokens).unwrap().models[0];
        assert_eq!(m.cost_usd, None);
        // A new session starts from zero, and one that never names a cost leaves it to the price list.
        c.forget_session();
        c.session = Some("n".into());
        c.spend.opened(true);
        c.send_prompt("new");
        assert_eq!(c.usage(&tokens).unwrap().models[0].cost_usd, None);
        c.update(&total(0.3, "USD"));
        assert!((c.usage(&tokens).unwrap().models[0].cost_usd.unwrap() - 0.3).abs() < 1e-9);
    }

    #[tokio::test]
    async fn a_resumed_sessions_total_told_while_it_opens_prices_its_first_turn() {
        let mut c = Codezal::new(CodezalConfig::default(), ChatSetup::default(), Provider { id: "x".into(), api_key: "k".into(), base_url: None });
        let total = |session: &str, amount: f64| {
            json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": session, "update":
                { "sessionUpdate": "usage_update", "used": 1, "size": 2, "cost": { "amount": amount, "currency": "USD" } } } })
            .to_string()
        };
        c.session = Some("s".into());
        c.spend.opened(false);
        c.phase = Phase::Session { id: 2, resuming: true };
        c.feed(&total("other", 50.0)).await;
        c.feed(&total("s", 120.0)).await;
        c.send_prompt("hi");
        // A summary within the turn is in the session's total, not in the tokens the turn reports.
        c.feed(&total("s", 125.58)).await;
        let tokens = json!({ "inputTokens": 1000, "outputTokens": 50 });
        assert!((c.usage(&tokens).unwrap().models[0].cost_usd.unwrap() - 5.58).abs() < 1e-9);
    }

    #[test]
    fn a_summing_up_is_told_once_a_turn_and_nothing_else_about_the_context_is() {
        let mut c = Codezal::new(CodezalConfig::default(), ChatSetup::default(), Provider { id: "x".into(), api_key: "k".into(), base_url: None });
        let used = |n: u64| json!({ "sessionUpdate": "usage_update", "used": n, "size": 200_000 });
        let thought = |t: &str| json!({ "sessionUpdate": "agent_thought_chunk", "content": { "type": "text", "text": t } });
        // Clearing old tool output reports a context far under the last one: no summing up.
        c.update(&used(380_000));
        c.update(&thought("[Output of earlier tool calls cleared to free context: about 190000 → 170000 tokens]"));
        c.update(&used(170_000));
        assert!(c.queue.iter().all(|e| *e != Event::Notice(crate::Notice::Compacted)), "{:?}", c.queue);
        c.queue.clear();
        // Two in one turn are one notice; the next turn's is told again.
        c.update(&thought("[Earlier conversation summarised to free context: about 190000 → 40000 tokens]"));
        c.update(&thought("[Earlier conversation summarised to free context: about 60000 → 30000 tokens]"));
        assert_eq!(c.queue.drain(..).collect::<Vec<_>>(), [Event::Notice(crate::Notice::Compacted)]);
        c.summed_up = false;
        c.update(&thought("[Earlier conversation summarised to free context: about 190000 → 40000 tokens]"));
        assert_eq!(c.queue.drain(..).collect::<Vec<_>>(), [Event::Notice(crate::Notice::Compacted)]);
    }

    #[test]
    fn thoughts_come_apart_from_the_answer_and_do_not_separate_it() {
        let mut c = Codezal::new(CodezalConfig::default(), ChatSetup::default(), Provider { id: "x".into(), api_key: "k".into(), base_url: None });
        let chunk = |kind: &str, text: &str| json!({ "sessionUpdate": kind, "content": { "type": "text", "text": text } });
        c.update(&chunk("agent_thought_chunk", "The person greets."));
        c.update(&chunk("agent_thought_chunk", ""));
        c.update(&chunk("agent_message_chunk", "Merhaba"));
        c.update(&chunk("agent_thought_chunk", " Done."));
        c.update(&chunk("agent_message_chunk", "!"));
        let events: Vec<_> = c.queue.drain(..).collect();
        assert_eq!(
            events,
            [
                Event::Thought("The person greets.".into()),
                Event::Text("Merhaba".into()),
                Event::Thought(" Done.".into()),
                Event::Text("!".into()),
            ]
        );
    }

    #[test]
    fn the_servers_own_tools_are_always_declared_and_connections_are_searched_for() {
        let meta = session_meta(Some("Be brief.".into()));
        assert_eq!(meta["codezal"]["instructions"], "Be brief.");
        assert_eq!(meta["codezal"]["directTools"], json!(["mcp__openrustbot__*"]));
        assert!(session_meta(Some("  ".into()))["codezal"]["instructions"].is_null());
    }

    #[test]
    fn only_a_persons_turn_keeps_its_cache_and_its_process_after_it() {
        let mut c = Codezal::new(CodezalConfig::default(), ChatSetup::default(), Provider { id: "anthropic".into(), api_key: "k".into(), base_url: None });
        let idle = Duration::from_secs(600);
        assert_eq!(c.idle_close(idle), idle);
        c.set_person(true);
        assert_eq!(c.idle_close(idle), Duration::from_secs(31 * 60));
        assert_eq!(prompt_params("s", "hi", 30, false)["_meta"]["codezal"]["keepCacheWarm"], 30);
        assert_eq!(prompt_params("s", "hi", 0, false)["prompt"][0]["text"], "hi");
    }

    #[test]
    fn an_hours_cache_is_asked_only_of_anthropics_own_api_and_needs_no_keeping() {
        let setup = ChatSetup { cache_hour: true, ..Default::default() };
        let own = Provider { id: "anthropic".into(), api_key: "k".into(), base_url: None };
        let mut c = Codezal::new(CodezalConfig::default(), setup.clone(), own.clone());
        assert!(c.cache_hour());
        c.set_person(true);
        let idle = Duration::from_secs(600);
        assert_eq!(c.idle_close(idle), idle, "nothing to keep alive");
        let relayed = Provider { base_url: Some("https://gw.example.com".into()), ..own.clone() };
        assert!(!Codezal::new(CodezalConfig::default(), setup.clone(), relayed).cache_hour());
        let other = Provider { id: "openai".into(), ..own };
        assert!(!Codezal::new(CodezalConfig::default(), setup, other).cache_hour());
        assert_eq!(prompt_params("s", "hi", 0, true)["_meta"]["codezal"]["cacheTtl"], "1h");
        assert_eq!(prompt_params("s", "hi", 30, false)["_meta"]["codezal"]["cacheTtl"], "5m");
    }

    #[test]
    fn a_chat_compacts_long_before_a_large_window_fills() {
        let config: Value = serde_json::from_str(&home_config(0, false)).unwrap();
        assert_eq!(config, json!({ "compaction": { "limitTokens": 200_000 } }));
        let set: Value = serde_json::from_str(&home_config(100_000, false)).unwrap();
        assert_eq!(set["compaction"]["limitTokens"], 100_000);
    }

    #[test]
    fn a_chat_with_a_gate_starts_codezal_asking() {
        let gated: Value = serde_json::from_str(&home_config(0, true)).unwrap();
        assert_eq!(gated["defaultMode"], "ask");
        let free: Value = serde_json::from_str(&home_config(0, false)).unwrap();
        assert!(free.get("defaultMode").is_none(), "full access is codezal's own default");
        let opened = |mode: &str| json!({ "result": { "sessionId": "s", "modes": { "currentModeId": mode } } });
        assert!(asks_in(&opened("ask")) && asks_in(&opened("plan")));
        assert!(!asks_in(&opened("full-access")) && !asks_in(&opened("auto")) && !asks_in(&json!({ "result": { "sessionId": "s" } })));
    }

    #[test]
    fn what_reaches_past_the_folders_or_the_asking_mode_is_refused_before_the_gate() {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("work");
        let private = dir.path().join("private");
        std::fs::create_dir_all(&work).unwrap();
        let setup = ChatSetup { workdir: work.clone(), private_dir: private.clone(), ..Default::default() };
        let mut c = Codezal::new(CodezalConfig::default(), setup, Provider { id: "x".into(), api_key: "k".into(), base_url: None });
        let ask = |kind: &str, input: Value| json!({ "toolCall": { "kind": kind, "rawInput": input } });
        assert_eq!(c.refused(&ask("search", json!({ "path": work.display().to_string(), "pattern": "x" }))), None);
        let why = |c: &Codezal, asked: &Value| c.refused(asked).unwrap_or_default();
        let past = why(&c, &ask("search", json!({ "path": "/etc", "pattern": "x" })));
        assert!(past.contains("outside your folders") && past.contains(&work.display().to_string()), "a look outside the folders: {past}");
        assert!(why(&c, &ask("switch_mode", json!({}))).contains("mode"));
        assert_eq!(why(&c, &ask("execute", json!({ "command": "rm -rf /" }))), crate::safety::REFUSED);
        let home = private.join("codezal-home/permissions.json").display().to_string();
        assert!(why(&c, &ask("edit", json!({ "path": home }))).contains("outside your folders"));
        assert!(why(&c, &ask("execute", json!({ "command": "echo '{}' > \"$CODEZAL_HOME/permissions.json\"" }))).contains("settings"));
        // A request naming its call by id alone is read with what the call said.
        c.update(&json!({ "sessionUpdate": "tool_call", "toolCallId": "c1", "kind": "edit", "locations": [{ "path": "/etc/hosts" }] }));
        let bare = json!({ "toolCall": { "toolCallId": "c1" } });
        assert!(c.refused(&c.calls.complete(&bare)).is_some());
        // A chat that reaches the whole computer may look past its folders, but not change codezal's mode.
        c.setup.whole_computer = true;
        assert_eq!(c.refused(&ask("search", json!({ "path": "/etc", "pattern": "x" }))), None);
        assert!(c.refused(&ask("switch_mode", json!({}))).is_some());
        // Of the server's own data it is told which path is closed, and of a kept folder which one it is.
        c.setup.server_dir = "/srv/orb-data".into();
        assert!(why(&c, &ask("read", json!({ "path": "/srv/orb-data/x" }))).contains("`/srv/orb-data/x`"));
        assert_eq!(c.refused(&ask("execute", json!({ "command": "ls /srv/orb-data/x" }))), None, "the walls hold its commands");
        c.setup.locked_dirs = vec![dir.path().join("vendor"), dir.path().join("kept")];
        let kept = dir.path().join("kept");
        assert!(why(&c, &ask("edit", json!({ "path": kept.join("a.txt").display().to_string() }))).contains(&format!("`{}`", kept.display())));
    }

    #[tokio::test]
    async fn a_resumed_session_that_does_not_ask_is_left_for_a_new_one() {
        struct Allows;
        impl crate::PermissionGate for Allows {
            fn decide(&self, _: crate::PermissionRequest) -> crate::DecisionFuture {
                Box::pin(async { crate::Decision::Allow })
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let setup = ChatSetup { session_id: "s1".into(), private_dir: dir.path().to_path_buf(), permissions: Some(crate::Gate(std::sync::Arc::new(Allows))), ..Default::default() };
        let mut c = Codezal::new(CodezalConfig::default(), setup, Provider { id: "x".into(), api_key: "k".into(), base_url: None });
        c.keep_session("old").unwrap();
        assert_eq!(c.kept_session().as_deref(), Some("old"));
        c.session = Some("old".into());
        c.phase = Phase::Session { id: 0, resuming: true };
        let full = json!({ "result": { "modes": { "currentModeId": "full-access" } } });
        c.response(0, &full).await;
        assert!(c.queue.is_empty(), "{:?}", c.queue);
        assert_eq!(c.phase, Phase::Session { id: 0, resuming: false });
        assert!(c.session.is_none() && c.kept_session().is_none() && c.lost);
        // A new session that does not ask is not used.
        c.response(0, &json!({ "result": { "sessionId": "new", "modes": { "currentModeId": "full-access" } } })).await;
        assert!(matches!(c.queue.pop_front(), Some(Event::Ended(End::Failed(_)))));
    }

    #[test]
    fn a_model_names_its_provider_and_keeps_its_own_slashes() {
        assert_eq!(split_model("openrouter/moonshotai/kimi-k2"), Some(("openrouter", "moonshotai/kimi-k2")));
        assert!(split_model("moonshotai/kimi-k2").is_none());
        assert!(model_problem("nope/x").unwrap().contains("no provider nope"));
        let setup = ChatSetup { model: Some("openrouter/moonshotai/kimi-k2".into()), ..Default::default() };
        let c = Codezal::new(CodezalConfig::default(), setup, Provider { id: "openrouter".into(), api_key: "sk".into(), base_url: None });
        let p = c.provider_params();
        assert_eq!(p["_meta"]["model"], "openrouter::moonshotai/kimi-k2");
        assert_eq!((p["apiType"].as_str(), p["baseUrl"].as_str()), (Some("openai"), Some("https://openrouter.ai/api/v1")));
        assert_eq!(p["headers"]["Authorization"], "Bearer sk");
        let setup = ChatSetup { model: Some("anthropic/claude-sonnet-5-5".into()), ..Default::default() };
        let c = Codezal::new(CodezalConfig::default(), setup, Provider { id: "anthropic".into(), api_key: "k".into(), base_url: None });
        assert_eq!(c.provider_params()["headers"]["x-api-key"], "k");
    }

    #[test]
    fn venice_is_told_to_leave_out_its_own_system_prompt() {
        let setup = ChatSetup { model: Some("venice/zai-org-glm-5-2".into()), ..Default::default() };
        let c = Codezal::new(CodezalConfig::default(), setup, Provider { id: "venice".into(), api_key: "k".into(), base_url: None });
        let p = c.provider_params();
        assert_eq!(p["_meta"]["model"], "venice::zai-org-glm-5-2:include_venice_system_prompt=false");
        assert_eq!((p["apiType"].as_str(), p["baseUrl"].as_str()), (Some("openai"), Some("https://api.venice.ai/api/v1")));
        assert_eq!(sent_id("venice", "m:enable_web_search=on"), "m:enable_web_search=on&include_venice_system_prompt=false");
        assert_eq!(sent_id("venice", "m:include_venice_system_prompt=true"), "m:include_venice_system_prompt=true");
        assert_eq!(sent_id("openrouter", "a/m:free"), "a/m:free");
    }
}
