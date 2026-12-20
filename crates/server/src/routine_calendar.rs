//! The calendar trigger: a run shortly before an event of the person's primary Google Calendar starts, or after it
//! ends, found by asking Calendar every [`EVERY`].
//!
//! An event fires once its moment has come (its start less the minutes, or its end plus them) and for as long as
//! [`GRACE`] after, so a poll that is late, or a server that was off a little, still runs it; the key names the
//! event and its start, so an event moved to another time may fire again and one that did not move does not.

use crate::App;
use crate::gmail::gmail;
use crate::routine_filter;
use crate::routine_triggers::{self as triggers};
use protocol::{CalendarTrigger, CalendarWhen, Routine};
use serde_json::Value;
use std::time::Duration;

/// How often the calendar is looked at.
pub const EVERY: i64 = 5 * 60_000;
/// How late after its moment an event may still fire.
pub const GRACE: i64 = 30 * 60_000;
const MAX_EVENTS: usize = 50;
const ONE_POLL: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq)]
pub(crate) struct Event {
    pub id: String,
    pub title: String,
    pub start: String,
    pub end: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub guests: Vec<String>,
    pub organizer: Vec<String>,
    pub description: String,
}

fn people(person: &Value) -> Vec<String> {
    ["email", "displayName"].iter().filter_map(|k| person[*k].as_str()).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

fn instant(time: &Value) -> Option<(String, i64)> {
    // An all-day event has a `date` and no `dateTime`: it has no moment to run at.
    let text = time["dateTime"].as_str()?;
    let at: jiff::Timestamp = text.parse().ok()?;
    Some((text.to_owned(), at.as_millisecond()))
}

/// An event that has a start and an end in time and is not cancelled.
pub(crate) fn read(item: &Value) -> Option<Event> {
    if item["status"].as_str() == Some("cancelled") {
        return None;
    }
    let (start, start_ms) = instant(&item["start"])?;
    let (end, end_ms) = instant(&item["end"])?;
    Some(Event {
        id: item["id"].as_str()?.to_owned(),
        title: item["summary"].as_str().unwrap_or_default().to_owned(),
        start,
        end,
        start_ms,
        end_ms,
        guests: item["attendees"].as_array().map(|a| a.iter().flat_map(people).collect()).unwrap_or_default(),
        organizer: people(&item["organizer"]),
        description: item["description"].as_str().unwrap_or_default().to_owned(),
    })
}

/// When the trigger's moment is for the event.
fn moment(t: &CalendarTrigger, e: &Event) -> i64 {
    let minutes = i64::from(t.minutes) * 60_000;
    if t.when == CalendarWhen::After { e.end_ms + minutes } else { e.start_ms - minutes }
}

/// Whether the event's moment has come and is not older than the grace.
pub(crate) fn due(t: &CalendarTrigger, e: &Event, now: i64) -> bool {
    let at = moment(t, e);
    now >= at && now - at <= GRACE
}

fn passes(filter: &str, e: &Event) -> bool {
    routine_filter::passes(filter, |field| match field {
        "title" => vec![e.title.clone()],
        "guest" => e.guests.clone(),
        "organizer" => e.organizer.clone(),
        "description" => vec![e.description.clone()],
        _ => vec![],
    })
}

fn rfc3339(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map(|t| t.to_string()).unwrap_or_default()
}

/// Looks at each owner's calendar for the routines that watch events.
pub async fn poll(app: &App, now: i64) {
    for (owner, routine) in triggers::with(app, "calendar", None).await {
        match tokio::time::timeout(ONE_POLL, poll_one(app, &owner, &routine, now)).await {
            Ok(Ok(())) => triggers::forget(app, &routine.id, "problem:calendar").await,
            Ok(Err(why)) => {
                tracing::debug!(routine = routine.id, "cannot look at the calendar: {why:#}");
                triggers::note(app, &routine.id, "problem:calendar", now).await;
            }
            Err(_) => tracing::debug!(routine = routine.id, "Google Calendar did not answer in time"),
        }
    }
}

async fn poll_one(app: &App, owner: &str, routine: &Routine, now: i64) -> anyhow::Result<()> {
    let Some(t) = &routine.settings.calendar else { return Ok(()) };
    let Some(token) = crate::connections::token_of(app, owner, &routine.bot, "google-calendar").await? else { anyhow::bail!("the person has no Google Calendar connection signed in") };
    // Events whose moment is within the grace of now: a start (or an end) in this window.
    let minutes = i64::from(t.minutes) * 60_000;
    let (from, to) = if t.when == CalendarWhen::After { (now - minutes - GRACE, now - minutes + 60_000) } else { (now + minutes - GRACE, now + minutes + 60_000) };
    let api = app.connections.calendar_api();
    let url = format!(
        "{api}/calendars/primary/events?singleEvents=true&orderBy=startTime&maxResults={MAX_EVENTS}&timeMin={}&timeMax={}",
        rfc3339(from).replace('+', "%2B"),
        rfc3339(to).replace('+', "%2B"),
    );
    let client = app.connections.outbound.client(crate::connections::private_allowed(app, owner));
    let listed = gmail(client, &token, reqwest::Method::GET, &url, None).await?;
    let when = if t.when == CalendarWhen::After { "after" } else { "before" };
    for event in listed.get("items").and_then(Value::as_array).map(|a| a.iter().filter_map(read).collect::<Vec<_>>()).unwrap_or_default() {
        if !due(t, &event, now) || !passes(&t.filter, &event) {
            continue;
        }
        let key = format!("calendar:{when}:{}:{}", event.id, event.start);
        let timing = if t.when == CalendarWhen::After { format!("ended at {}", event.end) } else { format!("starts at {}", event.start) };
        let mut given = format!("Calendar event \"{}\" {timing}\nStart: {}\nEnd: {}\n", event.title, event.start, event.end);
        if !event.organizer.is_empty() {
            given.push_str(&format!("Organizer: {}\n", event.organizer.join(", ")));
        }
        if !event.guests.is_empty() {
            given.push_str(&format!("Guests: {}\n", event.guests.join(", ")));
        }
        if !event.description.trim().is_empty() {
            given.push_str(&format!("\n{}", event.description));
        }
        triggers::fire(app, owner, routine, &key, triggers::cut(&given)).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(start: &str, end: &str) -> Event {
        read(&json!({ "id": "e1", "summary": "Sync", "start": { "dateTime": start }, "end": { "dateTime": end },
            "attendees": [{ "email": "a@x.io", "displayName": "Ann" }], "organizer": { "email": "o@x.io" } }))
        .unwrap()
    }

    #[test]
    fn all_day_and_cancelled_events_have_no_moment() {
        assert!(read(&json!({ "id": "e", "start": { "date": "2026-12-08" }, "end": { "date": "2026-12-09" } })).is_none());
        assert!(read(&json!({ "id": "e", "status": "cancelled", "start": { "dateTime": "2026-12-08T10:00:00Z" }, "end": { "dateTime": "2026-12-08T11:00:00Z" } })).is_none());
    }

    #[test]
    fn an_event_is_due_from_its_moment_until_the_grace_ends() {
        let e = event("2026-12-08T10:00:00+03:00", "2026-12-08T11:00:00+03:00");
        let before = CalendarTrigger { when: CalendarWhen::Before, minutes: 15, filter: String::new() };
        let after = CalendarTrigger { when: CalendarWhen::After, minutes: 0, filter: String::new() };
        // 10:00 +03:00 is 07:00 UTC.
        let utc = |h: i64, m: i64| e.start_ms - 7 * 3_600_000 + h * 3_600_000 + m * 60_000;
        assert!(!due(&before, &e, utc(6, 44)));
        assert!(due(&before, &e, utc(6, 45)));
        assert!(due(&before, &e, utc(7, 15)));
        assert!(!due(&before, &e, utc(7, 16)), "later than the grace");
        assert!(!due(&after, &e, utc(7, 59)));
        assert!(due(&after, &e, utc(8, 0)));
    }

    #[test]
    fn the_filter_reads_guests_and_organizer() {
        let e = event("2026-12-08T10:00:00Z", "2026-12-08T11:00:00Z");
        assert!(passes("guest=ann", &e) || passes("guest=a@x.io", &e));
        assert!(!passes("guest!=a@x.io", &e));
        assert!(passes("organizer~=o@x\ntitle=sync", &e));
        assert!(!passes("description", &e));
    }
}
