//! A failed answer as a report, so the owner can send it from the chat where it failed. The server writes the words, so
//! every app shows the same ones and secrets are hidden in one place. They tell why it failed and what ran, never what
//! was said in the chat: a report goes to people who were not in it.

use crate::access::Caller;
use crate::api::{Failure, bad, visible_message};
use crate::App;
use axum::extract::{Path, State};
use axum::{Extension, Json, routing};
use i18n::Key;
use protocol::{ChatMessage, MessageStatus, TurnReport};
use std::sync::Arc;

/// The most kept of why it failed, in characters, which leaves room in a report for the lines under it.
const WHY: usize = 3000;

fn words(m: &ChatMessage, bot: Option<&protocol::Bot>) -> String {
    // Cut after hiding, or half a secret could be left at the end with nothing to tell it by.
    let why: String = crate::redact::redact(m.error.as_deref().unwrap_or_default().trim(), &[]).chars().take(WHY).collect();
    let ran = bot.map(|b| [b.engine.as_deref(), b.model.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(" · ")).filter(|r| !r.is_empty());
    let at = jiff::Timestamp::from_millisecond(m.created_at).map(|t| t.strftime("%Y-%m-%d %H:%M:%S UTC").to_string()).unwrap_or_default();
    let last = format!("{at} · OpenRustBot Server {}", env!("CARGO_PKG_VERSION"));
    ["Failed answer".to_owned(), why].into_iter().chain(ran).chain([last]).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// `GET /api/messages/{message}/report`. Owning the server opens nobody else's chat, so the message must also be one the
/// owner can read.
async fn report(State(app): State<Arc<App>>, Extension(caller): Extension<Caller>, Path(id): Path<String>) -> Result<Json<TurnReport>, Failure> {
    super::owner(&caller)?;
    let (message, _) = visible_message(&app, &caller.person, &id).await?;
    let protocol::Author::Bot { id: bot, .. } = &message.author else { return Err(bad(Key::ProblemsNotFailed)) };
    if message.status != MessageStatus::Failed {
        return Err(bad(Key::ProblemsNotFailed));
    }
    let bot = app.hub.bot(bot).await?.map(|(_, b)| b);
    Ok(Json(TurnReport { text: words(&message, bot.as_ref()), sends: super::report::taken(&app).await }))
}

pub(super) fn routes() -> axum::Router<Arc<App>> {
    axum::Router::new().route("/api/messages/{message}/report", routing::get(report))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_tells_why_and_what_ran_with_secrets_hidden_and_fits_what_can_be_sent() {
        let m = |error: &str| ChatMessage {
            id: "m".into(),
            chat: "c".into(),
            author: protocol::Author::Bot { id: "b".into(), name: "Ada's bot".into() },
            parts: vec![protocol::Part::Text { text: "her own words".into() }],
            created_at: 0,
            turn: None,
            client_nonce: None,
            status: MessageStatus::Failed,
            error: Some(error.into()),
            reaction: None,
            reply_to: None,
            event: None,
        };
        let text = words(&m("refused with Bearer s3cr3t-token"), None);
        assert!(text.starts_with("Failed answer\nrefused with Bearer") && text.contains("1970-01-01"), "{text}");
        assert!(!text.contains("s3cr3t") && !text.contains("her own words") && !text.contains("Ada"), "{text}");
        assert!(words(&m(&"é".repeat(9000)), None).chars().count() < super::super::report::LONGEST);
    }
}
