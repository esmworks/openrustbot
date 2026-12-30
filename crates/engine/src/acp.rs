//! The generic half of an Agent Client Protocol client: the process an agent runs in, the JSON-RPC lines to and
//! from it, what a turn's `session/update`s mean for the chat, and how a permission request is answered. What
//! differs between agents (how a session is opened, what is set up before a turn, what the agent charges for)
//! stays with the driver of each: [`crate::codezal`] for our own agent, [`crate::agents`] for the others.

use crate::invented_note::InventedNote;
use crate::{Decision, End, Event, Gate, MCP_SERVER_NAME, PermissionRequest, answer_later};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncWriteExt, BufReader};
use tokio::process::Child;
use tokio::sync::mpsc;
use tokio::time::Instant;

/// What an agent is started with.
pub struct Launch<'a> {
    pub bin: &'a Path,
    pub args: &'a [&'a str],
    /// The agent's working folder, which is also where its process starts.
    pub cwd: &'a Path,
    /// Added to the few variables of the server's environment that agents get ([`crate::passed_env`]).
    pub env: &'a [(&'a str, OsString)],
    /// When set, the lines read from and written to the agent are appended here as JSON, for fixtures.
    pub transcript: Option<&'a Path>,
    /// A method whose request carries a secret: only its shape is recorded.
    pub hide: Option<&'static str>,
    /// What the process and the commands it starts are kept out of; none starts it as the server's user is.
    pub walls: Option<&'a crate::walls::Walls>,
}

/// One agent process with the lines to and from it.
pub struct Link {
    child: Child,
    to_cli: mpsc::UnboundedSender<String>,
    lines: mpsc::Receiver<String>,
    stderr: Arc<Mutex<VecDeque<String>>>,
    next_id: u64,
}

/// What one wait for the agent's output came to.
pub enum Recv {
    Line(String),
    /// The agent closed its output.
    Closed,
    Timeout,
}

/// How an agent process ended: its status and the last lines it wrote to its error output.
pub struct Exit {
    pub status: String,
    /// The signal that ended it, if one did.
    pub signal: Option<i32>,
    pub stderr: Vec<String>,
}

impl Exit {
    /// What the person is told: the agent's own last words when it had any.
    pub fn reason(&self) -> String {
        crate::output::stopped_unexpectedly(&self.stderr, self.signal)
    }
}

impl Link {
    pub fn spawn(l: Launch<'_>) -> anyhow::Result<Link> {
        let mut cmd = match l.walls {
            Some(walls) => crate::walls::command(l.bin, walls).map_err(|e| crate::cannot_start(l.bin, e))?,
            None => crate::platform::command(l.bin),
        };
        cmd.env_clear();
        cmd.envs(crate::passed_env());
        for (k, v) in l.env {
            cmd.env(k, v);
        }
        cmd.args(l.args)
            .current_dir(l.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        crate::platform::own_group(&mut cmd);
        let mut child = crate::start(&mut cmd, l.bin)?;

        let record = Recorder::open(l.transcript);
        let mut stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("the agent process has no piped stdin"))?;
        let (to_cli, mut from_driver) = mpsc::unbounded_channel::<String>();
        let rec = record.clone();
        let hide = l.hide;
        let needle = l.hide.map(|m| format!(r#""method":"{m}""#));
        tokio::spawn(async move {
            while let Some(line) = from_driver.recv().await {
                match (&needle, hide) {
                    (Some(n), Some(method)) if line.contains(n.as_str()) => rec.write("in", &json!({ "method": method, "params": "<not recorded>" }).to_string()),
                    _ => rec.write("in", line.trim_end()),
                }
                if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                    break;
                }
            }
        });
        let (line_tx, lines) = mpsc::channel(1024);
        let stdout = child.stdout.take().ok_or_else(|| anyhow::anyhow!("the agent process has no piped stdout"))?;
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
        let err = child.stderr.take().ok_or_else(|| anyhow::anyhow!("the agent process has no piped stderr"))?;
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
        Ok(Link { child, to_cli, lines, stderr, next_id: 0 })
    }

    pub fn pid(&self) -> Option<u32> {
        self.child.id()
    }

    /// Sends a request and returns the id its answer will carry.
    pub fn request(&mut self, method: &str, params: Value) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        id
    }

    pub fn notify(&self, method: &str, params: Value) {
        self.send(json!({ "jsonrpc": "2.0", "method": method, "params": params }));
    }

    pub fn send(&self, value: Value) {
        let _ = self.to_cli.send(value.to_string() + "\n");
    }

    /// A way to write to the agent from a task of its own, for an answer that is not ready yet.
    pub fn sender(&self) -> mpsc::UnboundedSender<String> {
        self.to_cli.clone()
    }

    /// The next line the agent wrote, until `deadline` if one is given. Cancel-safe.
    pub async fn recv(&mut self, deadline: Option<Instant>) -> Recv {
        let got = match deadline {
            Some(at) => match tokio::time::timeout_at(at, self.lines.recv()).await {
                Ok(line) => line,
                Err(_) => return Recv::Timeout,
            },
            None => self.lines.recv().await,
        };
        match got {
            Some(line) => Recv::Line(line),
            None => Recv::Closed,
        }
    }

    /// Whether the process has ended; nothing reads its output while no turn runs, so its end is seen only here.
    pub fn try_exited(&mut self) -> Option<Exit> {
        let status = self.child.try_wait().ok().flatten()?;
        Some(Exit { status: format!("{status:?}"), signal: crate::output::signal_of(&status), stderr: self.stderr.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().cloned().collect() })
    }

