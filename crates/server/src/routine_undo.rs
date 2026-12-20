//! What a bot did to routines in a chat, so rewinding the chat takes it back with the bot's files. Each routine the
//! bot makes, changes or deletes there is kept with how it was before; rewinding to a message undoes, newest first,
//! what was done from that message on: a routine made is deleted, a changed one gets back what it was, and a
//! deleted one is made again (with a new id and no web address, as an address is a secret given out once).
//! Each routine is taken back once, to how it was at that message, which its oldest change from then on tells: one
//! the bot made and deleted again is not made again, and one it changed and then deleted comes back as it was before
//! the change.
//! What the person changed since by hand is not looked at: the rewind is theirs to ask for.

use protocol::{EditRoutine, NewRoutine, Routine, RoutineChange};

use crate::App;

/// How long what a bot did to a routine is kept for a rewind, as long as a turn's files.
const KEEP_MS: i64 = 30 * 86_400_000;

/// Keeps what the bot of `chat` did to a routine: `before` is the routine as it was, none for one it made.
pub async fn keep(app: &App, chat: &str, owner: &str, routine: &str, change: RoutineChange, before: Option<&Routine>) {
    let kind = match change {
        RoutineChange::Created => "created",
        RoutineChange::Updated => "changed",
        _ => "deleted",
    };
    let result: anyhow::Result<()> = async {
        let before = before.map(serde_json::to_string).transpose()?;
        let now = crate::now_ms();
        let mut w = app.hub.writer().await;
        sqlx::query("INSERT INTO routine_turn_changes (chat, at, owner, routine, kind, before) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(chat)
            .bind(now)
            .bind(owner)
            .bind(routine)
            .bind(kind)
            .bind(before)
            .execute(&mut *w)
            .await?;
        sqlx::query("DELETE FROM routine_turn_changes WHERE at < ?").bind(now - KEEP_MS).execute(&mut *w).await?;
        Ok(())
    }
    .await;
    if let Err(e) = result {
        tracing::warn!(chat, routine, "cannot keep what a bot did to a routine: {e:#}");
    }
}

/// Undoes, newest first, what bots did to routines in `chat` from `since` on, and says what became of each.
pub async fn rewind(app: &App, chat: &str, since: i64) -> Vec<protocol::RewoundRoutine> {
    let rows: Vec<(i64, String, String, String, Option<String>)> =
        match sqlx::query_as("SELECT id, owner, routine, kind, before FROM routine_turn_changes WHERE chat = ? AND at >= ? ORDER BY id DESC")
            .bind(chat)
            .bind(since)
            .fetch_all(&app.hub.read)
            .await
        {
            Ok(rows) => rows,
            Err(e) => {
                tracing::warn!(chat, "cannot read what bots did to routines: {e:#}");
                return vec![];
            }
        };
    let mut said = Vec::new();
    for change in by_routine(rows) {
        let before: Option<Routine> = change.before.and_then(|b| serde_json::from_str(&b).ok());
        let person = crate::access_log::person(app, &change.owner).await;
        let (name, how) = match undo(app, &change.owner, &change.routine, change.kind, before.as_ref(), person.as_ref()).await {
            Ok(done) => done,
            Err(e) => {
                tracing::warn!(routine = change.routine, "cannot undo what a bot did to a routine: {e:#}");
                (before.map(|b| b.name).unwrap_or_default(), "kept".to_owned())
            }
        };
        if !name.is_empty() {
            said.push(protocol::RewoundRoutine { name, how });
        }
        for id in change.rows {
            let _ = sqlx::query("DELETE FROM routine_turn_changes WHERE id = ?").bind(id).execute(&mut *app.hub.writer().await).await;
        }
    }
    said
}

/// What to take back of one routine: how it was at the rewind's message, and its rows.
#[derive(Debug, PartialEq)]
struct Change {
    owner: String,
    routine: String,
    /// `created` when it did not exist then, `deleted` when it did and is gone since, `changed` otherwise.
    kind: &'static str,
    before: Option<String>,
    rows: Vec<i64>,
}

/// The rows, newest first, as one change a routine, the routine changed last first. The oldest row tells how it was:
/// made then, or its `before`; any row deleting it tells it is gone.
fn by_routine(rows: Vec<(i64, String, String, String, Option<String>)>) -> Vec<Change> {
    let mut out: Vec<Change> = Vec::new();
    for (id, owner, routine, kind, before) in rows {
        let at = match out.iter().position(|c| c.routine == routine) {
            Some(at) => at,
            None => {
                out.push(Change { owner: owner.clone(), routine: routine.clone(), kind: "changed", before: None, rows: vec![] });
                out.len() - 1
            }
        };
        let Some(c) = out.get_mut(at) else { continue };
        let gone = c.kind == "deleted" || kind == "deleted";
        c.rows.push(id);
        c.owner = owner;
        c.before = before;
        c.kind = match kind.as_str() {
            "created" => "created",
            _ if gone => "deleted",
            _ => "changed",
        };
    }
    out
}

/// Takes back one change, written in the record of changes as the person's, who rewound the chat.
async fn undo(app: &App, owner: &str, id: &str, kind: &'static str, before: Option<&Routine>, person: Option<&protocol::Person>) -> anyhow::Result<(String, String)> {
    let now = crate::routines::get(app, id).await?.map(|(_, r)| r);
    match (kind, now, before) {
        ("created", Some(made), _) => {
            crate::routines::delete(app, owner, id).await?;
            crate::access_log::routine(app, person, &made, None, true).await;
            Ok((made.name, "removed".into()))
        }
        ("changed", Some(now), Some(b)) => {
            let back = EditRoutine {
                name: Some(b.name.clone()),
                prompt: Some(b.prompt.clone()),
                schedule: Some(b.schedule.clone()),
                timezone: Some(b.timezone.clone()),
                enabled: Some(b.enabled),
                steps: Some(b.steps.clone()),
                settings: Some(b.settings.clone()),
                layout: Some(b.layout.clone()),
                notes: Some(b.notes.clone()),
            };
            let was = now.clone();
            let back = crate::routines::edit(app, owner, now, &back).await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
            crate::access_log::routine(app, person, &back, Some(&was), false).await;
            Ok((back.name, "restored".into()))
        }
        ("deleted", None, Some(b)) => {
            let Some((_, bot)) = app.hub.bot(&b.bot).await? else { return Ok((b.name.clone(), "kept".into())) };
            let new = NewRoutine {
                name: b.name.clone(),
                prompt: b.prompt.clone(),
                schedule: b.schedule.clone(),
                timezone: b.timezone.clone(),
                enabled: Some(b.enabled),
                steps: Some(b.steps.clone()),
                settings: Some(b.settings.clone()),
                layout: Some(b.layout.clone()),
                notes: Some(b.notes.clone()),
            };
            let made = crate::routines::create(app, owner, &bot, &new).await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
            crate::access_log::routine(app, person, &made, None, false).await;
            Ok((made.name, "restored".into()))
        }
        // Gone since, or made again since: nothing to take back.
        (_, now, before) => Ok((now.map(|r| r.name).or(before.map(|b| b.name.clone())).unwrap_or_default(), "kept".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: i64, routine: &str, kind: &str, before: Option<&str>) -> (i64, String, String, String, Option<String>) {
        (id, "o".into(), routine.into(), kind.into(), before.map(str::to_owned))
    }

    #[test]
    fn each_routine_goes_back_to_how_it_was_at_the_rewind() {
        // Newest first: made and deleted again; changed twice; changed then deleted.
        let rows = vec![
            row(6, "c", "deleted", Some("c2")),
            row(5, "b", "changed", Some("b2")),
            row(4, "a", "deleted", Some("a1")),
            row(3, "c", "changed", Some("c1")),
            row(2, "b", "changed", Some("b1")),
            row(1, "a", "created", None),
        ];
        let got: Vec<(String, &str, Option<String>, Vec<i64>)> = by_routine(rows).into_iter().map(|c| (c.routine, c.kind, c.before, c.rows)).collect();
        assert_eq!(
            got,
            [
                ("c".to_owned(), "deleted", Some("c1".to_owned()), vec![6, 3]),
                ("b".to_owned(), "changed", Some("b1".to_owned()), vec![5, 2]),
                ("a".to_owned(), "created", None, vec![4, 1]),
            ]
        );
    }
}
