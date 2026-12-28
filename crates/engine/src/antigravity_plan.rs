//! How much of the Antigravity (Gemini) subscription's limits is used, as `antigravity -p /usage` tells it.
//!
//! The CLI answers `/usage` in print mode without a turn: no model runs and nothing is spent. Print mode has no flag
//! for its folders and always uses `~/.gemini/antigravity-cli`, which on a person's own computer belongs to their own
//! Antigravity CLI. So it is started in a scratch home that holds only a copy of the bots' login. Everything it writes
//! (its logs, its database) lands there and goes with the scratch home; the bots' own folder is only read.
//! A refreshed token stays in the copy too, which is enough, as the bots' agent refreshes its own.

use crate::plan::PlanWindow;
use serde_json::Value;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

/// How long the CLI gets to start and answer. Without a login it waits for one forever, so it is ended then.
const ANSWER_TIME: Duration = Duration::from_secs(30);

/// At most this many groups and buckets are read, so an answer of an unexpected size cannot flood the apps.
const MOST: usize = 6;

/// The windows of the bots' Antigravity login, asked of the CLI at `bin` in `scratch`, which it may fill and the
/// caller removes. Empty when the CLI answers with a shape this does not know.
pub async fn usage(bin: &Path, home: &Path, scratch: &Path) -> anyhow::Result<Vec<PlanWindow>> {
    let login = crate::sign_in::antigravity_login(home);
    anyhow::ensure!(login.is_file(), "Antigravity is not signed in");
    let folder = scratch.join(".gemini").join("antigravity-cli");
    tokio::fs::create_dir_all(&folder).await?;
    tokio::fs::copy(&login, folder.join("antigravity-oauth-token")).await?;

    let mut cmd = crate::platform::command(bin);
    cmd.env_clear();
    for key in crate::PASSED_ENV {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    cmd.envs(crate::sign_in::ANTIGRAVITY_ENV.iter().copied())
        .env("HOME", scratch)
        .env("USERPROFILE", scratch)
        .args(["-p", "/usage", "--output-format", "json"])
        .current_dir(scratch)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let out = tokio::time::timeout(ANSWER_TIME, cmd.output())
        .await
        .map_err(|_| crate::plan::Unread::Slow("Antigravity did not tell its usage in time".into()))?
        .map_err(|e| crate::cannot_start(bin, e))?;
    let answer: Value = serde_json::from_slice(&out.stdout).map_err(|_| anyhow::anyhow!("Antigravity did not answer /usage with JSON"))?;
    Ok(from_usage(&answer))
}

/// The windows of the CLI's JSON answer to `/usage`: under `command.data`, groups of models that share a limit, each
/// with its buckets (`window`, `remaining_fraction`, `reset_time`).
///
/// The first group's buckets take the plan's own kinds (`seven_day` for a weekly one), so they are the ones the
/// header's ring follows. Another group holds back only the bots on its models, as a Claude model's own weekly
/// window does, so it is named by the group (`model:<group>`) and shown only in the list.
pub fn from_usage(answer: &Value) -> Vec<PlanWindow> {
    let Some(groups) = answer.pointer("/command/data/groups").and_then(Value::as_array) else { return vec![] };
    let mut out = vec![];
    for (at, group) in groups.iter().take(MOST).enumerate() {
        let name: String = group.get("name").and_then(Value::as_str).map(str::trim).unwrap_or_default().chars().take(60).collect();
        let buckets: Vec<&Value> = group.get("buckets").and_then(Value::as_array).into_iter().flatten().take(MOST).collect();
        for bucket in &buckets {
            let window = bucket.get("window").and_then(Value::as_str).unwrap_or_default();
            let kind = match (at, plan_kind(window)) {
                (0, Some(kind)) => kind.to_owned(),
                _ if buckets.len() == 1 && !name.is_empty() => format!("model:{name}"),
                _ => format!("model:{name}:{window}"),
            };
            // A window the plan has no name for is shown under its group's.
            let label = (kind.starts_with("model:") && !name.is_empty()).then(|| name.clone());
            out.push(PlanWindow {
                kind,
                label,
                // A bucket that does not say what is left is not taken for an empty one.
                used: bucket.get("remaining_fraction").and_then(Value::as_f64).filter(|f| f.is_finite()).map(|f| (1.0 - f).clamp(0.0, 1.0)),
                resets_at: bucket.get("reset_time").and_then(crate::plan::iso_ms),
            });
        }
    }
    out.dedup_by(|a, b| a.kind == b.kind);
    out
}

/// The plan's kind for one of Antigravity's windows, when it has one.
fn plan_kind(window: &str) -> Option<&'static str> {
    match window {
        "weekly" | "week" | "seven_day" => Some("seven_day"),
        "five_hour" | "5h" => Some("five_hour"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The answer of Antigravity 1.5.4 on a server, as it came.
    fn answer() -> Value {
        json!({
            "conversation_id": "", "status": "SUCCESS",
            "response": "Gemini Models\tWeekly Limit Remaining\t98%\t2026-12-19T11:19:08Z\n",
            "num_turns": 0,
            "command": { "name": "usage", "data": {
                "description": "Within each group, models share a weekly limit.",
                "groups": [{
                    "name": "Gemini Models",
                    "description": "Models within this group: Gemini 4 Hydrogen",
                    "buckets": [{
                        "id": "gemini-weekly", "name": "Weekly Limit Remaining", "window": "weekly",
                        "remaining_fraction": 0.9759960174560547, "reset_time": "2026-12-19T11:19:08Z"
                    }]
                }]
            }}
        })
    }

    #[test]
    fn a_weekly_bucket_is_the_plans_weekly_window() {
        let windows = from_usage(&answer());
        assert_eq!(windows.len(), 1);
        let w = &windows[0];
        assert_eq!(w.kind, "seven_day");
        assert_eq!(w.label, None);
        assert!((w.used.unwrap() - 0.024).abs() < 0.001, "{:?}", w.used);
        assert_eq!(w.resets_at, Some(crate::plan::iso_ms(&json!("2026-12-19T11:19:08Z")).unwrap()));
    }

    #[test]
    fn another_group_is_named_by_its_models() {
        let mut a = answer();
        let groups = a.pointer_mut("/command/data/groups").unwrap().as_array_mut().unwrap();
        groups.push(json!({ "name": "Claude Models", "buckets": [{ "window": "weekly", "remaining_fraction": 0.5 }] }));
        let windows = from_usage(&a);
        assert_eq!(windows.iter().map(|w| w.kind.as_str()).collect::<Vec<_>>(), ["seven_day", "model:Claude Models"]);
        assert_eq!(windows[1].label.as_deref(), Some("Claude Models"));
        assert_eq!(windows[1].used, Some(0.5));
        assert_eq!(windows[1].resets_at, None);
    }

    #[test]
    fn a_bucket_that_does_not_say_what_is_left_tells_no_use() {
        let mut a = answer();
        a.pointer_mut("/command/data/groups/0/buckets/0").unwrap().as_object_mut().unwrap().remove("remaining_fraction");
        assert_eq!(from_usage(&a)[0].used, None);
    }

    #[test]
    fn an_answer_of_another_shape_tells_nothing() {
        assert!(from_usage(&json!({ "status": "SUCCESS", "response": "Gemini Models\t98%" })).is_empty());
        assert!(from_usage(&json!("Authentication required")).is_empty());
    }
}