    /// The process closed its output: waits briefly for its status.
    pub async fn exited(mut self) -> Exit {
        let status = tokio::time::timeout(Duration::from_secs(5), self.child.wait()).await;
        let signal = status.as_ref().ok().and_then(|s| s.as_ref().ok()).and_then(crate::output::signal_of);
        Exit { status: format!("{status:?}"), signal, stderr: self.stderr.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().cloned().collect() }
    }

    /// Ends the process: closing its input first, then its process group (it leads one, so this ends the commands
    /// it started too), then the process itself.
    pub async fn close(mut self) {
        drop(self.to_cli);
        crate::platform::close_led(&mut self.child).await;
    }
}

/// One line the agent wrote.
pub enum Msg {
    Request { method: String, id: Value, params: Value },
    Notification { method: String, params: Value },
    Response { id: u64, value: Value },
}

impl Msg {
    /// `None` for what is not JSON-RPC at all.
    pub fn parse(line: &str) -> Option<Msg> {
        let v = serde_json::from_str::<Value>(line).ok()?;
        let method = v.get("method").and_then(Value::as_str).map(str::to_owned);
        match (method, v.get("id")) {
            (Some(method), Some(id)) => Some(Msg::Request { method, id: id.clone(), params: v.get("params").cloned().unwrap_or_default() }),
            (Some(method), None) => Some(Msg::Notification { method, params: v.get("params").cloned().unwrap_or_default() }),
            (None, Some(id)) => Some(Msg::Response { id: id.as_u64().unwrap_or(u64::MAX), value: v }),
            (None, None) => None,
        }
    }
}

/// A response's error, when it has one.
pub fn error_of(v: &Value) -> Option<&Value> {
    v.get("error").filter(|e| !e.is_null())
}

/// A JSON-RPC error in words: its details when the agent gives them, wherever in `data` it puts them.
pub fn error_text(e: &Value) -> String {
    let message = e.get("message").and_then(Value::as_str).unwrap_or("error");
    let data = e.get("data").unwrap_or(&Value::Null);
    let details = data
        .as_str()
        .or_else(|| ["details", "message", "detail", "error"].iter().find_map(|k| data.get(*k).and_then(Value::as_str)))
        .map(str::trim)
        .filter(|d| !d.is_empty() && *d != message);
    let name = data.get("errorName").and_then(Value::as_str).filter(|n| !n.is_empty() && !message.contains(n));
    match (name, details) {
        (Some(name), Some(details)) => format!("{message} ({name}): {details}"),
        (Some(name), None) => format!("{message} ({name})"),
        (None, Some(details)) => format!("{message}: {details}"),
        (None, None) => message.to_owned(),
    }
}

/// The answer to a request the client does not implement.
pub fn method_not_found(id: Value, method: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("method not found: {method}") } })
}

/// The id of an option of a permission request of the wanted kind (`allow` or `reject`), the once-only one first. A
/// yes is only ever given once: a rule an agent keeps ("always allow") would let its later steps of that kind past the
/// gate, so a request that offers no once-only yes gets none and is cancelled. A no may be kept, as it lets nothing
/// through.
pub fn pick_option(params: &Value, kind: &str) -> Option<String> {
    let options = params.get("options")?.as_array()?;
    let kind_of = |o: &Value| o.get("kind").and_then(Value::as_str).map(str::to_owned);
    let of_kind = |suffix: &str| options.iter().find(|o| kind_of(o).as_deref() == Some(&format!("{kind}_{suffix}")));
    let chosen = match kind {
        "allow" => of_kind("once"),
        _ => of_kind("once").or_else(|| of_kind("always")).or_else(|| options.iter().find(|o| kind_of(o).is_some_and(|k| k.starts_with(kind)))),
    };
    if chosen.is_none() && kind == "allow" {
        tracing::warn!("the agent offers no once-only yes for this step; it is cancelled rather than allowed for good");
    }
    chosen.and_then(|o| o.get("optionId")?.as_str()).map(str::to_owned)
}

/// What a permission request asks, in the terms of a [`PermissionRequest`]: the tool by one name across engines,
/// the command when it runs one, and the agent's own title as the summary.
pub fn permission_request(params: &Value) -> PermissionRequest {
    let call = params.get("toolCall").unwrap_or(&Value::Null);
    let input = call.get("rawInput").cloned().unwrap_or_default();
    let tool = match tool_name(call).as_str() {
        "" => call.get("kind").and_then(Value::as_str).unwrap_or("tool").to_owned(),
        "bash" => "Bash".to_owned(),
        "edit" => "Edit".to_owned(),
        "read" => "Read".to_owned(),
        // The reads an asking agent still asks about (a fetch, a search, a listing outside its folder), by the names
        // the rules and what only reads go by.
        "webfetch" => "WebFetch".to_owned(),
        "websearch" => "WebSearch".to_owned(),
        "grep" => "Grep".to_owned(),
        "glob" => "Glob".to_owned(),
        "list" => "LS".to_owned(),
        other => other.to_owned(),
    };
    let command = (tool == "Bash")
        .then(|| match input.get("command") {
            Some(Value::String(c)) => Some(c.clone()),
            Some(Value::Array(a)) => Some(a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")),
            _ => None,
        })
        .flatten();
    PermissionRequest { tool, command, input, summary: call.get("title").and_then(Value::as_str).map(str::to_owned) }
}

/// Has the gate decide a permission request; the agent is answered with its once-only allow or reject option when it
/// is decided, and a refusal with the gate's reason. A rule a person keeps is the server's, so the agent is never told
/// to keep one.
pub fn ask_gate(gate: &Gate, to_agent: mpsc::UnboundedSender<String>, id: Value, params: &Value) {
    let params = params.clone();
    answer_later(gate, permission_request(&params), to_agent, move |decision| {
        match &decision {
            Decision::Allow => permission_answer(id, pick_option(&params, "allow")),
            Decision::Deny(why) => refusal(id, &params, why),
        }
    });
}

/// The answer to a permission request: the option chosen, or a cancellation when there is none to choose.
pub fn permission_answer(id: Value, option: Option<String>) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": { "outcome": outcome(option) } })
}

