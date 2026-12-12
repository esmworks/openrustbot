//! Codex says a tool server it could not start as the thread opens, before its turn; the person learns of it with the
//! turn, as Claude Code's are told.

use crate::Event;
use serde_json::Value;

/// The tool servers Codex could not start, each told once.
#[derive(Default)]
pub(crate) struct ToolServers {
    failed: Vec<String>,
    told: std::collections::HashSet<String>,
}

impl ToolServers {
    /// Takes in a `mcpServer/startupStatus/updated` notice.
    pub(crate) fn heard(&mut self, p: &Value) {
        if p.get("status").and_then(Value::as_str) == Some("failed")
            && let Some(name) = p.get("name").and_then(Value::as_str)
            && self.told.insert(name.to_owned())
        {
            let error = p.get("error").and_then(Value::as_str).unwrap_or_default();
            tracing::warn!(server = name, error, "codex could not start a tool server");
            self.failed.push(name.to_owned());
        }
    }

    /// The notice of those not yet told, for the running turn.
    pub(crate) fn take(&mut self) -> Option<Event> {
        (!self.failed.is_empty()).then(|| Event::Notice(crate::Notice::ToolsFailed(std::mem::take(&mut self.failed))))
    }
}
