//! The `claude` CLI in stream-json mode, one process per chat.
//!
//! Full access without prompts: the CLI runs in `default` permission mode with `--permission-prompt-tool
//! stdio` and asks over stdout (`control_request` `can_use_tool`); the driver allows every request, unless the chat
//! has a permission gate: then each request goes to the gate and is answered when it decides. A command that wipes a
//! disk or a home folder is refused before either (see [`crate::safety`]). A
//! person's stop is a `control_request` `interrupt`; the CLI ends the turn and stays ready for the next.
//!
//! Full access is access to the chat's folders, not to the computer: the file tools stay in the working folders, and
//! the commands run in the operating system's sandbox, which hides the home, the server's data and the CLI's own
//! folder from them, opens the chat's folders again, and lets them write only there. A chat that reaches the whole
//! computer ([`crate::reach`]) has the file tools go anywhere but the server's data, which the driver refuses, and
//! its commands run in a sandbox that hides only that data and lets them write anywhere else.

mod unasked;

use crate::{ChatSetup, Decision, End, Event, ModelUsage, PASSED_ENV, PermissionRequest, Usage, answer_later, write_private};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::process::Child;
use tokio::sync::mpsc;

/// How the server starts `claude`. Shared by every chat.
#[derive(Debug, Clone)]
pub struct ClaudeConfig {
    pub bin: PathBuf,
    pub model: Option<String>,
    /// The CLI's own settings and login folder. `None` uses the CLI's default (the person's `~/.claude`).
    pub config_dir: Option<PathBuf>,
    /// Whether the CLI strips login secrets from the environment of the commands it starts. On Linux it needs
    /// bubblewrap for that and refuses to start without it; a container's default limits do not let bubblewrap run.
    pub scrub_env: bool,
    /// When set, every line written to and read from the CLI is appended here as JSON
    /// (`{"dir":"in"|"out","line":…}`), for recording fixtures.
    pub transcript: Option<PathBuf>,
    /// The operating system's sandbox for the commands the agent runs, or `None` where something else is the
    /// boundary, as a container is: on Linux the sandbox needs bubblewrap, which a container's default limits do not
    /// let run, and the CLI does not start when the sandbox it is told to use cannot.
    pub sandbox: Option<Sandbox>,
}

/// What the sandbox keeps from a chat's commands.
struct Walls {
    /// Folders they may not read.
    hidden: Vec<PathBuf>,
    /// Files and folders inside those they may read all the same, besides the chat's own folders.
    readable: Vec<PathBuf>,
    /// They write anywhere but the hidden folders, rather than only in the chat's own (the whole computer).
    anywhere: bool,
}

/// What the sandbox hides from the agent's commands besides the home and the CLI's own folder.
#[derive(Debug, Clone, Default)]
pub struct Sandbox {
    /// Folders the commands may not read, such as the server's data, which holds every person's chats and keys.
    /// The chat's own folders inside them are opened again.
    pub hidden: Vec<PathBuf>,
}

pub struct Claude {
    config: ClaudeConfig,
    setup: ChatSetup,
    process: Option<Process>,
    parser: Parser,
    queue: VecDeque<Event>,
    running: bool,
    /// The running turn's text, sent again if the process has to be started over for it.
    turn_text: String,
    /// Whether the running turn was already sent again once.
    resent: bool,
    /// The next turn starts without planning first, as one that answers another bot: no person is there to
    /// approve a plan, and the asking bot waits for an answer.
    plain_next: bool,
    /// When a turn told to stop has had time enough to end; after it, its process is ended.
    stop_by: Option<tokio::time::Instant>,
    /// What the CLI wrote while no turn ran (see [`unasked`]).
    between: unasked::Between,
    /// Work the agent started in the background still runs.
    background: bool,
    /// The process was started with the five-minute prompt cache and a person's turn comes: the next turn starts a
    /// process with the hour-long one, as they may well write again within it.
    respawn: bool,
}

/// How long a turn told to stop has to end before its process is ended with it.
const STOP_GRACE: Duration = Duration::from_secs(15);

struct Process {
    child: Child,
    to_cli: mpsc::UnboundedSender<String>,
    lines: mpsc::Receiver<String>,
    stderr: Arc<Mutex<VecDeque<String>>>,
}

/// A model the CLI offers: the value `--model` takes, its name, and the efforts it takes.
#[derive(Debug, Clone, PartialEq)]
pub struct ClaudeModel {
    pub value: String,
    pub name: String,
    pub efforts: Vec<String>,
}

impl Claude {
    pub fn new(config: ClaudeConfig, setup: ChatSetup) -> Self {
        let gated = setup.permissions.is_some();
        let server_data = crate::reach::ServerData::of(&setup);
        Claude {
            config,
            setup,
            process: None,
            parser: Parser { gated, server_data, ..Parser::default() },
            queue: VecDeque::new(),
            running: false,
            turn_text: String::new(),
            resent: false,
            plain_next: false,
            stop_by: None,
            between: Default::default(),
            background: false,
            respawn: false,
        }
    }

    /// Says whether the coming turn is a person's. One that comes to a process started with the five-minute prompt
    /// cache (`ChatSetup::short_cache`) starts a new process, resuming the session, with the hour-long cache.
    pub fn set_person(&mut self, person: bool) {
        if person && self.setup.short_cache {
            self.setup.short_cache = false;
            self.respawn = self.process.is_some();
        }
    }

    pub fn is_open(&self) -> bool {
        self.process.is_some()
    }

    /// Whether the session exists: given as resumed, or reported by the CLI. A process that died before
    /// reporting it leaves none, and the next process creates it rather than resuming one that never existed.
    pub fn session_started(&self) -> bool {
        self.setup.resume
    }

    /// The process id, while the process runs.
    pub fn pid(&self) -> Option<u32> {
        self.process.as_ref().and_then(|p| p.child.id())
    }

    pub async fn start_turn(&mut self, text: &str) -> anyhow::Result<()> {
        anyhow::ensure!(!self.running, "a turn is already running");
        if std::mem::take(&mut self.respawn) && !self.background {
            self.close().await;
        }
        self.forget_exited();
        if self.process.is_none() {
            self.process = Some(self.spawn()?);
            self.parser.new_process();
        }
        if let Some(process) = self.process.as_mut() {
            // Output written while no turn ran and not taken up as a turn of its own would otherwise be read as
            // this turn's and could end it at once with words that are not its answer.
            while let Ok(line) = process.lines.try_recv() {
                tracing::info!(line = %line.chars().take(200).collect::<String>(), "dropped claude output from between turns");
            }
        }
        self.forget_between();
        self.parser.begin_turn();
        self.running = true;
        self.stop_by = None;
        self.turn_text = text.to_owned();
        self.resent = false;
        self.plan_again();
        self.plain_next = false;
        self.send(user_line(text, &self.setup.workdir));
        Ok(())
    }

    pub async fn next_event(&mut self) -> Option<Event> {
        loop {
            if let Some(event) = self.queue.pop_front() {
                if matches!(event, Event::Ended(_)) {
                    self.running = false;
                    self.stop_by = None;
                }
                return Some(event);
            }
            if !self.running {
                return std::future::pending().await;
            }
            // A turn the agent started on its own: what it wrote before it was taken up comes first.
            if let Some(line) = self.between.adopted.pop_front() {
                self.take_line(&line);
                continue;
            }
            let Some(process) = self.process.as_mut() else {
                self.queue.push_back(Event::Ended(End::Failed("The agent is not running.".into())));
                continue;
            };
            let got = match self.stop_by {
                Some(at) => tokio::time::timeout_at(at, process.lines.recv()).await.ok(),
                None => Some(process.lines.recv().await),
            };
            let Some(got) = got else {
                tracing::warn!("claude did not stop when asked; ending its process");
                self.close().await;
                self.queue.push_back(Event::Ended(End::Stopped));
                continue;
            };
            match got {
                Some(line) => self.take_line(&line),
                None => {
                    // stdout closed: the process is gone. Wait for it so its status and stderr are known.
                    let Some(mut process) = self.process.take() else { continue };
                    let status = tokio::time::timeout(Duration::from_secs(5), process.child.wait()).await;
                    let tail: Vec<String> = process.stderr.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().cloned().collect();
                    // The session was created by an earlier process whose start was never recorded (the server
                    // stopped right after the CLI reported it). Resume it and send the turn again, once.
                    if !self.setup.resume && !self.resent && tail.iter().any(|l| l.contains("is already in use")) {
                        tracing::info!("the session exists already; resuming it");
                        self.setup.resume = true;
                        self.resent = true;
                        match self.spawn() {
                            Ok(p) => {
                                self.process = Some(p);
                                self.parser.new_process();
                                let text = self.turn_text.clone();
                                self.send(user_line(&text, &self.setup.workdir));
                            }
                            Err(e) => self.queue.push_back(Event::Ended(End::Failed(format!("{e:#}")))),
                        }
                        continue;
                    }
                    tracing::warn!(?status, stderr = %crate::output::logged(&tail), "claude exited during a turn");
                    // A process that ends after it was told to stop has stopped as asked.
                    let signal = status.as_ref().ok().and_then(|s| s.as_ref().ok()).and_then(crate::output::signal_of);
                    let end = if self.parser.stop_requested { End::Stopped } else { End::Failed(crate::output::stopped_unexpectedly(&tail, signal)) };
                    self.queue.push_back(Event::Ended(end));
                }
            }
        }
    }

    /// Reads one line of the running turn.
    fn take_line(&mut self, line: &str) {
        self.note_background(line);
        let outputs = self.parser.feed(line);
        if self.parser.session_reported {
            // From now on a new process must resume this session, not create it again.
            self.setup.resume = true;
        }
        for out in outputs {
            match out {
                Output::Event(e) => self.queue.push_back(e),
                Output::Reply(v) => self.send(v),
                Output::Ask { id, request } => self.ask_gate(id, request),
            }
        }
    }

