//! What bots write to send from a link. A message goes out from the person's account, in their name, so it goes out
//! only when the person allows it: on a card they press while they read the bot's chat, or from the drafts list (a
//! routine's run has nobody to press, so what it writes waits there). The press sends exactly the words and the chat
//! the draft holds; words written in a chat are never a yes.
//!
//! The one exception is a routine the person let answer the direct chat that started its run, the way a firm's line
//! answers whoever writes: that answer goes by itself, to that chat only and never to a group, at most
//! [`ANSWERS_PER_CHAT`] an hour to one chat and [`ANSWERS_PER_LINK`] an hour in all, since a linked device that writes
//! a lot is what WhatsApp restricts.

use super::owned;
use crate::App;
use crate::api::{Failure, bad};
use axum::Json;
use axum::extract::{Path as UrlPath, State};
use i18n::Key;
use protocol::{Person, WhatsAppDraft, WhatsAppDraftState, WhatsAppDrafts};
use std::sync::Arc;

/// The most a routine may answer one chat by itself in an hour.
pub const ANSWERS_PER_CHAT: i64 = 6;
/// The most a link may answer by itself in an hour, all chats together.
pub const ANSWERS_PER_LINK: i64 = 60;
/// The longest message sent.
pub const TEXT_MAX: usize = 4000;
const HOUR: i64 = 3_600_000;

fn state_of(word: &str) -> WhatsAppDraftState {
    match word {
        "sending" => WhatsAppDraftState::Sending,
        "sent" => WhatsAppDraftState::Sent,
        "failed" => WhatsAppDraftState::Failed,
        "dropped" => WhatsAppDraftState::Dropped,
        _ => WhatsAppDraftState::Draft,
    }
}

/// How many drafts of a link wait for the person.
pub async fn waiting(app: &App, link: &str) -> anyhow::Result<u32> {
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM whatsapp_drafts WHERE link = ? AND state = 'draft'").bind(link).fetch_one(&app.hub.read).await?;
    Ok(u32::try_from(n).unwrap_or(u32::MAX))
}

/// Who wrote a message: the bot, and the routine whose run did.
pub struct Writer<'a> {
    pub bot: Option<&'a str>,
    pub routine: Option<&'a str>,
}

/// Keeps a draft for the person to send; a draft that waited for the same chat gives way to it, so two never go.
pub async fn write(app: &App, link: &str, chat: &str, text: &str, by: &Writer<'_>) -> anyhow::Result<String> {
    let id = crate::new_id();
    let now = crate::now_ms();
    let mut w = app.hub.writer().await;
    sqlx::query("UPDATE whatsapp_drafts SET state = 'dropped', error = 'replaced', done_at = ? WHERE link = ? AND chat = ? AND state = 'draft'")
        .bind(now)
        .bind(link)
        .bind(chat)
        .execute(&mut *w)
        .await?;
    sqlx::query("INSERT INTO whatsapp_drafts (id, link, chat, text, bot, routine, state, created_at) VALUES (?, ?, ?, ?, ?, ?, 'draft', ?)")
        .bind(&id)
        .bind(link)
        .bind(chat)
        .bind(text)
        .bind(by.bot)
        .bind(by.routine)
        .bind(now)
        .execute(&mut *w)
        .await?;
    Ok(id)
}

/// Whether a routine may still answer the chat by itself this hour.
pub async fn may_answer(app: &App, link: &str, chat: &str) -> anyhow::Result<bool> {
    let since = crate::now_ms() - HOUR;
    let (to_chat, in_all): (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(chat = ?), 0), COUNT(*) FROM whatsapp_drafts WHERE link = ? AND auto = 1 AND state IN ('sending', 'sent') AND created_at > ?",
    )
    .bind(chat)
    .bind(link)
    .bind(since)
    .fetch_one(&app.hub.read)
    .await?;
    Ok(to_chat < ANSWERS_PER_CHAT && in_all < ANSWERS_PER_LINK)
}

