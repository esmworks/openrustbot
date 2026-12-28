//! What Codex's errors say: in words, by kind, and whether one means the chat's thread is gone.

use crate::trouble::Kind;
use serde_json::Value;

/// The kind of trouble a turn error's `codexErrorInfo` names: a name, or an object holding one with its details.
pub(super) fn named_trouble(info: &Value) -> Option<Kind> {
    let name = info.as_str().or_else(|| info.as_object().and_then(|o| o.keys().next()).map(String::as_str))?;
    Some(match name {
        "usageLimitExceeded" => Kind::Limit,
        "unauthorized" => Kind::Auth,
        "serverOverloaded" | "internalServerError" => Kind::Overloaded,
        _ => return None,
    })
}

/// Whether Codex's answer to resuming a thread says it has no such thread: none kept under that id, an id it cannot
/// read, a thread whose earlier part, kept in a file of its own, is gone, or one whose file has nothing readable in it,
/// as a full disk or a cut in power leaves it. They come with the codes of any bad request or failure, so the words
/// tell them.
pub(super) fn thread_gone(e: &Value) -> bool {
    let message = e["message"].as_str().unwrap_or_default();
    message.starts_with("no rollout found")
        || message.starts_with("invalid session id")
        || message.contains("missing source rollout")
        || (message.contains("rollout at ") && message.ends_with(" is empty"))
}

/// A JSON-RPC error or a turn's error in words: its details when Codex gives them.
pub(super) fn error_text(e: &Value) -> String {
    let message = e["message"].as_str().unwrap_or("error");
    match e["additionalDetails"].as_str().filter(|d| !d.is_empty()) {
        Some(details) => format!("{message}: {details}"),
        None => message.to_owned(),
    }
}
