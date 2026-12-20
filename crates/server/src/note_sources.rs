//! The page a note was read from. A bot names it when it saves the note (`memory_write`'s `source`); each week the
//! page is read again with no AI, and when much of its text changed since, the bot that cited it gets a memory flag
//! on the note, for the person (or the bot, the next time it reads it) to say whether it still holds. The note itself
//! is never changed here: only a reader can tell whether a change touches it.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};

use sqlx::Row;

use crate::App;

/// How long a page rests between two looks, and how many pages one pass reads.
const EVERY_MS: i64 = 7 * 86_400_000;
const PER_PASS: i64 = 20;
/// The most of a page's text kept to compare with.
const PAGE_CHARS: usize = 20_000;
/// The share of a page's lines that differ past which it is another page, whatever the note says.
const REWRITTEN: f64 = 0.5;

static RUNNING: AtomicBool = AtomicBool::new(false);

/// The address a note was read from, kept for `bot`; another address starts the comparison over. Only an address the
/// bot may read without anyone being asked is kept: the server reads it later outside any turn, so it may not reach
/// further than the bot's own steps would. Whether it was kept.
pub async fn keep(app: &App, note: &str, bot: &str, url: &str) -> anyhow::Result<bool> {
    let url = url::Url::parse(url.trim())
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https"))
        .ok_or_else(|| anyhow::anyhow!("source is an http(s) address, not {url}"))?
        .to_string();
    if !allowed(app, bot, &url).await? {
        return Ok(false);
    }
    let mut conn = app.hub.writer().await;
    sqlx::query(
        "INSERT INTO note_sources (note, bot, url) VALUES (?, ?, ?)
         ON CONFLICT(note) DO UPDATE SET bot = excluded.bot, url = excluded.url,
             page = CASE WHEN note_sources.url = excluded.url THEN note_sources.page END,
             checked_at = CASE WHEN note_sources.url = excluded.url THEN note_sources.checked_at END",
    )
    .bind(note)
    .bind(bot)
    .bind(&url)
    .execute(&mut *conn)
    .await?;
    Ok(true)
}

/// Whether the server may read `url` for `bot` with nobody asked: as the bot's own steps could. A private address
/// (this computer, the local network) only for a bot with full access, which reaches them with its own commands; a
/// bot that asks first may at most have its web fetches allowed, which this server cannot hold to public addresses.
async fn allowed(app: &App, bot: &str, url: &str) -> anyhow::Result<bool> {
    if !crate::approvals::may_read_unasked(app, bot, url).await? {
        return Ok(false);
    }
    let public = reqwest::Url::parse(url).is_ok_and(|u| crate::outbound::Outbound::check(&u, false).is_ok());
    if public {
        return Ok(true);
    }
    Ok(app.hub.bot(bot).await?.is_some_and(|(_, b)| b.approval.is_none()))
}

/// What the bot is told after a note with a source was saved.
pub fn kept_words(kept: bool) -> &'static str {
    if kept {
        " Its page is looked at again each week."
    } else {
        " Its source was not kept: you read pages only when the person allows it, so the page is not looked at again by itself."
    }
}

fn lines(t: &str) -> BTreeSet<String> {
    t.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect()
}

/// Words too common to tie a line of a page to a note.
const COMMON: &[&str] = &[
    "from", "with", "that", "this", "your", "have", "will", "they", "them", "what", "when", "were", "been", "more", "only",
    "also", "than", "then", "into", "each", "about", "there", "their", "which", "would", "could", "should", "here",
    "page", "home", "click", "read", "contact", "ile", "için", "olarak", "daha", "gibi", "kadar", "veya", "sonra",
];

/// The words of a text that name something, folded: its numbers, and its words of four letters or more.
fn telling(t: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    let folded = crate::search::fold(t);
    let words = folded.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
    let (numbers, words): (Vec<&str>, Vec<&str>) = words.partition(|w| w.chars().any(|c| c.is_ascii_digit()));
    let words = words.into_iter().filter(|w| w.chars().count() >= 4 && !COMMON.contains(w));
    (numbers.into_iter().map(str::to_owned).collect(), words.map(str::to_owned).collect())
}