/// Sends words now (the person allowed it, or a routine answers its chat), keeping the message as a done draft.
/// Gives back WhatsApp's id of the message, or why it did not go.
pub async fn send_now(app: &App, link: &str, chat: &str, text: &str, by: &Writer<'_>, auto: bool) -> anyhow::Result<Result<String, String>> {
    let id = crate::new_id();
    {
        let mut w = app.hub.writer().await;
        sqlx::query("INSERT INTO whatsapp_drafts (id, link, chat, text, bot, routine, state, auto, created_at) VALUES (?, ?, ?, ?, ?, ?, 'sending', ?, ?)")
            .bind(&id)
            .bind(link)
            .bind(chat)
            .bind(text)
            .bind(by.bot)
            .bind(by.routine)
            .bind(auto)
            .bind(crate::now_ms())
            .execute(&mut *w)
            .await?;
    }
    deliver(app, &id, link, chat, text, false).await
}

/// Sends a draft's words to its chat and records how it went. A draft that could not go waits again when
/// `back_to_draft`, so the person can press once more.
async fn deliver(app: &App, id: &str, link: &str, chat: &str, text: &str, back_to_draft: bool) -> anyhow::Result<Result<String, String>> {
    let outcome = match app.whatsapp.session(link) {
        Some(session) => session.send_text(chat, text).await.map_err(|e| format!("{e:#}")),
        None => Err("the WhatsApp account is not connected now".to_owned()),
    };
    let now = crate::now_ms();
    let mut w = app.hub.writer().await;
    match &outcome {
        Ok(message) => {
            sqlx::query("UPDATE whatsapp_drafts SET state = 'sent', message = ?, error = NULL, done_at = ? WHERE id = ?").bind(message).bind(now).bind(id).execute(&mut *w).await?;
            drop(w);
            remember_sent(app, link, chat, message, text, now).await;
        }
        Err(why) => {
            let state = if back_to_draft { "draft" } else { "failed" };
            sqlx::query("UPDATE whatsapp_drafts SET state = ?, error = ?, done_at = ? WHERE id = ?").bind(state).bind(why).bind(now).bind(id).execute(&mut *w).await?;
        }
    }
    Ok(outcome)
}

/// A sent message joins the chat's kept messages, and the chat is read from then on unless the person set it aside,
/// so a bot reading it later sees the whole conversation and the answer.
async fn remember_sent(app: &App, link: &str, chat: &str, message: &str, text: &str, at: i64) {
    if let Err(e) = super::chats::read_after_send(app, link, chat).await {
        tracing::warn!("cannot read a WhatsApp chat a message went to: {e:#}");
    }
    match super::chats::reads(app, link, chat).await {
        Ok(true) => {}
        _ => return,
    }
    let mut w = app.hub.writer().await;
    let done = async {
        sqlx::query("UPDATE whatsapp_chats SET last_at = MAX(COALESCE(last_at, 0), ?) WHERE link = ? AND chat = ?").bind(at).bind(link).bind(chat).execute(&mut *w).await?;
        let kept_at = super::inbox::kept_now(&mut w, link, chat).await?;
        let kept = sqlx::query(
            "INSERT OR IGNORE INTO whatsapp_messages (link, chat, id, from_me, at, text, kept_at) SELECT ?, ?, ?, 1, ?, ?, ? WHERE EXISTS (SELECT 1 FROM whatsapp_chats WHERE link = ? AND chat = ?)",
        )
        .bind(link)
        .bind(chat)
        .bind(message)
        .bind(at)
        .bind(text)
        .bind(kept_at)
        .bind(link)
        .bind(chat)
        .execute(&mut *w)
        .await?
        .rows_affected()
            > 0;
        if kept {
            super::inbox::mark_kept(&mut w, link, chat, kept_at).await?;
        }
        anyhow::Ok(())
    };
    if let Err(e) = done.await {
        tracing::warn!("cannot keep a sent WhatsApp message: {e:#}");
    }
}

type DraftColumns = (String, String, String, Option<String>, String, Option<String>, String, Option<String>, i64);

