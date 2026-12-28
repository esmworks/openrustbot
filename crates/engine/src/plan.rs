//! How much of the Claude subscription's usage limits is used, as the `claude` CLI tells it.
//!
//! Two sources say it. Every turn's `rate_limit_event` line carries the five-hour and weekly windows read from the
//! API's answer, so a running chat keeps them current at no cost. Before any turn has run (a server just started)
//! the CLI is asked with a `get_usage` control request, in a process started for that alone: no message is sent, so
//! no model runs and nothing is spent. An API key has no such limits; then both say nothing. Each Claude account has
//! its own plan, so the server keeps what it hears by the account the turn or the question ran as.

use crate::ChatSetup;
use crate::claude::{Claude, ClaudeConfig};
use serde_json::{Value, json};
use std::time::Duration;

/// One window of the plan's limit: `five_hour`, `seven_day`, a model's own weekly window (`seven_day_opus`), or one
/// the account names (`model:Fable`, with `label`).
#[derive(Debug, Clone, PartialEq)]
pub struct PlanWindow {
    pub kind: String,
    /// The account's own name for the window, when it gives one.
    pub label: Option<String>,
    /// The share used, from 0 to 1; `None` when the window's use is not told.
    pub used: Option<f64>,
    /// When the window starts over, in milliseconds since the epoch.
    pub resets_at: Option<i64>,
}

/// Why an account that has a plan did not tell it, where the question itself can say; any other error says only that it
/// failed. The words are for the log, the kind for the person.
#[derive(Debug, Clone, PartialEq)]
pub enum Unread {
    /// No answer came in the time it was given.
    Slow(String),
    /// The provider could not be reached.
    Unreachable(String),
    /// The provider was asked too often.
    Busy(String),
}

impl std::fmt::Display for Unread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Unread::Slow(words) | Unread::Unreachable(words) | Unread::Busy(words)) = self;
        f.write_str(words)
    }
}

impl std::error::Error for Unread {}

/// The windows asked of the CLI, in the order they are shown.
const KINDS: [&str; 4] = ["five_hour", "seven_day", "seven_day_opus", "seven_day_sonnet"];

/// How long the CLI gets to start and answer.
const ANSWER_TIME: Duration = Duration::from_secs(20);

fn share(v: f64) -> Option<f64> {
    v.is_finite().then(|| v.clamp(0.0, 1.0))
}

/// A time to the nearest minute: the two sources tell the same reset a fraction of a second apart, and shown to the
/// minute it would read as two times.
pub(crate) fn to_minute(ms: i64) -> i64 {
    (ms + 30_000).div_euclid(60_000) * 60_000
}

/// An ISO time (`2026-12-08T16:30:00.27+00:00`) in milliseconds since the epoch.
pub fn iso_ms(v: &Value) -> Option<i64> {
    let ts: jiff::Timestamp = v.as_str()?.parse().ok()?;
    Some(to_minute(ts.as_millisecond()))
}

/// The windows of the CLI's answer to `get_usage`, whose `utilization` is a percentage. An answer of another shape
/// gives none: the CLI marks this request as one that may still change.
pub fn from_usage(answer: &Value) -> Vec<PlanWindow> {
    let Some(limits) = answer.get("rate_limits").filter(|l| l.is_object()) else { return vec![] };
    let window = |kind: String, label: Option<String>, v: &Value| PlanWindow {
        kind,
        label,
        used: v.get("utilization").and_then(Value::as_f64).and_then(|u| share(u / 100.0)),
        resets_at: v.get("resets_at").and_then(iso_ms),
    };
    let mut out: Vec<PlanWindow> =
        KINDS.iter().filter_map(|&k| limits.get(k).filter(|v| v.is_object()).map(|v| window(k.into(), None, v))).collect();
    // A model's own weekly window, named by the account; listed under `limits` with its percentage.
    for l in limits.get("limits").and_then(Value::as_array).into_iter().flatten().take(6) {
        if l.get("kind").and_then(Value::as_str) != Some("weekly_scoped") {
            continue;
        }
        let Some(name) = l.pointer("/scope/model/display_name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()) else {
            continue;
        };
        let name: String = name.chars().take(60).collect();
        out.push(PlanWindow {
            kind: format!("model:{name}"),
            used: l.get("percent").and_then(Value::as_f64).and_then(|u| share(u / 100.0)),
            resets_at: l.get("resets_at").and_then(iso_ms),
            label: Some(name),
        });
    }
    out
}

/// Whether the CLI says that the account has limits and yet gives none, which is not an account without a plan.
fn limits_missing(answer: &Value) -> bool {
    answer.get("rate_limits_available").and_then(Value::as_bool) == Some(true) && !answer.get("rate_limits").is_some_and(Value::is_object)
}