/// A refusal of a permission request, and why. The protocol has no place for the reason, so an agent takes any refusal
/// for the person's own no, and asks them about a step they never saw; codezal reads it from the answer's `_meta`,
/// which the others pass over.
pub fn refusal(id: Value, params: &Value, why: &str) -> Value {
    let outcome = outcome(pick_option(params, "reject"));
    json!({ "jsonrpc": "2.0", "id": id, "result": { "outcome": outcome, "_meta": { "codezal": { "rejectReason": why } } } })
}

fn outcome(option: Option<String>) -> Value {
    match option {
        Some(option) => json!({ "outcome": "selected", "optionId": option }),
        None => json!({ "outcome": "cancelled" }),
    }
}

/// The tool calls of a turn as the agent has described them so far. A permission request is a tool call update and
/// may name its call by id alone, with the kind, input and paths given only in the `tool_call` before it; read alone,
/// it names no path, which would pass as a step inside the working folder.
#[derive(Default)]
pub struct Calls(std::collections::HashMap<String, serde_json::Map<String, Value>>);

impl Calls {
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Keeps what a `tool_call` or `tool_call_update` says about its call; a later field replaces an earlier one.
    pub fn update(&mut self, u: &Value) {
        if !matches!(u["sessionUpdate"].as_str(), Some("tool_call" | "tool_call_update")) {
            return;
        }
        let Some(id) = u["toolCallId"].as_str() else { return };
        let call = self.0.entry(id.to_owned()).or_default();
        for (k, v) in u.as_object().into_iter().flatten().filter(|(k, v)| *k != "sessionUpdate" && !v.is_null()) {
            call.insert(k.clone(), v.clone());
        }
    }

    /// All that was said of the call `id` so far.
    pub fn of(&self, id: &str) -> Value {
        self.0.get(id).cloned().map(Value::Object).unwrap_or_default()
    }

    /// The permission request with its tool call completed from what the agent said of that call before; what the
    /// request itself says comes first.
    pub fn complete(&self, params: &Value) -> Value {
        let mut params = params.clone();
        let Some(known) = params.pointer("/toolCall/toolCallId").and_then(Value::as_str).and_then(|id| self.0.get(id)) else {
            return params;
        };
        let mut call = known.clone();
        for (k, v) in params.get("toolCall").and_then(Value::as_object).into_iter().flatten().filter(|(_, v)| !v.is_null()) {
            call.insert(k.clone(), v.clone());
        }
        if let Some(p) = params.as_object_mut() {
            p.insert("toolCall".into(), Value::Object(call));
        }
        params
    }
}

/// What a turn has written so far, which decides whether the next text starts a paragraph.
#[derive(Default)]
pub struct Stream {
    /// Whether the turn wrote text, and whether the next text follows a tool and so starts a paragraph.
    wrote: bool,
    separate_next: bool,
    /// The name and title each step of the turn shows, by call, so a later update that names it better replaces it.
    names: std::collections::HashMap<String, String>,
    titles: std::collections::HashMap<String, String>,
    /// The skills the turn's steps were seen to load.
    skills: std::collections::HashSet<String>,
    /// Leaves out the system notes the agent's model makes up, for an agent whose model does.
    note: Option<InventedNote>,
    /// The message the last text belongs to, when the agent names it.
    message: Option<String>,
    /// The agent calls a command that ended with another exit code than 0 failed, so one it calls completed ended well.
    fails_by_exit: bool,
}

impl Stream {
    /// The steps of an agent that calls a command failed when its exit code says so.
    pub fn failing_by_exit() -> Self {
        Stream { fails_by_exit: true, ..Stream::default() }
    }

    /// The text of an agent whose model makes up system notes.
    pub fn without_invented_notes() -> Self {
        Stream { note: Some(InventedNote::default()), ..Stream::default() }
    }

    pub fn reset(&mut self) {
        *self = Stream { note: self.note.is_some().then(InventedNote::default), fails_by_exit: self.fails_by_exit, ..Stream::default() };
    }

    /// The answer so far is over: gives the text held back that turned out to be the agent's own.
    pub fn end_text(&mut self) -> Option<Event> {
        let (text, cut) = self.note.as_mut()?.end();
        // What the agent says after a note that was left out is another answer.
        self.separate_next |= cut;
        self.say(&text)
    }

    /// The answer's next text as an event, a paragraph of its own after a step.
    fn say(&mut self, text: &str) -> Option<Event> {
        if text.is_empty() {
            return None;
        }
        let text = if self.separate_next && self.wrote { format!("\n\n{text}") } else { text.to_owned() };
        self.separate_next = false;
        self.wrote = true;
        Some(Event::Text(text))
    }

    /// Whether `u` says that the answer written until now is over. A step's news does not, as a command in the
    /// background tells its output and its end in the middle of an answer. Only while a note is being left out does its
    /// end count, and only of an agent that does not name its messages: nothing else would tell there that the agent
    /// goes on, and its real answer would be left out too.
    fn ends_answer(&self, u: &Value) -> bool {
        match u.get("sessionUpdate").and_then(Value::as_str) {
            Some("agent_message_chunk") => {
                let message = u.get("messageId").and_then(Value::as_str);
                message.is_some() && self.message.is_some() && message != self.message.as_deref()
            }
            Some("tool_call" | "agent_thought_chunk" | "user_message_chunk") => true,
            Some("tool_call_update") if self.message.is_none() && self.note.as_ref().is_some_and(InventedNote::cutting) => matches!(u.get("status").and_then(Value::as_str), Some("completed" | "failed")),
            _ => false,
        }
    }

