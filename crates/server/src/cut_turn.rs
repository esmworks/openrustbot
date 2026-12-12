//! A turn the server's stop cut off comes back interrupted, and the person may go on with another message instead of
//! asking it to continue. The agent's session holds that turn as if it had ended, so its next turn is told it did not.

use crate::App;

/// Put before the next turn's words, once.
pub(crate) const CUT_NOTE: &str = "(Your last turn in this chat was cut off part way when the server stopped, and did not finish: \
what you were doing then may be left half done.)";

/// Whether the chat's last answer is one the server's stop cut off.
pub(crate) async fn was_cut(app: &App, chat: &str) -> bool {
    let status: Option<String> = sqlx::query_scalar(
        "SELECT status FROM messages WHERE chat = ? AND author_kind = 'bot' ORDER BY created_at DESC, rowid DESC LIMIT 1",
    )
    .bind(chat)
    .fetch_optional(&app.hub.read)
    .await
    .unwrap_or_else(|e| {
        tracing::error!(chat, "cannot read the chat's last answer: {e:#}");
        None
    });
    status.as_deref() == Some("interrupted")
}
