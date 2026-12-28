//! How much of a subscription's usage limits is used. Each account the server's bots run on (its own sign-in to Claude,
//! ChatGPT, Google and OpenCode, and those added beside it) has its own plan, and so has each person's OpenCode Go key;
//! the server sends one as `plan` whenever it learns more of it (a turn on that
//! account tells it, or the CLI or the provider is asked).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The `account` the plan of the bots' Antigravity (Gemini) login is sent under, beside the Claude accounts' ids. An
/// added account cannot have it: their ids are made by the server and are UUIDs.
pub const ANTIGRAVITY_PLAN: &str = "antigravity";

/// The `account` the plan of the server's own Codex (ChatGPT) sign-in is sent under.
pub const CODEX_PLAN: &str = "codex";

/// The `account` the plan of the server's own OpenCode sign-in, its Go subscription, is sent under.
pub const OPENCODE_PLAN: &str = "opencode";

/// What the provider part of the models OpenCode runs on a Go subscription is; its other models use none of it.
pub const OPENCODE_GO: &str = "opencode-go";

/// What the server's own sign-in for `engine` goes by where accounts of every engine are told apart, as for their
/// plans; `None` for an engine that has no accounts. An added account goes by its id.
pub fn own_account(engine: &str) -> Option<&'static str> {
    match engine {
        "claude" => Some(crate::DEFAULT_ACCOUNT),
        "codex" => Some(CODEX_PLAN),
        "antigravity" => Some(ANTIGRAVITY_PLAN),
        "opencode" => Some(OPENCODE_PLAN),
        _ => None,
    }
}

/// Whether a bot on `engine` can move to a backup account before its own is used up: the server weighs that account's
/// plan. Antigravity tells its limits by groups of models only, so its bots move at the limit.
pub fn moves_early(engine: &str) -> bool {
    engine != "antigravity" && own_account(engine).is_some()
}

/// What the plan of a person's OpenCode Go key is sent under starts with this, followed by the person's id: the key is
/// the person's own, so the plan is sent to them alone.
const OPENCODE_GO_PLAN: &str = "opencode-go:";

/// The `account` the plan of `person`'s OpenCode Go key is sent under.
pub fn opencode_go_plan(person: &str) -> String {
    format!("{OPENCODE_GO_PLAN}{person}")
}

/// Whose plan `account` is, when it is one person's alone; `None` for a plan of the server's.
pub fn plan_owner(account: &str) -> Option<&str> {
    account.strip_prefix(OPENCODE_GO_PLAN)
}

/// One window of the plan's limit: `five_hour`, `seven_day`, `month` (thirty days), a model's own weekly window
/// (`seven_day_opus`), or one the account names (`model:Fable`, with `label`).
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlanWindow {
    pub kind: String,
    /// The account's own name for the window, when it gives one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The share used, from 0 to 1; missing when the window's use is not told.
    #[serde(default)]
    pub used: Option<f64>,
    /// When the window starts over, in milliseconds since the epoch.
    #[serde(default)]
    pub resets_at: Option<i64>,
}

/// The plan's windows and when they were last heard.
#[derive(Serialize, Deserialize, JsonSchema, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PlanUsage {
    pub windows: Vec<PlanWindow>,
    /// When the server last heard any of them, in milliseconds since the epoch.
    pub at: i64,
    /// Why the server could not read the plan when it last asked: `slow` (no answer in time), `unreachable`, `busy`
    /// (asked too often) or `failed`. The windows are then the last ones heard, or none. Missing once it was read, and
    /// for an account that has no plan to tell, such as one on an API key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unread: Option<String>,
}

/// How a window's use reads: nearly used up, used faster than its time passes, or fine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanTone {
    Fine,
    Ahead,
    Near,
}

const HOUR_MS: i64 = 3_600_000;

impl PlanWindow {
    /// How long the window lasts: five hours, thirty days for a month, else a week.
    pub fn length_ms(&self) -> i64 {
        match self.kind.as_str() {
            "five_hour" => 5 * HOUR_MS,
            "month" => 30 * 24 * HOUR_MS,
            _ => 7 * 24 * HOUR_MS,
        }
    }

    /// The whole percent used, 0–100.
    pub fn percent(&self) -> u8 {
        (self.used.unwrap_or(0.0).clamp(0.0, 1.0) * 100.0).round() as u8
    }

    /// Whether the window has started over by `now`: what it said is no longer true.
    pub fn over(&self, now: i64) -> bool {
        self.resets_at.is_some_and(|at| at <= now)
    }

    /// How much of the window has passed at `now`, 0–1; `None` when its reset is not known.
    fn passed(&self, now: i64) -> Option<f64> {
        let left = self.resets_at? - now;
        Some((1.0 - left as f64 / self.length_ms() as f64).clamp(0.0, 1.0))
    }

    /// `Near` at 90% used and over; `Ahead` when at least half is used and faster than the window's time passes (it
    /// would run out before it starts over); else `Fine`. Early in a window any use is ahead of its time, which says
    /// nothing yet, so half is the threshold.
    pub fn tone(&self, now: i64) -> PlanTone {
        let used = self.used.unwrap_or(0.0);
        if used >= 0.9 {
            return PlanTone::Near;
        }
        match self.passed(now) {
            Some(passed) if used >= 0.5 && used > passed => PlanTone::Ahead,
            _ => PlanTone::Fine,
        }
    }
}

