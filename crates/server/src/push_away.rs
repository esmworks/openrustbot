//! One place at a time: while a person uses a computer whose app shows their bots' news, their phones stay quiet, and
//! what still matters goes to the phones once they are away.
//!
//! The desktop app says when a key or the pointer was last used there and which news it shows (`POST
//! /api/push/computer`); this is kept in memory only, as it is stale within minutes. The server does not know what was
//! read, so use stands for it: a person who touched the computer after the news came was there for it. News that came
//! after their last touch goes to the phones when their time is up, unless they wrote on in its chat meanwhile, and a
//! question goes then too if it still waits, however long they stayed.

use crate::access::Caller;
use crate::api::Failure;
use crate::{App, now_ms};
use protocol::account::PushKind;
use protocol::{AtComputer, AtComputerKept, CardState, PushAway, PushLevel};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

/// How long without a touch a person is away, until they choose otherwise, and the bounds of that choice.
const AFTER_SECONDS: u32 = 30;
const LEAST: u32 = 30;
const MOST: u32 = 600;
/// How late a touch may be heard of: the app looks for one every two seconds, and its word takes a while to arrive.
/// The wait is this much longer, so nobody at a computer is taken for gone, and a touch counts as after the news only
/// by more than this, so nobody who left just before it is taken for there.
const LATE_MS: i64 = 5000;
/// The most of a computer's own name that is kept.
const NAME_MAX: usize = 64;
/// A question that waited this long beside a person who kept working is not told of late.
const QUESTION_FOR_MS: i64 = 12 * 3_600_000;

struct Use {
    at: i64,
    shows: PushLevel,
}

/// The computers people use now, by person and device session, or the computer's own name where the access key opened it.
#[derive(Default)]
pub struct Computers(Mutex<HashMap<(String, String), Use>>);

impl Computers {
    fn used(&self, person: &str, session: &str, at: i64, shows: PushLevel, now: i64) {
        let mut all = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        all.retain(|_, u| now - u.at < i64::from(MOST) * 1000 + LATE_MS);
        let key = (person.to_owned(), session.to_owned());
        if matches!(shows, PushLevel::All | PushLevel::NeedsYou) {
            all.insert(key, Use { at, shows });
        } else {
            all.remove(&key);
        }
    }

    /// When the person last used a computer that shows news of this kind.
    fn last(&self, person: &str, kind: PushKind) -> Option<i64> {
        let all = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        all.iter()
            .filter(|((whose, _), u)| whose == person && (u.shows == PushLevel::All || (u.shows == PushLevel::NeedsYou && kind == PushKind::NeedsYou)))
            .map(|(_, u)| u.at)
            .max()
    }
}

/// What the person chose, or the default.
pub(crate) async fn chosen(app: &App, person: &str) -> anyhow::Result<PushAway> {
    let kept: Option<Option<u32>> = sqlx::query_scalar("SELECT after_seconds FROM push_away WHERE person = ?").bind(person).fetch_optional(&app.hub.read).await?;
    Ok(PushAway { after_seconds: kept.unwrap_or(Some(AFTER_SECONDS)) })
}

/// `PUT /api/push/away`.
pub async fn choose(app: &App, caller: &Caller, given: PushAway) -> Result<PushAway, Failure> {
    let kept = PushAway { after_seconds: given.after_seconds.map(|s| s.clamp(LEAST, MOST)) };
    sqlx::query("INSERT INTO push_away (person, after_seconds) VALUES (?, ?) ON CONFLICT (person) DO UPDATE SET after_seconds = excluded.after_seconds")
        .bind(&caller.person.id)
        .bind(kept.after_seconds)
        .execute(&mut *app.hub.writer().await)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(kept)
}

/// `POST /api/push/computer`: the caller's computer was used `idle_seconds` ago. Answers whether that keeps any phone
/// quiet, so an app whose word changes nothing can stop giving it for a while.
pub async fn at_computer(app: &App, caller: &Caller, given: &AtComputer) -> Result<AtComputerKept, Failure> {
    let now = now_ms();
    // The access key opens any number of computers and has no session to tell them apart.
    let computer = match &caller.session {
        Some(session) => session.clone(),
        None => given.computer.iter().flat_map(|name| name.chars()).take(NAME_MAX).collect(),
    };
    app.push_away.used(&caller.person.id, &computer, now - i64::from(given.idle_seconds) * 1000, given.shows, now);
    let phones: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM push_devices WHERE person = ? AND level != 'off')")
        .bind(&caller.person.id)
        .fetch_one(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    Ok(AtComputerKept { phones: phones && chosen(app, &caller.person.id).await?.after_seconds.is_some() })
}

