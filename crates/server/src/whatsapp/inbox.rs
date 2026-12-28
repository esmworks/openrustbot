//! The messages of the chats a link reads, kept for [`KEEP_DAYS`] so bots can read them and routines can start from
//! them. A message of a chat the link does not read leaves no trace, not even the chat's name. A message that looks
//! like a one-time code is kept without its words, so a code meant for the person never reaches a bot. A file is
//! fetched only for a chat that is read, and kept beside the link's messages, apart from the device keys.
//!
//! Each running device has one task here that takes its messages in the order they came; it never waits on a link or
//! an unlink, nor they on it. WhatsApp may hand the same message over twice, so a message is kept by its chat and id
//! and a second copy is let go.

use super::Incoming;
use crate::App;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::mpsc;

/// How long messages are kept, with their files.
pub const KEEP_DAYS: i64 = 30;
/// The most of a message's words kept.
const TEXT_MAX: usize = 16_000;

/// Takes one device's messages until it stops.
pub async fn follow(app: Arc<App>, link: String, mut messages: mpsc::UnboundedReceiver<Incoming>) {
    while let Some(m) = messages.recv().await {
        if m.missing.is_none()
            && let Some(said) = super::talk::mine(&m)
            && super::talk::heard(&app, &link, &said).await
        {
            continue;
        }
        match take(&app, &link, m).await {
            Ok(true) => crate::routine_whatsapp::nudge(&app, &link),
            Ok(false) => {}
            Err(e) => tracing::warn!("cannot keep a WhatsApp message: {e:#}"),
        }
    }
}

/// What one-time codes come with. Only these: a product's, an order's or an account's code ("ürün kodu 1234") is
/// business a bot must read.
const CODE_PHRASES: &[&str] = &[
    "doğrulama kod", "dogrulama kod", "onay kod", "giriş kod", "giris kod", "güvenlik kod", "guvenlik kod", "kodunuz", "tek kullanımlık",
    "tek kullanimlik", "şifre", "sifre", "parola", "verification code", "security code", "login code", "your code", "one-time", "one time password",
    "passcode",
];

/// Short words codes come with, which also stand inside other words ("hotpoint", "footprint"): these count only as
/// words of their own.
const CODE_WORDS: &[&str] = &["otp"];

