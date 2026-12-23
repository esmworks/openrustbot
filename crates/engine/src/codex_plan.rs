//! How much of the ChatGPT plan's Codex limits is used, as `codex app-server` tells it.
//!
//! Two sources say it, as for Claude. A running turn's `account/rateLimits/updated` notifications carry the limits as
//! they change, a part at a time. Before any turn has run the app-server is asked with `account/rateLimits/read`, by a
//! process started for that alone with no thread, so no model runs and nothing is spent.
//!
//! A limit has up to two windows, `primary` and `secondary`, whose lengths differ by plan (the free plan has one of
//! thirty days), so each is named by its length, not its place. A limit other than `codex` holds back only the
//! models it is for, so it is named by the limit (`model:<name>`) and shown only in the list.

use crate::codex::CodexConfig;
use crate::plan::{PlanWindow, to_minute};
use serde_json::Value;
use std::path::Path;

/// At most this many other limits are read, so an answer of an unexpected size cannot flood the apps.
const MOST: usize = 6;

/// The plan's kind for a window `minutes` long, a little either way (a month of 28 to 31 days); `None` for a length
/// the apps cannot name.
fn kind_of(minutes: i64) -> Option<&'static str> {
    match minutes {
        270..=330 => Some("five_hour"),
        9_000..=11_000 => Some("seven_day"),
        39_000..=46_000 => Some("month"),
        _ => None,
    }
}

/// One window of a limit: its share used and when it starts over (Codex tells seconds).
fn window(v: &Value) -> Option<(i64, f64, Option<i64>)> {
    let minutes = v.get("windowDurationMins")?.as_i64()?;
    let used = v.get("usedPercent")?.as_f64().filter(|u| u.is_finite())?;
    let resets_at = v.get("resetsAt").and_then(Value::as_i64).map(|s| to_minute(s * 1000));
    Some((minutes, (used / 100.0).clamp(0.0, 1.0), resets_at))
}

/// The windows of one limit's snapshot (`RateLimitSnapshot`). A window it does not carry is not told, so the one
/// last heard stands.
pub fn from_snapshot(snapshot: &Value) -> Vec<PlanWindow> {
    let windows = ["primary", "secondary"].into_iter().filter_map(|slot| window(snapshot.get(slot)?));
    let limit = snapshot.get("limitId").and_then(Value::as_str).filter(|id| !id.is_empty() && *id != "codex");
    match limit {
        None => windows
            .filter_map(|(minutes, used, resets_at)| Some(PlanWindow { kind: kind_of(minutes)?.to_owned(), label: None, used: Some(used), resets_at }))
            .collect(),
        // Another limit is one line in the list: its fuller window.
        Some(id) => {
            let name = snapshot.get("limitName").and_then(Value::as_str).filter(|n| !n.trim().is_empty()).unwrap_or(id).trim().to_owned();
            windows
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(_, used, resets_at)| PlanWindow { kind: format!("model:{name}"), label: Some(name), used: Some(used), resets_at })
                .into_iter()
                .collect()
        }
    }
}

/// The windows of the answer to `account/rateLimits/read`: the `codex` limit's, then the others'.
pub fn from_read(answer: &Value) -> Vec<PlanWindow> {
    let mut out = from_snapshot(answer.get("rateLimits").unwrap_or(&Value::Null));
    if let Some(others) = answer.get("rateLimitsByLimitId").and_then(Value::as_object) {
        out.extend(others.iter().filter(|(id, _)| id.as_str() != "codex").take(MOST).flat_map(|(_, s)| from_snapshot(s)));
    }
    out
}

/// Whether Codex is signed in with an account that has a plan: one with an OpenAI key keeps no tokens beside it.
pub fn has_plan(config: &CodexConfig) -> bool {
    let login = std::fs::read(crate::sign_in::codex_login(&config.login_home())).ok();
    login.and_then(|text| serde_json::from_slice::<Value>(&text).ok()).is_some_and(|login| login.get("tokens").is_some_and(|t| !t.is_null()))
}

/// The login's windows, asked of Codex in `scratch`, which the caller removes. Empty without a login: an OpenAI key
/// alone has no plan.
pub async fn usage(config: &CodexConfig, scratch: &Path) -> anyhow::Result<Vec<PlanWindow>> {
    if !config.login_home().join("auth.json").is_file() {
        return Ok(vec![]);
    }
    let answer = crate::codex::ask_once(config, scratch, "account/rateLimits/read", Value::Null, "tell its limits").await?;
    Ok(from_read(&answer))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_login_with_an_account_has_a_plan() {
        let dir = tempfile::tempdir().unwrap();
        let config = CodexConfig { login_home: Some(dir.path().to_owned()), ..Default::default() };
        assert!(!has_plan(&config), "not signed in");
        for (login, has) in [(r#"{"OPENAI_API_KEY":null,"tokens":{"access_token":"a"}}"#, true), (r#"{"OPENAI_API_KEY":"k","tokens":null}"#, false), (r#"{"OPENAI_API_KEY":"k"}"#, false)] {
            std::fs::write(dir.path().join("auth.json"), login).unwrap();
            assert_eq!(has_plan(&config), has, "{login}");
        }
    }

    #[test]
    fn the_free_plans_one_window_is_a_month_and_its_reset_is_read_in_seconds() {
        // As Codex 0.174 answers for a free ChatGPT plan.
        let answer = json!({
            "rateLimits": { "limitId": "codex", "limitName": null, "primary": { "usedPercent": 12, "windowDurationMins": 43200, "resetsAt": 1_799_677_468 },
                "secondary": null, "planType": "free" },
            "rateLimitsByLimitId": { "codex": { "limitId": "codex", "primary": { "usedPercent": 12, "windowDurationMins": 43200, "resetsAt": 1_799_677_468 } } }
        });
        let windows = from_read(&answer);
        assert_eq!(windows.len(), 1, "the codex limit is read once: {windows:?}");
        assert_eq!((windows[0].kind.as_str(), windows[0].used), ("month", Some(0.12)));
        assert_eq!(windows[0].resets_at, Some(to_minute(1_799_677_468_000)));
    }

    #[test]
    fn windows_are_named_by_their_length_not_their_place() {
        let s = json!({ "limitId": "codex", "primary": { "usedPercent": 40, "windowDurationMins": 10080 }, "secondary": { "usedPercent": 70, "windowDurationMins": 300 } });
        let kinds: Vec<_> = from_snapshot(&s).into_iter().map(|w| w.kind).collect();
        assert_eq!(kinds, ["seven_day", "five_hour"]);
        assert!(from_snapshot(&json!({ "primary": { "usedPercent": 5, "windowDurationMins": 77 } })).is_empty(), "a length with no name is left out");
        assert_eq!(kind_of(299), Some("five_hour"));
        assert_eq!(kind_of(31 * 24 * 60), Some("month"), "a month of thirty-one days");
        assert_eq!(kind_of(24 * 60), None, "a day is none of them");
    }

    #[test]
    fn a_sparse_update_tells_only_what_it_carries_and_another_limit_is_one_named_line() {
        assert!(from_snapshot(&json!({ "primary": null, "secondary": null })).is_empty());
        let other = json!({ "limitId": "gpt-5.5-pro", "limitName": "GPT-5.5 Pro", "primary": { "usedPercent": 30, "windowDurationMins": 300 },
            "secondary": { "usedPercent": 80, "windowDurationMins": 10080 } });
        let w = from_snapshot(&other);
        assert_eq!((w[0].kind.as_str(), w[0].label.as_deref(), w[0].used), ("model:GPT-5.5 Pro", Some("GPT-5.5 Pro"), Some(0.8)));
    }
}
