//! A routine's open alerts. A routine that watches something (orders, invoices, a deadline) used to write the same
//! warnings into the chat on every run, burying them; with `routine_alerts` its run sets the routine's whole list
//! instead, at most [`MAX`], each under a key that stays the same while the matter does (an order number). An alert
//! kept under its key stays one line however many runs repeat it; one left out of the list is resolved and goes. The
//! person sees the open ones on their Today page, and is told once of a new one due within [`SOON_HOURS`]; the rest
//! wait there quietly. What a run writes here is cleaned of hidden text like anything read from outside.

use crate::App;
use crate::mcp::Caller;
use crate::mcp::Tool;
use anyhow::{Context, bail};
use serde_json::{Value, json};

pub const NAME: &str = "routine_alerts";
/// The most alerts a routine keeps open.
pub const MAX: usize = 6;
/// A new alert due within this many hours is told to the person at once.
pub const SOON_HOURS: i64 = 36;
const KEY_MAX: usize = 80;
const TITLE_MAX: usize = 140;
const DETAIL_MAX: usize = 400;

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Only in a routine's run: set the routine's open alerts, at most 6, instead of writing the same \
                      warnings into the chat each run. Give the whole list each time; an alert left out is resolved. \
                      Keep an alert's key the same while the matter is (an order or invoice number), so it stays one \
                      line. The person sees the open alerts on their Today page and is told once of a new one due \
                      within 36 hours. An empty list resolves them all.",
        input_schema: json!({
            "type": "object",
            "properties": {
                "alerts": {
                    "type": "array",
                    "maxItems": MAX,
                    "items": {
                        "type": "object",
                        "properties": {
                            "key": { "type": "string", "description": "What the alert is about, the same each run." },
                            "title": { "type": "string", "description": "One line." },
                            "detail": { "type": "string" },
                            "due": { "type": "string", "description": "When it is due: an ISO date or date and time." }
                        },
                        "required": ["key", "title"]
                    }
                }
            },
            "required": ["alerts"]
        }),
    }
}

/// One alert as the run gave it, cleaned and cut.
struct Given {
    key: String,
    title: String,
    detail: Option<String>,
    due: Option<i64>,
}

fn text(v: &Value, field: &str, max: usize) -> Option<String> {
    let s = v.get(field)?.as_str()?;
    let s = engine::unseen::clean(s).replace(['\r', '\n'], " ");
    let s: String = s.trim().chars().take(max).collect();
    (!s.is_empty()).then_some(s)
}

/// The run's list; a due time without an offset is read in the routine's `tz`.
fn given(args: &Value, now: i64, tz: &jiff::tz::TimeZone) -> anyhow::Result<Vec<Given>> {
    let list = args.get("alerts").and_then(Value::as_array).context("alerts is a list")?;
    if list.len() > MAX {
        bail!("A routine keeps at most {MAX} alerts; keep the ones that matter most.");
    }
    let mut out: Vec<Given> = Vec::new();
    for a in list {
        let key = text(a, "key", KEY_MAX).context("each alert needs a key")?;
        let title = text(a, "title", TITLE_MAX).context("each alert needs a title")?;
        if out.iter().any(|g| g.key == key) {
            bail!("two alerts have the key {key:?}; one key is one matter");
        }
        let due = match a.get("due").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
            Some(s) => Some(crate::followups::parse_when(s, now, tz).map_err(|e| anyhow::anyhow!("due: {e}"))?),
            None => None,
        };
        out.push(Given { key, title, detail: text(a, "detail", DETAIL_MAX), due });
    }
    Ok(out)
}

