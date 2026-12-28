//! Which chats a link reads. The person chooses per link: nothing (where every link starts), every chat and group but
//! those set aside, or only the chats picked. A chat set aside is never read. A chat is known by the other side's number, so a rule written for a number holds before
//! its first message and whichever way WhatsApp names the person (`device.rs` turns hidden ids into numbers).

use super::owned;
use crate::App;
use crate::api::{Body, Failure, bad, body};
use axum::Json;
use axum::extract::{Path as UrlPath, Query, State};
use i18n::Key;
use protocol::{Person, SetWhatsAppChat, WhatsAppChat, WhatsAppChats, WhatsAppReads, WhatsAppRule};
use serde::Deserialize;
use std::sync::Arc;

/// The most chats one list gives.
const LIST_MAX: i64 = 300;

/// A chat as the person or a bot names it, as it is kept: a number becomes its digits (with the country code), a
/// number's WhatsApp address becomes its digits too, and a group's or hidden id's address stays as written.
pub fn address(given: &str) -> Option<String> {
    let given = given.trim();
    if let Some((user, server)) = given.split_once('@') {
        let user = user.trim();
        let server = server.trim().to_ascii_lowercase();
        let user_ok = !user.is_empty() && user.len() <= 64 && user.bytes().all(|b| b.is_ascii_digit() || b == b'-');
        return match server.as_str() {
            "s.whatsapp.net" | "c.us" => super::phone_number(user),
            "g.us" | "lid" if user_ok => Some(format!("{user}@{server}")),
            _ => None,
        };
    }
    super::phone_number(given)
}

/// Whether a kept address is a group's.
pub fn is_group(chat: &str) -> bool {
    chat.ends_with("@g.us")
}

fn rule_of(word: Option<&str>) -> Option<WhatsAppRule> {
    match word {
        Some("read") => Some(WhatsAppRule::Read),
        Some("skip") => Some(WhatsAppRule::Skip),
        _ => None,
    }
}

fn rule_word(rule: Option<WhatsAppRule>) -> Option<&'static str> {
    rule.and_then(|r| match r {
        WhatsAppRule::Read => Some("read"),
        WhatsAppRule::Skip => Some("skip"),
        // Refused where it comes in (`put`).
        WhatsAppRule::Unknown => None,
    })
}

/// Whether a chat is read, from the link's choice and the chat's own rule. Reading everything takes in the groups as
/// well: a mode called "all" that left them out read as a fault, and a busy group is set aside like any chat.
pub fn decide(reads: WhatsAppReads, rule: Option<WhatsAppRule>) -> bool {
    match (reads, rule) {
        // A rule or a choice this server does not know reads nothing rather than more than the person meant.
        (WhatsAppReads::None | WhatsAppReads::Unknown, _) | (_, Some(WhatsAppRule::Skip | WhatsAppRule::Unknown)) => false,
        (_, Some(WhatsAppRule::Read)) => true,
        (WhatsAppReads::All, None) => true,
        (WhatsAppReads::Chosen, None) => false,
    }
}

/// Whether the link reads the chat now.
pub async fn reads(app: &App, link: &str, chat: &str) -> anyhow::Result<bool> {
    let found: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT l.reads, c.rule FROM whatsapp_links l LEFT JOIN whatsapp_chats c ON c.link = l.id AND c.chat = ? WHERE l.id = ?")
            .bind(chat)
            .bind(link)
            .fetch_optional(&app.hub.read)
            .await?;
    Ok(found.is_some_and(|(reads, rule)| decide(super::reads_of(&reads), rule_of(rule.as_deref()))))
}