    /// Lets go of a process that ended between turns, so the turn starts a new one (resuming the session) instead
    /// of writing to one that is gone. Nothing reads the process's output while no turn runs, so its end is seen
    /// only here.
    fn forget_exited(&mut self) {
        let Some(process) = self.process.as_mut() else { return };
        let Ok(Some(status)) = process.child.try_wait() else { return };
        let tail: Vec<String> = process.stderr.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().cloned().collect();
        tracing::warn!(?status, stderr = %crate::output::logged(&tail), "claude exited between turns; starting it again");
        self.process = None;
        self.background = false;
    }

    /// Sends a person's words into the running turn, for the agent to take up as soon as the step it is on ends;
    /// false when no turn runs to take them (or it is being stopped), and they wait for a turn of their own.
    pub fn steer(&mut self, text: &str) -> bool {
        // A turn whose end is read but not yet taken is over: words sent now would start a turn of the CLI's own,
        // whose answer nobody waits for. Refused, they wait for the next turn instead.
        let ended = self.queue.iter().any(|e| matches!(e, Event::Ended(_)));
        if !self.running || ended || self.process.is_none() || self.parser.stop_requested {
            return false;
        }
        let id = uuid::Uuid::new_v4().to_string();
        let mut line = user_line(text, &self.setup.workdir);
        if let Some(fields) = line.as_object_mut() {
            fields.insert("priority".into(), json!("now"));
            fields.insert("uuid".into(), json!(id));
        }
        self.parser.steered(&id);
        self.turn_text = format!("{}\n\n{text}", self.turn_text);
        self.send(line);
        true
    }

    pub async fn stop(&mut self) -> anyhow::Result<()> {
        if self.running && self.process.is_some() {
            self.parser.stop_requested = true;
            self.stop_by.get_or_insert(tokio::time::Instant::now() + STOP_GRACE);
            self.send(json!({
                "type": "control_request", "request_id": format!("stop-{}", self.parser.turns),
                "request": { "subtype": "interrupt" }
            }));
        }
        Ok(())
    }

    /// The models the CLI's login can use, from its answer to the `initialize` request. The process is started
    /// for this alone, in `scratch` (no message is sent, so no session is written), and closed.
    pub async fn models(config: ClaudeConfig, scratch: &std::path::Path) -> anyhow::Result<Vec<ClaudeModel>> {
        let setup = ChatSetup {
            workdir: scratch.join("work"),
            private_dir: scratch.join("private"),
            session_id: uuid::Uuid::new_v4().to_string(),
            ..Default::default()
        };
        let mut claude = Claude::new(ClaudeConfig { model: None, transcript: None, ..config }, setup);
        claude.open_alone()?;
        let read = async { claude.control_answer("init-1").await.map(|r| r.pointer("/response/models").cloned().unwrap_or_default()) };
        let answer = tokio::time::timeout(Duration::from_secs(30), read).await;
        let tail: Vec<String> = claude.process.as_ref().map(|p| p.stderr.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().cloned().collect()).unwrap_or_default();
        claude.close().await;
        let models = match answer {
            Ok(Some(models)) => models,
            Ok(None) => anyhow::bail!("Claude stopped before listing its models: {}", tail.last().map_or("", String::as_str)),
            Err(_) => anyhow::bail!("Claude did not list its models in time"),
        };
        Ok(models
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| {
                let value = m["value"].as_str()?.to_owned();
                let name = m["displayName"].as_str().filter(|n| !n.is_empty()).unwrap_or(&value).to_owned();
                // A model that does not say it takes an effort takes none.
                let levels = m["supportedEffortLevels"].as_array().into_iter().flatten().filter_map(|l| l.as_str());
                let efforts = if m["supportsEffort"] == true { levels.map(str::to_owned).collect() } else { vec![] };
                Some(ClaudeModel { value, name, efforts })
            })
            .collect())
    }

    pub async fn close(&mut self) {
        let Some(mut process) = self.process.take() else { return };
        self.background = false;
        self.between = Default::default();
        drop(process.to_cli);
        // The CLI leads its own process group; this also ends the helpers it shares the group with. Shell commands
        // it starts lead groups of their own and are not reached (an open item).
        crate::platform::close_led(&mut process.child).await;
        if self.running {
            self.running = false;
            self.queue.clear();
        }
    }

    /// Starts the process without a turn, for a question asked of the CLI alone (its models, the plan's usage).
    pub(crate) fn open_alone(&mut self) -> anyhow::Result<()> {
        self.process = Some(self.spawn()?);
        Ok(())
    }

    pub(crate) fn send_alone(&mut self, value: Value) {
        self.send(value);
    }

    /// The `response` of the CLI's answer to the control request `id`, skipping every other line; `None` when the
    /// process ends first.
    pub(crate) async fn control_answer(&mut self, id: &str) -> Option<Value> {
        let process = self.process.as_mut()?;
        while let Some(line) = process.lines.recv().await {
            let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
            if v.get("type").and_then(Value::as_str) == Some("control_response") && v.pointer("/response/request_id").and_then(Value::as_str) == Some(id) {
                return v.get("response").cloned();
            }
        }
        None
    }

    fn send(&mut self, value: Value) {
        if let Some(p) = &self.process {
            let _ = p.to_cli.send(value.to_string() + "\n");
        }
    }

    /// Has the chat's gate decide a request; the CLI waits for its answer while the turn goes on being read.
    fn ask_gate(&mut self, id: Value, request: PermissionRequest) {
        let (Some(gate), Some(p)) = (&self.setup.permissions, &self.process) else { return };
        let input = request.input.clone();
        let plan = request.tool == PLAN_TOOL;
        answer_later(gate, request, p.to_cli.clone(), move |decision| gate_reply(&id, &input, &decision, plan));
    }

    /// A turn of a bot that plans first starts in plan mode, though the last one left it; one that answers another
    /// bot starts without it.
    fn plan_again(&mut self) {
        if self.setup.plan_first {
            let id = format!("plan-{}", self.parser.turns);
            let mode = if self.plain_next { "default" } else { "plan" };
            self.send(json!({ "type": "control_request", "request_id": id, "request": { "subtype": "set_permission_mode", "mode": mode } }));
        }
    }

    /// The next turn answers another bot, so it does not plan first.
    pub fn plain_next(&mut self) {
        self.plain_next = true;
    }

    /// What the sandbox hides from the chat's commands, or `None` when they run without it: the home, which holds
    /// the person's keys and sign-ins, the CLI's own folder, wherever it is, and the server's own.
    fn walls(&self) -> Option<Walls> {
        let sandbox = self.config.sandbox.as_ref()?;
        // The whole computer: only the server's own data is kept from them; the home and the CLI's folder are the
        // owner's, as the bot is.
        if self.setup.whole_computer {
            return Some(Walls { hidden: sandbox.hidden.clone(), readable: vec![], anywhere: true });
        }
        let home = std::env::var_os("HOME").map(PathBuf::from);
        // Git stops at a settings file it may not read; these hold the person's name for commits and their aliases.
        let git = home.iter().flat_map(|h| [h.join(".gitconfig"), h.join(".config").join("git")]).collect();
        let hidden = home.into_iter().chain(self.config.config_dir.clone()).chain(sandbox.hidden.iter().cloned()).collect();
        Some(Walls { hidden, readable: git, anywhere: false })
    }

    fn spawn(&self) -> anyhow::Result<Process> {
        let settings = self.setup.private_dir.join("claude-settings.json");
        write_private(&settings, &settings_for(&self.setup, self.walls().as_ref()).to_string())?;
        let mut args: Vec<String> = [
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
            "--permission-mode",
            if self.setup.plan_first { "plan" } else { "default" },
            "--permission-prompt-tool",
            "stdio",
            "--strict-mcp-config",
            "--setting-sources",
            "project",
            "--settings",
        ]
        .map(String::from)
        .to_vec();
        args.push(settings.display().to_string());
        for dir in &self.setup.extra_dirs {
            std::fs::create_dir_all(dir)?;
            args.extend(["--add-dir".into(), dir.display().to_string()]);
        }
        // Our tools: the key sits in a 0600 file, so it never shows on the command line.
        let mut servers = serde_json::Map::new();
        if let Some(m) = &self.setup.mcp {
            for (name, url) in m.servers() {
                servers.insert(name, json!({
                    "type": "http",
                    "url": url,
                    "headers": { "Authorization": format!("Bearer {}", m.key) },
                    // Milliseconds.
                    "timeout": crate::MCP_TOOL_TIMEOUT.as_millis() as u64
                }));
            }
        }
        let mcp_config = self.setup.private_dir.join("mcp.json");
        write_private(&mcp_config, &json!({ "mcpServers": servers }).to_string())?;
        args.extend(["--mcp-config".into(), mcp_config.display().to_string()]);
        if let Some(model) = self.setup.model.as_ref().or(self.config.model.as_ref()) {
            args.extend(["--model".into(), model.clone()]);
        }
        if let Some(effort) = &self.setup.effort {
            args.extend(["--effort".into(), effort.clone()]);
        }
        // From a 0600 file, so the bot's instructions and the person's notes are not on the command line.
        if let Some(text) = self.setup.instructions.as_ref().filter(|t| !t.trim().is_empty()) {
            let path = self.setup.private_dir.join("instructions.md");
            write_private(&path, text)?;
            args.extend(["--append-system-prompt-file".into(), path.display().to_string()]);
        }
        let flag = if self.setup.resume { "--resume" } else { "--session-id" };
        args.extend([flag.into(), self.setup.session_id.clone()]);

        std::fs::create_dir_all(&self.setup.workdir)?;
        let mut cmd = crate::platform::command(self.config.bin.as_ref());
        cmd.env_clear();
        for key in PASSED_ENV {
            if let Some(v) = std::env::var_os(key) {
                cmd.env(key, v);
            }
        }
        // The CLI removes login secrets from the environment of the commands it starts, unless told the place it
        // runs in cannot (see `ClaudeConfig::scrub_env`).
        cmd.env("CLAUDE_CODE_SUBPROCESS_ENV_SCRUB", if self.config.scrub_env { "1" } else { "0" });
        // The server reads the CLI's output, so the CLI stays at the version it was tested with.
        cmd.env("DISABLE_AUTOUPDATER", "1");
        if self.setup.short_cache {
            cmd.env("CLAUDE_CODE_PROMPT_CACHE_TTL", "5m").env("CLAUDE_CODE_SUBAGENT_PROMPT_CACHE_TTL", "5m");
        }
        if let Some(dir) = &self.config.config_dir {
            cmd.env("CLAUDE_CONFIG_DIR", dir);
        }
        // Another account than the sign-in: same config dir (so the session files stay), its own credential.
        if let Some(c) = &self.setup.credential {
            cmd.env(c.kind.env(), &c.secret);
        }
        cmd.args(&args)
            .current_dir(&self.setup.workdir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        crate::platform::own_group(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| crate::cannot_start(&self.config.bin, e))?;
        tracing::info!(pid = child.id(), resume = self.setup.resume, "claude started");

        let record = Recorder::open(self.config.transcript.as_deref());
        let mut stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("the Claude process has no piped stdin"))?;
        let (to_cli, mut from_driver) = mpsc::unbounded_channel::<String>();
        let rec = record.clone();
        tokio::spawn(async move {
            // One writer, so a cancelled caller never leaves half a line on stdin.
            while let Some(line) = from_driver.recv().await {
                rec.write("in", line.trim_end());
                if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                    break;
                }
            }
        });
        let (line_tx, lines) = mpsc::channel(1024);
        let stdout = child.stdout.take().ok_or_else(|| anyhow::anyhow!("the Claude process has no piped stdout"))?;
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
        let err = child.stderr.take().ok_or_else(|| anyhow::anyhow!("the Claude process has no piped stderr"))?;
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
        let _ = to_cli.send(
            json!({ "type": "control_request", "request_id": "init-1", "request": { "subtype": "initialize" } })
                .to_string()
                + "\n",
        );
        Ok(Process { child, to_cli, lines, stderr })
    }
}

