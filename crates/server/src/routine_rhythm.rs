//! The rhythm of words a person keeps sending a bot by hand, so an idea for a routine comes with the schedule they
//! already keep: the usual hour of the day's first request, and one weekday, every working day or every day.

use jiff::tz::TimeZone;
use protocol::Schedule;

/// Days with a request a rhythm needs at least, and how far from the middle hour most days' first request may be.
const DAYS_MIN: usize = 3;
const HOUR_SPREAD_MIN: i32 = 90;

/// The rhythm of requests at `times` (Unix ms) in `tz`, or none when they keep none.
pub fn found(times: &[i64], tz: &TimeZone) -> Option<Schedule> {
    // Only each day's first request: the hour the person usually thinks of it.
    let mut sorted = times.to_vec();
    sorted.sort_unstable();
    let mut days: Vec<(jiff::civil::Date, i32)> = vec![];
    for at in sorted {
        let wall = tz.to_datetime(jiff::Timestamp::from_millisecond(at).ok()?);
        let date = wall.date();
        if days.last().is_none_or(|(d, _)| *d != date) && !days.iter().any(|(d, _)| *d == date) {
            days.push((date, i32::from(wall.hour()) * 60 + i32::from(wall.minute())));
        }
    }
    if days.len() < DAYS_MIN {
        return None;
    }
    let mut minutes: Vec<i32> = days.iter().map(|(_, m)| *m).collect();
    minutes.sort_unstable();
    let middle = *minutes.get(minutes.len() / 2)?;
    let near: Vec<i32> = minutes.iter().copied().filter(|m| (m - middle).abs() <= HOUR_SPREAD_MIN).collect();
    if (near.len() as f64) / (days.len() as f64) < 0.7 {
        return None;
    }
    let mean = f64::from(near.iter().sum::<i32>()) / near.len() as f64;
    let rounded = ((mean / 5.0).round() as i32 * 5).clamp(0, 23 * 60 + 55);
    let time = format!("{:02}:{:02}", rounded / 60, rounded % 60);

    // 0 is Sunday, as a weekly schedule counts.
    let weekday = |d: &jiff::civil::Date| d.weekday().to_sunday_zero_offset();
    let mut per_weekday = [0usize; 7];
    for (d, _) in &days {
        if let Some(n) = per_weekday.get_mut(usize::try_from(weekday(d)).ok()?) {
            *n += 1;
        }
    }
    let (top, count) = per_weekday.iter().enumerate().max_by_key(|(_, n)| **n)?;
    if *count >= DAYS_MIN && (*count as f64) / (days.len() as f64) >= 0.75 {
        return Some(Schedule::Weekly { days: vec![u8::try_from(top).ok()?], time });
    }
    let (first, last) = (days.first()?.0, days.last()?.0);
    let span = i64::from(last.since(first).ok()?.get_days()) + 1;
    if days.len() < 4 || span < 5 {
        return None;
    }
    let working = |d: &jiff::civil::Date| (1..=5).contains(&weekday(d));
    if days.iter().all(|(d, _)| working(d)) {
        let working_days = (0..span).filter_map(|i| first.checked_add(jiff::Span::new().days(i)).ok()).filter(working).count();
        return ((days.len() as f64) / (working_days as f64) >= 0.6).then_some(Schedule::Weekdays { time });
    }
    ((days.len() as f64) / (span as f64) >= 0.6).then_some(Schedule::Daily { time })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> i64 {
        let tz = TimeZone::get("Europe/Istanbul").unwrap();
        tz.to_ambiguous_timestamp(s.parse::<jiff::civil::DateTime>().unwrap()).compatible().unwrap().as_millisecond()
    }

    #[test]
    fn a_rhythm_is_a_usual_hour_and_one_weekday_working_days_or_every_day() {
        let tz = TimeZone::get("Europe/Istanbul").unwrap();
        // Mondays near nine.
        let mondays = [at("2026-11-16T09:05"), at("2026-11-23T08:50"), at("2026-11-30T09:10"), at("2026-11-30T15:00")];
        assert_eq!(found(&mondays, &tz), Some(Schedule::Weekly { days: vec![1], time: "09:00".into() }));
        // Working days of two weeks, around half past eight.
        let work: Vec<i64> = ["2026-11-30", "2026-12-01", "2026-12-02", "2026-12-04", "2026-12-07", "2026-12-08", "2026-12-10"].iter().map(|d| at(&format!("{d}T08:30"))).collect();
        assert_eq!(found(&work, &tz), Some(Schedule::Weekdays { time: "08:30".into() }));
        // Most days of a week, weekend too.
        let daily: Vec<i64> = ["2026-12-05", "2026-12-06", "2026-12-07", "2026-12-08", "2026-12-10"].iter().map(|d| at(&format!("{d}T20:00"))).collect();
        assert_eq!(found(&daily, &tz), Some(Schedule::Daily { time: "20:00".into() }));
        // No usual hour.
        let scattered = [at("2026-12-01T07:00"), at("2026-12-02T13:00"), at("2026-12-03T22:00"), at("2026-12-04T10:00")];
        assert_eq!(found(&scattered, &tz), None);
        assert_eq!(found(&mondays[..2], &tz), None, "two days are not a rhythm");
    }
}