/// Keeps the groups the account is in, by name, so the person can pick the ones to read. Their messages are not read.
pub async fn learn_groups(app: &App, link: &str, session: &dyn super::Session) {
    let groups = match session.groups().await {
        Ok(groups) => groups,
        Err(e) => return tracing::debug!("cannot learn the WhatsApp groups: {e:#}"),
    };
    let mut nameless = Vec::new();
    let mut w = app.hub.writer().await;
    for (chat, name) in groups {
        let Some(chat) = address(&chat).filter(|c| is_group(c)) else { continue };
        let name = name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
        if name.is_none() {
            nameless.push(chat.clone());
        }
        let done = sqlx::query(
            "INSERT INTO whatsapp_chats (link, chat, group_chat, name) VALUES (?, ?, 1, ?) ON CONFLICT (link, chat) DO UPDATE SET name = COALESCE(excluded.name, NULLIF(name, ''))",
        )
        .bind(link)
        .bind(&chat)
        .bind(name)
        .execute(&mut *w)
        .await;
        if let Err(e) = done {
            // The link may have been removed meanwhile.
            return tracing::debug!("cannot keep a WhatsApp group: {e}");
        }
    }
    drop(w);
    // The list left these subjects out: each is asked of its group, only while no name is kept for it, a few a
    // connect and slowly, since WhatsApp limits how fast a device asks. The first refusal ends the asking.
    let mut asked = 0;
    for chat in nameless {
        if asked == SUBJECTS_PER_CONNECT {
            break;
        }
        if name_of(app, link, &chat).await.is_some_and(|n| !n.trim().is_empty()) {
            continue;
        }
        if asked > 0 {
            tokio::time::sleep(SUBJECT_PAUSE).await;
        }
        asked += 1;
        let subject = match session.group_subject(&chat).await {
            Ok(s) => s.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()),
            Err(e) => return tracing::warn!("cannot ask a WhatsApp group its subject: {e:#}"),
        };
        let Some(subject) = subject else { continue };
        let mut w = app.hub.writer().await;
        if let Err(e) = sqlx::query("UPDATE whatsapp_chats SET name = ? WHERE link = ? AND chat = ? AND name IS NULL").bind(subject).bind(link).bind(&chat).execute(&mut *w).await {
            return tracing::debug!("cannot keep a WhatsApp group's subject: {e}");
        }
    }
}

/// The most groups asked their subject each time an account connects.
const SUBJECTS_PER_CONNECT: usize = 10;
/// The wait between two groups asked.
const SUBJECT_PAUSE: std::time::Duration = std::time::Duration::from_secs(2);

/// The name a chat goes by, if known.
pub async fn name_of(app: &App, link: &str, chat: &str) -> Option<String> {
    sqlx::query_scalar("SELECT name FROM whatsapp_chats WHERE link = ? AND chat = ?").bind(link).bind(chat).fetch_optional(&app.hub.read).await.ok().flatten().flatten()
}

type ChatColumns = (String, i64, Option<String>, Option<String>, Option<i64>);

/// The link's chats, newest first, narrowed by `q` (a part of a name or number).
pub async fn list(app: &App, link: &str, reads: WhatsAppReads, q: Option<&str>) -> anyhow::Result<Vec<WhatsAppChat>> {
    let like = q.map(str::trim).filter(|q| !q.is_empty()).map(|q| format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")));
    let rows: Vec<ChatColumns> = sqlx::query_as(
        "SELECT chat, group_chat, name, rule, last_at FROM whatsapp_chats WHERE link = ?1 AND (?2 IS NULL OR chat LIKE ?2 ESCAPE '\\' OR name LIKE ?2 ESCAPE '\\')
         ORDER BY last_at IS NULL, last_at DESC, group_chat, name LIMIT ?3",
    )
    .bind(link)
    .bind(like)
    .bind(LIST_MAX)
    .fetch_all(&app.hub.read)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(chat, group, name, rule, last_at)| {
            let rule = rule_of(rule.as_deref());
            let name = name.filter(|n| !n.trim().is_empty());
            WhatsAppChat { read: decide(reads, rule), chat, group: group != 0, name, rule, last_at }
        })
        .collect())
}

/// Sets what one chat does. A chat no longer read loses what was kept of it.
pub async fn set_rule(app: &App, link: &str, chat: &str, rule: Option<WhatsAppRule>) -> anyhow::Result<()> {
    {
        let mut w = app.hub.writer().await;
        sqlx::query("INSERT INTO whatsapp_chats (link, chat, group_chat, rule) VALUES (?, ?, ?, ?) ON CONFLICT (link, chat) DO UPDATE SET rule = excluded.rule")
            .bind(link)
            .bind(chat)
            .bind(is_group(chat))
            .bind(rule_word(rule))
            .execute(&mut *w)
            .await?;
    }
    forget_unread(app, link).await
}