/// The windows a turn's `rate_limit_event` line tells, those whose use is known. `unifiedWindows` carries the
/// five-hour and weekly windows on every event, with `utilization` from 0 to 1 and `resetsAt` in seconds; the
/// event's own window says its use only near a limit, and is newer when it does.
pub fn from_event(info: &Value) -> Vec<PlanWindow> {
    let window = |kind: &str, v: &Value| PlanWindow {
        kind: kind.into(),
        label: None,
        used: v.get("utilization").and_then(Value::as_f64).and_then(share),
        resets_at: v.get("resetsAt").and_then(Value::as_i64).map(|s| to_minute(s * 1000)),
    };
    let mut out: Vec<PlanWindow> = vec![];
    if let Some(unified) = info.get("unifiedWindows") {
        for kind in KINDS {
            if let Some(v) = unified.get(kind).filter(|v| v.is_object()) {
                out.push(window(kind, v));
            }
        }
    }
    // `overage` is the extra spending beyond the plan, not one of its windows.
    if let Some(kind) = info.get("rateLimitType").and_then(Value::as_str).filter(|k| *k != "overage" && !k.is_empty()) {
        let own = window(kind, info);
        if own.used.is_some() {
            out.retain(|w| w.kind != kind);
            out.push(own);
        }
    }
    out.retain(|w| w.used.is_some());
    out
}

impl Claude {
    /// The plan's windows, asked of a CLI started in `scratch` for this alone and closed after, as the server's own
    /// sign-in or, given `credential`, as that account. Empty when the login is an API key or the CLI does not know
    /// the request.
    pub async fn plan_usage(config: ClaudeConfig, credential: Option<crate::Credential>, scratch: &std::path::Path) -> anyhow::Result<Vec<PlanWindow>> {
        let setup = ChatSetup {
            workdir: scratch.join("work"),
            private_dir: scratch.join("private"),
            session_id: uuid::Uuid::new_v4().to_string(),
            credential,
            ..Default::default()
        };
        let mut claude = Claude::new(ClaudeConfig { model: None, transcript: None, ..config }, setup);
        claude.open_alone()?;
        claude.send_alone(json!({
            "type": "control_request", "request_id": "usage-1",
            "request": { "subtype": "get_usage", "skip_behaviors": true }
        }));
        let answer = tokio::time::timeout(ANSWER_TIME, claude.control_answer("usage-1")).await;
        claude.close().await;
        match answer {
            Ok(Some(v)) if v.get("subtype").and_then(Value::as_str) == Some("success") => {
                let answer = v.get("response").unwrap_or(&Value::Null);
                anyhow::ensure!(!limits_missing(answer), "Claude has limits for this account but could not tell them");
                Ok(from_usage(answer))
            }
            // A CLI that does not know the request answers it with an error.
            Ok(Some(v)) => {
                let error = v.get("error").cloned().unwrap_or_default();
                tracing::debug!(%error, "Claude did not say the plan's usage");
                Ok(vec![])
            }
            Ok(None) => anyhow::bail!("Claude stopped before it said the plan's usage"),
            Err(_) => Err(Unread::Slow("Claude did not say the plan's usage in time".into()).into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usage_answer_gives_its_windows_as_shares_with_their_resets() {
        let answer = json!({
            "rate_limits_available": true,
            "rate_limits": {
                "five_hour": { "utilization": 12, "resets_at": "2026-12-08T16:30:00.272583+00:00" },
                "seven_day": { "utilization": 64, "resets_at": "2026-12-09T10:00:00+00:00" },
                "seven_day_opus": null,
                "limits": [
                    { "kind": "session", "percent": 12 },
                    { "kind": "weekly_scoped", "percent": 30, "resets_at": "2026-12-09T10:00:00+00:00",
                      "scope": { "model": { "id": null, "display_name": "Fable" } } }
                ]
            }
        });
        let w = from_usage(&answer);
        assert_eq!(w.iter().map(|w| w.kind.as_str()).collect::<Vec<_>>(), ["five_hour", "seven_day", "model:Fable"]);
        assert_eq!(w[0].used, Some(0.12));
        assert_eq!(w[0].resets_at, Some(1_796_747_400_000), "to the minute");
        assert_eq!(w[2].label.as_deref(), Some("Fable"));
        assert_eq!(w[2].used, Some(0.3));
    }

    #[test]
    fn an_answer_without_limits_gives_nothing() {
        assert!(from_usage(&json!({ "rate_limits_available": false })).is_empty());
        assert!(from_usage(&Value::Null).is_empty());
        for no_plan in [json!({ "rate_limits_available": false, "rate_limits": null }), json!({ "rate_limits_available": true, "rate_limits": {} }), Value::Null] {
            assert!(!limits_missing(&no_plan), "{no_plan}");
        }
        assert!(limits_missing(&json!({ "rate_limits_available": true, "rate_limits": null })));
    }

    #[test]
    fn a_turns_event_gives_the_unified_windows_and_its_own_when_it_says_its_use() {
        let info = json!({
            "status": "allowed_warning", "rateLimitType": "seven_day", "utilization": 0.91, "resetsAt": 1_796_810_400,
            "unifiedWindows": {
                "five_hour": { "utilization": 0.12, "resetsAt": 1_796_747_400 },
                "seven_day": { "utilization": 0.63, "resetsAt": 1_796_810_400 }
            }
        });
        let w = from_event(&info);
        assert_eq!(w.len(), 2);
        assert_eq!(w[0], PlanWindow { kind: "five_hour".into(), label: None, used: Some(0.12), resets_at: Some(1_796_747_400_000) });
        assert_eq!(w.iter().find(|w| w.kind == "seven_day").and_then(|w| w.used), Some(0.91));
    }

    #[test]
    fn an_event_without_use_or_about_overage_gives_nothing() {
        assert!(from_event(&json!({ "status": "allowed", "rateLimitType": "five_hour", "resetsAt": 1 })).is_empty());
        assert!(from_event(&json!({ "rateLimitType": "overage", "utilization": 0.5 })).is_empty());
    }
}