/// Whether a message looks like a one-time code: a run of four to eight digits (`123 456` and `123-456` count as one)
/// beside words codes come with.
pub fn looks_like_code(text: &str) -> bool {
    let lower = text.to_lowercase();
    let word_of_its_own = |w: &str| lower.split(|c: char| !c.is_alphanumeric()).any(|part| part == w);
    if !CODE_PHRASES.iter().any(|w| lower.contains(w)) && !CODE_WORDS.iter().any(|w| word_of_its_own(w)) {
        return false;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut run = 0usize;
    for (i, c) in chars.iter().enumerate() {
        if c.is_ascii_digit() {
            run += 1;
            continue;
        }
        let joins = matches!(c, ' ' | '-') && run > 0 && chars.get(i + 1).is_some_and(char::is_ascii_digit);
        if joins {
            continue;
        }
        if (4..=8).contains(&run) {
            return true;
        }
        run = 0;
    }
    (4..=8).contains(&run)
}

/// Keeps a message, if its chat is read; whether it was a new one from someone else. One that came without its content
/// is kept as a place for it, which wakes no routine: there is nothing to act on, and the message itself may follow.
pub async fn take(app: &App, link: &str, m: Incoming) -> anyhow::Result<bool> {
    if !super::chats::reads(app, link, &m.chat).await? {
        return note_writer(app, link, m).await.map(|()| false);
    }
    let theirs = !m.from_me && m.missing.is_none();
    let withheld = m.missing.is_some() || looks_like_code(&m.text);
    let text: String = if withheld { String::new() } else { super::mentions::named(app, link, &m.text, &m.mentions).await?.chars().take(TEXT_MAX).collect() };
    // The other side's own name names a direct chat; a group keeps its subject.
    let name = (!m.group && !m.from_me).then(|| m.sender_name.trim().to_owned()).filter(|n| !n.is_empty());
    let file_name = m.file.as_ref().map(|f| f.name.clone());
    let file_mime = m.file.as_ref().and_then(|f| f.mime.clone());
    let kept = {
        let mut w = app.hub.writer().await;
        sqlx::query(
            "INSERT INTO whatsapp_chats (link, chat, group_chat, name, last_at) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (link, chat) DO UPDATE SET name = COALESCE(excluded.name, name), last_at = MAX(COALESCE(last_at, 0), excluded.last_at)",
        )
        .bind(link)
        .bind(&m.chat)
        .bind(m.group)
        .bind(&name)
        .bind(m.at)
        .execute(&mut *w)
        .await?;
        let kept_at = kept_now(&mut w, link, &m.chat).await?;
        if m.missing.is_none() {
            // The message itself takes the place kept for it.
            sqlx::query("DELETE FROM whatsapp_messages WHERE link = ? AND chat = ? AND id = ? AND missing IS NOT NULL").bind(link).bind(&m.chat).bind(&m.id).execute(&mut *w).await?;
        }
        let kept = sqlx::query(
            "INSERT OR IGNORE INTO whatsapp_messages (link, chat, id, sender, sender_name, from_me, at, text, withheld, quoted, file_name, file_mime, kept_at, mentions_me, missing)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(link)
        .bind(&m.chat)
        .bind(&m.id)
        .bind(&m.sender)
        .bind(Some(m.sender_name.trim()).filter(|n| !n.is_empty()))
        .bind(m.from_me)
        .bind(m.at)
        .bind(&text)
        .bind(withheld)
        .bind(&m.quoted)
        .bind(&file_name)
        .bind(&file_mime)
        .bind(kept_at)
        .bind(m.mentions_me)
        .bind(m.missing.map(super::Missing::word))
        .execute(&mut *w)
        .await?
        .rows_affected()
            > 0;
        if kept && m.missing.is_none() {
            mark_kept(&mut w, link, &m.chat, kept_at).await?;
        }
        kept
    };
    // A second copy of a message kept already brings nothing new.
    if !kept {
        return Ok(false);
    }
    if let Some(file) = m.file {
        let (stored, error) = match fetch(app, link, &m.id, file).await {
            Ok(stored) => (Some(stored), None),
            Err(why) => (None, Some(why)),
        };
        let mut w = app.hub.writer().await;
        sqlx::query("UPDATE whatsapp_messages SET file = ?, file_error = ? WHERE link = ? AND chat = ? AND id = ?")
            .bind(stored)
            .bind(error)
            .bind(link)
            .bind(&m.chat)
            .bind(&m.id)
            .execute(&mut *w)
            .await?;
    }
    Ok(theirs)
}

/// A link that reads only chosen chats still lists who wrote, by name and without their words, so the person can
/// choose them; a chat set aside, a group, or a link that reads nothing notes nothing.
async fn note_writer(app: &App, link: &str, m: Incoming) -> anyhow::Result<()> {
    if m.group || m.from_me {
        return Ok(());
    }
    let name = Some(m.sender_name.trim()).filter(|n| !n.is_empty());
    let mut w = app.hub.writer().await;
    sqlx::query(
        "INSERT INTO whatsapp_chats (link, chat, group_chat, name, last_at)
         SELECT ?1, ?2, 0, ?3, ?4 FROM whatsapp_links WHERE id = ?1 AND reads = 'chosen'
         ON CONFLICT (link, chat) DO UPDATE SET name = COALESCE(excluded.name, name), last_at = MAX(COALESCE(last_at, 0), excluded.last_at)
         WHERE rule IS NULL",
    )
    .bind(link)
    .bind(&m.chat)
    .bind(name)
    .bind(m.at)
    .execute(&mut *w)
    .await?;
    Ok(())
}

/// The folder a link's files are kept in.
pub fn media_dir(app: &App, link: &str) -> PathBuf {
    app.config.data_dir.join("whatsapp-media").join(link)
}

/// Where a kept file is, by the name `fetch` gave it.
pub fn file_path(app: &App, link: &str, stored: &str) -> Option<PathBuf> {
    // Only a name this module wrote: no folder in it, nothing that climbs out.
    (!stored.is_empty() && !stored.contains(['/', '\\']) && stored != "." && stored != "..").then(|| media_dir(app, link).join(stored))
}

/// Fetches a message's file into the link's folder, giving back the name it is kept by, or why it could not be.
async fn fetch(app: &App, link: &str, id: &str, file: super::Attachment) -> Result<String, String> {
    if file.size.is_some_and(|s| s > crate::files::MAX_BYTES) {
        return Err("too large".into());
    }
    let bytes = match tokio::time::timeout(std::time::Duration::from_secs(120), (file.fetch)()).await {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(e)) => return Err(format!("{e:#}")),
        Err(_) => return Err("WhatsApp did not give the file in time".into()),
    };
    if bytes.len() as u64 > crate::files::MAX_BYTES {
        return Err("too large".into());
    }
    let name = crate::files::clean_name(&file.name).unwrap_or_else(|| "file".into());
    let safe_id: String = id.chars().filter(char::is_ascii_alphanumeric).take(40).collect();
    let stored = format!("{safe_id}-{name}");
    let dir = media_dir(app, link);
    let write = async {
        tokio::fs::create_dir_all(&dir).await?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            tokio::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).await?;
        }
        tokio::fs::write(dir.join(&stored), &bytes).await
    };
    write.await.map_err(|e| format!("cannot keep the file: {e}"))?;
    Ok(stored)
}

