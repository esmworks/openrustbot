//! The record of who changed who may do what on the server: a bot's access and sharing, people's roles, invites
//! and limits, the server's settings and connections. A line holds who, what and when, the target's name and the
//! names of the fields that changed, never a value, message text or secret, so it can be shown to the server's
//! managers as it is. Kept ninety days, and five thousand lines at most.

use crate::App;
use protocol::{AccessChange, AccessChanges};

/// The most lines one page gives, and the most kept.
const PAGE: i64 = 50;
const KEEP: i64 = 5000;
/// How long a line is kept, however few there are: as long as what bots did (`bot_actions`).
const KEEP_MS: i64 = crate::bot_actions::KEEP_DAYS * 86_400_000;

/// Writes one line; a failure to write is logged and never stops the change.
pub async fn record(app: &App, actor: Option<&protocol::Person>, action: &str, target: &str, name: Option<&str>, fields: &[String]) {
    let fields: Vec<&String> = fields.iter().take(40).collect();
    let mut w = app.hub.writer().await;
    let result = sqlx::query("INSERT INTO access_log (at, actor, actor_name, action, target, name, fields) VALUES (?, ?, ?, ?, ?, ?, ?)")
        .bind(crate::now_ms())
        .bind(actor.map(|a| a.id.as_str()))
        .bind(actor.map(|a| a.name.as_str()))
        .bind(action)
        .bind(target)
        .bind(name)
        .bind(serde_json::to_string(&fields).unwrap_or_else(|_| "[]".into()))
        .execute(&mut *w)
        .await;
    if let Err(e) = result {
        tracing::warn!(action, "cannot write the access log: {e}");
        return;
    }
    let _ = sqlx::query("DELETE FROM access_log WHERE id <= (SELECT MAX(id) FROM access_log) - ? OR at < ?").bind(KEEP).bind(crate::now_ms() - KEEP_MS).execute(&mut *w).await;
}

/// The names of what an edit changed in a routine, a setting by its own name (`settings.model`); where the flow
/// view's boxes sit is left out, as it changes nothing the routine does.
fn routine_fields(before: &protocol::Routine, after: &protocol::Routine) -> Vec<String> {
    let (Ok(serde_json::Value::Object(b)), Ok(serde_json::Value::Object(a))) = (serde_json::to_value(before), serde_json::to_value(after)) else { return vec![] };
    let mut out = vec![];
    for key in ["name", "prompt", "schedule", "timezone", "enabled", "steps", "settings"] {
        let (was, now) = (b.get(key), a.get(key));
        if was == now {
            continue;
        }
        match (was, now) {
            (Some(serde_json::Value::Object(was)), Some(serde_json::Value::Object(now))) if key == "settings" => {
                let keys: std::collections::BTreeSet<&String> = was.keys().chain(now.keys()).collect();
                out.extend(keys.into_iter().filter(|k| was.get(*k) != now.get(*k)).map(|k| format!("settings.{k}")));
            }
            _ => out.push(key.to_owned()),
        }
    }
    out
}

/// Writes the line for a change to a routine: made, changed, paused, resumed or deleted, with the names of what an
/// edit changed; `before` is the routine before an edit. An edit that changed nothing it does writes nothing. No
/// `actor` is the server itself, as when it turns off a routine that keeps failing.
pub async fn routine(app: &App, actor: Option<&protocol::Person>, routine: &protocol::Routine, before: Option<&protocol::Routine>, deleted: bool) {
    let (action, fields) = match (before, deleted) {
        (_, true) => ("routine.deleted", vec![]),
        (None, false) => ("routine.created", vec![]),
        (Some(before), false) => {
            let mut fields = routine_fields(before, routine);
            if fields.is_empty() {
                return;
            }
            let action = match (before.enabled, routine.enabled) {
                (true, false) => "routine.paused",
                (false, true) => "routine.resumed",
                _ => "routine.changed",
            };
            if action != "routine.changed" {
                fields.retain(|f| f != "enabled");
            }
            (action, fields)
        }
    };
    record(app, actor, action, &routine.id, Some(&routine.name), &fields).await;
}

/// The person `id` as the record names them; none when they are gone.
pub async fn person(app: &App, id: &str) -> Option<protocol::Person> {
    app.hub.person(id).await.ok().flatten().map(|p| crate::api::who_is(&p))
}

/// A line as kept: id, at, actor, actor's name, action, target, name, fields.
type Row = (i64, i64, Option<String>, Option<String>, String, String, Option<String>, String);

/// Newest first, older than `before` when given.
pub async fn list(app: &App, before: Option<i64>) -> anyhow::Result<AccessChanges> {
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, at, actor, actor_name, action, target, name, fields FROM access_log WHERE id < ? ORDER BY id DESC LIMIT ?",
    )
    .bind(before.unwrap_or(i64::MAX))
    .bind(PAGE + 1)
    .fetch_all(&app.hub.read)
    .await?;
    let more = rows.len() as i64 > PAGE;
    let changes = rows
        .into_iter()
        .take(PAGE as usize)
        .map(|(id, at, actor, actor_name, action, target, name, fields)| AccessChange {
            id,
            at,
            actor,
            actor_name,
            action,
            target,
            name,
            fields: serde_json::from_str(&fields).unwrap_or_default(),
        })
        .collect();
    Ok(AccessChanges { changes, more })
}

/// The names of the fields an edit sets: the keys of its JSON that are not empty.
pub fn fields_of(edit: &impl serde::Serialize) -> Vec<String> {
    match serde_json::to_value(edit) {
        Ok(serde_json::Value::Object(map)) => map.into_iter().filter(|(_, v)| !v.is_null()).map(|(k, _)| k).collect(),
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_routines_change_is_named_by_what_changed_and_a_setting_by_its_own_name() {
        let before: protocol::Routine = serde_json::from_value(serde_json::json!({ "id": "r", "bot": "b", "chat": "c", "name": "Sabah", "prompt": "Bak",
            "schedule": { "type": "manual" }, "timezone": "UTC", "enabled": true }))
        .unwrap();
        let mut after = before.clone();
        after.prompt = "Bak iyice".into();
        after.settings.report_only = true;
        after.layout.insert("start".into(), protocol::FlowPoint { x: 1, y: 2 });
        assert_eq!(super::routine_fields(&before, &after), ["prompt", "settings.reportOnly"]);
        assert!(super::routine_fields(&before, &before).is_empty());
    }
}
