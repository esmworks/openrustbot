//! When a routine runs: its next time after a moment, worked out in the routine's time zone, and whether a
//! schedule may be saved. The server keeps times in UTC milliseconds; only these functions read wall clocks.

use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use i18n::{Key, Text};
use protocol::Schedule;

/// The shortest time between two runs of a routine.
pub const MIN_GAP_MINUTES: u32 = 5;
const MAX_INTERVAL_MINUTES: u32 = 7 * 24 * 60;
const MINUTE: i64 = 60_000;

/// The time zone by its IANA name, or why it cannot be used.
pub fn time_zone(name: &str) -> Result<TimeZone, Text> {
    TimeZone::get(name)
        .map_err(|_| Text::with(Key::NotTimeZone, [("name", name.to_owned())]))
}

/// Why a schedule cannot be saved, if it cannot.
pub fn check(s: &Schedule) -> Result<(), Text> {
    let day = |d: &u8| *d <= 6;
    match s {
        Schedule::Hourly { minute } if *minute > 59 => Err(Key::MinuteRange.into()),
        Schedule::Hourly { .. } => Ok(()),
        Schedule::Daily { time } | Schedule::Weekdays { time } => parse_time(time).map(|_| ()),
        Schedule::Weekly { days, time } => {
            if days.is_empty() || !days.iter().all(day) {
                return Err(Key::DaysNeeded.into());
            }
            parse_time(time).map(|_| ())
        }
        Schedule::Weeks { weeks, days, time, from } => {
            if !(WEEKS_MIN..=WEEKS_MAX).contains(weeks) {
                return Err(Text::with(Key::WeeksRange, [("min", WEEKS_MIN.to_string()), ("max", WEEKS_MAX.to_string())]));
            }
            if days.is_empty() || !days.iter().all(day) {
                return Err(Key::DaysNeeded.into());
            }
            if from.parse::<Date>().is_err() {
                return Err(Key::WeeksFrom.into());
            }
            parse_time(time).map(|_| ())
        }
        Schedule::Monthly { day, time } => {
            if !(1..=31).contains(day) {
                return Err(Key::MonthDayRange.into());
            }
            parse_time(time).map(|_| ())
        }
        Schedule::Interval { minutes, .. }
            if !(MIN_GAP_MINUTES..=MAX_INTERVAL_MINUTES).contains(minutes) =>
        {
            Err(Text::with(Key::IntervalRange, [("min", MIN_GAP_MINUTES.to_string())]))
        }
        Schedule::Interval { days, from, to, .. } => {
            if days.as_ref().is_some_and(|d| d.is_empty() || !d.iter().all(day)) {
                return Err(Key::DaysNeeded.into());
            }
            match (from, to) {
                (None, None) => Ok(()),
                // A start later than the end is a window over midnight, as a night watch runs.
                (Some(from), Some(to)) if parse_time(from)? != parse_time(to)? => Ok(()),
                _ => Err(Key::TimeWindow.into()),
            }
        }
        Schedule::Unknown => Err(Key::ScheduleUnknown.into()),
        Schedule::Manual {} => Ok(()),
        Schedule::Once { at } => once_at(at).map(|_| ()),
        Schedule::Cron { expr } => {
            let cron = Cron::parse(expr)
                .ok_or_else(|| Text::with(Key::NotCron, [("expr", expr.clone())]))?;
            if cron.too_often() {
                return Err(Text::with(Key::CronTooOften, [("min", MIN_GAP_MINUTES.to_string())]));
            }
            Ok(())
        }
    }
}

