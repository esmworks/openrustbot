//! A turn's beginning, its id once Codex tells it, and asking Codex to end it.

use super::Codex;
use serde_json::json;

impl Codex {
    /// Forgets what the turn before left.
    pub(super) fn turn_begins(&mut self) {
        self.stop_requested = false;
        self.turn = None;
        self.interrupt_due = false;
        self.tools.clear();
        self.answer = Default::default();
        self.held.clear();
        self.failure = None;
        self.named = None;
        self.retry_told = false;
        self.compaction_told = false;
        self.compactions = (0, None);
        self.gave_up = None;
        self.commands.clear();
        self.forget_exited();
        self.spending.turn_starts();
    }

    /// The running turn has its id: a stop asked for before is sent now.
    pub(super) fn turn_known(&mut self, id: Option<&str>) {
        let Some(id) = id else { return };
        self.turn = Some(id.to_owned());
        if self.interrupt_due {
            self.interrupt_due = false;
            self.send_interrupt();
        }
    }

    pub(super) fn send_interrupt(&mut self) {
        if let (Some(thread), Some(turn)) = (self.thread.clone(), self.turn.clone()) {
            self.request("turn/interrupt", json!({ "threadId": thread, "turnId": turn }));
        }
    }
}