/// Whether a line of a page holds what the note says: a number of the note's, or two of its words.
fn holds_note(line: &str, note: &(BTreeSet<String>, BTreeSet<String>)) -> bool {
    let (numbers, words) = telling(line);
    !numbers.is_disjoint(&note.0) || words.intersection(&note.1).count() >= 2
}

/// The lines of the page that went and that came where they matter to the note: lines gone that held a number of the
/// note's or two of its words, and every line that came. Empty when nothing of the note's moved; the whole difference
/// when most of the page did. A date, a counter or an ad elsewhere on the page is no change.
fn changed_for(note: &str, old: &str, new: &str) -> Option<(Vec<String>, Vec<String>)> {
    let (a, b) = (lines(old), lines(new));
    let all = a.union(&b).count();
    let gone: Vec<String> = a.difference(&b).cloned().collect();
    let came: Vec<String> = b.difference(&a).cloned().collect();
    if all > 0 && (gone.len() + came.len()) as f64 / all as f64 >= REWRITTEN {
        return Some((gone, came));
    }
    let note = telling(note);
    let touched: Vec<String> = gone.into_iter().filter(|l| holds_note(l, &note)).collect();
    (!touched.is_empty()).then_some((touched, came))
}

/// What the person is shown of a change: the lines that went, then those that came, within `max` characters.
fn told(gone: &[String], came: &[String], max: usize) -> String {
    let mut out = String::new();
    for (sign, line) in gone.iter().map(|l| ('-', l)).chain(came.iter().map(|l| ('+', l))) {
        out.push(sign);
        out.push(' ');
        out.push_str(line);
        out.push('\n');
    }
    out.trim_end().chars().take(max).collect()
}

/// Reads again the pages whose week is over, a few at a time; one pass at once.
pub async fn check_due(app: &App) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Err(e) = pass(app, crate::now_ms()).await {
        tracing::warn!("looking at notes' pages again failed: {e:#}");
    }
    RUNNING.store(false, Ordering::SeqCst);
}

/// One pass at `now`: how many notes' pages were found changed.
pub async fn pass(app: &App, now: i64) -> anyhow::Result<usize> {
    let rows = sqlx::query(
        "SELECT s.note, s.bot, s.url, s.page, n.owner, n.text FROM note_sources s
           JOIN notes n ON n.id = s.note JOIN bots b ON b.id = s.bot
          WHERE (s.checked_at IS NULL OR s.checked_at <= ?) AND (n.expires_at IS NULL OR n.expires_at > ?) AND b.memory = 1
          ORDER BY s.checked_at IS NOT NULL, s.checked_at LIMIT ?",
    )
    .bind(now - EVERY_MS)
    .bind(now)
    .bind(PER_PASS)
    .fetch_all(&app.hub.read)
    .await?;
    let mut changed = 0;
    for r in rows {
        let (note, bot, url, old, owner, text): (String, String, String, Option<String>, String, String) =
            (r.get(0), r.get(1), r.get(2), r.get(3), r.get(4), r.get(5));
        // The bot's lists may have changed since the source was kept: a page it may no longer read unasked rests.
        if !allowed(app, &bot, &url).await? {
            sqlx::query("UPDATE note_sources SET checked_at = ? WHERE note = ?").bind(now).bind(&note).execute(&mut *app.hub.writer().await).await?;
            continue;
        }
        let page = match crate::fetch::read(app, &owner, &url).await {
            Ok(text) => Some(text.chars().take(PAGE_CHARS).collect::<String>()),
            // A page that cannot be read now is tried again next week; it says nothing about the note.
            Err(why) => {
                tracing::debug!(note, url, "a note's page could not be read: {why}");
                None
            }
        };
        let moved = match (&old, &page) {
            (Some(old), Some(new)) => changed_for(&text, old, new),
            _ => None,
        };
        let mut conn = app.hub.writer().await;
        sqlx::query("UPDATE note_sources SET page = COALESCE(?, page), checked_at = ?, changed_at = CASE WHEN ? THEN ? ELSE changed_at END WHERE note = ?")
            .bind(&page)
            .bind(now)
            .bind(moved.is_some())
            .bind(now)
            .bind(&note)
            .execute(&mut *conn)
            .await?;
        if let Some((gone, came)) = moved {
            changed += 1;
            flag(&mut conn, &owner, &bot, &note, &url, &told(&gone, &came, 1000), now).await?;
        }
    }
    Ok(changed)
}

