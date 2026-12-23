//! What a bot did in its chats, found by words: the steps each of its messages took, by the tool's name, what the bot
//! said it did with it and why it failed. `search_chats` read only what was said, so a bot asked "which file did you
//! send them" or "did that command work" did not find a step its answer had not spoken of, and did it again.
//!
//! The steps are indexed with the message that took them and go with it. Only their words are kept, as the chat shows
//! them, never what a tool was given or gave back.

use crate::App;
use crate::search::{Find, IN_SCOPE, indexed, loose};
use protocol::{Part, ToolStatus};
use sqlx::{SqliteConnection, SqlitePool};

/// The most steps of one message shown.
const STEPS: usize = 4;
/// The most of a step's words shown.
const WORDS_MAX: usize = 300;

/// A step's words, one line; none for a search of the chats itself, which holds the words looked for and did nothing.
fn words(part: &Part) -> Option<String> {
    let Part::Tool { name, title, error, status, .. } = part else { return None };
    if name.ends_with(crate::chat_search::NAME) {
        return None;
    }
    let mut out = name.clone();
    if let Some(t) = title.as_deref().filter(|t| !t.trim().is_empty()) {
        out.push_str(&format!(": {t}"));
    }
    if *status == ToolStatus::Failed {
        out.push_str(&error.as_deref().map_or(" (failed)".to_owned(), |e| format!(" (failed: {e})")));
    }
    Some(out.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// Indexes the steps of a message as it is written.
pub(crate) async fn keep(tx: &mut SqliteConnection, message: &str, parts: &[Part]) -> sqlx::Result<()> {
    let steps: Vec<String> = parts.iter().filter_map(words).collect();
    if !steps.is_empty() {
        sqlx::query("INSERT INTO steps_fts (folded, message) VALUES (?, ?)").bind(indexed(&steps.join("\n"))).bind(message).execute(tx).await?;
    }
    Ok(())
}

/// Forgets the steps of the messages in `list`, a JSON array of ids.
pub(crate) async fn forget(tx: &mut SqliteConnection, list: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM steps_fts WHERE message IN (SELECT value FROM json_each(?))").bind(list).execute(tx).await?;
    Ok(())
}

/// A message whose steps hold the words looked for.
pub struct Hit {
    pub chat: String,
    pub chat_title: String,
    pub created_at: i64,
    pub bot_name: Option<String>,
    /// The steps that hold one of the words, at most [`STEPS`].
    pub steps: Vec<String>,
}

/// The messages of the chats `find` names whose steps hold the FTS5 `terms`, best match first.
async fn in_bot_chats(read: &SqlitePool, query: &str, terms: &str, find: &Find<'_>) -> anyhow::Result<Vec<Hit>> {
    let rows: Vec<(String, String, String, i64, Option<String>)> = sqlx::query_as(&format!(
        "SELECT c.id, c.title, m.parts, m.created_at, b.name
         FROM steps_fts f JOIN messages m ON m.id = f.message JOIN chats c ON c.id = m.chat LEFT JOIN bots b ON b.id = c.bot
         WHERE steps_fts MATCH ?1 AND {IN_SCOPE} ORDER BY f.rank LIMIT ?5"
    ))
    .bind(terms)
    .bind(find.person)
    .bind(find.since)
    .bind(find.bot)
    .bind(find.limit)
    .bind(find.chat)
    .fetch_all(read)
    .await?;
    let looked: Vec<String> = loose(query).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect();
    Ok(rows
        .into_iter()
        .map(|(chat, chat_title, parts, created_at, bot_name)| {
            let parts: Vec<Part> = serde_json::from_str(&parts).unwrap_or_default();
            // The step that holds the most of the words first, the later one before an earlier that holds as many.
            let mut steps: Vec<(usize, String)> = parts
                .iter()
                .rev()
                .filter_map(words)
                .map(|w| {
                    let plain = loose(&w);
                    (looked.iter().filter(|l| plain.contains(l.as_str())).count(), w)
                })
                .filter(|(held, _)| *held > 0)
                .collect();
            steps.sort_by_key(|(held, _)| std::cmp::Reverse(*held));
            steps.dedup();
            let steps = steps.into_iter().take(STEPS).map(|(_, w)| w).collect();
            Hit { chat, chat_title, created_at, bot_name: bot_name.filter(|_| find.bot.is_none()), steps }
        })
        .filter(|h| !h.steps.is_empty())
        .collect())
}

/// The steps found for `query` as `search_chats` gives them; empty when none was. With `any`, those that hold one of
/// its words.
pub async fn told(app: &App, query: &str, find: &Find<'_>, any: bool) -> anyhow::Result<String> {
    let terms = if any { crate::search::any_terms(query) } else { crate::search::match_terms(query) };
    let Some(terms) = terms else { return Ok(String::new()) };
    let mut out = String::new();
    for h in in_bot_chats(&app.hub.read, query, &terms, find).await? {
        let with = h.bot_name.map(|b| format!(" · with {b}")).unwrap_or_default();
        out.push_str(&format!("[{}{with} · steps · {}]\n", h.chat_title, crate::tools::iso(h.created_at)));
        let row = app.hub.chat(&h.chat).await?;
        for step in h.steps {
            // A step's title is the bot's own words, which may hold a key it was given; another bot may read this.
            let step = match &row {
                Some(row) => crate::agent_secrets::hidden_in(app, row, &step).await,
                None => continue,
            };
            out.push_str(&format!("- {}\n", crate::hub::excerpt(&step, WORDS_MAX)));
        }
        out.push('\n');
    }
    Ok(out)
}