/// A person's message as the CLI reads it on stdin, with the pictures they sent given as pictures.
fn user_line(text: &str, workdir: &std::path::Path) -> Value {
    use base64::Engine as _;
    let mut content = vec![json!({ "type": "text", "text": text })];
    for picture in crate::pictures::in_text(text, workdir) {
        if let Some((bytes, kind)) = crate::pictures::read(&picture) {
            let data = base64::engine::general_purpose::STANDARD.encode(bytes);
            content.push(json!({ "type": "image", "source": { "type": "base64", "media_type": kind, "data": data } }));
        }
    }
    json!({
        "type": "user", "session_id": "", "parent_tool_use_id": null,
        "message": { "role": "user", "content": content }
    })
}

/// Appends the lines of a CLI conversation to a file, for fixtures.
#[derive(Clone)]
struct Recorder(Option<Arc<Mutex<std::fs::File>>>);

impl Recorder {
    fn open(path: Option<&std::path::Path>) -> Self {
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

/// What one line of CLI output asks of the driver.
#[derive(Debug, PartialEq)]
pub enum Output {
    Event(Event),
    /// A line to write back to the CLI.
    Reply(Value),
    /// A permission request for the chat's gate to decide; the answer goes back under `id`.
    Ask { id: Value, request: PermissionRequest },
}

/// Turns CLI output lines into events. Kept apart from the process so the recorded output can drive it.
#[derive(Default)]
pub struct Parser {
    /// Permission requests are asked of a gate rather than allowed.
    pub gated: bool,
    /// What a chat that reaches the whole computer is kept from: a request naming it is refused before the gate or
    /// full access sees it.
    pub server_data: Option<crate::reach::ServerData>,
    pub stop_requested: bool,
    /// The CLI said which session it runs (its `system` `init` line), so the session exists.
    pub session_reported: bool,
    /// The last `rate_limit_event` of this turn that said requests are refused.
    refused: Option<crate::trouble::Trouble>,
    /// The turn called a tool.
    stepped: bool,
    /// What kind of trouble the CLI named on an answer of this turn (its `error` field), which says it more surely
    /// than the words of the failure.
    named: Option<crate::trouble::Kind>,
    /// A retry of this turn was told; later ones of it are not, so the chat is not filled with them.
    retry_told: bool,
    /// The tool servers that did not start were told, once for the process.
    tools_told: bool,
    turns: u64,
    /// Words sent into the running turn (`Claude::steer`), by the id they went with, and whether the CLI has
    /// started on them. The CLI ends what it was doing with a `result` of its own before it starts on them, so a
    /// `result` while one has not started does not end the turn.
    steers: Vec<(String, bool)>,
    /// The answer's text told so far, so a whole block fills in pieces the stream left out.
    words: crate::claude_words::Words,
    /// What this process had used per model at its last `result`. The CLI reports totals since the process
    /// started, so a turn's share is the difference.
    used: std::collections::HashMap<String, ModelUsage>,
    /// What each model call of this turn used, by the call's message id: the CLI can repeat a message, with its
    /// usage, once for each of its blocks.
    spent: std::collections::HashMap<String, ModelUsage>,
    /// The title each sub-agent call of this turn was given, by the call's id, so its row can show what the
    /// sub-agent does now and go back to its own title when the call ends.
    agents: std::collections::HashMap<String, (String, u32)>,
}

impl Parser {
    pub fn begin_turn(&mut self) {
        self.turns += 1;
        self.stop_requested = false;
        self.spent.clear();
        self.agents.clear();
        self.refused = None;
        self.stepped = false;
        self.named = None;
        self.retry_told = false;
        self.steers.clear();
        self.words = Default::default();
    }

    /// Words with id `id` were sent into the running turn.
    pub fn steered(&mut self, id: &str) {
        self.steers.push((id.to_owned(), false));
    }

    /// Words sent into the turn that the CLI has not started on yet.
    fn steer_waits(&self) -> bool {
        self.steers.iter().any(|(_, started)| !started)
    }

    pub fn feed(&mut self, line: &str) -> Vec<Output> {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            tracing::debug!(line, "claude printed a line that is not JSON");
            return vec![];
        };
        // Events of sub-agents carry their parent tool call; only the main conversation is shown for now.
        let top_level = v.get("parent_tool_use_id").is_none_or(Value::is_null);
        match v.get("type").and_then(Value::as_str).unwrap_or("") {
            "stream_event" if top_level => self.stream_event(v.get("event").unwrap_or(&Value::Null)),
            "user" if top_level => {
                let ended = tool_results(&v);
                // A sub-agent's call ends under its own title, not the last step its agent took.
                let mut out = vec![];
                for o in &ended {
                    if let Output::Event(Event::ToolEnded { id, .. }) = o
                        && let Some((title, _)) = self.agents.remove(id)
                    {
                        out.push(Output::Event(Event::ToolTitled { id: id.clone(), title }));
                    }
                }
                out.extend(ended);
                out
            }
            // A sub-agent's calls cost the turn too.
            "assistant" => {
                if let Some(kind) = v.get("error").and_then(Value::as_str).and_then(named_trouble) {
                    self.named = Some(kind);
                }
                let mut out = self.spending(v.get("message").unwrap_or(&Value::Null));
                if top_level {
                    if let Some(text) = crate::claude_words::answer_text(&v).and_then(|t| self.words.whole_block(t)) {
                        out.push(Output::Event(Event::Text(text)));
                    }
                    self.stepped |= v.pointer("/message/content").and_then(Value::as_array).is_some_and(|c| c.iter().any(|b| b["type"] == "tool_use"));
                    let titles = tool_titles(&v);
                    for (id, title) in agent_calls(&v, &titles) {
                        self.agents.insert(id, (title, 0));
                    }
                    out.extend(titles);
                    out.extend(skill_loads(&v));
                } else if let Some(parent) = v.get("parent_tool_use_id").and_then(Value::as_str)
                    && let Some(step) = agent_step(&v)
                    && let Some((own, steps)) = self.agents.get_mut(parent)
                {
                    // The sub-agent works out of sight; its call's row says how far it is and what it does now.
                    *steps += 1;
                    out.push(Output::Event(Event::ToolTitled { id: parent.to_owned(), title: format!("{own} · {steps}. {step}") }));
                }
                out
            }
            "control_request" => match refused(&v).or_else(|| self.closed(&v)).or_else(|| crate::claude_question::own_question(&v)) {
                Some(refusal) => vec![refusal],
                None if self.gated => ask(&v).into_iter().collect(),
                None => allow(&v).into_iter().collect(),
            },
            "system" if v.get("subtype").and_then(Value::as_str) == Some("init") => {
                self.session_reported = true;
                let failed: Vec<String> = v
                    .get("mcp_servers")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter(|s| s.get("status").and_then(Value::as_str) == Some("failed"))
                    .filter_map(|s| s.get("name").and_then(Value::as_str).map(str::to_owned))
                    .collect();
                if failed.is_empty() || self.tools_told {
                    return vec![];
                }
                self.tools_told = true;
                vec![Output::Event(Event::Notice(crate::Notice::ToolsFailed(failed)))]
            }
            "system" if v.get("subtype").and_then(Value::as_str) == Some("compact_boundary") => {
                vec![Output::Event(Event::Notice(crate::Notice::Compacted))]
            }
            "system" if v.get("subtype").and_then(Value::as_str) == Some("api_retry") => {
                let (Some(attempt), Some(max)) = (v.get("attempt").and_then(Value::as_u64), v.get("max_retries").and_then(Value::as_u64)) else { return vec![] };
                if self.retry_told {
                    return vec![];
                }
                self.retry_told = true;
                let reachable = v.get("error_status").is_some_and(|e| !e.is_null());
                vec![Output::Event(Event::Notice(crate::Notice::Retrying { tries: Some((attempt as u32, max as u32)), reachable }))]
            }
            // The event does not end the turn; the `result` after it does, and says whether it failed. It also tells
            // how much of the plan's limits is used.
            "rate_limit_event" => {
                let info = v.get("rate_limit_info").unwrap_or(&Value::Null);
                self.refused = crate::trouble::rejection(info).or(self.refused);
                let windows = crate::plan::from_event(info);
                if windows.is_empty() { vec![] } else { vec![Output::Event(Event::Plan(windows))] }
            }
            // The CLI's account of each message it was sent: queued, started, done or set aside.
            "command_lifecycle" => {
                let id = v.get("command_uuid").and_then(Value::as_str).unwrap_or_default();
                match v.get("state").and_then(Value::as_str) {
                    Some("started") => self.steers.iter_mut().filter(|(s, _)| s == id).for_each(|(_, started)| *started = true),
                    Some("cancelled") => self.steers.retain(|(s, _)| s != id),
                    _ => {}
                }
                vec![]
            }
            "result" => {
                let mut out = vec![];
                if let Some(usage) = self.usage(&v) {
                    out.push(Output::Event(Event::Usage(usage)));
                }
                // What the turn was doing ended to take up words sent into it; the turn goes on with them. A stop
                // asked for ends it here all the same.
                if self.steer_waits() && !self.stop_requested {
                    return out;
                }
                let end = self.end(&v);
                if let End::Failed(reason) = &end {
                    out.push(Output::Event(Event::Trouble(self.trouble(&v, reason))));
                }
                out.push(Output::Event(Event::Ended(end)));
                out
            }
            _ => vec![],
        }
    }

    fn stream_event(&mut self, e: &Value) -> Vec<Output> {
        match e["type"].as_str().unwrap_or("") {
            "content_block_start" => {
                let block = &e["content_block"];
                match block["type"].as_str() {
                    Some("tool_use") => vec![Output::Event(Event::ToolStarted {
                        id: block["id"].as_str().unwrap_or_default().into(),
                        name: block["name"].as_str().unwrap_or_default().into(),
                    })],
                    // Claude Code leaves the words of a thought out of its stream; the block still says the model
                    // is thinking, which is shown while it lasts.
                    Some("thinking") => vec![Output::Event(Event::Thought(String::new()))],
                    Some("text") => {
                        self.words.block_started();
                        vec![]
                    }
                    _ => vec![],
                }
            }
            "content_block_delta" if e.pointer("/delta/type").and_then(Value::as_str) == Some("thinking_delta") => {
                match e.pointer("/delta/thinking").and_then(Value::as_str).filter(|t| !t.is_empty()) {
                    Some(t) => vec![Output::Event(Event::Thought(t.into()))],
                    None => vec![],
                }
            }
            "content_block_delta" if e.pointer("/delta/type").and_then(Value::as_str) == Some("text_delta") => {
                let text = e.pointer("/delta/text").and_then(Value::as_str).unwrap_or_default();
                self.words.piece(text).map(|t| Output::Event(Event::Text(t))).into_iter().collect()
            }
            _ => vec![],
        }
    }

    /// A new process reports its totals from zero.
    pub fn new_process(&mut self) {
        self.used.clear();
    }

    /// What the turn has used so far, once a model call's message tells more of it.
    fn spending(&mut self, message: &Value) -> Vec<Output> {
        let (Some(id), Some(model)) = (message["id"].as_str(), message["model"].as_str()) else { return vec![] };
        let u = &message["usage"];
        let n = |k: &str| u[k].as_u64().unwrap_or(0);
        let call = ModelUsage {
            model: model.to_owned(),
            input_tokens: n("input_tokens"),
            output_tokens: n("output_tokens"),
            cache_read_tokens: n("cache_read_input_tokens"),
            cache_write_tokens: n("cache_creation_input_tokens"),
            cost_usd: None,
        };
        if call.is_empty() || self.spent.get(id) == Some(&call) {
            return vec![];
        }
        self.spent.insert(id.to_owned(), call);
        let mut models: Vec<ModelUsage> = vec![];
        for c in self.spent.values() {
            match models.iter_mut().find(|m| m.model == c.model) {
                Some(m) => {
                    m.input_tokens += c.input_tokens;
                    m.output_tokens += c.output_tokens;
                    m.cache_read_tokens += c.cache_read_tokens;
                    m.cache_write_tokens += c.cache_write_tokens;
                }
                None => models.push(c.clone()),
            }
        }
        models.sort_by(|a, b| a.model.cmp(&b.model));
        vec![Output::Event(Event::Spent(Usage { models }))]
    }

    /// The turn's share of the totals in a `result` line: each model's totals less those at the last one. A total
    /// smaller than the one kept means the counting started over, so it is the turn's share whole.
    fn usage(&mut self, v: &Value) -> Option<Usage> {
        let totals = v["modelUsage"].as_object()?;
        let mut models = vec![];
        for (model, t) in totals {
            let n = |k: &str| t[k].as_u64().unwrap_or(0);
            let now = ModelUsage {
                model: model.clone(),
                input_tokens: n("inputTokens"),
                output_tokens: n("outputTokens"),
                cache_read_tokens: n("cacheReadInputTokens"),
                cache_write_tokens: n("cacheCreationInputTokens"),
                cost_usd: t["costUSD"].as_f64(),
            };
            let before = self.used.insert(model.clone(), now.clone()).unwrap_or_default();
            let started_over = now.input_tokens < before.input_tokens
                || now.output_tokens < before.output_tokens
                || now.cache_read_tokens < before.cache_read_tokens
                || now.cache_write_tokens < before.cache_write_tokens
                || now.cost_usd.unwrap_or(0.0) < before.cost_usd.unwrap_or(0.0) - 1e-9;
            let share = if started_over {
                now
            } else {
                ModelUsage {
                    model: model.clone(),
                    input_tokens: now.input_tokens - before.input_tokens,
                    output_tokens: now.output_tokens - before.output_tokens,
                    cache_read_tokens: now.cache_read_tokens - before.cache_read_tokens,
                    cache_write_tokens: now.cache_write_tokens - before.cache_write_tokens,
                    cost_usd: now.cost_usd.map(|c| (c - before.cost_usd.unwrap_or(0.0)).max(0.0)),
                }
            };
            if !share.is_empty() {
                models.push(share);
            }
        }
        (!models.is_empty()).then_some(Usage { models })
    }

    /// Why a failed `result` failed: a refusal the CLI reported, else the provider's status it carries, else its text.
    fn trouble(&self, v: &Value, reason: &str) -> crate::trouble::Trouble {
        use crate::trouble::{Trouble, classify, from_status};
        let by_text = classify(reason);
        match (self.refused, self.named.or_else(|| v["api_error_status"].as_u64().and_then(from_status))) {
            (Some(refused), _) => refused,
            (None, Some(kind)) => Trouble { kind, ..by_text },
            (None, None) => by_text,
        }
    }

    fn end(&mut self, v: &Value) -> End {
        let failed = v["is_error"].as_bool().unwrap_or(false) || v["subtype"] != "success";
        if self.stop_requested {
            End::Stopped
        } else if !failed && self.refused.is_some() && !self.words.told() && !self.stepped && v["result"].as_str().is_none_or(|r| r.trim().is_empty()) {
            // The account's limit refused the request and nothing was said: no answer, though the CLI calls it done.
            End::Failed("The account's usage limit refused the request.".into())
        } else if !failed {
            End::Done
        } else if v["subtype"] == "error_max_turns" {
            End::Failed(crate::OUT_OF_STEPS.into())
        } else {
            let reason = v["result"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| v["errors"].as_array().map(|e| e.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("; ")))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("The agent ended the turn with {}.", v["subtype"]));
            End::Failed(reason)
        }
    }
}