/// Removes one kept file.
pub fn remove_file(app: &App, link: &str, stored: &str) {
    if let Some(path) = file_path(app, link, stored) {
        let _ = std::fs::remove_file(path);
    }
}

/// Removes every file a link kept.
pub fn remove_media(app: &App, link: &str) {
    let _ = std::fs::remove_dir_all(media_dir(app, link));
}

/// Removes what is older than [`KEEP_DAYS`]: messages with their files, chats nothing is left of and no rule names,
/// and drafts long done.
pub async fn prune(app: &App, now: i64) {
    let before = now - KEEP_DAYS * 86_400_000;
    let files: Vec<(String, String)> = match sqlx::query_as("SELECT link, file FROM whatsapp_messages WHERE at < ? AND file IS NOT NULL").bind(before).fetch_all(&app.hub.read).await {
        Ok(files) => files,
        Err(e) => return tracing::warn!("cannot look for old WhatsApp messages: {e:#}"),
    };
    let done = async {
        let mut w = app.hub.writer().await;
        sqlx::query("DELETE FROM whatsapp_messages WHERE at < ?").bind(before).execute(&mut *w).await?;
        sqlx::query(
            "DELETE FROM whatsapp_chats WHERE rule IS NULL AND group_chat = 0 AND COALESCE(last_at, 0) < ?
             AND NOT EXISTS (SELECT 1 FROM whatsapp_messages m WHERE m.link = whatsapp_chats.link AND m.chat = whatsapp_chats.chat)",
        )
        .bind(before)
        .execute(&mut *w)
        .await?;
        sqlx::query("DELETE FROM whatsapp_drafts WHERE state != 'draft' AND COALESCE(done_at, created_at) < ?").bind(before).execute(&mut *w).await?;
        anyhow::Ok(())
    };
    if let Err(e) = done.await {
        return tracing::warn!("cannot remove old WhatsApp messages: {e:#}");
    }
    for (link, file) in files {
        remove_file(app, &link, &file);
    }
}

