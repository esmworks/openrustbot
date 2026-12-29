//! The hours of the day a person may be reminded in, on their own clock. A server serves people in more than one time
//! zone, and its own zone woke some of them in the night; so each person has the zone their app last said, and the
//! hours they chose, eight to nine in the evening until they do.

use crate::App;
use i18n::Key;
use jiff::tz::TimeZone;

/// A loose end with a time is brought up this long before it.
const AHEAD_MS: i64 = 4 * 3_600_000;
/// How long after its morning a day named alone still counts as that day.
const DAY_LEFT_MS: i64 = 12 * 3_600_000;

/// A person's clock, and the hours they are reminded in: from the first, until the last begins.
#[derive(Debug, Clone)]
pub struct Hours {
    pub zone: String,
    pub tz: TimeZone,
    pub from: i8,
    pub until: i8,
}

pub async fn of(app: &App, person: &str) -> anyhow::Result<Hours> {
    let row: Option<(Option<String>, i8, i8)> =
        sqlx::query_as("SELECT timezone, remind_from, remind_until FROM people WHERE id = ?").bind(person).fetch_optional(&app.hub.read).await?;
    let (zone, from, until) = row.unwrap_or((None, 8, 21));
    let own = zone.and_then(|zone| TimeZone::get(&zone).ok().map(|tz| (zone, tz)));
    let (zone, tz) = match own {
        Some(own) => own,
        None => crate::usage::zone(app).await?,
    };
    Ok(Hours { zone, tz, from, until })
}

/// The zone the person's app last said, if any did.
pub async fn known(app: &App, person: &str) -> anyhow::Result<Option<String>> {
    Ok(sqlx::query_scalar("SELECT timezone FROM people WHERE id = ?").bind(person).fetch_optional(&app.hub.read).await?.flatten())
}

/// Keeps the zone the person's app says it is in; one that is not a zone is passed over.
pub async fn heard(app: &App, person: &str, zone: &str) -> anyhow::Result<()> {
    let Ok(tz) = TimeZone::get(zone) else { return Ok(()) };
    if known(app, person).await?.as_deref() == Some(zone) {
        return Ok(());
    }
    move_reminders(app, person, &Hours { zone: zone.to_owned(), tz, ..of(app, person).await? }).await?;
    sqlx::query("UPDATE people SET timezone = ? WHERE id = ?").bind(zone).bind(person).execute(&mut *app.hub.writer().await).await?;
    Ok(())
}

/// Moves what the person is still to be reminded of into `hours`. Done before these are saved: what is saved already
/// is not changed again, so a move that broke off after it would never be finished.
async fn move_reminders(app: &App, person: &str, hours: &Hours) -> anyhow::Result<()> {
    crate::loose_ends::hours_changed(app, person, hours).await?;
    crate::promises::hours_changed(app, person, hours).await
}

/// Changes the first and the last hour, the one not given staying as it was.
pub async fn choose(app: &App, person: &str, from: Option<u8>, until: Option<u8>) -> Result<(), crate::notes::Error> {
    let now = of(app, person).await?;
    let hour = |given: Option<u8>, kept: i8| given.map_or(Some(kept), |h| i8::try_from(h).ok().filter(|h| *h < 24));
    let (Some(from), Some(until)) = (hour(from, now.from), hour(until, now.until)) else { return Err(crate::notes::Error::Refused(Key::ReminderHours.into())) };
    if from >= until {
        return Err(crate::notes::Error::Refused(Key::ReminderHours.into()));
    }
    if (from, until) == (now.from, now.until) {
        return Ok(());
    }
    move_reminders(app, person, &Hours { from, until, ..now }).await?;
    sqlx::query("UPDATE people SET remind_from = ?, remind_until = ? WHERE id = ?")
        .bind(from)
        .bind(until)
        .bind(person)
        .execute(&mut *app.hub.writer().await)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(())
}

fn at_hour(t: &jiff::ZonedDateTime, hour: i8) -> Option<i64> {
    t.with().hour(hour).minute(0).second(0).subsec_nanosecond(0).build().ok().map(|z| z.timestamp().as_millisecond())
}

impl Hours {
    fn local(&self, at: i64) -> Option<jiff::ZonedDateTime> {
        Some(jiff::Timestamp::from_millisecond(at).ok()?.to_zoned_datetime(self.tz.clone()))
    }

    /// Whether `now` is within the hours the person hears from their bots in.
    pub fn awake(&self, now: i64) -> bool {
        self.local(now).is_none_or(|t| (self.from..self.until).contains(&t.hour()))
    }

    /// The person's day at `now`, as a date.
    pub fn day(&self, now: i64) -> String {
        self.local(now).map(|t| t.date().to_string()).unwrap_or_default()
    }

    /// When the person's next day begins.
    pub fn next_day(&self, now: i64) -> i64 {
        self.local(now).and_then(|t| t.tomorrow().ok()?.start_of_day().ok()).map_or(now + 86_400_000, |t| t.timestamp().as_millisecond())
    }

    /// When the person's day at `now` began.
    pub fn day_start(&self, now: i64) -> i64 {
        self.local(now).and_then(|t| t.start_of_day().ok()).map_or(now - 86_400_000, |t| t.timestamp().as_millisecond())
    }