/// What the model says it does with each tool call of a finished message: a shell command and a sub-agent carry a
/// short `description` of it ("Checking the disk space"), which shows while the call runs.
fn tool_titles(v: &Value) -> Vec<Output> {
    let Some(blocks) = v.pointer("/message/content").and_then(Value::as_array) else { return vec![] };
    blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
        .filter_map(|b| {
            let id = b["id"].as_str().filter(|i| !i.is_empty())?;
            let title = b.pointer("/input/description").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty())?;
            Some(Output::Event(Event::ToolTitled { id: id.into(), title: title.into() }))
        })
        .collect()
}

/// The sub-agent calls of a finished message with the titles `titles` gave them (or the agent's kind).
fn agent_calls(v: &Value, titles: &[Output]) -> Vec<(String, String)> {
    let Some(blocks) = v.pointer("/message/content").and_then(Value::as_array) else { return vec![] };
    blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use") && matches!(b.get("name").and_then(Value::as_str), Some("Task" | "Agent")))
        .filter_map(|b| {
            let id = b["id"].as_str().filter(|i| !i.is_empty())?;
            let titled = titles.iter().find_map(|o| match o {
                Output::Event(Event::ToolTitled { id: t, title }) if t == id => Some(title.clone()),
                _ => None,
            });
            let title = titled.or_else(|| b.pointer("/input/subagent_type").and_then(Value::as_str).map(str::to_owned)).unwrap_or_else(|| "Task".into());
            Some((id.to_owned(), title))
        })
        .collect()
}

/// What a sub-agent's message does, in a few words: the last tool call's own description, or the tool and what it
/// works on (a file's name, a pattern, an address).
fn agent_step(v: &Value) -> Option<String> {
    let blocks = v.pointer("/message/content").and_then(Value::as_array)?;
    let call = blocks.iter().rev().find(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))?;
    let input = call.get("input").unwrap_or(&Value::Null);
    if let Some(d) = input.get("description").and_then(Value::as_str).map(str::trim).filter(|d| !d.is_empty()) {
        return Some(cut_step(d));
    }
    let name = call.get("name").and_then(Value::as_str).unwrap_or("tool");
    let on = ["file_path", "path", "pattern", "url", "query", "command"]
        .iter()
        .find_map(|k| input.get(*k).and_then(Value::as_str))
        .map(|s| if s.contains('/') && !s.contains(' ') { s.rsplit('/').find(|p| !p.is_empty()).unwrap_or(s).to_owned() } else { s.to_owned() });
    Some(cut_step(&match on {
        Some(on) => format!("{name} {on}"),
        None => name.to_owned(),
    }))
}

