//! A bot's instructions taken from a document at an address. The server reads the document when it is given and once
//! a day after; text that differs from the instructions waits, and the bot's person is told in its chat, until they
//! take it or turn it down on the bot's page. The bot follows only what was taken, so a change made at the address
//! does not reach it unseen. Text turned down is remembered by its digest and not asked about again; a later change
//! is.
//!
//! Only `https` addresses are read (and `http` on this computer), through the server's outbound checks; a GitHub
//! file's page is read as its raw text.

use crate::App;
use crate::api::{Body, Failure, INSTRUCTIONS_MAX, bad, body, seen_by, usable_bot};
use crate::hub::Use;
use axum::Json;
use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use i18n::{Key, Text};
use protocol::{Bot, ErrorCode, Person};
use sha2::Digest;
use sqlx::Row;
use std::sync::Arc;
use std::time::Duration;

/// How long a reading holds before the document is read again.
const EVERY_MS: i64 = 23 * 3_600_000;

/// The address to read for what was written, or why it cannot be one.
pub fn address(written: &str) -> Result<String, Text> {
    let url = reqwest::Url::parse(written.trim()).map_err(|_| Text::from(Key::InstructionsDocAddress))?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || (url.scheme() == "http" && local)) || url.host_str().is_none() {
        return Err(Key::InstructionsDocAddress.into());
    }
    // A file's page on GitHub is a page around it; its raw text is the document.
    if url.host_str() == Some("github.com") {
        let parts: Vec<&str> = url.path().trim_matches('/').split('/').collect();
        if let [owner, repo, "blob", path @ ..] = parts.as_slice()
            && path.len() > 1
        {
            return Ok(format!("https://raw.githubusercontent.com/{owner}/{repo}/{}", path.join("/")));
        }
    }
    Ok(url.to_string())
}

