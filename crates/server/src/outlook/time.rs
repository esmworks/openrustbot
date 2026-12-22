//! Times as Outlook and the bot each write them. Graph is asked and answered in UTC, and what the bot reads and writes
//! is turned here to the person's own zone: Graph knows zones by other names than the ones kept here, and a name it
//! does not know would put an event at the wrong hour.

use crate::App;
use anyhow::bail;
use jiff::Timestamp;
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use serde_json::{Value, json};

pub(super) struct Zone {
    name: String,
    zone: TimeZone,
}

impl Zone {
    pub(super) async fn of(app: &App, person: &str) -> Zone {
        Zone::named(&crate::computer::zone_for(app, person).await)
    }

    pub(super) fn named(name: &str) -> Zone {
        match TimeZone::get(name) {
            Ok(zone) => Zone { name: name.to_owned(), zone },
            Err(_) => Zone { name: "UTC".into(), zone: TimeZone::UTC },
        }
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    /// A moment the bot wrote: with an offset as it says, without one in the person's zone; a date is its midnight.
    pub(super) fn moment(&self, key: &str, written: &str) -> anyhow::Result<Timestamp> {
        if let Ok(at) = written.parse::<Timestamp>() {
            return Ok(at);
        }
        let Ok(civil) = written.parse::<DateTime>() else {
            bail!("{key} is a time like 2026-05-04T14:30 or a date like 2026-05-04");
        };
        Ok(civil.to_zoned_datetime(self.zone.clone())?.timestamp())
    }

    /// [`Self::moment`] as the end of a stretch: a date is the end of that day, so the day itself is in it.
    pub(super) fn end(&self, key: &str, written: &str) -> anyhow::Result<Timestamp> {
        match written.parse::<Date>() {
            // A date is also read out of a time; only one written alone means the whole day.
            Ok(day) if written.len() == 10 => self.at(day.tomorrow()?, jiff::civil::Time::midnight()),
            _ => self.moment(key, written),
        }
    }

    /// The person's day `at` falls on.
    pub(super) fn day(&self, at: Timestamp) -> Date {
        at.to_zoned_datetime(self.zone.clone()).date()
    }

    /// `time` on `day` in the person's zone.
    pub(super) fn at(&self, day: Date, time: jiff::civil::Time) -> anyhow::Result<Timestamp> {
        Ok(day.to_datetime(time).to_zoned_datetime(self.zone.clone())?.timestamp())
    }

    /// A moment as the bot reads it, in the person's zone with its offset.
    pub(super) fn shown(&self, at: Timestamp) -> String {
        at.to_zoned_datetime(self.zone.clone()).strftime("%Y-%m-%dT%H:%M%:z").to_string()
    }

    /// A moment as a card shows it.
    pub(super) fn on_card(&self, at: Timestamp) -> String {
        at.to_zoned_datetime(self.zone.clone()).strftime("%Y-%m-%d %H:%M").to_string()
    }

    /// A mail's time (`2026-05-04T11:30:00Z`) as the bot reads it.
    pub(super) fn of_mail(&self, v: &Value, key: &str) -> Option<String> {
        v.get(key).and_then(Value::as_str).and_then(|t| t.parse::<Timestamp>().ok()).map(|t| self.shown(t))
    }
}

/// A moment as Graph takes it for an event.
pub(super) fn for_graph(at: Timestamp) -> Value {
    json!({ "dateTime": at.to_zoned_datetime(TimeZone::UTC).strftime("%Y-%m-%dT%H:%M:%S").to_string(), "timeZone": "UTC" })
}

/// A day as Graph takes it for an event that lasts whole days.
pub(super) fn day_for_graph(day: Date) -> Value {
    json!({ "dateTime": format!("{day}T00:00:00"), "timeZone": "UTC" })
}

/// Where an event starts or ends (`key`), which Graph gives in UTC when it is not asked for another zone.
pub(super) fn of_event(event: &Value, key: &str) -> Option<Timestamp> {
    let written = event.get(key)?.get("dateTime")?.as_str()?;
    written.trim_end_matches('Z').parse::<DateTime>().ok()?.to_zoned_datetime(TimeZone::UTC).ok().map(|z| z.timestamp())
}

/// The day an event of whole days starts or ends on, which is the same in every zone.
pub(super) fn day_of_event(event: &Value, key: &str) -> Option<Date> {
    event.get(key)?.get("dateTime")?.as_str()?.get(..10)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_without_an_offset_is_the_persons_own() {
        let z = Zone::named("Europe/Istanbul");
        let at = z.moment("start", "2026-05-04T14:30").unwrap();
        assert_eq!(for_graph(at), json!({ "dateTime": "2026-05-04T11:30:00", "timeZone": "UTC" }));
        assert_eq!(z.moment("start", "2026-05-04T13:30:00+02:00").unwrap(), at);
        assert_eq!(z.shown(at), "2026-05-04T14:30+03:00");
        assert_eq!(z.shown(z.moment("start", "2026-05-04").unwrap()), "2026-05-04T00:00+03:00");
        assert!(z.moment("start", "tomorrow").is_err());
        assert_eq!(z.shown(z.end("end", "2026-05-04").unwrap()), "2026-05-05T00:00+03:00", "the day named is in the stretch");
        assert_eq!(z.end("end", "2026-05-04T14:30").unwrap(), at);
        let event = json!({ "start": { "dateTime": "2026-05-04T11:30:00.0000000", "timeZone": "UTC" } });
        assert_eq!(of_event(&event, "start"), Some(at));
    }
}
