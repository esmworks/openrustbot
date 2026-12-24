//! Words the person sends into a running turn (`Claude::steer`). While the agent thinks, they go at once: the CLI
//! ends what it was doing, with a `result` of its own, and starts on them. While a tool runs, that would cut the tool
//! off with its work half done: the agent is told the call was interrupted, does not know whether a mail went, and drops
//! the task it was on. An answer cut off stays in the chat half written. So then they wait in the CLI until the tool
//! returns or the answer ends. So that they need not wait out a long command or a sub-agent, the CLI is asked to move
//! those to the background once it can; other tools are waited for.
//!
//! The CLI starts on words that wait even after the turn they were sent into is stopped, as a turn nobody asked for.
//! So a stop takes them back first, and they go with the next turn, since the person sees them in the chat as read.

use super::{Claude, Output, user_line};
use serde_json::{Value, json};
use std::collections::HashSet;

struct Sent {
    id: String,
    text: String,
    /// The saved message they are, for the caller to know them by; none for words nobody wrote.
    message: Option<String>,
    /// They went at once, so they wait for nothing.
    at_once: bool,
    /// Whether the CLI has started on them.
    started: bool,
}

#[derive(Default)]
pub(super) struct Steers {
    sent: Vec<Sent>,
    /// The main conversation's tool calls that have not returned.
    tools: HashSet<String>,
    /// Those of them the CLI runs as a task, which it can move to the background.
    tasks: HashSet<String>,
    /// The answer's words are coming.
    writing: bool,
}

impl Steers {
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(super) fn sent(&mut self, id: &str, text: &str, message: Option<&str>, at_once: bool) {
        self.sent.push(Sent { id: id.to_owned(), text: text.to_owned(), message: message.map(str::to_owned), at_once, started: false });
    }

    /// Whether the CLI has yet to start on some of the words sent.
    pub(super) fn wait(&self) -> bool {
        self.sent.iter().any(|s| !s.started)
    }

    /// Whether words that go at once would cut off something that is lost by it.
    fn would_lose(&self) -> bool {
        self.writing || !self.tools.is_empty()
    }

    /// The words the CLI never started on.
    fn unread(&self) -> impl Iterator<Item = &Sent> {
        self.sent.iter().filter(|s| !s.started)
    }

    /// The CLI's account of each message it was sent: queued, started, done or set aside. Words set aside because the
    /// turn is being stopped are still the person's, and kept.
    pub(super) fn lifecycle(&mut self, v: &Value, stopping: bool) {
        let id = v["command_uuid"].as_str().unwrap_or_default();
        match v["state"].as_str() {
            Some("started") => self.sent.iter_mut().filter(|s| s.id == id).for_each(|s| s.started = true),
            Some("cancelled") if !stopping => self.sent.retain(|s| s.id != id),
            _ => {}
        }
    }

    /// Takes note of the main conversation's tool calls as they start and return, and gives the request to move them
    /// to the background when words wait for one that can be moved.
    pub(super) fn heard(&mut self, v: &Value) -> Option<Output> {
        let top_level = v.get("parent_tool_use_id").is_none_or(Value::is_null);
        let blocks = || v.pointer("/message/content").and_then(Value::as_array).into_iter().flatten();
        match v["type"].as_str() {
            Some("stream_event") if top_level => {
                match v.pointer("/event/type").and_then(Value::as_str) {
                    Some("content_block_start") => self.writing = v.pointer("/event/content_block/type").and_then(Value::as_str) == Some("text"),
                    Some("content_block_stop" | "message_stop") => self.writing = false,
                    _ => {}
                }
                let block = v.pointer("/event/content_block").filter(|b| b["type"] == "tool_use");
                self.tools.extend(block.and_then(|b| b["id"].as_str()).map(str::to_owned));
            }
            Some("assistant") if top_level => {
                self.tools.extend(blocks().filter(|b| b["type"] == "tool_use").filter_map(|b| b["id"].as_str().map(str::to_owned)));
            }
            Some("user") if top_level => {
                for id in blocks().filter(|b| b["type"] == "tool_result").filter_map(|b| b["tool_use_id"].as_str()) {
                    self.tools.remove(id);
                    self.tasks.remove(id);
                }
            }
            Some("result") => {
                self.tools.clear();
                self.tasks.clear();
                self.writing = false;
            }
            Some("system") if v["subtype"] == "task_started" => {
                if let Some(id) = v["tool_use_id"].as_str().filter(|id| self.tools.contains(*id)) {
                    self.tasks.insert(id.to_owned());
                    return self.move_away();
                }
            }
            _ => {}
        }
        None
    }

    /// The request to move what runs to the background, when words wait and something can be moved. It moves all that
    /// can be at once, so each is asked for once.
    fn move_away(&mut self) -> Option<Output> {
        if !self.wait() || self.tasks.is_empty() {
            return None;
        }
        self.tasks.clear();
        let id = format!("background-{}", uuid::Uuid::new_v4());
        Some(Output::Reply(json!({ "type": "control_request", "request_id": id, "request": { "subtype": "background_tasks" } })))
    }
}

