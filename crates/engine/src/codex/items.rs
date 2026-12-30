//! The items of a Codex turn: its messages, and the steps shown between them. Codex runs steps while the model still
//! writes a message, one that a script it left running calls among them. A step shown at once would cut the message
//! where it stood, in the middle of a word, and the rest would read as a paragraph of its own. So a step that begins
//! or ends meanwhile is held until the message is complete.

use super::Codex;
use crate::Event;
use serde_json::Value;

impl Codex {
    /// An item of the turn began or is `done`: a message, or a step to show.
    pub(super) fn item(&mut self, item: &Value, done: bool) {
        let kind = item["type"].as_str().unwrap_or("");
        let id = item["id"].as_str().unwrap_or_default().to_owned();
        if kind == "agentMessage" {
            if done {
                self.answer.complete();
                self.tell_held();
            } else {
                self.answer.separate();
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
        let mut told = vec![];
        if self.tools.insert(id.clone()) {
            self.answer.separate();
            told.extend(std::iter::once(Event::ToolStarted { id: id.clone(), name }).chain(crate::step_input::of_codex(&id, item)));
            if kind == "commandExecution" {
                let command = item["command"].as_str().unwrap_or_default();
                for (skill, path) in crate::skill_loads::in_command(command) {
                    told.push(Event::SkillLoaded { skill, path: Some(path) });
                }
            }
        }
        if done {
            let failed = matches!(item["status"].as_str(), Some("failed" | "declined"));
            if failed && let Some(error) = crate::step_error::of_codex_item(item) {
                told.push(Event::ToolError { id: id.clone(), error });
            }
            // Not told as failed, it ended well only when its exit code says so.
            if kind == "commandExecution" && !failed && item["exitCode"].as_i64() != Some(0) {
                told.push(Event::CommandUnsure { id: id.clone() });
            }
            told.push(Event::ToolEnded { id, failed });
        }
        if self.answer.being_written() {
            self.held.extend(told);
        } else {
            self.queue.extend(told);
        }
    }

    /// Tells the steps held while a message was written.
    pub(super) fn tell_held(&mut self) {
        self.queue.append(&mut self.held);
    }

    /// The next event to give out. A turn that ends in the middle of a message still tells its steps before its end.
    pub(super) fn next_queued(&mut self) -> Option<Event> {
        if matches!(self.queue.front(), Some(Event::Ended(_))) && let Some(step) = self.held.pop_front() {
            return Some(step);
        }
        self.queue.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use crate::codex::{Codex, CodexConfig, Phase};
    use crate::{ChatSetup, End, Event};
    use serde_json::{Value, json};

    fn running() -> Codex {
        let mut c = Codex::new(CodexConfig::default(), ChatSetup::default());
        c.phase = Phase::Ready { start: None };
        c.thread = Some("t".into());
        c.running = true;
        c.turn_known(Some("u"));
        c
    }

    fn words(c: &mut Codex, item: &str, delta: &str) {
        c.notification("item/agentMessage/delta", &json!({ "threadId": "t", "turnId": "u", "itemId": item, "delta": delta }));
    }

    fn item(c: &mut Codex, what: &str, item: Value) {
        c.notification(&format!("item/{what}"), &json!({ "threadId": "t", "turnId": "u", "item": item }));
    }

    fn message(id: &str) -> Value {
        json!({ "type": "agentMessage", "id": id })
    }

    fn step(id: &str, status: &str) -> Value {
        json!({ "type": "mcpToolCall", "id": id, "server": "s", "tool": "look", "status": status })
    }

    fn told(c: &mut Codex) -> Vec<Event> {
        std::iter::from_fn(|| c.next_queued()).filter(|e| !matches!(e, Event::ToolAsked { .. })).collect()
    }

    fn started(id: &str) -> Event {
        Event::ToolStarted { id: id.into(), name: "mcp__s__look".into() }
    }

    fn ended(id: &str) -> Event {
        Event::ToolEnded { id: id.into(), failed: false }
    }

    #[test]
    fn a_command_ended_well_only_when_its_exit_code_is_told_to_be_0() {
        let unsure = |ended: Value| {
            let mut c = running();
            let mut command = json!({ "type": "commandExecution", "id": "c1", "command": "make test" });
            command.as_object_mut().unwrap().extend(ended.as_object().unwrap().clone());
            item(&mut c, "completed", command);
            told(&mut c).contains(&Event::CommandUnsure { id: "c1".into() })
        };
        assert!(!unsure(json!({ "status": "completed", "exitCode": 0 })));
        assert!(unsure(json!({ "status": "completed", "exitCode": 1 })));
        assert!(unsure(json!({ "status": "completed" })));
    }

    #[test]
    fn steps_taken_while_a_message_is_written_come_after_it_and_leave_its_words_whole() {
        let mut c = running();
        item(&mut c, "started", step("s1", "inProgress"));
        item(&mut c, "started", message("m1"));
        words(&mut c, "m1", "I did not count it as a ri");
        item(&mut c, "completed", step("s1", "completed"));
        item(&mut c, "started", step("s2", "inProgress"));
        words(&mut c, "m1", "se.");
        assert_eq!(told(&mut c), [started("s1"), Event::Text("I did not count it as a ri".into()), Event::Text("se.".into())]);
        item(&mut c, "completed", message("m1"));
        item(&mut c, "completed", step("s2", "completed"));
        item(&mut c, "started", message("m2"));
        words(&mut c, "m2", "Next.");
        assert_eq!(told(&mut c), [ended("s1"), started("s2"), ended("s2"), Event::Text("\n\nNext.".into())]);
    }

    #[test]
    fn a_message_cut_off_is_taken_back_before_the_steps_held_for_it_are_told() {
        let mut c = running();
        words(&mut c, "m1", "The ans");
        item(&mut c, "started", step("s1", "inProgress"));
        c.notification("error", &json!({ "threadId": "t", "turnId": "u", "willRetry": true, "error": { "message": "stream disconnected" } }));
        let events = told(&mut c);
        assert_eq!(events.get(..3), Some(&[Event::Text("The ans".into()), Event::TakenBack("The ans".into()), started("s1")][..]));
    }

    #[test]
    fn a_turn_that_ends_in_the_middle_of_a_message_still_tells_its_steps() {
        let mut c = running();
        words(&mut c, "m1", "Half a");
        item(&mut c, "started", step("s1", "inProgress"));
        c.notification("turn/completed", &json!({ "threadId": "t", "turn": { "id": "u", "status": "interrupted" } }));
        let events = told(&mut c);
        assert_eq!(events.first(), Some(&Event::Text("Half a".into())));
        assert_eq!(events.get(events.len() - 2..), Some(&[started("s1"), Event::Ended(End::Stopped)][..]));
    }

    #[test]
    fn a_step_that_asks_first_is_told_at_once_and_the_message_goes_on_without_a_break() {
        let mut c = running();
        words(&mut c, "m1", "Half a wo");
        item(&mut c, "started", step("s1", "inProgress"));
        c.tell_held();
        words(&mut c, "m1", "rd.");
        assert_eq!(told(&mut c), [Event::Text("Half a wo".into()), started("s1"), Event::Text("rd.".into())]);
    }
}
