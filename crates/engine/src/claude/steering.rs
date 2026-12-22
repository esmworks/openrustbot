//! How a person's words go into the running turn. The CLI takes words sent with the priority `now` at once and cuts off
//! what it was doing for them. While the model thinks that costs nothing, and the words are heard in seconds. A tool
//! server's call it cuts off is lost: the agent is told the call "was interrupted before a result was received", does
//! not know whether a mail went or a page was pressed, and drops the task it was on. An answer it cuts off stays in the
//! chat half written. So while a tool runs or an answer is being written the words go without that priority, and the
//! CLI hands them over when the step, or the answer, ends.
//!
//! A sub-agent the agent waits for can take many minutes. It is moved to the background first, so the words are not
//! held up by it: it works on, and the agent hears from it when it is done.

use super::{Claude, Parser, user_line};
use crate::Event;
use serde_json::{Value, json};
use std::collections::HashSet;

/// What the main conversation is doing just now, as its output tells.
#[derive(Default)]
pub(super) struct Doing {
    /// The tool calls that began and have not ended, by id.
    tools: HashSet<String>,
    /// The answer's words are coming.
    writing: bool,
}

impl Doing {
    /// Takes note of a line of the main conversation.
    pub(super) fn heard(&mut self, v: &Value) {
        let blocks = |kind: &'static str| {
            v.pointer("/message/content").and_then(Value::as_array).into_iter().flatten().filter(move |b| b["type"] == kind)
        };
        match v["type"].as_str() {
            Some("stream_event") => match v.pointer("/event/type").and_then(Value::as_str) {
                Some("content_block_start") => self.writing = v.pointer("/event/content_block/type").and_then(Value::as_str) == Some("text"),
                Some("content_block_stop" | "message_stop") => self.writing = false,
                _ => {}
            },
            Some("assistant") => self.tools.extend(blocks("tool_use").filter_map(|b| b["id"].as_str()).map(str::to_owned)),
            Some("user") => {
                for id in blocks("tool_result").filter_map(|b| b["tool_use_id"].as_str()) {
                    self.tools.remove(id);
                }
            }
            // What was going on ended with it.
            Some("result") => *self = Doing::default(),
            _ => {}
        }
    }

    /// Whether cutting it off would lose something.
    fn would_lose(&self) -> bool {
        self.writing || !self.tools.is_empty()
    }
}

impl Parser {
    /// Words with id `id` were sent into the running turn.
    pub fn steered(&mut self, id: &str) {
        self.steers.push((id.to_owned(), false));
    }

    /// Words sent into the turn that the CLI has not started on yet.
    pub(super) fn steer_waits(&self) -> bool {
        self.steers.iter().any(|(_, started)| !started)
    }
}

impl Claude {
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
            fields.insert("uuid".into(), json!(id));
            if !self.parser.doing.would_lose() {
                fields.insert("priority".into(), json!("now"));
            }
        }
        let agents: Vec<String> = self.parser.agents.keys().filter(|id| self.parser.doing.tools.contains(*id)).cloned().collect();
        for (n, agent) in agents.iter().enumerate() {
            self.send(json!({
                "type": "control_request", "request_id": format!("background-{id}-{n}"),
                "request": { "subtype": "background_tasks", "tool_use_id": agent }
            }));
        }
        self.parser.steered(&id);
        self.turn_text = format!("{}\n\n{text}", self.turn_text);
        self.send(line);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doing(lines: &[Value]) -> Doing {
        let mut d = Doing::default();
        lines.iter().for_each(|l| d.heard(l));
        d
    }

    #[test]
    fn a_running_tool_and_an_answer_being_written_are_not_cut_off() {
        let block = |kind: &str| json!({ "type": "stream_event", "event": { "type": "content_block_start", "content_block": { "type": kind } } });
        let stop = json!({ "type": "stream_event", "event": { "type": "content_block_stop" } });
        let call = |id: &str| json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": id, "name": "mcp__openrustbot__gmail_send", "input": {} }] } });
        let done = |id: &str| json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "tool_use_id": id, "content": "ok" }] } });
        assert!(!doing(&[]).would_lose(), "nothing yet");
        assert!(!doing(&[block("thinking")]).would_lose(), "a thought is taken up again");
        assert!(!doing(&[block("tool_use")]).would_lose(), "a call still being written has not run");
        assert!(doing(&[block("text")]).would_lose());
        assert!(!doing(&[block("text"), stop.clone()]).would_lose());
        assert!(doing(&[block("tool_use"), stop, call("a"), call("b"), done("a")]).would_lose(), "one of two still runs");
        assert!(!doing(&[call("a"), call("b"), done("a"), done("b")]).would_lose());
        assert!(!doing(&[call("a"), json!({ "type": "result", "subtype": "success" })]).would_lose(), "the turn's end closes what was open");
    }
}