fn digest(text: &str) -> String {
    sha2::Sha256::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Reads `bot`'s document now and keeps what it says: a waiting text, telling the person; or why it could not be
/// read.
pub async fn check(app: &App, bot: &str) -> anyhow::Result<Option<Bot>> {
    let Some(row) = sqlx::query("SELECT owner, name, instructions, instructions_url, instructions_pending, instructions_doc_hash FROM bots WHERE id = ?")
        .bind(bot)
        .fetch_optional(&app.hub.read)
        .await?
    else {
        return Ok(None);
    };
    let (owner, name): (String, String) = (row.get(0), row.get(1));
    let instructions: Option<String> = row.get(2);
    let Some(url) = row.get::<Option<String>, _>(3) else { return Ok(None) };
    let (pending, taken): (Option<String>, Option<String>) = (row.get(4), row.get(5));
    let now = crate::now_ms();
    let read = crate::fetch::read(app, &owner, &url).await.and_then(|text| {
        let text = text.trim().to_owned();
        if text.is_empty() {
            Err("The document is empty.".to_owned())
        } else if text.chars().count() > INSTRUCTIONS_MAX {
            Err(format!("The document is longer than {INSTRUCTIONS_MAX} characters, the most a bot's instructions hold."))
        } else {
            Ok(text)
        }
    });
    let mut told = false;
    {
        // Kept only while the bot still reads this address: it may have been changed or removed during the read,
        // and what this one said is then not about the bot's document.
        let mut w = app.hub.writer().await;
        let kept = match &read {
            Err(why) => {
                sqlx::query("UPDATE bots SET instructions_checked_at = ?, instructions_error = ? WHERE id = ? AND instructions_url = ?")
                    .bind(now)
                    .bind(why)
                    .bind(bot)
                    .bind(&url)
                    .execute(&mut *w)
                    .await?
            }
            Ok(text) => {
                // What the bot follows already, or was taken or turned down before, waits for nothing.
                let settled = instructions.as_deref().map(str::trim) == Some(text.as_str()) || taken.as_deref() == Some(digest(text).as_str());
                let waiting = (!settled).then_some(text.as_str());
                told = waiting.is_some() && pending.as_deref() != waiting;
                sqlx::query(
                    "UPDATE bots SET instructions_checked_at = ?, instructions_error = NULL, instructions_pending = ? WHERE id = ? AND instructions_url = ?",
                )
                .bind(now)
                .bind(waiting)
                .bind(bot)
                .bind(&url)
                .execute(&mut *w)
                .await?
            }
        };
        if kept.rows_affected() == 0 {
            return Ok(None);
        }
    }
    if told && let Some(chat) = app.hub.main_chat(&owner, bot).await? {
        let words = Text::with(Key::InstructionsDocChanged, [("bot", name.trim().to_owned())]).render(app.locale_of(&owner));
        app.hub.add_system_message(&chat, &words).await?;
    }
    // Sent again, so every device shows the reading.
    Ok(Some(app.hub.update_bot(bot, &protocol::UpdateBot::default()).await?))
}

/// What taking or turning down the waiting text came to.
pub enum Settled {
    // Boxed: a bot is large beside `Changed`, which carries nothing.
    Done(Box<Bot>),
    /// Nothing waits, or what waits is not the text the person saw.
    Changed,
}

/// Takes the waiting text as `bot`'s instructions, when it is still `expected`. The bot's chats start again with it.
pub async fn accept(app: &App, bot: &str, expected: &str) -> anyhow::Result<Settled> {
    let pending: Option<String> = sqlx::query_scalar("SELECT instructions_pending FROM bots WHERE id = ?").bind(bot).fetch_optional(&app.hub.read).await?.flatten();
    let Some(text) = pending.filter(|p| p == expected) else { return Ok(Settled::Changed) };
    {
        let mut w = app.hub.writer().await;
        let mut tx = sqlx::Connection::begin(&mut *w).await?;
        sqlx::query("UPDATE bots SET instructions = ?, instructions_pending = NULL, instructions_doc_hash = ? WHERE id = ? AND instructions_pending = ?")
            .bind(&text)
            .bind(digest(&text))
            .bind(bot)
            .bind(&text)
            .execute(&mut *tx)
            .await?;
        crate::bot_versions::keep(&mut tx, bot).await?;
        tx.commit().await?;
    }
    Ok(Settled::Done(Box::new(followed(app, bot).await?)))
}

/// Gives the bot back the document at `url` with the text it once followed from it. The document is read again in a
/// day, and asked about when it says something else by then.
pub(crate) async fn put_back(app: &App, bot: &str, url: &str, text: &str) -> anyhow::Result<Bot> {
    {
        let mut w = app.hub.writer().await;
        let mut tx = sqlx::Connection::begin(&mut *w).await?;
        sqlx::query(
            "UPDATE bots SET instructions = ?, instructions_url = ?, instructions_checked_at = ?, instructions_error = NULL, instructions_pending = NULL,
                 instructions_doc_hash = NULL WHERE id = ?",
        )
        .bind(text)
        .bind(url)
        .bind(crate::now_ms())
        .bind(bot)
        .execute(&mut *tx)
        .await?;
        crate::bot_versions::keep(&mut tx, bot).await?;
        tx.commit().await?;
    }
    followed(app, bot).await
}

/// Tells the apps of the bot's new instructions, and starts its chats again with them.
async fn followed(app: &App, bot: &str) -> anyhow::Result<Bot> {
    let updated = app.hub.update_bot(bot, &protocol::UpdateBot::default()).await?;
    // A running agent keeps the instructions it started with until it is started again.
    for chat in app.hub.bot_chats(bot).await? {
        if let Some(row) = app.hub.chat(&chat).await? {
            app.runners.reload(&row).await;
        }
    }
    Ok(updated)
}

/// Turns down the waiting text, when it is still `expected`; the document is asked about again only once it changes.
/// A text that came while the person looked at another is not turned down unseen, as it would never be asked about.
/// `expected` is none only from an app made before it was sent.
pub async fn decline(app: &App, bot: &str, expected: Option<&str>) -> anyhow::Result<Settled> {
    let pending: Option<String> = sqlx::query_scalar("SELECT instructions_pending FROM bots WHERE id = ?").bind(bot).fetch_optional(&app.hub.read).await?.flatten();
    let Some(text) = pending.filter(|p| expected.is_none_or(|e| p == e)) else { return Ok(Settled::Changed) };
    let declined = {
        let mut w = app.hub.writer().await;
        sqlx::query("UPDATE bots SET instructions_pending = NULL, instructions_doc_hash = ? WHERE id = ? AND instructions_pending = ?")
            .bind(digest(&text))
            .bind(bot)
            .bind(&text)
            .execute(&mut *w)
            .await?
    };
    if declined.rows_affected() == 0 {
        return Ok(Settled::Changed);
    }
    Ok(Settled::Done(Box::new(app.hub.update_bot(bot, &protocol::UpdateBot::default()).await?)))
}

// ---------- requests ----------

type Answer = Result<Json<Bot>, Failure>;

/// Reads the bot's document now.
pub(crate) async fn check_now(State(app): State<Arc<App>>, Extension(me): Extension<Person>, Path(bot): Path<String>) -> Answer {
    usable_bot(&app, &me, &bot, Use::Edit).await?;
    match check(&app, &bot).await? {
        Some(read) => Ok(Json(seen_by(&me, read))),
        None => Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::InstructionsDocAddress.into())),
    }
}

