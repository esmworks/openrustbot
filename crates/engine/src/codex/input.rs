//! What a turn hands Codex: the words, and what was sent with them that the model can take in itself.

use serde_json::{Value, json};
use std::path::Path;

/// `said`, and the pictures and voice notes among the files `text` lists, for the model to see and hear and not only to
/// open. Codex tells a model that takes no pictures or no sound that they were left out, and the turn goes on.
pub(super) fn of(said: &str, text: &str, workdir: &Path) -> Vec<Value> {
    let mut input = vec![json!({ "type": "text", "text": said })];
    for picture in crate::pictures::in_text(text, workdir) {
        if crate::pictures::givable(&picture) {
            input.push(json!({ "type": "localImage", "path": picture.path }));
        }
    }
    for note in crate::voice_notes::in_text(text, workdir) {
        if crate::voice_notes::givable(&note.path) {
            input.push(json!({ "type": "localAudio", "path": note.path }));
        }
    }
    input
}