    /// What a `session/update` of the running turn says, as events. Updates that are about neither text nor tools
    /// (the session's total cost, a plan) are the driver's to read.
    pub fn update(&mut self, u: &Value, queue: &mut VecDeque<Event>) {
        if self.note.is_some() && self.ends_answer(u) {
            queue.extend(self.end_text());
        }
        match u.get("sessionUpdate").and_then(Value::as_str).unwrap_or("") {
            "agent_message_chunk" => {
                let Some(text) = u.pointer("/content/text").and_then(Value::as_str).filter(|t| !t.is_empty()) else { return };
                let shown = match &mut self.note {
                    Some(note) => {
                        if let Some(id) = u.get("messageId").and_then(Value::as_str) {
                            self.message = Some(id.to_owned());
                        }
                        note.take(text)
                    }
                    None => text.to_owned(),
                };
                queue.extend(self.say(&shown));
            }
            // Thoughts are not the answer: they leave `wrote` and `separate_next` as the answer's text set them.
            "agent_thought_chunk" => {
                let Some(text) = u.pointer("/content/text").and_then(Value::as_str).filter(|t| !t.is_empty()) else { return };
                queue.push_back(Event::Thought(text.to_owned()));
            }
            "tool_call" => {
                self.separate_next = true;
                let id: String = u.get("toolCallId").and_then(Value::as_str).unwrap_or_default().into();
                let name = tool_name(u);
                self.names.insert(id.clone(), name.clone());
                queue.push_back(Event::ToolStarted { id: id.clone(), name });
                self.step_said(&id, u, queue);
                // Some agents tell of a step only once it is over, with no update that ends it.
                if let Some(status @ ("completed" | "failed")) = u.get("status").and_then(Value::as_str) {
                    if status == "failed" && let Some(error) = crate::step_error::of_acp_update(u) {
                        queue.push_back(Event::ToolError { id: id.clone(), error });
                    }
                    if status == "completed" && !self.ended_well(&id, u) {
                        queue.push_back(Event::CommandUnsure { id: id.clone() });
                    }
                    queue.push_back(Event::ToolEnded { id, failed: status == "failed" });
                }
            }
            "tool_call_update" => {
                let id: String = u.get("toolCallId").and_then(Value::as_str).unwrap_or_default().into();
                self.step_said(&id, u, queue);
                if let Some(status @ ("completed" | "failed")) = u.get("status").and_then(Value::as_str) {
                    if status == "failed" && let Some(error) = crate::step_error::of_acp_update(u) {
                        queue.push_back(Event::ToolError { id: id.clone(), error });
                    }
                    if status == "completed" && !self.ended_well(&id, u) {
                        queue.push_back(Event::CommandUnsure { id: id.clone() });
                    }
                    queue.push_back(Event::ToolEnded { id, failed: status == "failed" });
                }
            }
            _ => {}
        }
    }
}

impl Stream {
    /// Whether a step told as completed is no command, or one known to have ended with exit code 0.
    fn ended_well(&self, id: &str, u: &Value) -> bool {
        self.fails_by_exit || self.names.get(id).is_none_or(|name| name != "bash") || crate::step_input::exit_of_acp(u) == Some(0)
    }

    /// What a step's call or update tells beyond its name: what it does, in the agent's words (often only once its
    /// input is complete, in an update), and a skill it reads.
    fn step_said(&mut self, id: &str, u: &Value, queue: &mut VecDeque<Event>) {
        let name = self.names.get(id).cloned().unwrap_or_else(|| tool_name(u));
        let title = u.get("title").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty())
            // A title that only names the tool says nothing the name does not.
            .filter(|t| !name.eq_ignore_ascii_case(t) && !name.starts_with("mcp__"))
            .map(str::to_owned)
            .or_else(|| crate::step_input::runs(&name, u.get("rawInput").unwrap_or(&Value::Null)));
        if let Some(title) = title.filter(|t| self.titles.get(id) != Some(t)) {
            self.titles.insert(id.to_owned(), title.clone());
            queue.push_back(Event::ToolTitled { id: id.to_owned(), title });
        }
        queue.extend(crate::step_input::of_acp(id, u, name == "bash"));
        // Only a step that reads counts: a shell command that shows the file, or a read of it, not an edit or a search.
        let input = u.get("rawInput").unwrap_or(&Value::Null);
        let mut found: Vec<(String, String)> = match name.as_str() {
            "bash" => input.get("command").and_then(Value::as_str).map(crate::skill_loads::in_command).unwrap_or_default(),
            _ => vec![],
        };
        if name == "read" {
            let paths = ["filePath", "file_path", "path"].iter().filter_map(|k| input.get(*k).and_then(Value::as_str));
            let located = u.get("locations").and_then(Value::as_array).into_iter().flatten().filter_map(|l| l.get("path").and_then(Value::as_str));
            for path in paths.chain(located) {
                if let Some(skill) = crate::skill_loads::in_path(path) {
                    found.push((skill, path.to_owned()));
                }
            }
        }
        for (skill, path) in found {
            if self.skills.insert(skill.clone()) {
                queue.push_back(Event::SkillLoaded { skill, path: Some(path) });
            }
        }
    }
}