/// What the phones may be told of, by its id.
#[derive(Clone, Copy)]
pub(crate) enum News<'a> {
    Answer(&'a str),
    Question(&'a str),
}

/// Waits while the person is at a computer that shows this news of `chat`, and says whether their phones are to be told
/// then. Anything the server cannot read tells the phones: a notice too many is better than one that never comes.
pub(crate) async fn reaches_phones(app: &App, person: &str, kind: PushKind, chat: &str, news: News<'_>) -> bool {
    let told = now_ms();
    if app.push_away.last(person, kind).is_none() || in_a_thread(app, chat).await {
        return true;
    }
    let mut stopping = app.stopping.subscribe();
    loop {
        // Read anew each time: the person may change it, or close the app, while this waits.
        let Ok(PushAway { after_seconds: Some(after) }) = chosen(app, person).await else { return true };
        let Some(used) = app.push_away.last(person, kind) else { return true };
        if matches!(news, News::Answer(_)) && used > told + LATE_MS {
            return false;
        }
        let now = now_ms();
        let left = used + i64::from(after) * 1000 + LATE_MS - now;
        if left <= 0 {
            return true;
        }
        if now - told > QUESTION_FOR_MS {
            return false;
        }
        tokio::select! {
            () = tokio::time::sleep(Duration::from_millis(left.unsigned_abs())) => {}
            // Nothing waits past the server's end: an answer goes now, and a question closes with the server.
            _ = crate::stopped(&mut stopping) => return matches!(news, News::Answer(_)) && still_news(app, person, news, told).await,
        }
        if !still_news(app, person, news, told).await {
            return false;
        }
    }
}

/// Whether what waited since `told` is still worth telling: a question that waits for its answer; an answer that is
/// still there and since which the person wrote nothing in its chat, from whichever device. The answer's own time will
/// not do: it is when the bot began, and the person may have written while it worked.
async fn still_news(app: &App, person: &str, news: News<'_>, told: i64) -> bool {
    match news {
        News::Question(card) => !matches!(app.hub.card(card).await, Ok(found) if found.as_ref().is_none_or(|c| c.state != CardState::Pending)),
        News::Answer(message) => {
            let kept = crate::asked_words::not_sent_by_key_sql();
            let there: Result<bool, _> = sqlx::query_scalar(&format!(
                "SELECT EXISTS (SELECT 1 FROM messages a WHERE a.id = ? AND NOT EXISTS (
                   SELECT 1 FROM messages WHERE chat = a.chat AND author_kind = 'person' AND author_id = ? AND created_at > ? AND {kept}))"
            ))
            .bind(message)
            .bind(person)
            .bind(told)
            .fetch_one(&app.hub.read)
            .await;
            there.unwrap_or(true)
        }
    }
}

/// The desktop app shows no notice of a chat that belongs to another one, so its news is only the phones'.
async fn in_a_thread(app: &App, chat: &str) -> bool {
    let top: Result<Option<bool>, _> = sqlx::query_scalar("SELECT thread_of IS NULL FROM chats WHERE id = ?").bind(chat).fetch_optional(&app.hub.read).await;
    !matches!(top, Ok(Some(true)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_counts_only_for_the_news_it_shows() {
        let c = Computers::default();
        c.used("ada", "mac", 1000, PushLevel::NeedsYou, 2000);
        assert_eq!(c.last("ada", PushKind::NeedsYou), Some(1000));
        assert_eq!(c.last("ada", PushKind::Reply), None, "answers would be shown nowhere");
        assert_eq!(c.last("bora", PushKind::NeedsYou), None);
        c.used("ada", "pc", 1500, PushLevel::All, 2000);
        assert_eq!((c.last("ada", PushKind::Reply), c.last("ada", PushKind::NeedsYou)), (Some(1500), Some(1500)), "the computer used last");
        // One whose notices were turned off no longer stands for the person.
        c.used("ada", "pc", 1900, PushLevel::Off, 2000);
        assert_eq!(c.last("ada", PushKind::Reply), None);
        // Nor does one nobody touched for longer than anyone may choose to wait.
        c.used("bora", "pc", 700_000, PushLevel::All, 700_000);
        assert_eq!(c.last("ada", PushKind::NeedsYou), None);
    }
}