/// The schedule in a few words, for the agent and for lists.
pub fn describe(s: &Schedule) -> String {
    const DAYS: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    match s {
        Schedule::Hourly { minute } => format!("every hour at minute {minute}"),
        Schedule::Daily { time } => format!("every day at {time}"),
        Schedule::Weekdays { time } => format!("Monday to Friday at {time}"),
        Schedule::Weekly { days, time } => {
            let names: Vec<&str> = days
                .iter()
                .filter_map(|d| DAYS.get(*d as usize).copied())
                .collect();
            format!("every {} at {time}", names.join(", "))
        }
        Schedule::Weeks { weeks, days, time, from } => {
            let names: Vec<&str> = days.iter().filter_map(|d| DAYS.get(*d as usize).copied()).collect();
            format!("every {weeks} weeks on {} at {time}, counted from the week of {from}", names.join(", "))
        }
        Schedule::Monthly { day, time } => format!("on day {day} of each month at {time}"),
        Schedule::Interval { minutes, days, from, to } => {
            let mut out = format!("every {minutes} minutes");
            if let Some(days) = days {
                let names: Vec<&str> = days.iter().filter_map(|d| DAYS.get(*d as usize).copied()).collect();
                out.push_str(&format!(", on {}", names.join(", ")));
            }
            if let (Some(from), Some(to)) = (from, to) {
                out.push_str(&format!(", between {from} and {to}"));
            }
            out
        }
        Schedule::Cron { expr } => format!("on the cron schedule {expr}"),
        Schedule::Once { at } => format!("once, at {}", at.replace('T', " ")),
        Schedule::Manual {} => "only when started (by hand, by its address or by what starts it)".into(),
        Schedule::Unknown => "on a schedule this server does not know".into(),
    }
}

/// How many weeks apart an every-few-weeks schedule may run.
pub const WEEKS_MIN: u8 = 2;
pub const WEEKS_MAX: u8 = 4;

/// Whether the local week (Monday to Sunday) of `at` is one an every-`weeks`-weeks schedule counted from the week
/// of `anchor` runs in.
fn on_week(at: i64, tz: &TimeZone, anchor: Date, weeks: u8) -> bool {
    let monday = |d: Date| d.checked_sub(jiff::Span::new().days(i64::from(d.weekday().to_monday_zero_offset()))).ok();
    let Some(day) = wall(at, tz).map(|w| w.date()) else { return false };
    let (Some(this), Some(first)) = (monday(day), monday(anchor)) else { return false };
    let Ok(apart) = this.since(first) else { return false };
    (i64::from(apart.get_days()) / 7).rem_euclid(i64::from(weeks)) == 0
}

/// The first run strictly after `after` (Unix ms). `last` is the slot of the previous run: an interval counts from
/// it, and a wall time that happens twice when clocks go back runs once. `None` when nothing is due within a year.
pub fn next_run(s: &Schedule, tz: &TimeZone, after: i64, last: Option<i64>) -> Option<i64> {
    let start = (after.div_euclid(MINUTE) + 1) * MINUTE;
    match s {
        Schedule::Manual {} => return None,
        // Once it has run at its time, never again; a time gone by is not run late.
        Schedule::Once { .. } => {
            let at = once_ms(s, tz)?;
            return (at >= start && last.is_none_or(|l| l < at)).then_some(at);
        }
        _ => {}
    }
    if let Schedule::Interval { minutes, days, from, to } = s {
        let step = i64::from(*minutes) * MINUTE;
        let Some(last) = last else {
            return into_window(after.div_euclid(MINUTE) * MINUTE + step, tz, days.as_deref(), from.as_deref(), to.as_deref());
        };
        let mut next = last.div_euclid(MINUTE) * MINUTE + step;
        if next <= after {
            next += ((after - next) / step + 1) * step;
        }
        return into_window(next, tz, days.as_deref(), from.as_deref(), to.as_deref());
    }
    if let Schedule::Weeks { weeks, days, time, from } = s {
        let weekly = Schedule::Weekly { days: days.clone(), time: time.clone() };
        let anchor = from.parse::<Date>().ok()?;
        let mut after = after;
        // The weekly times in order, keeping those of the weeks it runs: a few weeks' worth reaches one.
        for _ in 0..7 * usize::from(*weeks) + 7 {
            let next = next_run(&weekly, tz, after, last)?;
            if on_week(next, tz, anchor, *weeks) {
                return Some(next);
            }
            after = next;
        }
        return None;
    }
    let cron = match s {
        Schedule::Cron { expr } => Cron::parse(expr)?,
        other => Cron::of(other)?,
    };
    cron.next(tz, start, last.and_then(|l| wall(l, tz)))
}

