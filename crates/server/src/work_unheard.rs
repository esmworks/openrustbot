//! Whether what the assistant's looks over the person's work (`work_finder`) tell them goes unanswered. Three looks a
//! day that each send a notice nobody reacts to teach the person to pass over all of them, and cost their allowance; so
//! after [`UNANSWERED`] such notices in a row only the first look of a day goes, until the person reacts to one. That
//! look finds what the others would have, a few hours later, and Today keeps every open matter meanwhile.
//!
//! A reaction is anything they did about it: words of theirs in the chat it was told in, an emoji on it, or an alert
//! of the looks closed or put off. Whether they only read it is not known here.

use crate::App;

/// Looks in a row that told the person something and got no reaction after which they are spaced out: two working days.
pub const UNANSWERED: i64 = 6;
/// Why a look was left out, as its history keeps it.
pub(crate) const SPACED_OUT: &str = "The last looks told the person things they did not react to, so it looks once a day until they do. A look by hand goes at once.";

pub(crate) async fn unheard(app: &App, owner: &str, routine: &str) -> anyhow::Result<bool> {
    let told: Vec<i64> = sqlx::query_scalar(
        "SELECT m.created_at FROM routine_runs r JOIN messages m ON m.id = r.message
          WHERE r.routine = ? AND r.status = 'done' AND r.outcome = 'ok' ORDER BY r.started_at DESC LIMIT ?",
    )
    .bind(routine)
    .bind(UNANSWERED)
    .fetch_all(&app.hub.read)
    .await?;
    let Some(first) = told.last().filter(|_| told.len() as i64 == UNANSWERED) else { return Ok(false) };
    // The instructions of a run stand in the chat as the person's, under the run's id, and a script's under an ask key:
    // neither was said by them.
    let reacted: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM messages m WHERE m.chat IN (SELECT chat FROM routine_runs WHERE routine = ?1) AND m.author_kind = 'person' AND m.author_id = ?2
                    AND m.created_at > ?3 AND (m.client_nonce IS NULL OR (m.client_nonce NOT LIKE ?4 || '%' AND NOT EXISTS (SELECT 1 FROM routine_runs r
                         WHERE r.id = substr(m.client_nonce || ':', 1, instr(m.client_nonce || ':', ':') - 1)))))
             OR EXISTS(SELECT 1 FROM routine_runs r JOIN messages m ON m.id = r.message JOIN events e ON e.rev = m.rev
                    WHERE r.routine = ?1 AND m.created_at >= ?3 AND json_extract(e.payload, '$.message.reaction') IS NOT NULL)
             OR EXISTS(SELECT 1 FROM routine_alerts WHERE routine = ?1 AND (closed_at > ?3 OR snoozed_until > ?3))",
    )
    .bind(routine)
    .bind(owner)
    .bind(first)
    .bind(crate::ask_api::NONCE_PREFIX)
    .fetch_one(&app.hub.read)
    .await?;
    Ok(!reacted)
}