impl Claude {
    /// Sends a person's words into the running turn, for the agent to take up as soon as the step it is on ends;
    /// false when no turn runs to take them (or it is being stopped), and they wait for a turn of their own.
    pub fn steer(&mut self, text: &str) -> bool {
        self.steer_message(text, None)
    }

    /// [`Claude::steer`] with the saved message the words are, by which [`Claude::unread`] names them.
    pub fn steer_message(&mut self, text: &str, message: Option<&str>) -> bool {
        // A turn whose end is read but not yet taken is over: words sent now would start a turn of the CLI's own,
        // whose answer nobody waits for. Refused, they wait for the next turn instead.
        let ended = self.queue.iter().any(|e| matches!(e, crate::Event::Ended(_)));
        if !self.running || ended || self.process.is_none() || self.parser.stop_requested {
            return false;
        }
        let id = uuid::Uuid::new_v4().to_string();
        let at_once = !self.parser.steers.would_lose();
        let mut line = user_line(text, &self.setup.workdir);
        if let Some(fields) = line.as_object_mut() {
            if at_once {
                fields.insert("priority".into(), json!("now"));
            }
            fields.insert("uuid".into(), json!(id));
        }
        // A sub-agent is moved by its call: the CLI may not have told of its task yet.
        let steers = &self.parser.steers;
        let agents: Vec<String> = self.parser.agents.keys().filter(|a| steers.tools.contains(*a) && !steers.tasks.contains(*a)).cloned().collect();
        for (n, agent) in agents.iter().enumerate() {
            self.send(json!({
                "type": "control_request", "request_id": format!("background-{id}-{n}"),
                "request": { "subtype": "background_tasks", "tool_use_id": agent }
            }));
        }
        self.parser.steers.sent(&id, text, message, at_once);
        self.turn_text = format!("{}\n\n{text}", self.turn_text);
        self.send(line);
        if let Some(Output::Reply(request)) = self.parser.steers.move_away() {
            self.send(request);
        }
        true
    }

    /// The saved messages sent into the running turn that wait for the step it is on to end, oldest first.
    pub fn unread(&self) -> impl Iterator<Item = &str> {
        self.parser.steers.unread().filter(|s| self.running && !s.at_once).filter_map(|s| s.message.as_deref())
    }

    /// Takes the saved messages the agent has not read out of the running turn, each with its words, for a turn of
    /// their own: the turn is about to be stopped for them.
    pub fn take_unread(&mut self) -> Vec<(String, String)> {
        let sent = std::mem::take(&mut self.parser.steers.sent);
        let (taken, kept) = sent.into_iter().partition::<Vec<_>, _>(|s| self.running && !s.started && s.message.is_some());
        self.parser.steers.sent = kept;
        self.cancel(taken.iter().map(|s| s.id.clone()).collect());
        taken.into_iter().filter_map(|s| Some((s.message?, s.text))).collect()
    }

    /// Takes back the words the CLI has not started on, before the turn is stopped.
    pub(super) fn take_back_steers(&mut self) {
        self.cancel(self.parser.steers.unread().map(|s| s.id.clone()).collect());
    }

    fn cancel(&mut self, ids: Vec<String>) {
        for id in ids {
            self.send(json!({
                "type": "control_request", "request_id": format!("cancel-{id}"),
                "request": { "subtype": "cancel_async_message", "message_uuid": id }
            }));
        }
    }

    /// `text` after the words sent into the last turn that the agent never read, because the turn was stopped first.
    pub(super) fn with_unread(&self, text: &str) -> String {
        if !self.parser.stop_requested {
            return text.to_owned();
        }
        self.parser.steers.unread().map(|s| s.text.as_str()).chain([text]).collect::<Vec<_>>().join("\n\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(lines: &[Value]) -> Steers {
        let mut d = Steers::default();
        for l in lines {
            assert!(d.heard(l).is_none(), "nothing waits, so nothing is moved");
        }
        d
    }

    #[test]
    fn a_running_tool_and_an_answer_being_written_are_not_cut_off() {
        let block = |kind: &str| json!({ "type": "stream_event", "event": { "type": "content_block_start", "content_block": { "type": kind } } });
        let tool = json!({ "type": "stream_event", "event": { "type": "content_block_start", "content_block": { "type": "tool_use", "id": "a" } } });
        let stop = json!({ "type": "stream_event", "event": { "type": "content_block_stop" } });
        let call = |id: &str| json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": id, "name": "mcp__openrustbot__gmail_send", "input": {} }] } });
        let done = |id: &str| json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": id, "content": "ok" }] } });
        assert!(!after(&[]).would_lose(), "nothing yet");
        assert!(!after(&[block("thinking")]).would_lose(), "a thought is taken up again");
        assert!(after(std::slice::from_ref(&tool)).would_lose(), "a call may run before its message is whole");
        assert!(after(&[block("text")]).would_lose());
        assert!(!after(&[block("text"), stop.clone()]).would_lose());
        assert!(after(&[tool, stop, call("a"), call("b"), done("a")]).would_lose(), "one of two still runs");
        assert!(!after(&[call("a"), call("b"), done("a"), done("b")]).would_lose());
        assert!(!after(&[call("a"), json!({ "type": "result", "subtype": "success" })]).would_lose(), "the turn's end closes what was open");
    }
}
