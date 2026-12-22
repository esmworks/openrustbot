//! The commands a turn started. Codex ends an interrupted turn but leaves its commands running as background terminals
//! of the thread, so a build or a script the person stopped would go on writing files until the process closes. They
//! are kept here from their start to their end, and those still running when a turn is interrupted are ended with it.
//! A command an earlier turn left running on purpose is not the stopped turn's, and stays.

use super::Codex;
use serde_json::{Value, json};
use std::collections::HashMap;

/// The commands running now, by their item: the thread they run in (a sub-agent's is its own) and Codex's id of the
/// process.
#[derive(Default)]
pub(super) struct Commands(HashMap<String, (String, String)>);

impl Commands {
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    /// Takes note of a command that starts or ends.
    pub(super) fn heard(&mut self, method: &str, p: &Value) {
        let item = &p["item"];
        if item["type"].as_str() != Some("commandExecution") {
            return;
        }
        let Some(id) = item["id"].as_str() else { return };
        match method {
            "item/started" => {
                if let (Some(thread), Some(process)) = (p["threadId"].as_str(), item["processId"].as_str()) {
                    self.0.insert(id.to_owned(), (thread.to_owned(), process.to_owned()));
                }
            }
            "item/completed" => {
                self.0.remove(id);
            }
            _ => {}
        }
    }
}

impl Codex {
    /// Ends the commands of the turn that was interrupted. Codex's answers come between turns and say nothing the
    /// chat needs: one that had just ended by itself is told as not ended.
    pub(super) fn end_commands(&mut self) {
        for (thread, process) in std::mem::take(&mut self.commands.0).into_values() {
            self.request("thread/backgroundTerminals/terminate", json!({ "threadId": thread, "processId": process }));
        }
    }
}