/// The person's drafts waiting to be sent, newest first.
pub async fn list(app: &App, person: &str) -> anyhow::Result<Vec<WhatsAppDraft>> {
    let rows: Vec<DraftColumns> = sqlx::query_as(
        "SELECT d.id, d.link, d.chat, c.name, d.text, b.name, d.state, d.error, d.created_at
         FROM whatsapp_drafts d JOIN whatsapp_links l ON l.id = d.link
         LEFT JOIN whatsapp_chats c ON c.link = d.link AND c.chat = d.chat
         LEFT JOIN bots b ON b.id = d.bot
         WHERE l.person = ? AND d.state = 'draft' ORDER BY d.created_at DESC LIMIT 200",
    )
    .bind(person)
    .fetch_all(&app.hub.read)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, link, chat, chat_name, text, bot, state, error, created_at)| WhatsAppDraft { id, link, chat, chat_name, text, bot, state: state_of(&state), error, created_at })
        .collect())
}

/// The person's draft `id`, with its link checked to be theirs.
async fn draft_of(app: &App, person: &str, id: &str) -> Result<(String, String, String), Failure> {
    let found: Option<(String, String, String)> =
        sqlx::query_as("SELECT link, chat, text FROM whatsapp_drafts WHERE id = ? AND state = 'draft'").bind(id).fetch_optional(&app.hub.read).await.map_err(anyhow::Error::from)?;
    let Some((link, chat, text)) = found else { return Err(no_draft()) };
    owned(app, person, &link).await.map_err(|_| no_draft())?;
    Ok((link, chat, text))
}

fn no_draft() -> Failure {
    Failure(axum::http::StatusCode::NOT_FOUND, protocol::ErrorCode::NotFound, Key::WhatsappNoDraft.into())
}

pub async fn get(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<WhatsAppDrafts>, Failure> {
    Ok(Json(WhatsAppDrafts { drafts: list(&app, &me.id).await? }))
}

/// The person pressed Send: the draft's own words go to its own chat.
pub async fn post_send(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, UrlPath(id): UrlPath<String>) -> Result<Json<WhatsAppDrafts>, Failure> {
    let (link, chat, text) = draft_of(&app, &me.id, &id).await?;
    // A draft written while the account was not connected holds the number as it was given.
    let Some(chat) = super::numbers::reached(&app, &link, chat.clone()).await? else {
        return Err(bad(i18n::Text::with(Key::WhatsappNotSent, [("why", format!("WhatsApp has no account for +{chat}"))])));
    };
    // Taken from `draft` to `sending` once, so two presses send it once.
    let taken = {
        let mut w = app.hub.writer().await;
        sqlx::query("UPDATE whatsapp_drafts SET state = 'sending', chat = ? WHERE id = ? AND state = 'draft'").bind(&chat).bind(&id).execute(&mut *w).await.map_err(anyhow::Error::from)?.rows_affected()
    };
    if taken == 0 {
        return Err(no_draft());
    }
    if let Err(why) = deliver(&app, &id, &link, &chat, &text, true).await? {
        return Err(bad(i18n::Text::with(Key::WhatsappNotSent, [("why", why)])));
    }
    Ok(Json(WhatsAppDrafts { drafts: list(&app, &me.id).await? }))
}

pub async fn delete(State(app): State<Arc<App>>, axum::Extension(me): axum::Extension<Person>, UrlPath(id): UrlPath<String>) -> Result<Json<WhatsAppDrafts>, Failure> {
    draft_of(&app, &me.id, &id).await?;
    {
        let mut w = app.hub.writer().await;
        sqlx::query("UPDATE whatsapp_drafts SET state = 'dropped', done_at = ? WHERE id = ? AND state = 'draft'")
            .bind(crate::now_ms())
            .bind(&id)
            .execute(&mut *w)
            .await
            .map_err(anyhow::Error::from)?;
    }
    Ok(Json(WhatsAppDrafts { drafts: list(&app, &me.id).await? }))
}

/// Cuts words to what one message carries.
pub fn cut(text: &str) -> String {
    text.trim().chars().take(TEXT_MAX).collect()
}