/// A kept message, as bots and routines read it.
#[derive(Debug, Clone)]
pub struct Kept {
    pub chat: String,
    pub id: String,
    pub sender: Option<String>,
    pub sender_name: Option<String>,
    pub from_me: bool,
    pub at: i64,
    pub text: String,
    pub withheld: bool,
    pub file_name: Option<String>,
    pub file: Option<String>,
    pub file_error: Option<String>,
    /// Its writer named the person with an @.
    pub mentions_me: bool,
    /// Why its content is not here ([`super::Missing`], by its word).
    pub missing: Option<String>,
    /// The message it answers, when it answers one.
    pub answers: Option<Answered>,
}

/// The message another one answers, as far as it is kept.
#[derive(Debug, Clone)]
pub enum Answered {
    Kept { who: String, words: String },
    /// Written before the chat was read, or removed since.
    Gone,
}

impl Answered {
    fn of(chat: &HashMap<String, Answered>, quoted: Option<&str>) -> Option<Self> {
        quoted.filter(|q| !q.is_empty()).map(|q| chat.get(q).cloned().unwrap_or(Answered::Gone))
    }
}

type KeptColumns = (String, String, Option<String>, Option<String>, bool, i64, String, bool, Option<String>, Option<String>, Option<String>, bool, Option<String>, Option<String>);

const KEPT: &str = "SELECT chat, id, sender, sender_name, from_me, at, text, withheld, file_name, file, file_error, mentions_me, missing, quoted FROM whatsapp_messages";

fn from_kept((chat, id, sender, sender_name, from_me, at, text, withheld, file_name, file, file_error, mentions_me, missing, quoted): KeptColumns, answered: &HashMap<String, Answered>) -> Kept {
    let answers = Answered::of(answered, quoted.as_deref());
    Kept { chat, id, sender, sender_name, from_me, at, text, withheld, file_name, file, file_error, mentions_me, missing, answers }
}

/// The kept messages of a chat that those of `quoted` answer, by their ids.
async fn answered(app: &App, link: &str, chat: &str, quoted: impl Iterator<Item = &str>) -> anyhow::Result<HashMap<String, Answered>> {
    let ids: std::collections::HashSet<&str> = quoted.filter(|q| !q.is_empty()).collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    type Row = (String, Option<String>, Option<String>, bool, String, bool, Option<String>, bool);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT id, sender, sender_name, from_me, text, withheld, file_name, missing IS NOT NULL FROM whatsapp_messages
         WHERE link = ? AND chat = ? AND id IN (SELECT value FROM json_each(?))",
    )
    .bind(link)
    .bind(chat)
    .bind(serde_json::to_string(&ids)?)
    .fetch_all(&app.hub.read)
    .await?;
    // Told between double quotes: one of its own would end the quote, and the rest would read as said by who answers.
    let plain = |text: &str| crate::chatapp_in::one_line(text, QUOTE_MAX).map(|t| t.replace('"', "'"));
    let told = |(id, sender, name, from_me, text, withheld, file, missing): Row| {
        let words = match (withheld, plain(&text), file) {
            _ if missing => "a message that could not be read here".to_owned(),
            (true, ..) => "a one-time code".to_owned(),
            (_, Some(words), _) => words,
            (_, None, Some(file)) => format!("the file {}", plain(&file).unwrap_or_default()),
            (_, None, None) => "a message without words".to_owned(),
        };
        (id, Answered::Kept { who: plain(&writer(from_me, name.as_deref(), sender.as_deref())).unwrap_or_default(), words })
    };
    Ok(rows.into_iter().map(told).collect())
}