/// `at`, or the opening of the next window an interval may run in when `at` falls outside it: the next allowed day at
/// `from` (at midnight without one). A week holds an allowed day, so a few steps always find one. A window whose
/// start is later than its end runs over midnight, and its morning belongs to the day it opened.
fn into_window(at: i64, tz: &TimeZone, days: Option<&[u8]>, from: Option<&str>, to: Option<&str>) -> Option<i64> {
    if days.is_none() && from.is_none() {
        return Some(at);
    }
    let minutes = |t: Option<&str>, or: u16| t.and_then(|t| parse_time(t).ok()).map_or(or, |(h, m)| u16::from(h) * 60 + u16::from(m));
    let (start, end) = (minutes(from, 0), minutes(to, 23 * 60 + 59));
    let opens = |day: Date| -> Option<i64> {
        let (h, m) = (start / 60, start % 60);
        let at = day.at(i8::try_from(h).ok()?, i8::try_from(m).ok()?, 0, 0);
        Some(tz.to_ambiguous_timestamp(at).compatible().ok()?.as_millisecond())
    };
    let mut t = at;
    for _ in 0..9 {
        let w = wall(t, tz)?;
        let minute = u16::try_from(w.hour()).ok()? * 60 + u16::try_from(w.minute()).ok()?;
        let weekday = u8::try_from(w.weekday().to_sunday_zero_offset()).ok()?;
        let allowed = |d: u8| days.is_none_or(|ds| ds.contains(&d));
        let day_ok = allowed(weekday);
        let inside = if start <= end {
            day_ok && (start..=end).contains(&minute)
        } else {
            (day_ok && minute >= start) || (allowed((weekday + 6) % 7) && minute <= end)
        };
        if inside {
            return Some(t);
        }
        t = if day_ok && minute < start { opens(w.date())? } else { opens(w.date().tomorrow().ok()?)? };
    }
    Some(t)
}

/// When a one-time run is due, in Unix ms; none for another kind.
pub fn once_ms(s: &Schedule, tz: &TimeZone) -> Option<i64> {
    let Schedule::Once { at } = s else { return None };
    Some(tz.to_ambiguous_timestamp(once_at(at).ok()?).compatible().ok()?.as_millisecond())
}

/// A one-time run's wall time, `YYYY-MM-DDTHH:MM`.
fn once_at(at: &str) -> Result<DateTime, Text> {
    at.trim().parse::<DateTime>().map_err(|_| Text::with(Key::NotDateTime, [("at", at.to_owned())]))
}

/// Whether `set` has `i` on; an index past the set is off.
fn has(set: &[bool], i: usize) -> bool {
    set.get(i).copied().unwrap_or(false)
}

impl Cron {
    /// The first matching minute from `start` on, skipping the wall time of `last`.
    fn next(&self, tz: &TimeZone, start: i64, last: Option<DateTime>) -> Option<i64> {
        let cron = self;
        let limit = start + 370 * 24 * 60 * MINUTE;
        let mut t = start;
        while t < limit {
            let w = wall(t, tz)?;
            if !has(&cron.months, w.month() as usize) {
                t = t.max(start_of(first_of_next_month(w.date()), tz)?);
                continue;
            }
            if !cron.day_matches(w.day() as u8, w.weekday().to_sunday_zero_offset() as u8) {
                t = t.max(start_of(w.date().tomorrow().ok()?, tz)?);
                continue;
            }
            if !has(&cron.hours, w.hour() as usize) {
                t += i64::from(60 - w.minute()) * MINUTE;
                continue;
            }
            if has(&cron.minutes, w.minute() as usize) && last != Some(w) {
                return Some(t);
            }
            t += MINUTE;
        }
        None
    }
}

fn wall(ms: i64, tz: &TimeZone) -> Option<DateTime> {
    Some(
        Timestamp::from_millisecond(ms)
            .ok()?
            .to_zoned_datetime(tz.clone())
            .datetime(),
    )
}

/// The first moment of a local day, in ms (after the gap when a day starts inside one).
fn start_of(day: Date, tz: &TimeZone) -> Option<i64> {
    Some(
        tz.to_ambiguous_timestamp(day.to_datetime(jiff::civil::Time::midnight())).compatible().ok()?.as_millisecond(),
    )
}

fn first_of_next_month(d: Date) -> Date {
    d.first_of_month()
        .checked_add(jiff::Span::new().months(1))
        .unwrap_or(d)
}