/// A step's words on one short line.
fn cut_step(s: &str) -> String {
    let line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() > 60 { format!("{}…", line.chars().take(59).collect::<String>()) } else { line }
}

/// The skills the model's tool calls load: the Skill tool by name, a `SKILL.md` read or shown by a command.
fn skill_loads(v: &Value) -> Vec<Output> {
    let Some(blocks) = v.pointer("/message/content").and_then(Value::as_array) else { return vec![] };
    let mut out = vec![];
    for b in blocks.iter().filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use")) {
        let input = b.get("input").unwrap_or(&Value::Null);
        let found: Vec<(String, Option<String>)> = match b.get("name").and_then(Value::as_str) {
            Some("Skill") => input.get("skill").and_then(Value::as_str).filter(|s| crate::skill_loads::valid(s)).map(|s| (s.to_owned(), None)).into_iter().collect(),
            Some("Read") => input.get("file_path").and_then(Value::as_str).and_then(|p| crate::skill_loads::in_path(p).map(|s| (s, Some(p.to_owned())))).into_iter().collect(),
            Some("Bash") => input.get("command").and_then(Value::as_str).map(crate::skill_loads::in_command).unwrap_or_default().into_iter().map(|(s, p)| (s, Some(p))).collect(),
            _ => vec![],
        };
        out.extend(found.into_iter().map(|(skill, path)| Output::Event(Event::SkillLoaded { skill, path })));
    }
    out
}

fn tool_results(v: &Value) -> Vec<Output> {
    let Some(content) = v.pointer("/message/content").and_then(Value::as_array) else { return vec![] };
    let mut out = Vec::new();
    for c in content.iter().filter(|c| c["type"] == "tool_result") {
        let id: String = c["tool_use_id"].as_str().unwrap_or_default().into();
        let failed = c["is_error"].as_bool().unwrap_or(false);
        if failed && let Some(error) = crate::step_error::of_claude_result(&c["content"]) {
            out.push(Output::Event(Event::ToolError { id: id.clone(), error }));
        }
        out.push(Output::Event(Event::ToolEnded { id, failed }));
    }
    out
}

/// A command no access lets run, refused before the chat's gate or full access sees it.
fn refused(v: &Value) -> Option<Output> {
    let r = v.get("request")?;
    let command = r.pointer("/input/command").and_then(Value::as_str)?;
    if r.get("subtype").and_then(Value::as_str) != Some("can_use_tool") || r.get("tool_name").and_then(Value::as_str) != Some("Bash") {
        return None;
    }
    if !crate::safety::catastrophic(command) {
        return None;
    }
    tracing::warn!(command, "refused a command that is never run");
    let null = Value::Null;
    Some(Output::Reply(reply(v.get("request_id").unwrap_or(&null), &null, &Decision::Deny(crate::safety::REFUSED.to_owned()))))
}

impl Parser {
    /// A tool request that names the server's own data, refused in a chat that reaches the whole computer.
    fn closed(&self, v: &Value) -> Option<Output> {
        let data = self.server_data.as_ref()?;
        let r = v.get("request")?;
        if r.get("subtype").and_then(Value::as_str) != Some("can_use_tool") || !r.get("input").is_some_and(|i| data.closes_input(i)) {
            return None;
        }
        tracing::info!(tool = %r["tool_name"], "refused a step into the server's own data");
        let null = Value::Null;
        Some(Output::Reply(reply(v.get("request_id").unwrap_or(&null), &null, &Decision::Deny(SERVER_DATA_CLOSED.to_owned()))))
    }
}

/// Why a step into the server's own data is refused, for the agent.
const SERVER_DATA_CLOSED: &str = "The server's own data folder is closed to you, but for your own folders in it.";

/// Full access: every tool request of the CLI is allowed as asked.
fn allow(v: &Value) -> Option<Output> {
    if v.pointer("/request/subtype").and_then(Value::as_str) != Some("can_use_tool") {
        return None;
    }
    let null = Value::Null;
    Some(Output::Reply(reply(v.get("request_id").unwrap_or(&null), v.pointer("/request/input").unwrap_or(&null), &Decision::Allow)))
}

/// The line that answers a `can_use_tool` request: allowed with its input as asked, or refused with the reason.
pub(crate) fn reply(request_id: &Value, input: &Value, decision: &Decision) -> Value {
    let response = match decision {
        Decision::Allow => json!({ "behavior": "allow", "updatedInput": input }),
        Decision::Deny(why) => json!({ "behavior": "deny", "message": why }),
    };
    json!({ "type": "control_response", "response": { "subtype": "success", "request_id": request_id, "response": response } })
}

/// The gate's answer to a request; an approved plan is carried out, so the session leaves plan mode until the next
/// turn puts it back.
fn gate_reply(request_id: &Value, input: &Value, decision: &Decision, plan: bool) -> Value {
    let mut line = reply(request_id, input, decision);
    if plan
        && *decision == Decision::Allow
        && let Some(response) = line.pointer_mut("/response/response").and_then(Value::as_object_mut)
    {
        response.insert("updatedPermissions".into(), json!([{ "type": "setMode", "mode": "default", "destination": "session" }]));
    }
    line
}

/// A tool request of the CLI, for a gate to decide.
fn ask(v: &Value) -> Option<Output> {
    let r = v.get("request").unwrap_or(&Value::Null);
    if r.get("subtype").and_then(Value::as_str) != Some("can_use_tool") {
        return None;
    }
    let tool = r["tool_name"].as_str().unwrap_or_default().to_owned();
    let input = r.get("input").cloned().unwrap_or_default();
    let command = (tool == "Bash").then(|| input.get("command").and_then(Value::as_str).map(str::to_owned)).flatten();
    // A shell command says what it is for in its own input; other requests may carry a title of the CLI's.
    let summary = ["description", "title", "display_name"]
        .iter()
        .find_map(|k| r.get(*k).and_then(Value::as_str).or_else(|| input.get(*k).and_then(Value::as_str)).filter(|s| !s.is_empty()))
        .map(str::to_owned);
    Some(Output::Ask { id: v.get("request_id").cloned().unwrap_or_default(), request: PermissionRequest { tool, command, input, summary } })
}

/// The tool Claude Code shows its plan with, asking to carry it out.
pub const PLAN_TOOL: &str = "ExitPlanMode";

/// The tools Claude Code asks about in its default mode, which a project's own allow rules could let through unasked.
const ASKED_TOOLS: &[&str] = &["Bash", "Edit", "Write", "MultiEdit", "NotebookEdit", "WebFetch", "WebSearch"];

/// The CLI's settings for a chat.
///
/// The CLI reads the working folder's own `.claude/settings.json` too, for a project's skills and instructions. Its
/// hooks would run commands outside the sandbox that no one was asked about, and a bot could write one into its own
/// folder, so hooks are off. Every command is asked about whatever those settings allow, so the driver sees each one
/// (to refuse what is never run) and a bot that asks first is decided by its own rules; such a bot is asked about all
/// the steps the CLI asks about.
///
/// The file tools stay in the working folders. With `walls` (see [`Sandbox`]), commands run in the sandbox: they may
/// not read the hidden folders, their own folders are opened again, they write only there, and a command may not ask
/// to leave the sandbox.
fn settings_for(setup: &ChatSetup, walls: Option<&Walls>) -> Value {
    let mut settings = serde_json::Map::new();
    settings.insert("disableClaudeAiConnectors".to_owned(), json!(true));
    settings.insert("disableAllHooks".to_owned(), json!(true));
    let ask: &[&str] = if setup.permissions.is_some() { ASKED_TOOLS } else { &["Bash"] };
    // The whole computer: the file tools go outside the working folders, asking the driver, which refuses the
    // server's own data.
    let kept = !setup.whole_computer;
    settings.insert(
        "permissions".to_owned(),
        json!({ "ask": ask, "deny": crate::locked::claude_rules(&setup.locked_dirs), "blockReadsOutsideWorkingDirectories": kept, "blockWritesOutsideWorkingDirectories": kept }),
    );
    if let Some(walls) = walls {
        // As the server sees them: the CLI runs in the working folder, where a relative path would mean another place.
        let own: Vec<String> = std::iter::once(&setup.workdir)
            .chain(&setup.extra_dirs)
            .map(|d| std::path::absolute(d).unwrap_or_else(|_| d.clone()).display().to_string())
            .collect();
        let readable: Vec<String> = own.iter().cloned().chain(walls.readable.iter().map(|d| d.display().to_string())).collect();
        let hidden: Vec<String> = walls.hidden.iter().map(|d| d.display().to_string()).collect();
        let mut locked: Vec<String> = setup.locked_dirs.iter().map(|d| d.display().to_string()).collect();
        let mut writable = own.clone();
        if walls.anywhere {
            // A closed folder outweighs an open one inside it, so the hidden folders are closed to writes around
            // the chat's own.
            writable.push("/".to_owned());
            let open: Vec<PathBuf> = std::iter::once(&setup.workdir).chain(&setup.extra_dirs).cloned().collect();
            locked.extend(walls.hidden.iter().flat_map(|h| crate::reach::closed_around(h, &open)).map(|d| d.display().to_string()));
        }
        settings.insert(
            "sandbox".to_owned(),
            json!({
                "enabled": true,
                "failIfUnavailable": true,
                "autoAllowBashIfSandboxed": false,
                "allowUnsandboxedCommands": false,
                "filesystem": { "denyRead": hidden, "allowRead": readable, "allowWrite": writable, "denyWrite": locked },
            }),
        );
    }
    if let Some(advisor) = setup.advisor_model.as_deref().filter(|a| !a.is_empty()) {
        settings.insert("advisorModel".to_owned(), json!(advisor));
    }
    Value::Object(settings)
}

