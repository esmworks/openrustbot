//! How much of an OpenCode account's Go subscription is used, asked of OpenCode itself: it renews and sends the
//! account's sign-in, which so never leaves it. Nothing is spent by asking.

use crate::agents::AgentsConfig;
use crate::plan::{PlanWindow, to_minute};
use serde_json::Value;
use std::path::Path;

/// The meters of the answer and the plan's own names for their windows: Go's rolling limit spans five hours.
const METERS: [(&str, &str); 3] = [("rolling", "five_hour"), ("weekly", "seven_day"), ("monthly", "month")];

/// The windows of the account `config` runs on. Empty when it has no Go subscription or is not signed in.
/// `server_dir` is the server's data folder.
pub async fn usage(config: &AgentsConfig, server_dir: &Path) -> anyhow::Result<Vec<PlanWindow>> {
    let out = crate::sign_in::opencode_run(config, server_dir, &["api", "GET", "/api/experimental/usage/limits", "--standalone"]).await?;
    let answer: Value = serde_json::from_str(&out).map_err(|_| anyhow::anyhow!("OpenCode did not tell its limits as JSON"))?;
    Ok(from_limits(&answer))
}

fn from_limits(answer: &Value) -> Vec<PlanWindow> {
    METERS
        .into_iter()
        .filter_map(|(meter, kind)| {
            let m = answer.pointer(&format!("/data/go/{meter}"))?;
            let used = m.get("percent")?.as_f64().filter(|p| p.is_finite())?;
            Some(PlanWindow { kind: kind.to_owned(), label: None, used: Some((used / 100.0).clamp(0.0, 1.0)), resets_at: m.get("resetsAt").and_then(Value::as_i64).map(to_minute) })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_go_meters_are_the_five_hour_weekly_and_monthly_windows() {
        let meter = |percent: f64, limited: bool| json!({ "percent": percent, "limited": limited, "resetsAt": 1_800_000_000_000_i64 });
        let answer = json!({ "location": {}, "data": { "workspace": { "id": "w" }, "go": { "rolling": meter(30.0, false), "weekly": meter(100.0, true), "monthly": meter(50.0, false) }, "budgets": [] } });
        let windows = from_limits(&answer);
        assert_eq!(windows.iter().map(|w| (w.kind.as_str(), w.used)).collect::<Vec<_>>(), [("five_hour", Some(0.3)), ("seven_day", Some(1.0)), ("month", Some(0.5))]);
        assert_eq!(windows[0].resets_at, Some(1_800_000_000_000));
    }

    #[test]
    fn an_account_without_go_or_no_account_tells_nothing() {
        // The second is what OpenCode 2.4.4 answers when it is signed in nowhere.
        assert!(from_limits(&json!({ "data": { "workspace": { "id": "w" }, "budgets": [] } })).is_empty());
        assert!(from_limits(&json!({ "location": { "directory": "/tmp" }, "data": null })).is_empty());
    }
}
