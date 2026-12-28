//! How much of the model's window the thread fills, and summing it up before a turn has to. Codex sums a thread up by
//! itself when it is nearly full, in the middle of whatever turn it is on, and the person waits for that; done while the
//! chat rests, nobody does.

use super::{Codex, Phase};
use crate::{Event, Held, Usage};
use serde_json::{Value, json};
use std::time::Duration;

/// How long a summary asked to stop has for it; the chat waits meanwhile.
const GIVES_WAY: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct Context {
    /// The tokens the thread's last call took in and wrote.
    tokens: u64,
    /// What the model can take in; none until Codex tells.
    window: Option<u64>,
    /// Codex has told that it sums the thread up, and not yet that it is done.
    pub(super) summing_up: bool,
}

impl Context {
    /// Takes a `thread/tokenUsage/updated` of the chat's own thread; an agent beside it has a window of its own.
    pub(super) fn heard(&mut self, p: &Value, thread: Option<&str>) {
        if p["threadId"].as_str() != thread {
            return;
        }
        if let Some(tokens) = p.pointer("/tokenUsage/last/totalTokens").and_then(Value::as_u64) {
            self.tokens = tokens;
        }
        if let Some(window) = p.pointer("/tokenUsage/modelContextWindow").and_then(Value::as_u64).filter(|w| *w > 0) {
            self.window = Some(window);
        }
    }

    fn held(&self) -> Option<Held> {
        self.window.filter(|_| self.tokens > 0).map(|window| Held::Of { tokens: self.tokens, window })
    }
}

impl Codex {
    /// What the thread holds; none while no process has it open, or before a turn told.
    pub fn held(&self) -> Option<Held> {
        self.process.as_ref().and_then(|_| self.context.held())
    }

    /// Starts a turn that only sums the thread up; false when no process has the thread open.
    pub fn sum_up(&mut self) -> anyhow::Result<bool> {
        anyhow::ensure!(!self.running, "a turn is already running");
        self.turn_begins();
        let Some(thread) = self.thread.clone().filter(|_| self.process.is_some()) else { return Ok(false) };
        let id = self.request("thread/compact/start", json!({ "threadId": thread }));
        self.phase = Phase::Ready { start: Some(id) };
        self.running = true;
        Ok(true)
    }

    /// Ends a summing up that has to give way, and says what it used. The process is kept where it can be: commands the
    /// bot left running on purpose, such as a server the person looks at, run in it and would end with it.
    pub async fn leave_summary(&mut self) -> Option<Usage> {
        let mut used = None;
        let ended = tokio::time::timeout(GIVES_WAY, async {
            if self.running && self.stop().await.is_err() {
                return;
            }
            while self.running {
                if let Some(Event::Usage(usage)) = self.next_event().await {
                    used = Some(usage);
                }
            }
        })
        .await;
        if ended.is_err() {
            tracing::warn!("codex did not stop summing up; closing it");
            self.close().await;
        }
        used
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_is_filled_by_the_last_call_of_the_chats_own_thread() {
        let mut c = Context::default();
        assert_eq!(c.held(), None);
        let told = |thread: &str, last: u64, window: Value| json!({ "threadId": thread, "tokenUsage": { "total": { "totalTokens": 900_000 }, "last": { "totalTokens": last }, "modelContextWindow": window } });
        c.heard(&told("t", 1_000, Value::Null), Some("t"));
        assert_eq!(c.held(), None, "a window not told is not guessed");
        c.heard(&told("t", 200_000, json!(258_400)), Some("t"));
        c.heard(&told("beside", 5, json!(9)), Some("t"));
        assert_eq!(c.held(), Some(Held::Of { tokens: 200_000, window: 258_400 }));
    }
}