/// The newest `limit` messages of a chat, oldest first.
pub async fn latest(app: &App, link: &str, chat: &str, limit: i64) -> anyhow::Result<Vec<Kept>> {
    let mut rows: Vec<KeptColumns> =
        sqlx::query_as(&format!("{KEPT} WHERE link = ? AND chat = ? ORDER BY at DESC, rowid DESC LIMIT ?")).bind(link).bind(chat).bind(limit).fetch_all(&app.hub.read).await?;
    rows.reverse();
    let answered = answered(app, link, chat, rows.iter().filter_map(|r| r.13.as_deref())).await?;
    Ok(rows.into_iter().map(|r| from_kept(r, &answered)).collect())
}

/// The chats of a link whose newest message to be kept came late (the link was down), each with when it was kept: by the
/// time it was written it looks older than what was read since.
pub async fn late(app: &App, link: &str) -> anyhow::Result<HashMap<String, i64>> {
    let rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT chat, kept_at FROM whatsapp_chats WHERE link = ? AND kept_at > last_at + ?").bind(link).bind(LATE_MS).fetch_all(&app.hub.read).await?;
    Ok(rows.into_iter().collect())
}

/// How much of the message another one answers is told with it.
const QUOTE_MAX: usize = 300;

/// How long after it was written a message is kept before it counts as late.
const LATE_MS: i64 = 60_000;

/// The chats of a link where words to the person wait, each with when the first of them that nothing from the person
/// followed came. Only written answers and files are kept, so a reaction, a sticker, a location or a contact the person
/// answered with does not count. In a group only a message that mentions them counts: the rest is seldom said to them.
pub async fn unanswered(app: &App, link: &str) -> anyhow::Result<HashMap<String, i64>> {
    let rows: Vec<(String, i64)> = sqlx::query_as(
        "SELECT m.chat, MIN(m.at) FROM whatsapp_messages m JOIN whatsapp_chats c ON c.link = m.link AND c.chat = m.chat
          WHERE m.link = ?1 AND (c.group_chat = 0 OR m.mentions_me = 1) AND m.from_me = 0
            AND NOT EXISTS (SELECT 1 FROM whatsapp_messages o WHERE o.link = m.link AND o.chat = m.chat AND o.from_me = 1
                             AND (o.at > m.at OR o.at = m.at AND o.rowid > m.rowid))
          GROUP BY m.chat",
    )
    .bind(link)
    .fetch_all(&app.hub.read)
    .await?;
    Ok(rows.into_iter().collect())
}

/// When a message of `chat` kept now is kept: the server's time, and later than every message of the chat kept
/// before it, so what came after a message is told by this time even when two come in one millisecond.
pub(super) async fn kept_now(w: &mut sqlx::SqliteConnection, link: &str, chat: &str) -> anyhow::Result<i64> {
    let last: Option<i64> = sqlx::query_scalar("SELECT kept_at FROM whatsapp_chats WHERE link = ? AND chat = ?").bind(link).bind(chat).fetch_optional(&mut *w).await?.flatten();
    Ok(crate::now_ms().max(last.map_or(0, |l| l + 1)))
}

/// Notes that a message of `chat` was kept at `kept_at`.
pub(super) async fn mark_kept(w: &mut sqlx::SqliteConnection, link: &str, chat: &str, kept_at: i64) -> anyhow::Result<()> {
    sqlx::query("UPDATE whatsapp_chats SET kept_at = MAX(COALESCE(kept_at, 0), ?) WHERE link = ? AND chat = ?").bind(kept_at).bind(link).bind(chat).execute(&mut *w).await?;
    Ok(())
}