/// A chat the person sent a message to, with their press, is read from then on, so a bot sees the answer: a link that
/// read nothing reads the chats chosen, this one among them. A chat the person set aside stays set aside.
pub async fn read_after_send(app: &App, link: &str, chat: &str) -> anyhow::Result<()> {
    let mut w = app.hub.writer().await;
    sqlx::query("UPDATE whatsapp_links SET reads = 'chosen' WHERE id = ? AND reads = 'none'").bind(link).execute(&mut *w).await?;
    sqlx::query(
        "INSERT INTO whatsapp_chats (link, chat, group_chat, rule) VALUES (?, ?, ?, 'read')
         ON CONFLICT (link, chat) DO UPDATE SET rule = 'read' WHERE rule IS NULL",
    )
    .bind(link)
    .bind(chat)
    .bind(is_group(chat))
    .execute(&mut *w)
    .await?;
    Ok(())
}

/// The chats of link `?1` it does not read now, as SQL; [`decide`] says the same.
const UNREAD: &str = "SELECT c.chat FROM whatsapp_chats c JOIN whatsapp_links l ON l.id = c.link WHERE c.link = ?1
    AND NOT (l.reads != 'none' AND (COALESCE(c.rule, '') = 'read' OR c.rule IS NULL AND l.reads = 'all'))";

/// Drops what was kept of the chats a link no longer reads, with their files: the person was told only the chats
/// they let bots read are kept.
pub async fn forget_unread(app: &App, link: &str) -> anyhow::Result<()> {
    let files: Vec<String> = sqlx::query_scalar(&format!("SELECT file FROM whatsapp_messages WHERE link = ?1 AND file IS NOT NULL AND chat IN ({UNREAD})"))
        .bind(link)
        .fetch_all(&app.hub.read)
        .await?;
    {
        let mut w = app.hub.writer().await;
        sqlx::query(&format!("DELETE FROM whatsapp_messages WHERE link = ?1 AND chat IN ({UNREAD})")).bind(link).execute(&mut *w).await?;
    }
    for file in files {
        super::inbox::remove_file(app, link, &file);
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct ListQuery {
    q: Option<String>,
}

pub async fn get(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    UrlPath(id): UrlPath<String>,
    Query(query): Query<ListQuery>,
) -> Result<Json<WhatsAppChats>, Failure> {
    let link = owned(&app, &me.id, &id).await?;
    Ok(Json(WhatsAppChats { chats: list(&app, &id, link.reads, query.q.as_deref()).await? }))
}

pub async fn put(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    UrlPath(id): UrlPath<String>,
    b: Body<SetWhatsAppChat>,
) -> Result<Json<WhatsAppChats>, Failure> {
    let given = body(b)?;
    let link = owned(&app, &me.id, &id).await?;
    let chat = address(&given.chat).ok_or_else(|| bad(Key::WhatsappChat))?;
    // A rule a newer app knows and this server does not is refused, not stored as following the link.
    if given.rule == Some(WhatsAppRule::Unknown) {
        return Err(bad(Key::WhatsappSetting));
    }
    let chat = super::numbers::ruled(&app, &id, chat).await?;
    set_rule(&app, &id, &chat, given.rule).await?;
    Ok(Json(WhatsAppChats { chats: list(&app, &id, link.reads, None).await? }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_is_named_by_its_number_however_it_is_written() {
        assert_eq!(address("+90 532 123 45 67").as_deref(), Some("905321234567"));
        assert_eq!(address("905321234567@s.whatsapp.net").as_deref(), Some("905321234567"));
        assert_eq!(address("120363042@G.US").as_deref(), Some("120363042@g.us"));
        assert_eq!(address("1234567@lid").as_deref(), Some("1234567@lid"));
        assert_eq!(address("0532 123 45 67"), None, "without the country code the number is not known");
        assert_eq!(address("x@g.us"), None);
        assert_eq!(address("status@broadcast"), None);
    }

    #[test]
    fn nothing_is_read_until_chosen_and_a_chat_set_aside_never_is() {
        use WhatsAppReads::*;
        use WhatsAppRule::*;
        assert!(!decide(None, Some(Read)), "a link that reads nothing reads nothing");
        assert!(!decide(All, Some(Skip)));
        assert!(decide(All, Option::None), "reading everything takes in the groups too");
        assert!(decide(All, Some(Read)));
        assert!(!decide(Chosen, Option::None));
        assert!(decide(Chosen, Some(Read)));
        // What this server does not know reads nothing.
        assert!(!decide(WhatsAppReads::Unknown, Option::None));
        assert!(!decide(All, Some(WhatsAppRule::Unknown)));
    }
}