    /// The first of their hours on their next day.
    pub fn morning_after(&self, now: i64) -> i64 {
        let day = self.next_day(now);
        if self.awake(day) { day } else { self.next_morning(day) }
    }

    /// The next time their first hour comes: in the night, that of the day already begun.
    pub fn next_morning(&self, now: i64) -> i64 {
        let morning = |t: jiff::ZonedDateTime| at_hour(&if t.hour() < self.from { t } else { t.tomorrow().ok()? }, self.from);
        self.local(now).and_then(morning).unwrap_or(now + 86_400_000)
    }

    /// When something due at `due` is brought up: [`AHEAD_MS`] before a time, the morning of a day alone, kept within
    /// the person's hours when that still comes before it; `None` when it is already too late to help.
    pub fn remind_at(&self, due: i64, all_day: bool, now: i64) -> Option<i64> {
        let (wanted, last) = if all_day { (due, due + DAY_LEFT_MS) } else { (due - AHEAD_MS, due) };
        self.within(wanted.max(now + 60_000), last, now).filter(|at| *at < last)
    }

    /// `at` moved into the person's hours: to the morning when that is before `last`, else to the evening before when
    /// that is still to come; a night with neither keeps `at`.
    fn within(&self, at: i64, last: i64, now: i64) -> Option<i64> {
        let t = self.local(at)?;
        let (morning, evening) = if t.hour() < self.from {
            (at_hour(&t, self.from)?, at_hour(&t.yesterday().ok()?, self.until)?)
        } else if t.hour() >= self.until {
            (at_hour(&t.tomorrow().ok()?, self.from)?, at_hour(&t, self.until)?)
        } else {
            return Some(at);
        };
        Some(if morning < last && (t.hour() < self.from || evening <= now) {
            morning
        } else if evening > now {
            evening
        } else {
            at
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hours(from: i8, until: i8) -> Hours {
        Hours { zone: "Europe/Istanbul".into(), tz: TimeZone::get("Europe/Istanbul").unwrap(), from, until }
    }

    fn at(h: &Hours, s: &str) -> i64 {
        s.parse::<jiff::civil::DateTime>().unwrap().to_zoned_datetime(h.tz.clone()).unwrap().timestamp().as_millisecond()
    }

    #[test]
    fn reminders_come_ahead_of_time_within_the_day() {
        let h = hours(8, 21);
        let at = |s: &str| at(&h, s);
        let now = at("2026-12-19T10:00");
        assert_eq!(h.remind_at(at("2026-12-20T15:00"), false, now), Some(at("2026-12-20T11:00")), "four hours before");
        assert_eq!(h.remind_at(at("2026-12-21T10:00"), false, now), Some(at("2026-12-21T08:00")), "not in the night, but in the morning");
        assert_eq!(h.remind_at(at("2026-12-21T07:00"), false, now), Some(at("2026-12-20T21:00")), "the evening before when the morning is too late");
        assert_eq!(h.remind_at(at("2026-12-22T01:30"), false, now), Some(at("2026-12-21T21:00")));
        assert_eq!(h.remind_at(at("2026-12-23T09:00"), true, now), Some(at("2026-12-23T09:00")), "a day alone, that morning");
        assert_eq!(h.remind_at(at("2026-12-19T12:00"), false, now), Some(now + 60_000), "soon: at once");
        assert_eq!(h.remind_at(at("2026-12-19T10:00"), false, now), None, "too late");
        let late = at("2026-12-19T23:00");
        assert_eq!(h.remind_at(at("2026-12-20T10:00"), false, late), Some(at("2026-12-20T08:00")), "noticed at night: the morning");
        assert_eq!(h.remind_at(at("2026-12-20T03:00"), false, late), Some(late + 60_000), "due in the night: at once");
    }

    #[test]
    fn a_late_riser_is_reminded_of_a_day_that_same_day() {
        let h = hours(11, 23);
        let now = at(&h, "2026-12-19T12:00");
        assert_eq!(h.remind_at(at(&h, "2026-12-23T09:00"), true, now), Some(at(&h, "2026-12-23T11:00")), "not the evening before");
        assert_eq!(h.remind_at(at(&h, "2026-12-23T14:00"), false, now), Some(at(&h, "2026-12-23T11:00")));
    }

    #[test]
    fn the_next_day_is_the_persons_own() {
        let h = hours(9, 21);
        let now = at(&h, "2026-12-20T00:30");
        assert_eq!(h.day(now), "2026-12-20", "still the 19th in UTC");
        assert_eq!((h.next_day(now), h.next_morning(now)), (at(&h, "2026-12-21T00:00"), at(&h, "2026-12-20T09:00")), "at night the morning still to come");
        assert_eq!(h.next_morning(at(&h, "2026-12-20T09:00")), at(&h, "2026-12-21T09:00"));
        assert_eq!((h.day_start(now), h.morning_after(now)), (at(&h, "2026-12-20T00:00"), at(&h, "2026-12-21T09:00")), "the next day's, also from the night");
        assert_eq!(hours(0, 21).morning_after(now), at(&h, "2026-12-21T00:00"));
    }
}