/// Takes the document's waiting text as the bot's instructions.
pub(crate) async fn accept_waiting(
    State(app): State<Arc<App>>,
    Extension(me): Extension<Person>,
    Path(bot): Path<String>,
    b: Body<protocol::AcceptInstructions>,
) -> Answer {
    let given = body(b)?;
    let current = usable_bot(&app, &me, &bot, Use::Edit).await?;
    let who = crate::bot_versions::By::document(&me.id, current.instructions_doc.as_ref().map_or("", |d| d.url.as_str()));
    settled(&me, crate::bot_versions::by(who, accept(&app, &bot, &given.expected)).await?)
}

/// Turns the document's waiting text down.
pub(crate) async fn decline_waiting(
    State(app): State<Arc<App>>,
    Extension(me): Extension<Person>,
    Path(bot): Path<String>,
    b: axum::body::Bytes,
) -> Answer {
    // An app made before the text was sent asks with no body.
    let expected = if b.is_empty() {
        None
    } else {
        // The JSON reader's own words, which have no catalog entry.
        Some(serde_json::from_slice::<protocol::DeclineInstructions>(&b).map_err(|e| bad(Text::Raw(e.to_string())))?.expected)
    };
    usable_bot(&app, &me, &bot, Use::Edit).await?;
    settled(&me, decline(&app, &bot, expected.as_deref()).await?)
}

fn settled(me: &Person, s: Settled) -> Answer {
    match s {
        Settled::Done(updated) => Ok(Json(seen_by(me, *updated))),
        Settled::Changed => Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::InstructionsDocMoved.into())),
    }
}

/// Reads, once an hour, the documents last read a day ago or more, of the bots that are not archived.
pub fn spawn(app: Arc<App>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut stopping = app.stopping.subscribe();
        let mut wait = Duration::from_secs(60);
        loop {
            let stop = tokio::select! {
                _ = tokio::time::sleep(wait) => false,
                _ = stopping.wait_for(|s| *s) => true,
            };
            if stop {
                return;
            }
            wait = Duration::from_secs(3600);
            let due: Vec<String> = match sqlx::query_scalar(
                "SELECT id FROM bots WHERE instructions_url IS NOT NULL AND archived_at IS NULL
                     AND (instructions_checked_at IS NULL OR instructions_checked_at < ?) LIMIT 50",
            )
            .bind(crate::now_ms() - EVERY_MS)
            .fetch_all(&app.hub.read)
            .await
            {
                Ok(due) => due,
                Err(e) => {
                    tracing::error!("cannot read the instructions documents due: {e:#}");
                    continue;
                }
            };
            for bot in due {
                if let Err(e) = check(&app, &bot).await {
                    tracing::warn!(bot, "cannot read an instructions document: {e:#}");
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_is_read_over_https_and_a_github_file_as_its_raw_text() {
        assert_eq!(address(" https://example.com/BOT.md ").unwrap(), "https://example.com/BOT.md");
        assert_eq!(
            address("https://github.com/ada/bots/blob/main/docs/BOT.md").unwrap(),
            "https://raw.githubusercontent.com/ada/bots/main/docs/BOT.md"
        );
        assert_eq!(address("http://127.0.0.1:8080/b.md").unwrap(), "http://127.0.0.1:8080/b.md");
        for refused in ["http://example.com/BOT.md", "ftp://example.com/a", "BOT.md", "file:///etc/passwd"] {
            assert!(address(refused).is_err(), "{refused}");
        }
    }
}