pub(crate) fn parse_time(t: &str) -> Result<(u8, u8), Text> {
    let bad = || Text::with(Key::NotTime, [("time", t.to_owned())]);
    let (h, m) = t.split_once(':').ok_or_else(bad)?;
    if h.len() != 2 || m.len() != 2 {
        return Err(bad());
    }
    let (h, m): (u8, u8) = (h.parse().map_err(|_| bad())?, m.parse().map_err(|_| bad())?);
    if h > 23 || m > 59 {
        return Err(bad());
    }
    Ok((h, m))
}

/// A five-field cron expression: minute, hour, day of month, month, day of week (0 or 7 is Sunday). When both day
/// fields are restricted, either one matching is enough, as in cron. The other schedules are written as one too.
#[derive(Debug, Clone, PartialEq)]
struct Cron {
    minutes: [bool; 60],
    hours: [bool; 24],
    days: [bool; 32],
    months: [bool; 13],
    weekdays: [bool; 7],
    any_day: bool,
    any_weekday: bool,
}

impl Cron {
    fn parse(expr: &str) -> Option<Cron> {
        let fields: Vec<&str> = expr.split_whitespace().collect();
        let [minute, hour, day, month, weekday] = fields.as_slice() else {
            return None;
        };
        const MONTHS: [&str; 12] = [
            "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
        ];
        const DAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
        let mut c = Cron {
            minutes: [false; 60],
            hours: [false; 24],
            days: [false; 32],
            months: [false; 13],
            weekdays: [false; 7],
            any_day: *day == "*",
            any_weekday: *weekday == "*",
        };
        field(minute, 0, 59, &[], &mut c.minutes)?;
        field(hour, 0, 23, &[], &mut c.hours)?;
        field(day, 1, 31, &[], &mut c.days)?;
        field(month, 1, 12, &MONTHS, &mut c.months)?;
        let mut weekdays = [false; 8];
        field(weekday, 0, 7, &DAYS, &mut weekdays)?;
        for (i, on) in weekdays.iter().enumerate() {
            *c.weekdays.get_mut(i % 7)? |= on;
        }
        Some(c)
    }

    /// The other schedules as cron: they name a minute, an hour and days.
    fn of(s: &Schedule) -> Option<Cron> {
        let at = |t: &str| parse_time(t).ok();
        let expr = match s {
            Schedule::Hourly { minute } => format!("{minute} * * * *"),
            Schedule::Daily { time } => {
                let (h, m) = at(time)?;
                format!("{m} {h} * * *")
            }
            Schedule::Weekdays { time } => {
                let (h, m) = at(time)?;
                format!("{m} {h} * * 1-5")
            }
            Schedule::Weekly { days, time } => {
                let (h, m) = at(time)?;
                let days: Vec<String> = days.iter().map(u8::to_string).collect();
                format!("{m} {h} * * {}", days.join(","))
            }
            Schedule::Monthly { day, time } => {
                let (h, m) = at(time)?;
                format!("{m} {h} {day} * *")
            }
            Schedule::Interval { .. } | Schedule::Weeks { .. } | Schedule::Cron { .. } | Schedule::Once { .. } | Schedule::Manual {} | Schedule::Unknown => return None,
        };
        Cron::parse(&expr)
    }

    fn day_matches(&self, day: u8, weekday: u8) -> bool {
        let (d, w) = (has(&self.days, day as usize), has(&self.weekdays, weekday as usize));
        if !self.any_day && !self.any_weekday {
            d || w
        } else {
            (self.any_day || d) && (self.any_weekday || w)
        }
    }

    /// Whether two runs may come closer together than routines may: its next runs from a fixed day in UTC, enough
    /// of them to see a whole busy hour.
    fn too_often(&self) -> bool {
        let mut at = 1_767_571_200_000; // 2026-01-05, a Monday, in UTC
        let mut last: Option<i64> = None;
        for _ in 0..70 {
            let Some(next) = self.next(&TimeZone::UTC, at + MINUTE, None) else {
                return false;
            };
            if let Some(l) = last
                && next - l < i64::from(MIN_GAP_MINUTES) * MINUTE
            {
                return true;
            }
            last = Some(next);
            at = next;
        }
        false
    }
}