/// `routine_alerts`: replaces the list of the routine whose run this turn answers.
pub async fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let Some(run) = crate::routine_tools::answering_run(app, caller).await? else {
        bail!("You are not answering a routine's run here; routine_alerts is for routines. Say it in your answer instead.");
    };
    let (routine, owner, name, zone): (String, String, String, String) =
        sqlx::query_as("SELECT r.id, r.owner, r.name, r.timezone FROM routine_runs x JOIN routines r ON r.id = x.routine WHERE x.id = ?").bind(&run).fetch_one(&app.hub.read).await?;
    let now = crate::now_ms();
    let alerts = given(args, now, &jiff::tz::TimeZone::get(&zone).unwrap_or(jiff::tz::TimeZone::UTC))?;
    let before: Vec<(String,)> = sqlx::query_as("SELECT key FROM routine_alerts WHERE routine = ?").bind(&routine).fetch_all(&app.hub.read).await?;
    let mut w = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *w).await?;
    let keys: Vec<&str> = alerts.iter().map(|a| a.key.as_str()).collect();
    let mut resolved = 0;
    for (key,) in &before {
        if !keys.contains(&key.as_str()) {
            sqlx::query("DELETE FROM routine_alerts WHERE routine = ? AND key = ?").bind(&routine).bind(key).execute(&mut *tx).await?;
            resolved += 1;
        }
    }
    let mut tell = Vec::new();
    for a in &alerts {
        sqlx::query(
            "INSERT INTO routine_alerts (routine, key, title, detail, due, first_at, updated_at, told) VALUES (?, ?, ?, ?, ?, ?, ?, 0)
             ON CONFLICT(routine, key) DO UPDATE SET title = excluded.title, detail = excluded.detail, due = excluded.due, updated_at = excluded.updated_at",
        )
        .bind(&routine)
        .bind(&a.key)
        .bind(&a.title)
        .bind(&a.detail)
        .bind(a.due)
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        // Told once per key, when it is first due soon: a later run that moves the date up tells it then.
        let soon = a.due.is_some_and(|d| d <= now + SOON_HOURS * 3_600_000);
        if soon {
            let first = sqlx::query("UPDATE routine_alerts SET told = 1 WHERE routine = ? AND key = ? AND told = 0").bind(&routine).bind(&a.key).execute(&mut *tx).await?;
            if first.rows_affected() > 0 {
                tell.push(a);
            }
        }
    }
    tx.commit().await?;
    drop(w);
    for a in &tell {
        crate::push::needs_you(app, &owner, &format!("{name}: {}", a.title), a.detail.as_deref().unwrap_or_default()).await;
    }
    Ok(format!(
        "The routine has {} open alert(s){}{}. They show on the person's Today page; do not write them into the chat as well.",
        alerts.len(),
        if resolved > 0 { format!(", {resolved} resolved") } else { String::new() },
        if tell.is_empty() { String::new() } else { format!(", {} told to the person now as due soon", tell.len()) },
    ))
}

/// A row of `routine_alerts` with its routine's name, as `open` reads it.
type AlertRow = (String, String, String, String, Option<String>, Option<i64>, i64, i64);

/// The open alerts of the person's routines that are on, the soonest due first, then the newest: one switched off has
/// no run left to resolve them, so they would stay on the Today page for good.
pub async fn open(app: &App, person: &str) -> anyhow::Result<Vec<protocol::RoutineAlert>> {
    let rows: Vec<AlertRow> = sqlx::query_as(
        "SELECT a.routine, r.name, a.key, a.title, a.detail, a.due, a.first_at, a.updated_at
           FROM routine_alerts a JOIN routines r ON r.id = a.routine
          WHERE r.owner = ? AND r.enabled = 1 ORDER BY a.due IS NULL, a.due, a.updated_at DESC",
    )
    .bind(person)
    .fetch_all(&app.hub.read)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(routine, routine_name, key, title, detail, due, since, updated_at)| protocol::RoutineAlert { routine, routine_name, key, title, detail, due, since, updated_at })
        .collect())
}

/// Resolves all of a routine's alerts: it switched itself off as its work is done.
pub(crate) async fn resolve_all(app: &App, routine: &str) -> anyhow::Result<()> {
    sqlx::query("DELETE FROM routine_alerts WHERE routine = ?").bind(routine).execute(&mut *app.hub.writer().await).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_text_and_lines_are_cleaned_and_keys_are_one_matter_each() {
        let utc = jiff::tz::TimeZone::UTC;
        let got = given(&json!({ "alerts": [{ "key": "PO-1", "title": "Late\u{200b}\norder", "due": "2026-12-20T10:00:00Z" }] }), 0, &utc).unwrap();
        assert_eq!((got[0].title.as_str(), got[0].due), ("Late order", Some(1_797_760_800_000)));
        assert!(given(&json!({ "alerts": [{ "key": "a", "title": "x" }, { "key": "a", "title": "y" }] }), 0, &utc).is_err());
        let seven: Vec<Value> = (0..7).map(|i| json!({ "key": i.to_string(), "title": "t" })).collect();
        assert!(given(&json!({ "alerts": seven }), 0, &utc).is_err());
        assert!(given(&json!({ "alerts": [{ "key": "a", "title": "x", "due": "sometime" }] }), 0, &utc).is_err());
    }
}
