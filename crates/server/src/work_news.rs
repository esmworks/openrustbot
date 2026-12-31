//! Whether anything came since the assistant's last look over the person's work (`work_finder`), asked with no AI
//! before each look at its time. A look costs the person's allowance whether or not it finds anything, and on a quiet
//! afternoon there is nothing to find, so such a look is left out and recorded as one that found nothing new.
//!
//! A look is left out only when it is known that nothing came. What a look reads and this cannot (a service of the
//! person's other than Gmail and Google Calendar, a chat app the bot is in, a read that failed or took too long, words
//! the person gave the look themselves) lets it go, since a look too many costs a little and one too few loses a
//! matter. For the same reason the first look of a day always goes: it takes up what fell due by itself, the day's
//! meetings, and what the reads here pass over on purpose (promotions, calendars besides the person's main one).
//!
//! The later ones of a day are left out too while what the looks tell goes unanswered (`work_unheard`), and any while
//! what bots start by themselves is off, paused or used up for the day (`proactivity`).

use crate::App;
use crate::connections::Row;
use protocol::{ConnectionStatus, Routine};
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

/// Why a look was left out, as its history keeps it. `routines::COLUMNS` reads it too: such a time counts as a look.
pub(crate) const NOTHING_NEW: &str = "Nothing new came since the last look.";
/// How long the reads of one look may take: the scheduler's other routines wait meanwhile.
const READS: Duration = Duration::from_secs(20);
/// Gmail may show a mail a while after its date, so mail from a little before the last look counts as new.
const MAIL_OVERLAP: i64 = 5 * 60_000;
/// Services of the catalog that are only looked things up in: nothing comes to the person there, or, as in DİA, a look
/// nobody asked for may count against what the company paid for its calls.
const LOOKED_UP: &[&str] = &[
    "aws-knowledge", "cloudflare-docs", "cloudflare-radar", "context7", "deepwiki", "dia", "exa", "google-contacts", "kiwi-com", "mapbox",
    "microsoft-learn", "semrush", "similarweb", "tavily",
];

/// The looks among the routines `due` at `now` that do not go, by routine, each with why. They are asked about all at
/// once, as everyone's looks have the same times and a slow service would hold up the other routines once for each
/// person.
pub(crate) async fn quiet_looks(app: &App, now: i64, due: &[(String, Routine)]) -> HashMap<String, &'static str> {
    let looks = due.iter().filter(|(_, r)| r.follows_work && r.next_run_at.is_none_or(|slot| now - slot <= crate::routines::LATE_GRACE));
    let asked = looks.map(|(owner, r)| async move { holds_back(app, owner, r, now).await.map(|why| (r.id.clone(), why)) });
    futures_util::future::join_all(asked).await.into_iter().flatten().collect()
}

/// Why the look due at `now` does not go, when it does not.
async fn holds_back(app: &App, owner: &str, routine: &Routine, now: i64) -> Option<&'static str> {
    if let Some(why) = crate::proactivity::holds_look(app, owner, routine, now).await {
        return Some(why);
    }
    match tokio::time::timeout(READS, quiet(app, owner, routine, now)).await {
        Ok(Ok(quiet)) => quiet,
        Ok(Err(e)) => {
            tracing::info!(routine = routine.id, "cannot tell whether anything came since the last look, so it goes: {e:#}");
            None
        }
        Err(_) => {
            tracing::info!(routine = routine.id, "what came since the last look was not read in time, so it goes");
            None
        }
    }
}

/// Why the look is left out: it is known that nothing came since the last one of the same day, or what they tell goes
/// unanswered.
async fn quiet(app: &App, owner: &str, routine: &Routine, now: i64) -> anyhow::Result<Option<&'static str>> {
    if !crate::work_finder::as_made(routine) {
        return Ok(None);
    }
    let Some(since) = last_look(app, &routine.id).await? else { return Ok(None) };
    let tz = jiff::tz::TimeZone::get(&routine.timezone)?;
    let day = |at: i64| jiff::Timestamp::from_millisecond(at).map(|t| t.to_zoned_datetime(tz.clone()).date());
    if day(since)? != day(now)? {
        return Ok(None);
    }
    if crate::work_unheard::unheard(app, owner, &routine.id).await? {
        return Ok(Some(crate::work_unheard::SPACED_OUT));
    }
    if came_here(app, owner, &routine.bot, since).await? {
        return Ok(None);
    }
    // The week's look over all of it goes back further than the last look, so what is new says nothing of it.
    if crate::work_finder::wide(app, &routine.id, &routine.timezone, "", now).await? {
        return Ok(None);
    }
    if crate::chatapp_tools::in_any(app, &routine.bot).await? {
        return Ok(None);
    }
    let rows = crate::connections::of_person(app, owner).await?;
    let seen: Vec<Row> = rows.into_iter().filter(|r| r.status == ConnectionStatus::Connected && r.sees(&routine.bot)).collect();
    // Those that cannot be asked first, so no service is called for a look that goes anyway.
    if seen.iter().any(|r| !askable(r) && read_by_a_look(r)) {
        return Ok(None);
    }
    for row in seen.iter().filter(|r| askable(r)) {
        if came_in(app, row, since, now).await? {
            return Ok(None);
        }
    }
    Ok(Some(NOTHING_NEW))
}

/// When the last look that finished began: what came while it went may have been missed by it. One that failed or was
/// stopped saw to nothing.
async fn last_look(app: &App, routine: &str) -> anyhow::Result<Option<i64>> {
    let at = sqlx::query_scalar("SELECT MAX(started_at) FROM routine_runs WHERE routine = ? AND status = 'done' AND outcome IS NOT 'failed'")
        .bind(routine)
        .fetch_one(&app.hub.read)
        .await?;
    Ok(at)
}

