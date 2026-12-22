//! A person's coming routine runs as a calendar (iCalendar) a calendar app subscribes to: each switched-on routine's
//! times in the next [`DAYS`] days, as short events. Calendar apps cannot send the access key, so the address carries
//! a secret of its own that stands for the person and reads nothing else; a new one stops the old.

use crate::App;
use protocol::{Routine, Schedule};

/// How far ahead the calendar shows.
const DAYS: i64 = 14;
/// Times of one routine, at most: one every few minutes would fill the calendar.
const PER_ROUTINE: usize = 100;
const DAY_MS: i64 = 86_400_000;

pub fn path(token: &str) -> String {
    format!("/api/feeds/routines/{token}.ics")
}

pub async fn get(app: &App, person: &str) -> anyhow::Result<protocol::RoutineFeed> {
    let token: Option<String> = sqlx::query_scalar("SELECT token FROM routine_feeds WHERE person = ?").bind(person).fetch_optional(&app.hub.read).await?;
    Ok(protocol::RoutineFeed { path: token.as_deref().map(path) })
}

/// A new address for the person's calendar; the old one stops working.
pub async fn renew(app: &App, person: &str) -> anyhow::Result<protocol::RoutineFeed> {
    let token = crate::oauth::random_token();
    let mut w = app.hub.writer().await;
    sqlx::query("INSERT INTO routine_feeds (person, token, created_at) VALUES (?, ?, ?) ON CONFLICT(person) DO UPDATE SET token = excluded.token, created_at = excluded.created_at")
        .bind(person)
        .bind(&token)
        .bind(crate::now_ms())
        .execute(&mut *w)
        .await?;
    Ok(protocol::RoutineFeed { path: Some(path(&token)) })
}

pub async fn drop(app: &App, person: &str) -> anyhow::Result<()> {
    let mut w = app.hub.writer().await;
    sqlx::query("DELETE FROM routine_feeds WHERE person = ?").bind(person).execute(&mut *w).await?;
    Ok(())
}

/// The person whose calendar the secret opens: none for a wrong one, or a person no longer on the server.
pub async fn person_of(app: &App, token: &str) -> anyhow::Result<Option<String>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT f.person, f.token FROM routine_feeds f JOIN people p ON p.id = f.person WHERE p.removed_at IS NULL",
    )
    .fetch_all(&app.hub.read)
    .await?;
    // Compared in constant time, each, so the answer's time tells nothing of a secret.
    Ok(rows.into_iter().find(|(_, t)| crate::telegram::same(t, token)).map(|(p, _)| p))
}

/// The person's calendar now, of their switched-on routines of bots not archived; without what follows their work
/// (`work_finder`), which is no routine of theirs.
pub async fn calendar(app: &App, person: &str, now: i64, name: &str) -> anyhow::Result<String> {
    let mut runs: Vec<(i64, Routine, String)> = Vec::new();
    for routine in crate::routines::list(app, person).await? {
        if !routine.enabled || routine.follows_work {
            continue;
        }
        let Some((_, bot)) = app.hub.bot(&routine.bot).await? else { continue };
        if bot.archived == Some(true) {
            continue;
        }
        for at in times(&routine, now, now + DAYS * DAY_MS) {
            runs.push((at, routine.clone(), bot.name.clone()));
        }
    }
    runs.sort_by_key(|(at, _, _)| *at);
    Ok(ics(name, &runs, now))
}

/// The routine's times from `from` to `to`.
pub(crate) fn times(routine: &Routine, from: i64, to: i64) -> Vec<i64> {
    let Ok(tz) = crate::schedule::time_zone(&routine.timezone) else { return vec![] };
    if matches!(routine.schedule, Schedule::Manual {} | Schedule::Unknown) {
        return vec![];
    }
    let mut out = Vec::new();
    let mut at = from;
    let mut last = routine.last_run_at;
    while out.len() < PER_ROUTINE {
        let Some(next) = crate::routines::next_within(&routine.schedule, &tz, at, last, routine.settings.ends_on.as_deref()) else { break };
        if next > to {
            break;
        }
        out.push(next);
        at = next;
        last = Some(next);
    }
    out
}

fn ics(name: &str, runs: &[(i64, Routine, String)], now: i64) -> String {
    let stamp = utc(now);
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_owned(),
        "VERSION:2.0".to_owned(),
        "PRODID:-//OpenRustBot//Routines//EN".to_owned(),
        "CALSCALE:GREGORIAN".to_owned(),
        "METHOD:PUBLISH".to_owned(),
        format!("NAME:{}", text(name)),
        format!("X-WR-CALNAME:{}", text(name)),
        "REFRESH-INTERVAL;VALUE=DURATION:PT15M".to_owned(),
        "X-PUBLISHED-TTL:PT15M".to_owned(),
    ];
    for (at, routine, bot) in runs {
        let start = utc(*at);
        lines.extend([
            "BEGIN:VEVENT".to_owned(),
            format!("UID:{}-{start}@routines.openrustbot", routine.id),
            format!("DTSTAMP:{stamp}"),
            format!("DTSTART:{start}"),
            "DURATION:PT15M".to_owned(),
            format!("SUMMARY:{}", text(&routine.name)),
            format!("DESCRIPTION:{}", text(&format!("{bot} · {}", routine.timezone))),
            "TRANSP:TRANSPARENT".to_owned(),
            "END:VEVENT".to_owned(),
        ]);
    }
    lines.push("END:VCALENDAR".to_owned());
    let mut out = lines.iter().map(|l| fold(l)).collect::<Vec<_>>().join("\r\n");
    out.push_str("\r\n");
    out
}

fn utc(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).map(|t| t.strftime("%Y%m%dT%H%M%SZ").to_string()).unwrap_or_default()
}

/// Text as iCalendar writes it: its separators escaped, its line breaks as `\n`.
fn text(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '\\' | ';' | ',' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\n"),
            '\r' => {}
            c => out.push(c),
        }
    }
    out
}

/// A line cut into pieces of at most 75 bytes, each after the first starting with a space.
fn fold(line: &str) -> String {
    let mut out = String::new();
    let mut size = 0;
    for c in line.chars() {
        // A piece after the first starts with a space, which counts.
        let limit = if out.contains("\r\n") { 74 } else { 75 };
        if size + c.len_utf8() > limit {
            out.push_str("\r\n ");
            size = 0;
        }
        out.push(c);
        size += c.len_utf8();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_escaped_and_long_lines_are_folded_within_75_bytes() {
        assert_eq!(text("a,b;c\\d\ne"), "a\\,b\\;c\\\\d\\ne");
        let long = format!("SUMMARY:{}", "ğ".repeat(80));
        let folded = fold(&long);
        assert!(folded.split("\r\n").all(|l| l.len() <= 75), "{folded}");
        assert_eq!(folded.replace("\r\n ", ""), long);
    }
}