/// Marks the values one cron field names: `*`, `5`, `1-5`, `*/15`, `10-40/10`, lists of those, and names.
fn field(text: &str, min: u8, max: u8, names: &[&str], out: &mut [bool]) -> Option<()> {
    let value = |v: &str| -> Option<u8> {
        let lower = v.to_ascii_lowercase();
        if let Some(i) = names.iter().position(|n| *n == lower) {
            // Month names start at 1, day names at 0.
            return Some(i as u8 + min);
        }
        let n: u8 = v.parse().ok()?;
        (min..=max).contains(&n).then_some(n)
    };
    for part in text.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((r, s)) => (r, s.parse::<u8>().ok().filter(|s| *s > 0)?),
            None => (part, 1),
        };
        let (from, to) = if range == "*" {
            (min, max)
        } else if let Some((a, b)) = range.split_once('-') {
            (value(a)?, value(b)?)
        } else {
            let v = value(range)?;
            // `5/15` runs from 5 to the end, as in cron.
            (v, if part.contains('/') { max } else { v })
        };
        if from > to {
            return None;
        }
        let mut v = from;
        while v <= to {
            *out.get_mut(v as usize)? = true;
            v = v.checked_add(step)?;
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(tz: &str, local: &str) -> i64 {
        let dt: DateTime = local.parse().unwrap();
        time_zone(tz)
            .unwrap()
            .to_ambiguous_timestamp(dt).compatible().unwrap().as_millisecond()
    }

    fn local(tz: &str, ms: i64) -> String {
        wall(ms, &time_zone(tz).unwrap())
            .unwrap()
            .strftime("%Y-%m-%d %H:%M %a")
            .to_string()
    }

    fn next(s: &Schedule, tz: &str, after: &str) -> String {
        local(
            tz,
            next_run(s, &time_zone(tz).unwrap(), at(tz, after), None).unwrap(),
        )
    }

    fn daily(t: &str) -> Schedule {
        Schedule::Daily { time: t.into() }
    }

    #[test]
    fn every_few_weeks_keeps_to_the_weeks_counted_from_its_first() {
        let tz = "Europe/Istanbul";
        let fortnightly = Schedule::Weeks { weeks: 2, days: vec![1, 4], time: "09:00".into(), from: "2026-12-09".into() };
        // The week of 9 December (a Wednesday) is the first: its Thursday still runs, the next week is skipped.
        assert_eq!(next(&fortnightly, tz, "2026-12-09T12:00"), "2026-12-10 09:00 Thu");
        assert_eq!(next(&fortnightly, tz, "2026-12-10T12:00"), "2026-12-21 09:00 Mon");
        let monthly_ish = Schedule::Weeks { weeks: 4, days: vec![1], time: "09:00".into(), from: "2026-12-07".into() };
        assert_eq!(next(&monthly_ish, tz, "2026-12-07T10:00"), "2027-01-04 09:00 Mon");
        assert!(check(&Schedule::Weeks { weeks: 1, days: vec![1], time: "09:00".into(), from: "2026-12-07".into() }).is_err());
        assert!(check(&Schedule::Weeks { weeks: 2, days: vec![1], time: "09:00".into(), from: "someday".into() }).is_err());
    }

    #[test]
    fn typed_schedules_land_on_their_wall_time() {
        let tz = "Europe/Istanbul";
        assert_eq!(
            next(&daily("09:00"), tz, "2026-12-04T08:59"),
            "2026-12-04 09:00 Fri"
        );
        assert_eq!(
            next(&daily("09:00"), tz, "2026-12-04T09:00"),
            "2026-12-05 09:00 Sat",
            "strictly after"
        );
        assert_eq!(
            next(
                &Schedule::Weekdays {
                    time: "09:00".into()
                },
                tz,
                "2026-12-04T10:00"
            ),
            "2026-12-07 09:00 Mon"
        );
        assert_eq!(
            next(&Schedule::Hourly { minute: 15 }, tz, "2026-12-04T10:20"),
            "2026-12-04 11:15 Fri"
        );
        let weekly = Schedule::Weekly {
            days: vec![0, 3],
            time: "18:30".into(),
        };
        assert_eq!(
            next(&weekly, tz, "2026-12-04T10:00"),
            "2026-12-06 18:30 Sun"
        );
        // A month without the day is skipped.
        let monthly = Schedule::Monthly {
            day: 31,
            time: "08:00".into(),
        };
        assert_eq!(
            next(&monthly, tz, "2027-01-31T09:00"),
            "2027-03-31 08:00 Wed"
        );
    }

    #[test]
    fn clocks_changing_neither_lose_nor_double_a_run() {
        let tz = "Europe/Berlin";
        // 02:30 does not happen on 2027-03-28; the next 02:30 is the day after.
        assert_eq!(
            next(&daily("02:30"), tz, "2027-03-28T00:00"),
            "2027-03-29 02:30 Mon"
        );
        // 02:30 happens twice on 2027-10-31; it runs once.
        let berlin = time_zone(tz).unwrap();
        let first = next_run(&daily("02:30"), &berlin, at(tz, "2027-10-31T00:00"), None).unwrap();
        let second = next_run(&daily("02:30"), &berlin, first, Some(first)).unwrap();
        assert_eq!(local(tz, second), "2027-11-01 02:30 Mon");
        // A day keeps its wall time across the change: 09:00 before and after.
        assert_eq!(
            next(&daily("09:00"), tz, "2027-10-31T08:00"),
            "2027-10-31 09:00 Sun"
        );
    }

    #[test]
    fn a_one_time_run_comes_once_at_its_time_and_a_manual_one_never() {
        let tz = "Europe/Istanbul";
        let ist = time_zone(tz).unwrap();
        let once = Schedule::Once { at: "2027-01-31T09:00".into() };
        let at_nine = at(tz, "2027-01-31T09:00");
        assert_eq!(next_run(&once, &ist, at(tz, "2027-01-30T12:00"), None), Some(at_nine));
        assert_eq!(next_run(&once, &ist, at_nine, Some(at_nine)), None);
        // One that ran before, set for a new time, runs at it.
        assert_eq!(next_run(&once, &ist, at(tz, "2027-01-30T12:00"), Some(at(tz, "2027-01-01T09:00"))), Some(at_nine));
        assert_eq!(next_run(&once, &ist, at(tz, "2027-02-01T00:00"), None), None);
        assert!(check(&once).is_ok());
        assert!(check(&Schedule::Once { at: "31.01.2027 09:00".into() }).is_err());
        assert_eq!(next_run(&Schedule::Manual {}, &ist, at_nine, None), None);
        assert!(check(&Schedule::Manual {}).is_ok());
    }

    #[test]
    fn an_interval_held_to_a_window_waits_for_it_to_open() {
        let tz = "Europe/Istanbul";
        let ist = time_zone(tz).unwrap();
        // Weekdays 09:00-17:00, every 60 minutes; 2027-01-29 is a Friday.
        let s = Schedule::Interval { minutes: 60, days: Some(vec![1, 2, 3, 4, 5]), from: Some("09:00".into()), to: Some("17:00".into()) };
        assert!(check(&s).is_ok());
        assert_eq!(next_run(&s, &ist, at(tz, "2027-01-29T10:00"), Some(at(tz, "2027-01-29T10:00"))), Some(at(tz, "2027-01-29T11:00")));
        assert_eq!(next_run(&s, &ist, at(tz, "2027-01-29T17:00"), Some(at(tz, "2027-01-29T17:00"))), Some(at(tz, "2027-02-01T09:00")), "after Friday's window, Monday's opening");
        assert_eq!(next_run(&s, &ist, at(tz, "2027-02-01T06:10"), None), Some(at(tz, "2027-02-01T09:00")), "before the window, its opening");
        let weekend = Schedule::Interval { minutes: 30, days: Some(vec![0, 6]), from: None, to: None };
        assert_eq!(next_run(&weekend, &ist, at(tz, "2027-01-29T23:50"), None), Some(at(tz, "2027-01-30T00:20")), "Friday night waits for Saturday");
        assert_eq!(next_run(&weekend, &ist, at(tz, "2027-01-29T10:00"), None), Some(at(tz, "2027-01-30T00:00")), "a weekday waits for midnight");
        // A start after the end is a night: 22:00 to 06:00, its morning part the night before's.
        let night = Schedule::Interval { minutes: 60, days: Some(vec![5]), from: Some("22:00".into()), to: Some("06:00".into()) };
        assert!(check(&night).is_ok());
        assert_eq!(next_run(&night, &ist, at(tz, "2027-01-29T23:00"), Some(at(tz, "2027-01-29T23:00"))), Some(at(tz, "2027-01-30T00:00")), "Friday's night goes past midnight");
        assert_eq!(next_run(&night, &ist, at(tz, "2027-01-30T06:00"), Some(at(tz, "2027-01-30T06:00"))), Some(at(tz, "2027-02-05T22:00")), "its morning ends at six, next Friday opens it");
        assert_eq!(next_run(&night, &ist, at(tz, "2027-01-29T12:00"), None), Some(at(tz, "2027-01-29T22:00")), "midday waits for the evening");
        let same = Schedule::Interval { minutes: 30, days: None, from: Some("09:00".into()), to: Some("09:00".into()) };
        assert!(check(&same).is_err());
        assert!(check(&Schedule::Interval { minutes: 30, days: None, from: Some("09:00".into()), to: None }).is_err());
        assert!(check(&Schedule::Interval { minutes: 30, days: Some(vec![]), from: None, to: None }).is_err());
    }

    #[test]
    fn intervals_count_from_the_last_run_and_skip_what_was_missed() {
        let utc = TimeZone::UTC;
        let s = Schedule::Interval { minutes: 30, days: None, from: None, to: None };
        assert_eq!(
            next_run(&s, &utc, 1_000 * MINUTE + 5, None),
            Some(1_030 * MINUTE)
        );
        assert_eq!(
            next_run(&s, &utc, 1_031 * MINUTE, Some(1_000 * MINUTE)),
            Some(1_060 * MINUTE)
        );
        // Down for hours: the next slot after now, on the same beat.
        assert_eq!(
            next_run(&s, &utc, 1_200 * MINUTE + 7, Some(1_000 * MINUTE)),
            Some(1_210 * MINUTE)
        );
    }

    #[test]
    fn cron_reads_like_cron() {
        let tz = "Europe/Istanbul";
        let cron = |e: &str| Schedule::Cron { expr: e.into() };
        assert_eq!(
            next(&cron("0 9 * * 1-5"), tz, "2026-12-05T10:00"),
            "2026-12-07 09:00 Mon"
        );
        // Sunday is 0 and 7.
        assert_eq!(
            next(&cron("0 9 * * 7"), tz, "2026-12-04T10:00"),
            "2026-12-06 09:00 Sun"
        );
        assert_eq!(
            next(&cron("0 9 * * sun"), tz, "2026-12-04T10:00"),
            "2026-12-06 09:00 Sun"
        );
        // Both day fields restricted: either matches.
        assert_eq!(
            next(&cron("0 9 13 * 5"), tz, "2026-12-05T10:00"),
            "2026-12-11 09:00 Fri"
        );
        assert_eq!(
            next(&cron("*/20 10 * jan *"), tz, "2026-12-04T10:00"),
            "2027-01-01 10:00 Fri"
        );
        assert_eq!(
            next(&cron("5/20 * * * *"), tz, "2026-12-04T10:06"),
            "2026-12-04 10:25 Fri"
        );
        for bad in [
            "* * * *",
            "60 * * * *",
            "0 9 * * 8",
            "1-0 * * * *",
            "*/0 * * * *",
            "0 9 x * *",
        ] {
            assert!(check(&cron(bad)).is_err(), "{bad}");
        }
        assert!(
            check(&cron("* * * * *"))
                .unwrap_err()
                .render(i18n::Locale::En)
                .contains("at most every 5")
        );
        assert!(check(&cron("*/2 9 * * *")).is_err());
        assert!(check(&cron("*/5 9 * * *")).is_ok());
    }

    #[test]
    fn bad_schedules_are_told() {
        assert!(check(&daily("9:00")).is_err());
        assert!(check(&daily("24:00")).is_err());
        assert!(check(&Schedule::Interval { minutes: 4, days: None, from: None, to: None }).is_err());
        assert!(
            check(&Schedule::Weekly {
                days: vec![],
                time: "09:00".into()
            })
            .is_err()
        );
        assert!(
            check(&Schedule::Weekly {
                days: vec![7],
                time: "09:00".into()
            })
            .is_err()
        );
        assert!(
            check(&Schedule::Monthly {
                day: 0,
                time: "09:00".into()
            })
            .is_err()
        );
        assert!(time_zone("Mars/Base").is_err());
        assert!(time_zone("Europe/Istanbul").is_ok());
    }
}