/// Whether something came on this server: words the person wrote to a bot, or others wrote in a chat they share or a
/// group chat that `bot` reads (a routine's instructions stand in a chat as
/// theirs, under the run's id, and a script's under an ask key: neither was said by them), a WhatsApp message of anyone's
/// (one of their own may hold what they said they would do), a mail to the assistant's own address, a meeting's
/// minutes, a task of their board made, changed or commented on, a bot's question that waits for them, or a connection
/// opened to their bots, where what waited before is older than the last look and still new to it.
async fn came_here(app: &App, owner: &str, bot: &str, since: i64) -> anyhow::Result<bool> {
    let came = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM messages m JOIN chats c ON c.id = m.chat
                  WHERE c.owner = ?1 AND m.author_kind = 'person' AND (m.author_id = ?1 OR c.together = 1 OR (c.group_chat = 1 AND c.bot = ?4)) AND m.created_at > ?2
                    AND (m.client_nonce IS NULL OR (m.client_nonce NOT LIKE ?3 || '%' AND NOT EXISTS (SELECT 1 FROM routine_runs r
                         WHERE r.id = substr(m.client_nonce || ':', 1, instr(m.client_nonce || ':', ':') - 1)))))
             OR EXISTS(SELECT 1 FROM whatsapp_messages w JOIN whatsapp_links l ON l.id = w.link
                  WHERE l.person = ?1 AND COALESCE(w.kept_at, w.at) > ?2)
             OR EXISTS(SELECT 1 FROM bot_mails WHERE bot = ?4 AND received_at > ?2)
             OR EXISTS(SELECT 1 FROM meetings WHERE owner = ?1 AND status = 'ready' AND updated_at > ?2)
             OR EXISTS(SELECT 1 FROM tasks WHERE owner = ?1 AND updated_at > ?2)
             OR EXISTS(SELECT 1 FROM cards k JOIN chats c ON c.id = k.chat JOIN turns t ON t.id = k.turn AND t.status = 'running'
                  WHERE c.owner = ?1 AND k.state = 'pending' AND k.created_at > ?2)
             OR EXISTS(SELECT 1 FROM connections WHERE owner = ?1 AND status = 'connected' AND MAX(created_at, COALESCE(opened_at, 0)) > ?2)",
    )
    .bind(owner)
    .bind(since)
    .bind(crate::ask_api::NONCE_PREFIX)
    .bind(bot)
    .fetch_one(&app.hub.read)
    .await?;
    Ok(came)
}

/// Whether what came in the service can be asked for here.
fn askable(row: &Row) -> bool {
    matches!(row.catalog.as_deref(), Some(crate::connections::GMAIL | "google-calendar"))
}

/// Whether a look may find something new in the service: it has a tool that reads, the only kind a look may call, and
/// is not one things are only looked up in.
fn read_by_a_look(row: &Row) -> bool {
    !row.catalog.as_deref().is_some_and(|c| LOOKED_UP.contains(&c)) && row.tools.iter().any(|t| t.enabled && t.reads_unasked())
}

/// Whether there is new mail anywhere but in the spam and the trash (what the person read and put away meanwhile, or
/// sent, a look reads too), or an event of the main calendar that is not over was made, changed or called off.
async fn came_in(app: &App, row: &Row, since: i64, now: i64) -> anyhow::Result<bool> {
    let (url, list) = if row.catalog.as_deref() == Some(crate::connections::GMAIL) {
        let after = (since - MAIL_OVERLAP) / 1000;
        let api = app.connections.gmail().api;
        (format!("{api}/messages?includeSpamTrash=false&maxResults=1&q=after:{after}%20-category:promotions%20-category:social"), "messages")
    } else {
        let api = app.connections.calendar_api();
        let (since, now) = (jiff::Timestamp::from_millisecond(since)?, jiff::Timestamp::from_millisecond(now)?);
        (format!("{api}/calendars/primary/events?singleEvents=true&maxResults=1&updatedMin={since}&timeMin={now}"), "items")
    };
    let token = crate::connections::bearer(app, row).await?;
    let found = crate::gmail::gmail(&crate::connections::client_of(app, row), &token, reqwest::Method::GET, &url, None).await?;
    // An answer cut short, or a page of something in between, reads as null: it does not say that nothing came.
    anyhow::ensure!(found.is_object(), "Google's answer could not be read");
    Ok(holds_any(&found, list))
}

/// Whether an answer lists anything. Google may give an empty page with more to come, which does not say that nothing
/// is there.
fn holds_any(answer: &Value, list: &str) -> bool {
    answer.get(list).and_then(Value::as_array).is_some_and(|l| !l.is_empty()) || answer.get("nextPageToken").is_some_and(|t| !t.is_null())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_empty_page_with_more_to_come_is_not_nothing() {
        assert!(!holds_any(&json!({ "resultSizeEstimate": 0 }), "messages"));
        assert!(!holds_any(&json!({ "items": [], "nextPageToken": null }), "items"));
        assert!(holds_any(&json!({ "messages": [{ "id": "a" }] }), "messages"));
        assert!(holds_any(&json!({ "items": [], "nextPageToken": "more" }), "items"));
    }

    #[test]
    fn what_is_only_looked_up_in_is_in_the_catalog() {
        for id in LOOKED_UP {
            assert!(crate::connection_catalog::entry(id).is_some(), "{id}");
        }
    }
}