/// The messages of a chat kept after `after` and up to `until` (the server's Unix milliseconds of [`kept_now`]), each
/// with when it was kept, in the order they were kept.
pub async fn kept_between(app: &App, link: &str, chat: &str, after: i64, until: i64, limit: i64) -> anyhow::Result<Vec<(i64, Kept)>> {
    type Row = (i64, String, String, Option<String>, Option<String>, bool, i64, String, bool, Option<String>, Option<String>, Option<String>, bool, Option<String>, Option<String>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT kept_at, chat, id, sender, sender_name, from_me, at, text, withheld, file_name, file, file_error, mentions_me, missing, quoted FROM whatsapp_messages
         WHERE link = ? AND chat = ? AND kept_at > ? AND kept_at <= ? ORDER BY kept_at, rowid LIMIT ?",
    )
    .bind(link)
    .bind(chat)
    .bind(after)
    .bind(until)
    .bind(limit)
    .fetch_all(&app.hub.read)
    .await?;
    let answered = answered(app, link, chat, rows.iter().filter_map(|r| r.14.as_deref())).await?;
    Ok(rows.into_iter().map(|(kept_at, c, i, s, n, me, at, t, w, fname, f, fe, to, no, q)| (kept_at, from_kept((c, i, s, n, me, at, t, w, fname, f, fe, to, no, q), &answered))).collect())
}

/// Who wrote a message, as a bot is told it.
fn writer(from_me: bool, name: Option<&str>, number: Option<&str>) -> String {
    match (from_me, name, number) {
        (true, ..) => "me".to_owned(),
        (_, Some(name), Some(number)) => format!("{name} (+{number})"),
        (_, Some(name), None) => name.to_owned(),
        (_, None, Some(number)) => format!("+{number}"),
        (_, None, None) => "someone".to_owned(),
    }
}

/// A message as a line a bot reads: when, who, what, and the file with it.
pub fn line(m: &Kept, file_note: Option<&str>) -> String {
    let who = writer(m.from_me, m.sender_name.as_deref(), m.sender.as_deref());
    let to = if m.mentions_me { " (mentions the person)" } else { "" };
    let answers = match &m.answers {
        Some(Answered::Kept { who, words }) => format!(" (answers {who}: \"{words}\")"),
        Some(Answered::Gone) => " (answers an earlier message that is not kept)".to_owned(),
        None => String::new(),
    };
    let mut line = format!("[{}] {who}{to}{answers}: ", crate::tools::iso(m.at));
    if let Some(why) = m.missing.as_deref() {
        line.push_str(match why {
            "view_once" => "(a view-once message: WhatsApp shows it on the phone only, so what it holds is not known here)",
            _ => "(a message that could not be read here; the phone may show it)",
        });
    } else if m.withheld {
        line.push_str("(a one-time code; its words were not kept)");
    } else {
        line.push_str(&m.text);
    }
    if let Some(name) = &m.file_name {
        match (&m.file, &m.file_error, file_note) {
            (Some(_), _, Some(note)) => line.push_str(&format!("\n  file: {name} ({note})")),
            (Some(_), _, None) => line.push_str(&format!("\n  file: {name}")),
            (None, Some(why), _) => line.push_str(&format!("\n  file: {name} (not fetched: {why})")),
            (None, None, _) => line.push_str(&format!("\n  file: {name} (not fetched)")),
        }
    }
    line
}

#[cfg(test)]
mod tests {
    use super::looks_like_code;

    #[test]
    fn a_code_is_known_by_its_digits_and_the_words_around_them() {
        assert!(looks_like_code("WhatsApp kodunuz: 123-456"));
        assert!(looks_like_code("Your verification code is 482913"));
        assert!(looks_like_code("Giriş için şifreniz 4821"));
        assert!(!looks_like_code("Fiyat 12500 TL olur"), "digits alone are not a code");
        assert!(!looks_like_code("Doğrulama kodunu gönderirim"), "the words alone are not a code");
        assert!(!looks_like_code("Ürün kodu 1234, stok kodu 5678"), "a product's code is business");
        assert!(!looks_like_code("şifre 12"), "too short to be a code");
        assert!(looks_like_code("Your OTP: 739201"));
        assert!(!looks_like_code("Hotpoint fırın 2024 modeli 12500 TL"), "otp inside a word is not the word");
        assert!(!looks_like_code("Carbon footprint 2024 report"));
    }
}
