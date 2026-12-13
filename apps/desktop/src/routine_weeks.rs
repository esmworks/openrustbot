//! A schedule every two, three or four weeks: how many weeks, on which days, at what time, and the week it counts
//! from. The week picker and days are the routine page's own; this writes and reads the rest.

use protocol::Schedule;
use rune::{El, TextEdit, row};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::Host;
use crate::botpage::{input, labelled};
use crate::routine::RoutinePage;
use crate::text::t;

/// How many weeks apart, as the server takes it.
pub const WEEKS: [u8; 3] = [2, 3, 4];

/// Today on this computer's calendar, `YYYY-MM-DD`: the week a new schedule counts from.
pub fn today() -> String {
    let now = rune::LocalTime::at(crate::now_ms());
    format!("{:04}-{:02}-{:02}", now.year, now.month, now.day)
}

/// `2027-01-04`: a day as the server reads it.
fn date_ok(d: &str) -> bool {
    let parts: Vec<&str> = d.split('-').collect();
    let [y, m, day] = parts[..] else { return false };
    let num = |s: &str, len: usize| (s.len() == len && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<u32>().ok()).flatten();
    matches!((num(y, 4), num(m, 2), num(day, 2)), (Some(_), Some(1..=12), Some(1..=31)))
}

/// The schedule as written, `time` already checked.
pub fn written(f: &RoutinePage, time: String) -> Result<Schedule, String> {
    if f.days.is_empty() {
        return Err(t!("routine_pick_day").into());
    }
    let from = f.weeks_from.text.trim().to_owned();
    if !date_ok(&from) {
        return Err(t!("routine_weeks_from_format").into());
    }
    let mut days = f.days.clone();
    days.sort_unstable();
    days.dedup();
    Ok(Schedule::Weeks { weeks: f.weeks, days, time, from })
}

/// How many weeks apart, and the week it counts from; the days and time come from the page's own fields.
pub fn fields(p: &Pal, f: &RoutinePage) -> El {
    let mut every = row().key("routine-weeks-every").gap(8.0);
    for n in WEEKS {
        let on = f.weeks == n;
        every = every.child(
            button(p, &format!("routine-weeks-{n}"), &t!("routine_weeks_every", weeks = n), if on { Variant::Neutral } else { Variant::Ghost }, None, !on)
                .on_press(move |s: &mut Host| s.routine_page.weeks = n),
        );
    }
    row()
        .key("routine-weeks")
        .gap(16.0)
        .items_start()
        .wrap()
        .child(labelled(p, "routine-weeks-field", t!("routine_weeks"), None).child(every))
        .child(
            labelled(p, "routine-weeks-from", t!("routine_weeks_from"), Some(t!("routine_weeks_from_hint")))
                .w(220.0)
                .child(input(p, "routine-weeks-from", t!("routine_weeks_from"), "2027-01-04", &f.weeks_from, false, |s| &mut s.routine_page.weeks_from)),
        )
}

/// A blank page's: every two weeks, counted from this week.
pub fn blank() -> (u8, TextEdit) {
    (2, TextEdit::new(&today()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_few_weeks_needs_a_day_and_the_week_it_counts_from() {
        let mut f = RoutinePage { weeks: 3, days: vec![5, 1], weeks_from: TextEdit::new(" 2027-01-04 "), ..Default::default() };
        assert_eq!(written(&f, "09:00".into()), Ok(Schedule::Weeks { weeks: 3, days: vec![1, 5], time: "09:00".into(), from: "2027-01-04".into() }));
        f.weeks_from = TextEdit::new("4 Ocak");
        assert!(written(&f, "09:00".into()).is_err());
        f.weeks_from = TextEdit::new("2027-01-04");
        f.days.clear();
        assert!(written(&f, "09:00".into()).is_err());
    }
}