/// Titles a call to a tool of one of `servers` as `server: tool`, which [`tool_name`] reads, where the agent joins the
/// two as `server_tool`: rules, spending and what only reads go by the server and the tool apart. Of two servers that
/// fit the longer name is the one meant.
pub fn name_by_server(call: &mut Value, servers: &[String]) {
    if !matches!(call.get("kind").and_then(Value::as_str), None | Some("other")) {
        return;
    }
    let Some(title) = call.get("title").and_then(Value::as_str).filter(|t| !t.contains(' ')) else { return };
    let of = |server: &String| Some((server.len(), title.strip_prefix(server.as_str())?.strip_prefix('_').filter(|t| !t.is_empty())?));
    let Some((len, tool)) = servers.iter().filter_map(of).max_by_key(|(len, _)| *len) else { return };
    let named = format!("{}: {tool}", title.get(..len).unwrap_or_default());
    if let Some(call) = call.as_object_mut() {
        call.insert("title".into(), named.into());
    }
}

/// A tool call's name as the chat shows it: the agent's own tools by their kind, the server's as
/// `mcp__server__tool` (agents title them `server: tool` or `server_tool`), anything else by its title.
pub fn tool_name(u: &Value) -> String {
    let title = u.get("title").and_then(Value::as_str).unwrap_or_default();
    // A helper's title says what it is given to do; only the mark says that it is one.
    if u.pointer("/_meta/codezal/subagent").and_then(Value::as_bool) == Some(true) {
        return "agent".into();
    }
    match u.get("kind").and_then(Value::as_str).unwrap_or("") {
        "execute" => "bash".into(),
        "read" => "read".into(),
        "edit" | "delete" | "move" => "edit".into(),
        // One kind covers several tools; the title's first word tells them apart, so a listing is not shown as
        // a search.
        "search" => match title.split_once(' ').map_or(title, |(w, _)| w) {
            "List" => "list".into(),
            "Find" => "glob".into(),
            _ => "grep".into(),
        },
        "fetch" if title.starts_with("Search the web") => "websearch".into(),
        "fetch" => "webfetch".into(),
        _ => match title.split_once(": ") {
            Some((server, tool)) if !server.contains(' ') && !tool.contains(' ') => format!("mcp__{server}__{tool}"),
            _ => match title.strip_prefix(&format!("{MCP_SERVER_NAME}_")) {
                Some(tool) if !tool.contains(' ') => format!("mcp__{MCP_SERVER_NAME}__{tool}"),
                _ => title.to_owned(),
            },
        },
    }
}

/// The cost of a session as an agent reports it. An agent says the session's total, so a turn costs the difference
/// between the totals at its end and at its start.
#[derive(Default)]
pub struct Spend {
    /// The session's cost so far as the agent last said it (US dollars); `None` until it names one.
    spent: Option<f64>,
    at_prompt: Option<f64>,
    /// Whether the session was opened new by this process: its total before the first report is then zero, while
    /// a resumed session's is known only once the agent names it.
    fresh: bool,
}

impl Spend {
    /// A `usage_update` of the session: its total, also sent when a session is opened again.
    pub fn update(&mut self, u: &Value) {
        if let Some(cost) = u.get("cost").and_then(Value::as_object).filter(|c| c.get("currency").and_then(Value::as_str) == Some("USD")) {
            self.spent = cost.get("amount").and_then(Value::as_f64);
        }
    }

    pub fn opened(&mut self, fresh: bool) {
        self.fresh = fresh;
    }

    pub fn forget(&mut self) {
        *self = Spend::default();
    }

    /// A prompt is sent: the total to compare with at its end.
    pub fn prompt(&mut self) {
        self.at_prompt = self.spent.or(self.fresh.then_some(0.0));
    }

    /// What the turn cost. Without the total at the prompt (a resumed session the agent had not reported yet) the
    /// difference would charge the turn with the whole session's past; the cost is then left to the price list.
    pub fn turn(&self) -> Option<f64> {
        match (self.spent, self.at_prompt) {
            (Some(now), Some(before)) => Some((now - before).max(0.0)),
            _ => None,
        }
    }
}

/// How a turn that ended is told: the agent's stop reason, and whether the person asked to stop.
pub fn end_of(error: Option<&Value>, stop_reason: Option<&str>, stop_requested: bool) -> End {
    match (error, stop_reason) {
        (Some(e), _) => End::Failed(error_text(e)),
        (None, Some("cancelled")) => End::Stopped,
        (None, Some("refusal")) => End::Failed("The model refused to answer.".into()),
        (None, _) if stop_requested => End::Stopped,
        (None, _) => End::Done,
    }
}

