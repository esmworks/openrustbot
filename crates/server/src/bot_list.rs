//! `bots_list`: the person's other bots, for a bot that looks for one to give work to.

use crate::App;
use crate::mcp::Caller;
use std::collections::HashSet;

pub(crate) async fn call(app: &App, caller: &Caller) -> anyhow::Result<String> {
    let bots = app.hub.bots(&caller.person).await?;
    let busy = busy(app, &caller.person).await?;
    let rule = crate::delegation::of(app, &caller.bot).await?;
    let mut lines: Vec<String> = vec![];
    for b in bots.iter().filter(|b| b.id != caller.bot && b.archived != Some(true)) {
        let mut marks = crate::delegation::list_marks(app, caller, &rule, b).await?;
        if b.paused == Some(true) {
            marks.push_str(" · paused, takes no work");
        }
        // Else one that does not answer at once is taken for lost, and its work given to it again or to another.
        if busy.contains(&b.id) {
            marks.push_str(" · working now, so an answer may take a while");
        }
        let engine = b.engine.as_deref().filter(|e| !e.is_empty()).unwrap_or("claude");
        let model = b.model.as_deref().filter(|m| !m.is_empty()).unwrap_or("default model");
        marks.push_str(&format!(" · {engine}, {model}"));
        let first_line = |text: Option<&str>| -> String { text.unwrap_or("").trim().lines().next().unwrap_or("").chars().take(120).collect() };
        let about = Some(first_line(b.description.as_deref())).filter(|d| !d.is_empty()).unwrap_or_else(|| first_line(b.instructions.as_deref()));
        lines.push(if about.is_empty() { format!("- {} (id {}){marks}", b.name, b.id) } else { format!("- {} (id {}){marks}: {about}", b.name, b.id) });
    }
    Ok(if lines.is_empty() { "There are no other bots.".into() } else { lines.join("\n") })
}

/// The bots a turn runs of now in one of `person`'s chats. What a bot shared with others does in theirs is not told.
async fn busy(app: &App, person: &str) -> anyhow::Result<HashSet<String>> {
    let live = app.hub.turns_now().await;
    let chats: Vec<&String> = live.iter().map(|(chat, _)| chat).collect();
    let own: HashSet<String> = sqlx::query_scalar("SELECT id FROM chats WHERE owner = ? AND id IN (SELECT value FROM json_each(?))")
        .bind(person)
        .bind(serde_json::to_string(&chats)?)
        .fetch_all(&app.hub.read)
        .await?
        .into_iter()
        .collect();
    Ok(live.into_iter().filter(|(chat, _)| own.contains(chat)).map(|(_, bot)| bot).collect())
}