/// Asks whether the note still holds, through the bot's memory flags: once while one is open, within their limit.
async fn flag(conn: &mut sqlx::SqliteConnection, owner: &str, bot: &str, note: &str, url: &str, seen: &str, now: i64) -> anyhow::Result<()> {
    let open: Option<String> = sqlx::query_scalar("SELECT id FROM memory_flags WHERE owner = ? AND bot = ? AND note = ? AND state = 'open' AND kind = 'wrong'")
        .bind(owner)
        .bind(bot)
        .bind(note)
        .fetch_optional(&mut *conn)
        .await?;
    if let Some(id) = open {
        sqlx::query("UPDATE memory_flags SET times = times + 1, last_at = ?, seen = ? WHERE id = ?").bind(now).bind(seen).bind(&id).execute(&mut *conn).await?;
        return Ok(());
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM memory_flags WHERE bot = ? AND owner = ? AND state = 'open'").bind(bot).bind(owner).fetch_one(&mut *conn).await?;
    if count >= crate::memory_flags::OPEN_PER_BOT {
        return Ok(());
    }
    let about: String = format!("The page this note was read from changed: {url}").chars().take(300).collect();
    sqlx::query(
        "INSERT INTO memory_flags (id, owner, bot, chat, turn, kind, about, seen, note, source, created_at, last_at)
         VALUES (?, ?, ?, NULL, NULL, 'wrong', ?, ?, ?, ?, ?, ?)",
    )
    .bind(crate::new_id())
    .bind(owner)
    .bind(bot)
    .bind(&about)
    .bind(seen)
    .bind(note)
    .bind(url)
    .bind(now)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_changed_where_the_note_reads_it_not_elsewhere() {
        let note = "The shop opens 9 to 18 on weekdays";
        let old = "Opening hours\nMon to Fri 9 to 18\nPrices from 120 TL\nUpdated 1 May";
        assert!(changed_for(note, old, &old.replace("1 May", "2 May")).is_none(), "a date moving");
        assert!(changed_for(note, old, &old.replace("120", "180")).is_none(), "a price the note does not hold");
        assert!(changed_for("Prices start at 120 TL", old, &old.replace("120", "180")).is_some());
        let (gone, came) = changed_for(note, old, &old.replace("9 to 18", "10 to 20")).unwrap();
        assert_eq!((gone, came), (vec!["Mon to Fri 9 to 18".to_owned()], vec!["Mon to Fri 10 to 20".to_owned()]));
        assert!(changed_for("Anything", old, "Closed for the summer\nSee you in September").is_some(), "another page");
        assert!(changed_for(note, "", "").is_none());
    }

    #[test]
    fn a_sidebar_line_with_common_words_is_no_change_on_a_long_page() {
        let note = "Shipping to Germany takes 5 working days with DHL";
        let mut page: Vec<String> = (0..40).map(|i| format!("Article line {i} about something else entirely")).collect();
        page.push("Shipping to Germany: 5 working days, DHL".into());
        page.push("Latest from the blog: what we learned this week".into());
        let old = page.join("\n");
        let new = old.replace("what we learned this week", "with new arrivals from this season");
        assert!(changed_for(note, &old, &new).is_none());
        assert!(changed_for(note, &old, &old.replace("5 working days, DHL", "7 working days, UPS")).is_some());
    }
}
