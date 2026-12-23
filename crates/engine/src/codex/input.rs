//! What a turn hands Codex: the words, and what was sent with them that the model can take in itself.

use super::{Codex, Phase, put};
use crate::{End, Event};
use serde_json::{Value, json};
use std::path::Path;

const SOUND: &str = "localAudio";

/// Whether the installed Codex takes sound. The desktop app runs the person's own, which may be older than that, and an
/// older one refuses the whole turn over it.
#[derive(Default)]
pub(super) struct Sound {
    unknown: bool,
    /// The turn sent last, when sound went with it, to send again without.
    turn: Option<Value>,
}

/// `said`, and the pictures and voice notes among the files `text` lists, for the model to see and hear and not only to
/// open. Codex tells a model that takes no pictures or no sound that they were left out, and the turn goes on.
fn of(said: &str, text: &str, workdir: &Path, hears: bool) -> Vec<Value> {
    let mut input = vec![json!({ "type": "text", "text": said })];
    for picture in crate::pictures::in_text(text, workdir) {
        if crate::pictures::givable(&picture) {
            input.push(json!({ "type": "localImage", "path": picture.path }));
        }
    }
    if hears {
        let notes = crate::voice_notes::in_text(text, workdir).into_iter().filter(|note| crate::voice_notes::givable(note));
        input.extend(notes.map(|note| json!({ "type": SOUND, "path": note })));
    }
    input
}

impl Codex {
    pub(super) fn send_turn(&mut self, text: &str) {
        let Some(thread) = self.thread.clone() else {
            self.queue.push_back(Event::Ended(End::Failed("The agent has no thread.".into())));
            return;
        };
        // A thread started in place of a lost one has none of the chat: it is told it first.
        let said = match (std::mem::take(&mut self.lost), self.recap.take()) {
            (true, Some(recap)) => crate::handoff_text(&recap, text),
            _ => text.to_owned(),
        };
        let mut params = json!({ "threadId": thread, "input": of(&said, text, &self.setup.workdir, !self.sound.unknown) });
        if let Some(effort) = self.setup.effort.as_deref().filter(|e| !e.is_empty()) {
            put(&mut params, "effort", json!(effort));
        }
        // Only a turn can be told the sandbox is outside Codex; the thread starts in its own.
        if !self.config.own_sandbox {
            put(&mut params, "sandboxPolicy", json!({ "type": "externalSandbox", "networkAccess": "enabled" }));
            if self.setup.read_only || self.floor_only() {
                put(&mut params, "approvalPolicy", json!("untrusted"));
            }
        } else if self.setup.whole_computer {
            // The whole computer: no sandbox, and each command not known to be harmless is asked about as above.
            put(&mut params, "sandboxPolicy", json!({ "type": "dangerFullAccess" }));
            if self.floor_only() {
                put(&mut params, "approvalPolicy", json!("untrusted"));
            }
        }
        let with_sound = params.get("input").and_then(Value::as_array).is_some_and(|i| i.iter().any(|item| item["type"].as_str() == Some(SOUND)));
        self.sound.turn = with_sound.then(|| params.clone());
        let id = self.request("turn/start", params);
        self.phase = Phase::Ready { start: Some(id) };
    }

    /// Codex refused the turn with `error`: when it was over the sound, the turn is sent again without it, and so are
    /// the next ones. The words of the note and its file go with the text either way.
    pub(super) fn sent_without_sound(&mut self, error: &Value) -> bool {
        if self.sound.unknown || !error["message"].as_str().is_some_and(|m| m.contains(SOUND)) {
            return false;
        }
        let Some(mut params) = self.sound.turn.take() else { return false };
        tracing::info!("this Codex takes no sound; sending the turn without it");
        self.sound.unknown = true;
        if let Some(input) = params.get_mut("input").and_then(Value::as_array_mut) {
            input.retain(|item| item["type"].as_str() != Some(SOUND));
        }
        let id = self.request("turn/start", params);
        self.phase = Phase::Ready { start: Some(id) };
        true
    }
}
