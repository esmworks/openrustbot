//! Rules a person writes once for all the bots they own, beside each bot's own lists: what the bots never do,
//! always ask about, or do without asking, in "ask first" mode. They are read before the bot's own, so a person's
//! "never" and "always ask" hold on every bot that asks first, and a bot's list adds to them. A bot with full access
//! is held by no list, its own included.

use crate::App;
use crate::api::{AppState, Failure, bad, body, Body};
use axum::Json;
use axum::extract::State;
use protocol::{Person, PersonRules};

pub async fn read(app: &App, owner: &str) -> anyhow::Result<PersonRules> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT kind, pattern FROM person_rules WHERE owner = ? ORDER BY position").bind(owner).fetch_all(&app.hub.read).await?;
    let mut out = PersonRules::default();
    for (kind, pattern) in rows {
        match kind.as_str() {
            "allow" => out.allow.push(pattern),
            "ask" => out.ask.push(pattern),
            _ => out.block.push(pattern),
        }
    }
    Ok(out)
}

async fn write(app: &App, owner: &str, rules: &PersonRules) -> anyhow::Result<()> {
    let mut conn = app.hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    sqlx::query("DELETE FROM person_rules WHERE owner = ?").bind(owner).execute(&mut *tx).await?;
    for (kind, list) in [("allow", &rules.allow), ("ask", &rules.ask), ("block", &rules.block)] {
        for (i, pattern) in list.iter().enumerate() {
            sqlx::query("INSERT OR IGNORE INTO person_rules (owner, kind, pattern, position) VALUES (?, ?, ?, ?)")
                .bind(owner)
                .bind(kind)
                .bind(pattern)
                .bind(i as i64)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

/// A bot's lists with its owner's rules put first: `(allow, ask, block)`.
pub async fn with_bot(app: &App, owner: &str, bot: &protocol::Bot) -> anyhow::Result<(Vec<String>, Vec<String>, Vec<String>)> {
    let mine = read(app, owner).await?;
    let join = |a: Vec<String>, b: &[String]| a.into_iter().chain(b.iter().cloned()).collect::<Vec<_>>();
    // Rules allowed for some hours from a card (`timed_allow`) let the step through as the bot's own do.
    let timed = crate::timed_allow::live(app, &bot.id).await?;
    Ok((join(join(mine.allow, &bot.allow_rules), &timed), join(mine.ask, &bot.ask_rules), join(mine.block, &bot.block_rules)))
}

/// `GET /api/rules`: the person's rules for all their bots.
pub(crate) async fn get_rules(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<PersonRules>, Failure> {
    Ok(Json(read(&app, &me.id).await?))
}

/// `PUT /api/rules`: the three lists as they should be; each rule is read as a bot's would be.
pub(crate) async fn put_rules(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<PersonRules>) -> Result<Json<PersonRules>, Failure> {
    let asked = body(b)?;
    let rules = PersonRules {
        allow: crate::approvals::clean_rules(&asked.allow, true).map_err(bad)?,
        ask: crate::approvals::clean_rules(&asked.ask, false).map_err(bad)?,
        block: crate::approvals::clean_rules(&asked.block, false).map_err(bad)?,
    };
    write(&app, &me.id, &rules).await?;
    Ok(Json(rules))
}