/// What is said under a turn that ended done but cut short by a limit, by its stop reason.
pub fn cut_short(stop_reason: Option<&str>) -> Option<crate::Notice> {
    match stop_reason {
        Some("max_tokens") => Some(crate::Notice::CutShort { steps: false }),
        Some("max_turn_requests") => Some(crate::Notice::CutShort { steps: true }),
        _ => None,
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

    /// Records a line, with the keys it carries in headers taken out: a session's servers are reached with the chat's
    /// own key, and a transcript is a file someone may share as a fixture.
    fn write(&self, dir: &str, line: &str) {
        if let Some(f) = &self.0 {
            let mut line = serde_json::from_str::<Value>(line).unwrap_or_else(|_| Value::String(line.into()));
            unkeyed(&mut line);
            let entry = json!({ "dir": dir, "line": line });
            let _ = std::io::Write::write_all(&mut *f.lock().unwrap_or_else(std::sync::PoisonError::into_inner), format!("{entry}\n").as_bytes());
        }
    }
}

/// What a header that carries a key holds in a recorded line.
const NOT_RECORDED: &str = "<not recorded>";

/// `v` with the value of every header that carries a key replaced: a field named as one (`"Authorization": …`) or
/// an entry that names one (`{"name": "Authorization", "value": …}`).
fn unkeyed(v: &mut Value) {
    let keyed = |name: &str| ["authorization", "x-api-key", "api-key", "proxy-authorization"].iter().any(|k| name.eq_ignore_ascii_case(k));
    match v {
        Value::Object(map) => {
            if map.get("name").and_then(Value::as_str).is_some_and(keyed) && map.contains_key("value") {
                map.insert("value".to_owned(), json!(NOT_RECORDED));
            }
            for (k, field) in map.iter_mut() {
                if keyed(k) && field.is_string() {
                    *field = json!(NOT_RECORDED);
                } else {
                    unkeyed(field);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(unkeyed),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_joined_to_its_server_s_name_goes_by_both() {
        let servers = ["openrustbot", "crm", "crm_eu"].map(str::to_owned);
        let asked = |kind: &str, title: &str| {
            let mut call = json!({ "kind": kind, "title": title, "rawInput": { "id": 7 } });
            name_by_server(&mut call, &servers);
            permission_request(&json!({ "toolCall": call })).tool
        };
        assert_eq!(asked("other", "crm_deal_delete"), "mcp__crm__deal_delete");
        assert_eq!(asked("other", "crm_eu_deal_delete"), "mcp__crm_eu__deal_delete", "the longer name is the server meant");
        assert_eq!(asked("other", "openrustbot_remember"), "mcp__openrustbot__remember");
        // What runs code, or is the agent's own, never passes for a tool of a server or for a read.
        for own in ["execute", "opencode_worktree_create", "crm_", "crm"] {
            assert_eq!(asked("other", own), own);
        }
        assert_eq!(asked("think", "subagent"), "subagent");
        assert_eq!(asked("execute", "crm_x"), "Bash", "a command is a command whatever its title");
    }

    #[test]
    fn a_recorded_line_keeps_no_key_from_its_headers() {
        let mut line = json!({ "method": "session/new", "params": { "mcpServers": [
            { "name": "openrustbot", "headers": [{ "name": "Authorization", "value": "Bearer chat-key" }] },
            { "name": "other", "headers": { "x-api-key": "k2" } },
        ] } });
        unkeyed(&mut line);
        let text = line.to_string();
        assert!(!text.contains("chat-key") && !text.contains("k2"), "{text}");
        assert_eq!(line["params"]["mcpServers"][0]["name"], "openrustbot");
    }

    #[test]
    fn an_error_s_details_are_read_wherever_the_agent_puts_them() {
        let text = |data: Value| error_text(&json!({ "code": -32603, "message": "Internal error", "data": data }));
        assert_eq!(text(json!({ "details": "quota" })), "Internal error: quota");
        assert_eq!(text(json!({ "message": "model not found" })), "Internal error: model not found");
        assert_eq!(text(json!({ "detail": "bad request" })), "Internal error: bad request");
        assert_eq!(text(json!("socket hang up")), "Internal error: socket hang up");
        assert_eq!(text(json!({ "errorName": "AbortError", "message": "aborted" })), "Internal error (AbortError): aborted");
        assert_eq!(text(json!(null)), "Internal error");
        assert_eq!(text(json!({ "message": "Internal error" })), "Internal error", "the same words are not said twice");
    }

    #[test]
    fn a_turn_cut_by_a_limit_stays_done_and_says_so() {
        assert_eq!(end_of(None, Some("max_tokens"), false), End::Done, "what was written still reaches the person");
        assert_eq!(cut_short(Some("max_tokens")), Some(crate::Notice::CutShort { steps: false }));
        assert_eq!(cut_short(Some("max_turn_requests")), Some(crate::Notice::CutShort { steps: true }));
        assert_eq!(cut_short(Some("end_turn")), None);
    }

    #[test]
    fn tools_are_named_by_kind_and_the_servers_tools_as_mcp_names() {
        assert_eq!(tool_name(&json!({ "kind": "execute", "title": "echo hi" })), "bash");
        assert_eq!(tool_name(&json!({ "kind": "other", "title": "openrustbot: ask_user" })), "mcp__openrustbot__ask_user");
        assert_eq!(tool_name(&json!({ "kind": "other", "title": "openrustbot_ask_user" })), "mcp__openrustbot__ask_user");
        assert_eq!(tool_name(&json!({ "kind": "other", "title": "Plan the work" })), "Plan the work");
        assert_eq!(tool_name(&json!({ "kind": "other", "title": "explore · Find the config", "_meta": { "codezal": { "subagent": true } } })), "agent");
        assert_eq!(tool_name(&json!({ "kind": "search", "title": "List ." })), "list");
        assert_eq!(tool_name(&json!({ "kind": "search", "title": "Find *.rs in src" })), "glob");
        assert_eq!(tool_name(&json!({ "kind": "search", "title": "Grep fn in src" })), "grep");
        assert_eq!(tool_name(&json!({ "kind": "fetch", "title": "Search the web: news" })), "websearch");
        assert_eq!(tool_name(&json!({ "kind": "fetch", "title": "Fetch https://example.com" })), "webfetch");
    }

    #[test]
    fn a_turn_costs_what_the_session_total_rose_by() {
        let total = |amount: f64, currency: &str| json!({ "sessionUpdate": "usage_update", "used": 1, "size": 2, "cost": { "amount": amount, "currency": currency } });
        let mut s = Spend::default();
        // A session opened again says what it cost before.
        s.update(&total(1.25, "USD"));
        s.opened(false);
        s.prompt();
        s.update(&total(1.5, "USD"));
        s.update(&total(9.0, "EUR"));
        s.update(&total(1.75, "USD"));
        assert!((s.turn().unwrap() - 0.5).abs() < 1e-9);
        // A resumed session that named its total only after the prompt: the turn is not charged with its past.
        s.forget();
        s.opened(false);
        s.prompt();
        s.update(&total(4.0, "USD"));
        assert_eq!(s.turn(), None);
        // A new session starts from zero, and one that never names a cost leaves it to the price list.
        s.forget();
        s.opened(true);
        s.prompt();
        assert_eq!(s.turn(), None);
        s.update(&total(0.3, "USD"));
        assert!((s.turn().unwrap() - 0.3).abs() < 1e-9);
    }

    #[test]
    fn thoughts_come_apart_from_the_answer_and_do_not_separate_it() {
        let (mut stream, mut queue) = (Stream::default(), VecDeque::new());
        let chunk = |kind: &str, text: &str| json!({ "sessionUpdate": kind, "content": { "type": "text", "text": text } });
        stream.update(&chunk("agent_thought_chunk", "The person greets."), &mut queue);
        stream.update(&chunk("agent_thought_chunk", ""), &mut queue);
        stream.update(&chunk("agent_message_chunk", "Merhaba"), &mut queue);
        stream.update(&chunk("agent_thought_chunk", " Done."), &mut queue);
        stream.update(&chunk("agent_message_chunk", "!"), &mut queue);
        let events: Vec<_> = queue.drain(..).collect();
        assert_eq!(
            events,
            [Event::Thought("The person greets.".into()), Event::Text("Merhaba".into()), Event::Thought(" Done.".into()), Event::Text("!".into())]
        );
    }

    #[test]
    fn a_step_told_only_when_it_is_over_is_started_and_ended() {
        let (mut stream, mut queue) = (Stream::default(), VecDeque::new());
        stream.update(&json!({ "sessionUpdate": "tool_call", "toolCallId": "t", "kind": "read", "title": "Read", "status": "failed" }), &mut queue);
        let events: Vec<_> = queue.drain(..).collect();
        assert_eq!(events, [Event::ToolStarted { id: "t".into(), name: "read".into() }, Event::ToolEnded { id: "t".into(), failed: true }]);
    }

    #[test]
    fn a_failed_step_says_why_in_the_words_its_update_carries() {
        let (mut stream, mut queue) = (Stream::default(), VecDeque::new());
        stream.update(&json!({ "sessionUpdate": "tool_call", "toolCallId": "t", "kind": "read", "title": "Read" }), &mut queue);
        queue.clear();
        stream.update(&json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t", "status": "failed", "content": [{ "type": "content", "content": { "type": "text", "text": "permission denied" } }] }), &mut queue);
        let events: Vec<_> = queue.drain(..).collect();
        assert_eq!(events, [Event::ToolError { id: "t".into(), error: "permission denied".into() }, Event::ToolEnded { id: "t".into(), failed: true }]);
    }

    #[test]
    fn a_made_up_system_note_is_left_out_until_the_agent_goes_on() {
        let chunk = |kind: &str, text: &str| json!({ "sessionUpdate": kind, "content": { "text": text } });
        let note = "The following is a <SYSTEM_MESSAGE> not actually sent by the user.\n\n<SYSTEM_MESSAGE>\nexit code 0";
        let running = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t", "status": "in_progress" });
        let done = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t", "status": "completed" });
        let said = |updates: &[Value]| {
            let (mut stream, mut queue) = (Stream::without_invented_notes(), VecDeque::new());
            stream.reset();
            updates.iter().for_each(|u| stream.update(u, &mut queue));
            queue.extend(stream.end_text());
            queue.into_iter().filter_map(|e| if let Event::Text(t) = e { Some(t) } else { None }).collect::<String>()
        };
        let text = |t: &str| chunk("agent_message_chunk", t);
        // A command's output in between neither ends the note nor shows the half of it held back.
        let (first, second) = note.split_at(30);
        assert_eq!(said(&[text("Waiting."), text(first), running.clone(), text(second), running, text(" again"), done.clone(), text("It passed.")]), "Waiting.\n\nIt passed.");
        assert_eq!(said(&[text(note), chunk("agent_thought_chunk", "It ended."), text("It passed.")]), "It passed.");
        // Text held back as a step starts was the agent's own.
        let step = json!({ "sessionUpdate": "tool_call", "toolCallId": "t", "title": "ls" });
        assert_eq!(said(&[text("The"), step, text("End")]), "The\n\nEnd");
        // A step that ends in the middle of the answer neither lets a note through nor forgets the code block one is
        // shown in.
        assert_eq!(said(&[text("Waiting."), text(first), done.clone(), text(second)]), "Waiting.");
        let shown = [text("It looks so:\n```\n"), done.clone(), text(note), text("\n```\nand means nothing.")];
        assert_eq!(said(&shown), format!("It looks so:\n```\n{note}\n```\nand means nothing."));
        // An agent that names its messages says itself where the next one starts.
        let of = |id: &str, t: &str| json!({ "sessionUpdate": "agent_message_chunk", "messageId": id, "content": { "text": t } });
        assert_eq!(said(&[of("a", note), of("a", "more"), of("b", "It passed.")]), "It passed.");
        assert_eq!(said(&[of("a", note), done, of("a", "Wait: Wait:"), of("b", "It passed.")]), "It passed.");
        // Another agent's text goes through as it is.
        let (mut stream, mut queue) = (Stream::default(), VecDeque::new());
        stream.update(&text(note), &mut queue);
        assert_eq!(queue.pop_front(), Some(Event::Text(note.into())));
    }

    #[test]
    fn text_after_a_tool_starts_a_paragraph() {
        let (mut stream, mut queue) = (Stream::default(), VecDeque::new());
        stream.update(&json!({ "sessionUpdate": "agent_message_chunk", "content": { "text": "one" } }), &mut queue);
        stream.update(&json!({ "sessionUpdate": "tool_call", "toolCallId": "t", "kind": "execute", "title": "ls" }), &mut queue);
        stream.update(&json!({ "sessionUpdate": "agent_message_chunk", "content": { "text": "two" } }), &mut queue);
        let events: Vec<_> = queue.drain(..).collect();
        assert_eq!(events[2], Event::ToolTitled { id: "t".into(), title: "ls".into() });
        assert_eq!(events[3], Event::Text("\n\ntwo".into()));
    }

    #[test]
    fn a_step_shows_what_it_does_once_said_and_the_skills_it_reads() {
        let (mut stream, mut queue) = (Stream::default(), VecDeque::new());
        stream.update(&json!({ "sessionUpdate": "tool_call", "toolCallId": "t", "kind": "execute", "title": "" }), &mut queue);
        // The agent names the step once its input is complete.
        let update = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t", "title": "cat skills/pdf/SKILL.md", "rawInput": { "command": "cat skills/pdf/SKILL.md" } });
        stream.update(&update, &mut queue);
        stream.update(&update, &mut queue);
        stream.update(&json!({ "sessionUpdate": "tool_call", "toolCallId": "r", "kind": "read", "title": "Read", "locations": [{ "path": "/w/.agents/skills/pdf/SKILL.md" }] }), &mut queue);
        // An edit of a skill is no use of it.
        stream.update(&json!({ "sessionUpdate": "tool_call", "toolCallId": "e", "kind": "edit", "title": "Edit", "locations": [{ "path": "/w/skills/mail/SKILL.md" }] }), &mut queue);
        // What it was asked is told with each update; whoever counts repeats keeps the last of a step.
        let events: Vec<_> = queue.drain(..).filter(|e| !matches!(e, Event::ToolAsked { .. } | Event::CommandUnsure { .. })).collect();
        assert_eq!(
            events,
            [
                Event::ToolStarted { id: "t".into(), name: "bash".into() },
                Event::ToolTitled { id: "t".into(), title: "cat skills/pdf/SKILL.md".into() },
                Event::SkillLoaded { skill: "pdf".into(), path: Some("skills/pdf/SKILL.md".into()) },
                Event::ToolStarted { id: "r".into(), name: "read".into() },
                Event::ToolStarted { id: "e".into(), name: "edit".into() },
            ],
            "a title or a skill is told once"
        );
    }

    #[test]
    fn a_permission_is_answered_with_the_once_only_option_of_the_wanted_kind_and_never_a_kept_yes() {
        let params = json!({ "options": [
            { "optionId": "always", "kind": "allow_always" },
            { "optionId": "once", "kind": "allow_once" },
            { "optionId": "no", "kind": "reject_once" },
        ] });
        assert_eq!(pick_option(&params, "allow").as_deref(), Some("once"));
        assert_eq!(pick_option(&params, "reject").as_deref(), Some("no"));
        // A yes the agent would keep is never given: the step is cancelled instead.
        let only_always = json!({ "options": [{ "optionId": "a", "kind": "allow_always" }, { "optionId": "n", "kind": "reject_always" }] });
        assert_eq!(pick_option(&only_always, "allow"), None);
        assert_eq!(pick_option(&only_always, "reject").as_deref(), Some("n"), "a kept no lets nothing through");
        assert_eq!(pick_option(&json!({ "options": [{ "optionId": "a", "kind": "allow_always" }] }), "reject"), None);
        assert_eq!(permission_answer(json!(1), None)["result"]["outcome"]["outcome"], "cancelled");
    }

    #[tokio::test]
    async fn a_refusal_of_the_gates_carries_its_reason() {
        struct Says(Decision);
        impl crate::PermissionGate for Says {
            fn decide(&self, _: PermissionRequest) -> crate::DecisionFuture {
                let decision = self.0.clone();
                Box::pin(async move { decision })
            }
        }
        let params = json!({ "options": [{ "optionId": "once", "kind": "allow_once" }, { "optionId": "no", "kind": "reject_once" }] });
        for (decision, option, why) in [
            (Decision::Deny("The owner never lets it do this.".into()), "no", json!("The owner never lets it do this.")),
            (Decision::Allow, "once", Value::Null),
        ] {
            let (to_agent, mut sent) = mpsc::unbounded_channel();
            ask_gate(&Gate(std::sync::Arc::new(Says(decision))), to_agent, json!(7), &params);
            let answer: Value = serde_json::from_str(&sent.recv().await.unwrap()).unwrap();
            assert_eq!(answer["result"]["outcome"]["optionId"], option);
            assert_eq!(answer["result"]["_meta"]["codezal"]["rejectReason"], why);
        }
    }

    #[test]
    fn a_permission_request_names_the_tool_as_every_engine_does() {
        let asked = |kind: &str, title: &str, input: Value| {
            let r = permission_request(&json!({ "toolCall": { "kind": kind, "title": title, "rawInput": input } }));
            (r.tool, r.command)
        };
        assert_eq!(asked("execute", "touch made", json!({ "command": "touch made" })), ("Bash".into(), Some("touch made".into())));
        assert_eq!(asked("fetch", "Fetch https://github.com/x.atom", json!({ "url": "https://github.com/x.atom" })).0, "WebFetch");
        assert_eq!(asked("fetch", "Search the web: codezal", json!({ "query": "codezal" })).0, "WebSearch");
        assert_eq!(asked("search", "Grep foo", json!({ "pattern": "foo" })).0, "Grep");
        assert_eq!(asked("search", "Find *.rs", json!({ "pattern": "*.rs" })).0, "Glob");
        assert_eq!(asked("search", "List /etc", json!({ "path": "/etc" })).0, "LS");
        assert_eq!(asked("other", "openrustbot: task_create", json!({})).0, "mcp__openrustbot__task_create");
    }
}