/// The kind of trouble an answer's `error` names.
fn named_trouble(error: &str) -> Option<crate::trouble::Kind> {
    use crate::trouble::Kind;
    Some(match error {
        "rate_limit" => Kind::Limit,
        "authentication_failed" | "oauth_org_not_allowed" => Kind::Auth,
        "billing_error" => Kind::Billing,
        "model_not_found" | "invalid_model" => Kind::ModelGone,
        "overloaded" | "server_error" => Kind::Overloaded,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kind_an_answer_names_decides_its_trouble() {
        let mut p = Parser::default();
        p.begin_turn();
        p.feed(r#"{"type":"assistant","error":"billing_error","message":{"content":[{"type":"text","text":"Credit balance is too low"}]}}"#);
        let failed = json!({ "type": "result", "subtype": "success", "is_error": true, "result": "Something went wrong" });
        assert_eq!(p.trouble(&failed, "Something went wrong").kind, crate::trouble::Kind::Billing);
        p.begin_turn();
        assert_eq!(p.trouble(&failed, "Something went wrong").kind, crate::trouble::Kind::Other);
        assert_eq!(named_trouble("authentication_failed"), Some(crate::trouble::Kind::Auth));
        assert_eq!(named_trouble("unknown"), None);
    }

    const RECORDED: &str = include_str!("../../../fixtures/claude-2.1.326/events.jsonl");

    fn replay() -> Vec<Output> {
        let mut p = Parser::default();
        p.begin_turn();
        RECORDED.lines().flat_map(|l| p.feed(l)).collect()
    }

    #[test]
    fn each_turn_reports_its_own_share_of_the_process_totals() {
        let costs: Vec<f64> = replay()
            .into_iter()
            .filter_map(|o| match o {
                Output::Event(Event::Usage(u)) => Some(u.models.iter().filter_map(|m| m.cost_usd).sum()),
                _ => None,
            })
            .take(5)
            .collect();
        // The CLI's totals after each of the first five turns: 0.0016023, 0.00261225, 0.00329826 in one process,
        // then 0.0043854, 0.00468686 in a new one, whose token counts start lower.
        let want = [0.0016023, 0.00100995, 0.00068601, 0.0043854, 0.00030146];
        assert_eq!(costs.len(), want.len());
        for (got, want) in costs.iter().zip(want) {
            assert!((got - want).abs() < 1e-9, "{costs:?}");
        }
        let first = replay().into_iter().find_map(|o| match o {
            Output::Event(Event::Usage(u)) => Some(u),
            _ => None,
        });
        let m = &first.unwrap().models[0];
        assert_eq!((m.model.as_str(), m.input_tokens, m.output_tokens), ("claude-haiku-5-5", 2, 10));
        assert_eq!((m.cache_read_tokens, m.cache_write_tokens), (11950, 7388));
    }

    #[test]
    fn a_new_process_counts_from_zero() {
        let line = |cost: f64, out: u64| {
            format!(
                r#"{{"type":"result","subtype":"success","is_error":false,"modelUsage":{{"m":{{"inputTokens":1,"outputTokens":{out},"costUSD":{cost}}}}}}}"#
            )
        };
        let mut p = Parser::default();
        let cost = |p: &mut Parser, l: String| {
            p.feed(&l).into_iter().find_map(|o| match o {
                Output::Event(Event::Usage(u)) => u.models[0].cost_usd,
                _ => None,
            })
        };
        assert_eq!(cost(&mut p, line(0.5, 10)), Some(0.5));
        assert_eq!(cost(&mut p, line(0.75, 20)), Some(0.25));
        p.new_process();
        assert_eq!(cost(&mut p, line(0.1, 5)), Some(0.1));
    }

    #[test]
    fn recorded_runs_end_once_per_result() {
        let ends = replay().into_iter().filter(|o| matches!(o, Output::Event(Event::Ended(_)))).count();
        assert_eq!(ends, RECORDED.lines().filter(|l| l.contains(r#""type":"result""#)).count());
    }

    #[test]
    fn recorded_text_streams_in_deltas() {
        let text: String = replay()
            .into_iter()
            .filter_map(|o| match o {
                Output::Event(Event::Text(t)) => Some(t),
                _ => None,
            })
            .collect();
        assert!(text.contains("hello from openrustbot"), "{text}");
    }

    #[test]
    fn recorded_tool_calls_end_except_where_the_process_was_killed() {
        let out = replay();
        let open: Vec<_> = out
            .iter()
            .filter_map(|o| match o {
                Output::Event(Event::ToolStarted { id, .. }) => Some(id.clone()),
                _ => None,
            })
            .filter(|id| !out.iter().any(|o| matches!(o, Output::Event(Event::ToolEnded { id: e, .. }) if e == id)))
            .collect();
        // The recording kills the CLI twice while a shell command runs; those two calls never get a result.
        // The server closes such calls itself when the turn ends.
        assert_eq!(open.len(), 2, "{open:?}");
    }

    #[test]
    fn tool_requests_are_allowed_with_their_input() {
        let replies: Vec<_> = replay()
            .into_iter()
            .filter_map(|o| match o {
                Output::Reply(v) => Some(v),
                _ => None,
            })
            .collect();
        assert_eq!(replies.len(), 1);
        let r = &replies[0]["response"];
        assert_eq!(r["response"]["behavior"], "allow");
        assert_eq!(r["response"]["updatedInput"]["content"], "outside-ok");
        assert!(r["request_id"].is_string());
    }

    #[test]
    fn recorded_thinking_blocks_come_as_thoughts() {
        let thoughts: Vec<String> = replay()
            .into_iter()
            .filter_map(|o| match o {
                Output::Event(Event::Thought(t)) => Some(t),
                _ => None,
            })
            .collect();
        // One per thinking block: the recording has the blocks but not their words.
        assert_eq!(thoughts.len(), RECORDED.matches(r#""content_block":{"signature":"","thinking":"","type":"thinking""#).count());
        assert!(!thoughts.is_empty() && thoughts.iter().all(String::is_empty));
    }

    #[test]
    fn interrupted_turn_ends_stopped_when_asked_and_failed_otherwise() {
        let line = RECORDED.lines().find(|l| l.contains("error_during_execution")).unwrap();
        let mut p = Parser::default();
        p.begin_turn();
        let ended = |out: Vec<Output>| out.into_iter().find(|o| matches!(o, Output::Event(Event::Ended(_))));
        assert!(matches!(ended(p.feed(line)), Some(Output::Event(Event::Ended(End::Failed(_))))));
        p.stop_requested = true;
        assert_eq!(ended(p.feed(line)), Some(Output::Event(Event::Ended(End::Stopped))));
    }

    /// Words sent into a turn while a tool runs: the CLI queues them, ends what it was doing with an empty `result`,
    /// starts on them and ends with its answer to both. Only that last `result` ends the turn; a stop ends it at once.
    /// The lines are those the CLI wrote in such a run.
    #[test]
    fn words_sent_into_a_turn_keep_it_going_until_they_are_answered() {
        let life = |id: &str, state: &str| json!({"type": "command_lifecycle", "command_uuid": id, "state": state}).to_string();
        let empty = json!({"type": "result", "subtype": "success", "is_error": false, "result": "", "num_turns": 2}).to_string();
        let answer = json!({"type": "result", "subtype": "success", "is_error": false, "result": "DONE PINEAPPLE", "num_turns": 1}).to_string();
        let ends = |p: &mut Parser, line: &str| p.feed(line).into_iter().any(|o| matches!(o, Output::Event(Event::Ended(_))));
        let mut p = Parser::default();
        p.begin_turn();
        p.steered("s1");
        assert!(!ends(&mut p, &life("s1", "queued")));
        assert!(!ends(&mut p, &empty), "the empty result before the words are taken up");
        assert!(!ends(&mut p, &life("first", "cancelled")));
        assert!(!ends(&mut p, &life("s1", "started")));
        assert!(ends(&mut p, &answer));

        let mut p = Parser::default();
        p.begin_turn();
        p.steered("s2");
        p.stop_requested = true;
        assert!(ends(&mut p, &empty), "a stop is not held up by words waiting");

        let mut p = Parser::default();
        p.begin_turn();
        p.steered("s3");
        assert!(!ends(&mut p, &life("s3", "cancelled")));
        assert!(ends(&mut p, &empty), "words the CLI set aside wait for nothing");
    }

    /// A refusal arrives as its own event and the turn ends in a later `result`; the failure must carry the
    /// reset time the event gave, and a turn that is not refused must carry none.
    #[test]
    fn a_rejected_rate_limit_event_names_the_trouble_of_the_failed_result() {
        let event = |status: &str| {
            json!({"type": "rate_limit_event", "rate_limit_info": {"status": status, "resetsAt": 1796350200, "rateLimitType": "five_hour", "overageStatus": "rejected", "isUsingOverage": false}}).to_string()
        };
        let failed = json!({"type": "result", "subtype": "success", "is_error": true, "result": "You've hit your limit"}).to_string();
        let trouble = |lines: &[String]| {
            let mut p = Parser::default();
            p.begin_turn();
            let out: Vec<Output> = lines.iter().flat_map(|l| p.feed(l)).collect();
            out.into_iter().find_map(|o| match o {
                Output::Event(Event::Trouble(t)) => Some(t),
                _ => None,
            })
        };
        use crate::trouble::{Kind, Trouble};
        assert_eq!(trouble(&[event("rejected"), failed.clone()]), Some(Trouble { kind: Kind::Limit, resets_at: Some(1796350200) }));
        // Without the event the text is all there is: still a limit, with no time.
        assert_eq!(trouble(std::slice::from_ref(&failed)), Some(Trouble::of(Kind::Limit)));
        let other = json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "result": "boom"}).to_string();
        assert_eq!(trouble(&[event("allowed"), other]), Some(Trouble::of(Kind::Other)));
        let done = json!({"type": "result", "subtype": "success", "is_error": false, "result": "ok"}).to_string();
        assert_eq!(trouble(&[event("rejected"), done]), None, "a turn that finished is no failure");
        // Refused and with nothing said, the CLI's "success" is no answer.
        let empty = json!({"type": "result", "subtype": "success", "is_error": false, "result": ""}).to_string();
        assert_eq!(trouble(&[event("rejected"), empty]), Some(Trouble { kind: Kind::Limit, resets_at: Some(1796350200) }));
        let steps = json!({"type": "result", "subtype": "error_max_turns", "is_error": true}).to_string();
        let mut p = Parser::default();
        p.begin_turn();
        let end = p.feed(&steps).into_iter().find_map(|o| if let Output::Event(Event::Ended(e)) = o { Some(e) } else { None });
        assert_eq!(end, Some(End::Failed(crate::OUT_OF_STEPS.into())));
    }

    /// Both sides of a recorded chat: the driver's stdin decides where turns begin and stops are asked.
    #[test]
    fn recorded_exchange_with_stdin_replays_to_the_same_ends() {
        let recorded = include_str!("../../../fixtures/claude-2.1.336/stdio.jsonl");
        let mut p = Parser::default();
        let (mut ends, mut tools, mut titles, mut allows) = (vec![], vec![], vec![], 0);
        for entry in recorded.lines() {
            let entry: Value = serde_json::from_str(entry).unwrap();
            let line = &entry["line"];
            if entry["dir"] == "in" {
                match (line["type"].as_str(), line["request"]["subtype"].as_str()) {
                    (Some("user"), _) => p.begin_turn(),
                    (Some("control_request"), Some("interrupt")) => p.stop_requested = true,
                    _ => {}
                }
                continue;
            }
            for out in p.feed(&line.to_string()) {
                match out {
                    Output::Event(Event::Ended(end)) => ends.push(end),
                    Output::Event(Event::ToolStarted { id, name }) => tools.push((id, name)),
                    Output::Event(Event::ToolTitled { id, title }) => titles.push((id, title)),
                    Output::Reply(_) => allows += 1,
                    _ => {}
                }
            }
        }
        assert_eq!(ends, [End::Done, End::Stopped, End::Done]);
        // The CLI names its session, so a later process resumes it.
        assert!(p.session_reported);
        assert_eq!(tools.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(), ["Bash"]);
        // The finished message says what the command is for, under the id the call started with.
        assert_eq!(titles, [(tools[0].0.clone(), "Run echo orb-check once".to_owned())]);
        // The CLI let `echo` run without asking; no permission request was needed.
        assert_eq!(allows, 0);
    }

    #[test]
    fn second_text_block_is_set_apart() {
        let mut p = Parser::default();
        p.begin_turn();
        let start = r#"{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_start","content_block":{"type":"text","text":""}}}"#;
        let delta = r#"{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"x"}}}"#;
        p.feed(start);
        assert_eq!(p.feed(delta), vec![Output::Event(Event::Text("x".into()))]);
        p.feed(start);
        assert_eq!(p.feed(delta), vec![Output::Event(Event::Text("\n\nx".into()))]);
    }

    struct Yes;
    impl crate::PermissionGate for Yes {
        fn decide(&self, _: crate::PermissionRequest) -> crate::DecisionFuture {
            Box::pin(async { crate::Decision::Allow })
        }
    }

    #[test]
    fn a_person_writing_gives_up_the_short_prompt_cache_and_a_bot_does_not() {
        let config = ClaudeConfig { bin: "claude".into(), model: None, config_dir: None, scrub_env: false, transcript: None, sandbox: None };
        let mut claude = Claude::new(config, ChatSetup { short_cache: true, ..Default::default() });
        claude.set_person(false);
        assert!(claude.setup.short_cache, "a bot's or a routine's turn keeps it");
        claude.set_person(true);
        assert!(!claude.setup.short_cache);
        assert!(!claude.respawn, "no process ran, so the next one starts with the hour as it is");
    }

    #[test]
    fn hooks_are_off_and_every_command_is_asked_about_so_the_driver_sees_it() {
        let full = settings_for(&ChatSetup::default(), None);
        assert_eq!(full["disableAllHooks"], json!(true), "a bot could write a hook into its own folder's settings");
        assert_eq!(full["permissions"]["ask"], json!(["Bash"]));
        assert_eq!(full["permissions"]["blockReadsOutsideWorkingDirectories"], json!(true));
        assert_eq!(full["permissions"]["blockWritesOutsideWorkingDirectories"], json!(true));
        assert!(full.get("sandbox").is_none(), "where something else is the boundary the CLI is not told to sandbox");
        let asks = ChatSetup { permissions: Some(crate::Gate(std::sync::Arc::new(Yes))), ..Default::default() };
        assert_eq!(settings_for(&asks, None)["permissions"]["ask"], json!(ASKED_TOOLS));
    }

    #[test]
    fn commands_run_in_the_sandbox_with_only_the_chats_folders_opened_again() {
        let setup = ChatSetup { workdir: "/data/workspaces/b".into(), extra_dirs: vec!["/data/shared/p".into()], ..Default::default() };
        let walls = Walls { hidden: vec!["/home/me".into(), "/data".into()], readable: vec!["/home/me/.gitconfig".into()], anywhere: false };
        let s = &settings_for(&setup, Some(&walls))["sandbox"];
        assert_eq!(s["enabled"], json!(true));
        assert_eq!(s["failIfUnavailable"], json!(true), "a chat does not run unsandboxed because the sandbox could not start");
        assert_eq!(s["allowUnsandboxedCommands"], json!(false));
        assert_eq!(s["autoAllowBashIfSandboxed"], json!(false), "the driver still sees each command");
        assert_eq!(s["filesystem"]["denyRead"], json!(["/home/me", "/data"]));
        assert_eq!(s["filesystem"]["allowRead"], json!(["/data/workspaces/b", "/data/shared/p", "/home/me/.gitconfig"]));
        assert_eq!(s["filesystem"]["allowWrite"], json!(["/data/workspaces/b", "/data/shared/p"]));
        assert_eq!(s["filesystem"]["denyWrite"], json!([]));
    }

    #[test]
    fn the_skills_a_step_loads_are_told() {
        let v = json!({ "type": "assistant", "message": { "content": [
            { "type": "tool_use", "id": "t1", "name": "Skill", "input": { "skill": "pdf" } },
            { "type": "tool_use", "id": "t2", "name": "Read", "input": { "file_path": "/w/.claude/skills/xlsx/SKILL.md" } },
            { "type": "tool_use", "id": "t3", "name": "Read", "input": { "file_path": "/w/notes.md" } },
        ] } });
        let loads: Vec<(String, Option<String>)> = skill_loads(&v)
            .into_iter()
            .filter_map(|o| match o {
                Output::Event(Event::SkillLoaded { skill, path }) => Some((skill, path)),
                _ => None,
            })
            .collect();
        assert_eq!(loads, [("pdf".to_owned(), None), ("xlsx".to_owned(), Some("/w/.claude/skills/xlsx/SKILL.md".to_owned()))]);
    }

    #[test]
    fn a_sub_agents_steps_show_on_its_call_until_it_ends() {
        let mut parser = Parser::default();
        parser.begin_turn();
        let titles = |out: Vec<Output>| -> Vec<(String, String)> {
            out.into_iter()
                .filter_map(|o| match o {
                    Output::Event(Event::ToolTitled { id, title }) => Some((id, title)),
                    _ => None,
                })
                .collect()
        };
        let line = |v: Value| v.to_string();
        let called = line(json!({ "type": "assistant", "parent_tool_use_id": null, "message": { "id": "m1", "content": [
            { "type": "tool_use", "id": "t1", "name": "Task", "input": { "description": "Look for the config", "subagent_type": "general-purpose" } },
        ] } }));
        assert_eq!(titles(parser.feed(&called)), [("t1".to_owned(), "Look for the config".to_owned())]);
        let step = |id: &str, call: Value| line(json!({ "type": "assistant", "parent_tool_use_id": "t1", "message": { "id": id, "content": [call] } }));
        let read = step("m2", json!({ "type": "tool_use", "id": "s1", "name": "Read", "input": { "file_path": "/w/app/config.toml" } }));
        assert_eq!(titles(parser.feed(&read)), [("t1".to_owned(), "Look for the config · 1. Read config.toml".to_owned())]);
        let ran = step("m3", json!({ "type": "tool_use", "id": "s2", "name": "Bash", "input": { "command": "ls", "description": "Listing the folder" } }));
        assert_eq!(titles(parser.feed(&ran)), [("t1".to_owned(), "Look for the config · 2. Listing the folder".to_owned())]);
        // Words of the sub-agent, with no call, change nothing; nor does a step of a call not known.
        let said = line(json!({ "type": "assistant", "parent_tool_use_id": "t1", "message": { "id": "m4", "content": [{ "type": "text", "text": "Found it." }] } }));
        assert!(titles(parser.feed(&said)).is_empty());
        let stray = line(json!({ "type": "assistant", "parent_tool_use_id": "t9", "message": { "id": "m5", "content": [{ "type": "tool_use", "id": "s3", "name": "Read", "input": {} }] } }));
        assert!(titles(parser.feed(&stray)).is_empty());
        let ended = line(json!({ "type": "user", "parent_tool_use_id": null, "message": { "content": [{ "type": "tool_result", "tool_use_id": "t1", "content": "done" }] } }));
        let out = parser.feed(&ended);
        assert!(matches!(out.as_slice(), [Output::Event(Event::ToolTitled { title, .. }), Output::Event(Event::ToolEnded { .. })] if title == "Look for the config"));
    }

    #[test]
    fn a_failed_tool_result_says_why_before_it_ends() {
        let v = json!({ "type": "user", "message": { "content": [
            { "type": "tool_result", "tool_use_id": "a", "is_error": true, "content": [{ "type": "text", "text": "Exit code 2\nls: nope: No such file" }] },
            { "type": "tool_result", "tool_use_id": "b", "is_error": true, "content": "  " },
            { "type": "tool_result", "tool_use_id": "c", "content": "fine" },
        ] } });
        let events: Vec<_> = tool_results(&v).into_iter().filter_map(|o| if let Output::Event(e) = o { Some(e) } else { None }).collect();
        assert_eq!(events, [
            Event::ToolError { id: "a".into(), error: "Exit code 2 ls: nope: No such file".into() },
            Event::ToolEnded { id: "a".into(), failed: true },
            Event::ToolEnded { id: "b".into(), failed: true },
            Event::ToolEnded { id: "c".into(), failed: false },
        ]);
    }

    #[test]
    fn an_approved_plan_leaves_plan_mode_and_a_refused_one_stays() {
        let allowed = gate_reply(&json!("r1"), &json!({ "plan": "1." }), &Decision::Allow, true);
        assert_eq!(allowed["response"]["response"]["updatedPermissions"][0]["mode"], "default");
        let refused = gate_reply(&json!("r1"), &json!({ "plan": "1." }), &Decision::Deny("no".into()), true);
        assert!(refused["response"]["response"].get("updatedPermissions").is_none());
        let step = gate_reply(&json!("r2"), &json!({}), &Decision::Allow, false);
        assert!(step["response"]["response"].get("updatedPermissions").is_none());
    }

    #[test]
    fn a_folder_kept_as_it_is_is_closed_to_writes_by_tools_and_commands() {
        let setup = ChatSetup { workdir: "/p".into(), locked_dirs: vec!["/p/vendor".into()], ..Default::default() };
        let walls = Walls { hidden: vec![], readable: vec![], anywhere: false };
        let s = settings_for(&setup, Some(&walls));
        assert_eq!(s["permissions"]["deny"], json!(["Edit(//p/vendor/**)"]));
        assert_eq!(s["sandbox"]["filesystem"]["denyWrite"], json!(["/p/vendor"]));
        assert_eq!(settings_for(&setup, None)["permissions"]["deny"], json!(["Edit(//p/vendor/**)"]), "without the sandbox too");
    }

    #[test]
    fn a_chat_that_reaches_the_whole_computer_is_kept_only_from_the_server_s_data() {
        let setup = ChatSetup { workdir: "/data/workspaces/b".into(), server_dir: "/data".into(), whole_computer: true, locked_dirs: vec!["/p/vendor".into()], ..Default::default() };
        let walls = Walls { hidden: vec!["/data".into()], readable: vec![], anywhere: true };
        let s = settings_for(&setup, Some(&walls));
        assert_eq!(s["permissions"]["blockReadsOutsideWorkingDirectories"], json!(false));
        assert_eq!(s["permissions"]["blockWritesOutsideWorkingDirectories"], json!(false));
        assert_eq!(s["sandbox"]["filesystem"]["denyRead"], json!(["/data"]));
        assert_eq!(s["sandbox"]["filesystem"]["allowRead"], json!(["/data/workspaces/b"]));
        assert_eq!(s["sandbox"]["filesystem"]["allowWrite"], json!(["/data/workspaces/b", "/"]));
        assert_eq!(s["sandbox"]["filesystem"]["denyWrite"], json!(["/p/vendor"]), "nothing is there to close around its folder");
        let request = |tool: &str, input: Value| {
            json!({ "type": "control_request", "request_id": "r1", "request": { "subtype": "can_use_tool", "tool_name": tool, "input": input } }).to_string()
        };
        let server_data = crate::reach::ServerData::of(&setup);
        for gated in [false, true] {
            let mut p = Parser { gated, server_data: server_data.clone(), ..Parser::default() };
            match p.feed(&request("Read", json!({ "file_path": "/data/openrustbot.sqlite" }))).as_slice() {
                [Output::Reply(r)] => assert_eq!(r["response"]["response"]["behavior"], "deny"),
                other => panic!("gated {gated}: {other:?}"),
            }
        }
        let mut p = Parser { server_data, ..Parser::default() };
        for input in [json!({ "file_path": "/Users/me/Documents/site/page.tsx" }), json!({ "file_path": "/data/workspaces/b/notes.md" })] {
            match p.feed(&request("Edit", input.clone())).as_slice() {
                [Output::Reply(r)] => assert_eq!(r["response"]["response"]["behavior"], "allow", "{input}"),
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn a_command_that_wipes_a_home_is_refused_even_with_full_access() {
        let request = |command: &str| {
            json!({ "type": "control_request", "request_id": "r1",
                    "request": { "subtype": "can_use_tool", "tool_name": "Bash", "input": { "command": command } } })
            .to_string()
        };
        for gated in [false, true] {
            let mut p = Parser { gated, ..Parser::default() };
            match p.feed(&request("cd /tmp && rm -rf ~")).as_slice() {
                [Output::Reply(r)] => {
                    assert_eq!(r["response"]["response"]["behavior"], "deny");
                    assert_eq!(r["response"]["request_id"], "r1");
                }
                other => panic!("gated {gated}: {other:?}"),
            }
        }
        let mut p = Parser::default();
        match p.feed(&request("rm -rf ./build")).as_slice() {
            [Output::Reply(r)] => assert_eq!(r["response"]["response"]["behavior"], "allow"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_cli_is_given_an_advisor_only_when_the_chat_has_one() {
        assert!(settings_for(&ChatSetup::default(), None).get("advisorModel").is_none());
        let none = ChatSetup { advisor_model: Some(String::new()), ..Default::default() };
        assert!(settings_for(&none, None).get("advisorModel").is_none(), "an empty advisor is no advisor");
        let with = ChatSetup { advisor_model: Some("opus".into()), project: true, ..Default::default() };
        assert_eq!(settings_for(&with, None)["advisorModel"], json!("opus"));
        assert_eq!(settings_for(&with, None)["disableAllHooks"], json!(true), "the other settings stay");
    }

    #[test]
    fn a_turn_tells_what_it_has_spent_once_for_each_model_call_its_sub_agents_too() {
        let mut p = Parser::default();
        p.begin_turn();
        let line = |id: &str, model: &str, out: u64, parent: &str| {
            format!(
                r#"{{"type":"assistant","parent_tool_use_id":{parent},"message":{{"id":"{id}","model":"{model}","content":[],"usage":{{"input_tokens":10,"output_tokens":{out},"cache_read_input_tokens":100,"cache_creation_input_tokens":5}}}}}}"#
            )
        };
        let spent = |out: Vec<Output>| match out.as_slice() {
            [Output::Event(Event::Spent(u))] => u.models.iter().map(|m| (m.model.clone(), m.input_tokens, m.output_tokens, m.cache_read_tokens)).collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        assert_eq!(spent(p.feed(&line("m1", "claude-a", 3, "null"))), [("claude-a".into(), 10, 3, 100)]);
        assert!(p.feed(&line("m1", "claude-a", 3, "null")).is_empty(), "a message repeated for its next block counts once");
        assert_eq!(spent(p.feed(&line("m1", "claude-a", 7, "null"))), [("claude-a".into(), 10, 7, 100)], "a later copy tells more");
        assert_eq!(spent(p.feed(&line("m2", "claude-a", 1, "\"tool-1\""))), [("claude-a".into(), 20, 8, 200)]);
        assert_eq!(spent(p.feed(&line("m3", "claude-b", 1, "null"))).len(), 2);
        p.begin_turn();
        assert_eq!(spent(p.feed(&line("m4", "claude-a", 1, "null"))), [("claude-a".into(), 10, 1, 100)], "each turn its own");
    }

    #[test]
    fn a_rate_limit_line_tells_the_plans_windows() {
        let mut p = Parser::default();
        let line = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","rateLimitType":"five_hour","unifiedWindows":{"five_hour":{"utilization":0.12,"resetsAt":1796747400},"seven_day":{"utilization":0.63,"resetsAt":1796810400}}}}"#;
        let windows = p.feed(line).into_iter().find_map(|o| match o {
            Output::Event(Event::Plan(w)) => Some(w),
            _ => None,
        });
        assert_eq!(windows.map(|w| w.len()), Some(2));
    }

    #[test]
    fn a_retry_and_tool_servers_that_did_not_start_are_told_once() {
        let mut p = Parser::default();
        let notices = |p: &mut Parser, line: serde_json::Value| -> Vec<crate::Notice> {
            p.feed(&line.to_string()).into_iter().filter_map(|o| match o {
                Output::Event(Event::Notice(n)) => Some(n),
                _ => None,
            }).collect()
        };
        let init = json!({ "type": "system", "subtype": "init", "session_id": "s",
                           "mcp_servers": [{ "name": "openrustbot", "status": "connected" }, { "name": "github", "status": "failed" }] });
        assert_eq!(notices(&mut p, init.clone()), [crate::Notice::ToolsFailed(vec!["github".into()])]);
        assert!(notices(&mut p, init).is_empty());
        p.begin_turn();
        let retry = |attempt: u64| json!({ "type": "system", "subtype": "api_retry", "attempt": attempt, "max_retries": 10, "retry_delay_ms": 500, "error_status": 529 });
        assert_eq!(notices(&mut p, retry(1)), [crate::Notice::Retrying { tries: Some((1, 10)), reachable: true }]);
        assert!(notices(&mut p, retry(2)).is_empty());
        assert_eq!(notices(&mut p, json!({ "type": "system", "subtype": "compact_boundary", "compact_metadata": { "trigger": "auto" } })), [crate::Notice::Compacted]);
        p.begin_turn();
        let unreachable = json!({ "type": "system", "subtype": "api_retry", "attempt": 1, "max_retries": 10, "error_status": null });
        assert_eq!(notices(&mut p, unreachable), [crate::Notice::Retrying { tries: Some((1, 10)), reachable: false }]);
    }

    #[test]
    fn a_picture_sent_with_a_message_is_given_as_a_picture() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("attachments")).unwrap();
        std::fs::write(dir.path().join("attachments/a.png"), b"\x89PNG").unwrap();
        let text = "See\n\nFiles sent with this message, in your working folder:\n- attachments/a.png (image/png, 4 bytes)\n- attachments/gone.png (image/png, 4 bytes)";
        let line = user_line(text, dir.path());
        let content = line.pointer("/message/content").and_then(Value::as_array).unwrap();
        assert_eq!(content.len(), 2, "{content:?}");
        assert_eq!(content[1]["source"]["media_type"], "image/png");
        assert_eq!(content[1]["source"]["data"], "iVBORw==");
    }
}