impl PlanUsage {
    /// The windows still running at `now` whose use is known, in the order they were heard.
    pub fn current(&self, now: i64) -> impl Iterator<Item = &PlanWindow> {
        self.windows.iter().filter(move |w| !w.over(now) && w.used.is_some())
    }

    /// The window that says how much is left: the fullest of the five-hour, weekly and monthly windows. A model's own
    /// weekly window is left out, as it holds back only the bots on that model.
    pub fn headline(&self, now: i64) -> Option<&PlanWindow> {
        self.current(now)
            .filter(|w| matches!(w.kind.as_str(), "five_hour" | "seven_day" | "month"))
            .fold(None, |best: Option<&PlanWindow>, w| match best {
                Some(b) if b.used >= w.used => Some(b),
                _ => Some(w),
            })
    }

    /// Takes the windows a newer report tells, keeping the others; `at` is when it was heard.
    pub fn take(&mut self, windows: Vec<PlanWindow>, at: i64) {
        for w in windows {
            match self.windows.iter_mut().find(|x| x.kind == w.kind) {
                Some(x) => *x = w,
                None => self.windows.push(w),
            }
        }
        self.at = at;
    }

    /// Takes the whole set of windows an account reports when it is asked (not the few a turn tells): a window it no
    /// longer reports is gone, as one with no reset time would otherwise stay with its old use for good.
    pub fn take_whole(&mut self, windows: Vec<PlanWindow>, at: i64) {
        self.windows.retain(|kept| windows.iter().any(|w| w.kind == kept.kind));
        self.take(windows, at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(kind: &str, used: f64, resets_in_h: i64) -> PlanWindow {
        PlanWindow { kind: kind.into(), label: None, used: Some(used), resets_at: Some(resets_in_h * HOUR_MS) }
    }

    #[test]
    fn the_headline_is_the_fuller_of_the_five_hour_and_weekly_windows() {
        let plan = PlanUsage { windows: vec![w("five_hour", 0.12, 2), w("seven_day", 0.64, 40), w("model:Fable", 0.99, 40)], at: 0, unread: None };
        assert_eq!(plan.headline(0).map(|w| w.kind.as_str()), Some("seven_day"));
        assert_eq!(plan.headline(0).map(PlanWindow::percent), Some(64));
    }

    #[test]
    fn a_month_counts_toward_the_headline_and_its_tone_follows_thirty_days() {
        // ChatGPT's free plan has only a thirty-day window.
        let plan = PlanUsage { windows: vec![w("month", 0.4, 24)], at: 0, unread: None };
        assert_eq!(plan.headline(0).map(|w| w.kind.as_str()), Some("month"));
        // Over half used with a day of thirty left: fine, as most of the month has gone.
        assert_eq!(w("month", 0.6, 24).tone(0), PlanTone::Fine);
        assert_eq!(w("month", 0.6, 29 * 24).tone(0), PlanTone::Ahead);
    }

    #[test]
    fn an_opencode_go_plan_belongs_to_its_person_and_the_servers_to_nobody() {
        assert_eq!(plan_owner(&opencode_go_plan("p1")), Some("p1"));
        assert_eq!(plan_owner(CODEX_PLAN), None);
        assert_eq!(plan_owner(ANTIGRAVITY_PLAN), None);
    }

    #[test]
    fn a_window_past_its_reset_says_nothing() {
        let plan = PlanUsage { windows: vec![w("five_hour", 0.8, 1), w("seven_day", 0.3, 40)], at: 0, unread: None };
        assert_eq!(plan.headline(2 * HOUR_MS).map(|w| w.kind.as_str()), Some("seven_day"));
        assert_eq!(plan.current(50 * HOUR_MS).count(), 0);
    }

    #[test]
    fn the_tone_warns_near_the_limit_and_when_used_faster_than_time_passes() {
        assert_eq!(w("five_hour", 0.95, 4).tone(0), PlanTone::Near);
        // Two thirds used with only an hour of five gone: it would run out first.
        assert_eq!(w("five_hour", 0.66, 4).tone(0), PlanTone::Ahead);
        // As much used, but most of the window has gone.
        assert_eq!(w("five_hour", 0.66, 1).tone(0), PlanTone::Fine);
        assert_eq!(w("five_hour", 0.3, 4).tone(0), PlanTone::Fine, "early use under half says nothing yet");
    }

    #[test]
    fn a_newer_report_replaces_its_windows_and_keeps_the_rest() {
        let mut plan = PlanUsage { windows: vec![w("five_hour", 0.1, 2), w("model:Fable", 0.2, 40)], at: 1, unread: None };
        plan.take(vec![w("five_hour", 0.2, 2), w("seven_day", 0.5, 40)], 5);
        assert_eq!(plan.windows.iter().map(|w| (w.kind.as_str(), w.percent())).collect::<Vec<_>>(), [("five_hour", 20), ("model:Fable", 20), ("seven_day", 50)]);
        assert_eq!(plan.at, 5);
    }

    #[test]
    fn the_whole_report_of_an_account_drops_the_windows_it_no_longer_tells() {
        let mut plan = PlanUsage { windows: vec![w("seven_day", 0.1, 40), PlanWindow { kind: "model:Claude Models".into(), label: None, used: Some(0.8), resets_at: None }], at: 1, unread: None };
        plan.take_whole(vec![w("seven_day", 0.3, 40), w("five_hour", 0.2, 2)], 5);
        assert_eq!(plan.windows.iter().map(|w| (w.kind.as_str(), w.percent())).collect::<Vec<_>>(), [("seven_day", 30), ("five_hour", 20)]);
    }
}
