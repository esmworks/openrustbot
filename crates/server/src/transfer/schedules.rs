//! A transfer's schedules as this server's. One that cannot be kept to the minute is not brought near it: the routine
//! comes in without a schedule, and the report says so.

use protocol::Schedule;
use serde_json::Value;

pub fn schedule(v: &Value) -> Schedule {
    let found = read(v).unwrap_or(Schedule::Unknown);
    if crate::schedule::check(&found).is_err() { Schedule::Unknown } else { found }
}

fn read(v: &Value) -> Option<Schedule> {
    let small = |k: &str| v.get(k).and_then(Value::as_u64).and_then(|n| u8::try_from(n).ok());
    let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    Some(match v.get("kind")?.as_str()? {
        "hourly" => Schedule::Hourly { minute: small("minute")? },
        "daily" => Schedule::Daily { time: text("time")? },
        "weekdays" => Schedule::Weekdays { time: text("time")? },
        "weekly" => Schedule::Weekly { days: vec![small("weekday")?], time: text("time")? },
        "monthly" => Schedule::Monthly { day: small("day")?, time: text("time")? },
        "interval" => {
            let unit = match v.get("unit")?.as_str()? {
                "minutes" => 1,
                "hours" => 60,
                "days" => 24 * 60,
                _ => return None,
            };
            let minutes = u32::try_from(v.get("amount")?.as_u64()?).ok()?.checked_mul(unit)?;
            Schedule::Interval { minutes, days: None, from: None, to: None }
        }
        "advanced" => Schedule::Cron { expr: cron(v)? },
        "custom" => Schedule::Cron { expr: text("expression")?.trim().to_owned() },
        "once" => Schedule::Once { at: format!("{}T{}", text("date")?, text("time")?) },
        _ => return None,
    })
}

/// Months, days and a time chosen one by one, as the five fields that say the same.
fn cron(v: &Value) -> Option<String> {
    let list = |v: &Value, k: &str| -> Option<String> {
        let mut all = v.get(k)?.as_array()?.iter().map(Value::as_u64).collect::<Option<Vec<_>>>()?;
        all.sort_unstable();
        all.dedup();
        (!all.is_empty()).then(|| all.iter().map(u64::to_string).collect::<Vec<_>>().join(","))
    };
    let months = list(v, "months")?;
    let months = if months == "1,2,3,4,5,6,7,8,9,10,11,12" { "*".to_owned() } else { months };
    let days = v.get("days")?;
    let (of_month, of_week) = match days.get("kind")?.as_str()? {
        "every-day" => ("*".to_owned(), "*".to_owned()),
        "days-of-week" => ("*".to_owned(), list(days, "days")?),
        "days-of-month" => (list(days, "days")?, "*".to_owned()),
        _ => return None,
    };
    let time = v.get("time")?;
    let (minute, hour) = match time.get("kind")?.as_str()? {
        "at-time" => {
            let (h, m) = time.get("time")?.as_str()?.split_once(':')?;
            (m.parse::<u8>().ok()?.to_string(), h.parse::<u8>().ok()?.to_string())
        }
        "every" => {
            let amount = time.get("amount")?.as_u64()?;
            let (every, whole) = match time.get("unit")?.as_str()? {
                "minutes" => (amount, 60),
                "hours" => (amount.checked_mul(60)?, 24 * 60),
                _ => return None,
            };
            // A step that does not divide the hour or the day would start anew at each, and run at other times.
            match every {
                0 => return None,
                n if n < 60 && 60 % n == 0 => (format!("*/{n}"), "*".to_owned()),
                60 => ("0".to_owned(), "*".to_owned()),
                n if whole == 24 * 60 && n < whole && whole % n == 0 => ("0".to_owned(), format!("*/{}", n / 60)),
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(format!("{minute} {hour} {of_month} {months} {of_week}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_kind_of_schedule_keeps_its_times() {
        let cases = [
            (json!({ "kind": "hourly", "minute": 5 }), Schedule::Hourly { minute: 5 }),
            (json!({ "kind": "weekly", "weekday": 0, "time": "08:30" }), Schedule::Weekly { days: vec![0], time: "08:30".into() }),
            (json!({ "kind": "interval", "amount": 2, "unit": "hours", "anchorAt": "2026-01-01T00:00:00Z" }), Schedule::Interval { minutes: 120, days: None, from: None, to: None }),
            (json!({ "kind": "custom", "expression": "0 9 * * 1-5" }), Schedule::Cron { expr: "0 9 * * 1-5".into() }),
            (
                json!({ "kind": "advanced", "months": [3, 1], "days": { "kind": "days-of-week", "days": [5, 1] }, "time": { "kind": "at-time", "time": "09:05" } }),
                Schedule::Cron { expr: "5 9 * 1,3 1,5".into() },
            ),
            (
                json!({ "kind": "advanced", "months": [1,2,3,4,5,6,7,8,9,10,11,12], "days": { "kind": "every-day" }, "time": { "kind": "every", "amount": 15, "unit": "minutes" } }),
                Schedule::Cron { expr: "*/15 * * * *".into() },
            ),
            (json!({ "kind": "once", "date": "2030-01-31", "time": "09:00" }), Schedule::Once { at: "2030-01-31T09:00".into() }),
        ];
        for (given, wanted) in cases {
            assert_eq!(schedule(&given), wanted, "{given}");
        }
    }

    #[test]
    fn a_schedule_that_cannot_be_kept_is_left_unset() {
        let every = |amount: u64, unit: &str| json!({ "kind": "advanced", "months": [1], "days": { "kind": "every-day" }, "time": { "kind": "every", "amount": amount, "unit": unit } });
        for given in [
            json!({ "kind": "interval", "amount": 3, "unit": "minutes", "anchorAt": "2026-01-01T00:00:00Z" }),
            every(7, "minutes"),
            every(5, "hours"),
            json!({ "kind": "custom", "expression": "her sabah" }),
            json!({ "kind": "lunar" }),
            Value::Null,
        ] {
            assert_eq!(schedule(&given), Schedule::Unknown, "{given}");
        }
    }
}
