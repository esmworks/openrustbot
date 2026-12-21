//! What time it is, told to a bot with each turn the person starts. An agent's session knows at most the day it began
//! on, so in a chat that goes on for days "tomorrow", "in two hours" or "this morning" were guessed. The time goes in
//! the turn's words, not in the system prompt: a prompt that changed every minute would have the whole conversation
//! written to the provider's cache again each time.

use crate::App;
use crate::hub::ChatRow;

/// A pause since the bot last wrote that is worth telling it: words like "just now" mean something else after it.
const PAUSE: i64 = 10 * 60 * 1000;

/// `text` with the time before it. A message that begins with a slash goes as it is: an agent reads a command only at
/// the very start of what it is sent.
pub(crate) async fn with(app: &App, chat: &ChatRow, plain: &str, text: String) -> String {
    if plain.trim_start().starts_with('/') {
        return text;
    }
    let zone = crate::usage::zone_name(app).await;
    let Ok(tz) = jiff::tz::TimeZone::get(&zone) else { return text };
    let wrote: Option<i64> = sqlx::query_scalar("SELECT MAX(created_at) FROM messages WHERE chat = ? AND author_kind = 'bot' AND author_id = ?")
        .bind(&chat.id)
        .bind(&chat.bot.id)
        .fetch_one(&app.hub.read)
        .await
        .unwrap_or_else(|e| {
            tracing::warn!(chat = chat.id, "cannot read when the bot last wrote: {e:#}");
            None
        });
    format!("{}\n\n{text}", line(crate::now_ms(), wrote, &tz, &zone))
}

/// The time at `now` in `tz`, called `zone`, and how long ago the bot last wrote in the chat when that is a while.
fn line(now: i64, wrote: Option<i64>, tz: &jiff::tz::TimeZone, zone: &str) -> String {
    let at = crate::routine_walk::local_time(now, tz);
    let pause = wrote.map(|w| now - w).filter(|p| *p >= PAUSE).map(|p| format!(" You last wrote here {} ago.", span(p))).unwrap_or_default();
    format!("{}{at}, {zone}.{pause}]", engine::NOW)
}

/// A length of time in the largest unit that says it well enough.
fn span(ms: i64) -> String {
    let minutes = ms / 60_000;
    match minutes {
        m if m < 120 => format!("{m} minutes"),
        m if m < 48 * 60 => format!("{} hours", m / 60),
        m => format!("{} days", m / (24 * 60)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_is_told_in_the_zone_and_a_long_pause_with_it() {
        let tz = jiff::tz::TimeZone::get("Europe/Istanbul").unwrap();
        let now = "2026-12-22T11:05:00Z".parse::<jiff::Timestamp>().unwrap().as_millisecond();
        assert_eq!(line(now, None, &tz, "Europe/Istanbul"), "[Now: 2026-12-22 14:05, Tuesday, Europe/Istanbul.]");
        assert_eq!(line(now, Some(now - 5 * 60_000), &tz, "Europe/Istanbul"), "[Now: 2026-12-22 14:05, Tuesday, Europe/Istanbul.]", "a short pause is not told");
        assert!(line(now, Some(now - 3 * 3_600_000), &tz, "Europe/Istanbul").ends_with("You last wrote here 3 hours ago.]"));
    }

    #[test]
    fn a_pause_is_told_in_the_unit_that_fits() {
        assert_eq!(span(15 * 60_000), "15 minutes");
        assert_eq!(span(119 * 60_000), "119 minutes");
        assert_eq!(span(120 * 60_000), "2 hours");
        assert_eq!(span(72 * 3_600_000), "3 days");
    }
}
