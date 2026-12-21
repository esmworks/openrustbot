//! What bots remember: notes about a bot's work, seen in that bot's chats, and notes about a person, seen by all
//! of the person's bots.
//!
//! A note is either always given to the agent (in its instructions, within a byte budget per scope) or found with
//! `memory_search`. Search is SQLite FTS5 over the folded text (see `search.rs`), ranked by bm25; any word may match,
//! and words of six letters or more also match by their stem (all but the last three letters, at least four), so
//! Turkish suffixes (`kestaneler`, `kestaneyi`) find each other. Finding by meaning is `memory_meaning.rs`, which
//! builds on the keyword search here.
//!
//! A note may carry an end time. Once it has passed, the note is left out of what the agent is given and of search,
//! and stays in the list for the person.

use crate::hub::Hub;
use crate::note_history::Entry;
use crate::search::fold;
use i18n::{Key, Locale, Text};
use protocol::Note;
use sqlx::sqlite::SqliteRow;
use sqlx::{Row, SqlitePool};

/// The longest note, in characters.
pub const TEXT_MAX: usize = 2000;
/// The most notes of one scope.
pub const PER_SCOPE: i64 = 500;
/// Bytes of text the notes that are always given may take: for a bot, and for a person.
pub const BOT_BUDGET: u64 = 8192;
pub const PERSON_BUDGET: u64 = 4096;

/// Whose notes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scope<'a> {
    /// About a bot's work.
    Bot(&'a str),
    /// About the person, for all their bots.
    Person,
}

impl Scope<'_> {
    fn bot(&self) -> Option<&str> {
        match self {
            Scope::Bot(b) => Some(b),
            Scope::Person => None,
        }
    }

    pub fn budget(&self) -> u64 {
        match self {
            Scope::Bot(_) => BOT_BUDGET,
            Scope::Person => PERSON_BUDGET,
        }
    }
}

#[derive(Debug)]
pub enum Error {
    /// Not done, for a reason the person or the agent can act on.
    Refused(Text),
    Other(anyhow::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // An agent reads it; agents get English.
            Error::Refused(why) => f.write_str(&why.render(Locale::En)),
            Error::Other(e) => write!(f, "{e:#}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<sqlx::Error> for Error {
    fn from(e: sqlx::Error) -> Self {
        Error::Other(e.into())
    }
}

impl From<anyhow::Error> for Error {
    fn from(e: anyhow::Error) -> Self {
        Error::Other(e)
    }
}

type Result<T> = std::result::Result<T, Error>;

pub(crate) const COLUMNS: &str = "id, bot, text, essential, origin, updated_at, expires_at, source_chat, source_message, source_at";

pub(crate) fn note_from(r: &SqliteRow) -> Note {
    Note {
        id: r.get("id"),
        bot: r.get("bot"),
        text: r.get("text"),
        essential: r.get::<i64, _>("essential") != 0,
        origin: r.get("origin"),
        updated_at: r.get("updated_at"),
        expires_at: r.get("expires_at"),
        source: source_from(r),
    }
}

/// Where the note was learned, while its chat is there.
fn source_from(r: &SqliteRow) -> Option<protocol::NoteSource> {
    let chat: Option<String> = r.get("source_chat");
    let message: Option<String> = r.get("source_message");
    let at: Option<i64> = r.get("source_at");
    Some(protocol::NoteSource { chat: chat?, message: message?, at: at? })
}

fn clean(text: &str) -> Result<String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Error::Refused(Key::NoteNeedsText.into()));
    }
    if text.chars().count() > TEXT_MAX {
        return Err(Error::Refused(Text::with(Key::NoteTooLong, [("max", TEXT_MAX.to_string())])));
    }
    Ok(text.to_owned())
}

fn over_budget(scope: Scope) -> Error {
    let key = if matches!(scope, Scope::Bot(_)) { Key::NotesBudgetBot } else { Key::NotesBudgetPerson };
    Error::Refused(Text::with(key, [("bytes", scope.budget().to_string())]))
}

/// A scope's notes, those always given first, newest first.
pub async fn list(read: &SqlitePool, owner: &str, scope: Scope<'_>) -> anyhow::Result<protocol::Notes> {
    let rows = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM notes WHERE owner = ? AND bot IS ? ORDER BY essential DESC, updated_at DESC, id"
    ))
    .bind(owner)
    .bind(scope.bot())
    .fetch_all(read)
    .await?;
    let notes: Vec<Note> = rows.iter().map(note_from).collect();
    let now = crate::now_ms();
    let essential_bytes = notes.iter().filter(|n| n.essential && n.expires_at.is_none_or(|t| t > now)).map(|n| n.text.len() as u64).sum();
    Ok(protocol::Notes { notes, essential_bytes, essential_budget: scope.budget() })
}

/// A note and its owner.
pub async fn get<'e>(read: impl sqlx::SqliteExecutor<'e>, id: &str) -> anyhow::Result<Option<(String, Note)>> {
    let row = sqlx::query(&format!("SELECT owner, {COLUMNS} FROM notes WHERE id = ?")).bind(id).fetch_optional(read).await?;
    Ok(row.map(|r| (r.get("owner"), note_from(&r))))
}

async fn essential_bytes(conn: &mut sqlx::SqliteConnection, owner: &str, scope: Scope<'_>, except: Option<&str>) -> Result<u64> {
    let used: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(LENGTH(CAST(text AS BLOB))), 0) FROM notes
         WHERE owner = ? AND bot IS ? AND essential = 1 AND id IS NOT ? AND (expires_at IS NULL OR expires_at > ?)",
    )
    .bind(owner)
    .bind(scope.bot())
    .bind(except)
    .bind(crate::now_ms())
    .fetch_one(conn)
    .await?;
    Ok(used as u64)
}

/// Writes a note; the same text in the same scope is kept once. Returns the note and whether it is new. `expires_at`
/// ends the note (Unix milliseconds). Writing the text of a note that has run out brings it back with the new end.
pub async fn create(hub: &Hub, owner: &str, scope: Scope<'_>, text: &str, essential: bool, origin: &str, expires_at: Option<i64>) -> Result<(Note, bool)> {
    let mut conn = hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    let made = create_in(&mut tx, owner, scope, text, essential, origin, expires_at).await?;
    tx.commit().await?;
    Ok(made)
}

/// As [`create`], within a transaction of the caller's, which keeps something of its own with the note.
pub(crate) async fn create_in(tx: &mut sqlx::SqliteConnection, owner: &str, scope: Scope<'_>, text: &str, essential: bool, origin: &str, expires_at: Option<i64>) -> Result<(Note, bool)> {
    let text = clean(&kept(text, origin))?;
    let same = sqlx::query(&format!("SELECT {COLUMNS} FROM notes WHERE owner = ? AND bot IS ? AND text = ?"))
        .bind(owner)
        .bind(scope.bot())
        .bind(&text)
        .fetch_optional(&mut *tx)
        .await?;
    if let Some(r) = same {
        let mut note = note_from(&r);
        let now = crate::now_ms();
        if note.expires_at.is_some_and(|t| t <= now) {
            sqlx::query("UPDATE notes SET expires_at = ?, updated_at = ? WHERE id = ?").bind(expires_at).bind(now).bind(&note.id).execute(&mut *tx).await?;
            note.expires_at = expires_at;
            note.updated_at = now;
        }
        return Ok((note, false));
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notes WHERE owner = ? AND bot IS ?")
        .bind(owner)
        .bind(scope.bot())
        .fetch_one(&mut *tx)
        .await?;
    if count >= PER_SCOPE {
        return Err(Error::Refused(Text::with(Key::NotesFull, [("max", PER_SCOPE.to_string())])));
    }
    if essential && essential_bytes(&mut *tx, owner, scope, None).await? + text.len() as u64 > scope.budget() {
        return Err(over_budget(scope));
    }
    let now = crate::now_ms();
    let note = Note { id: crate::new_id(), bot: scope.bot().map(Into::into), text, essential, origin: origin.into(), updated_at: now, expires_at, source: None };
    sqlx::query("INSERT INTO notes (id, owner, bot, text, essential, origin, created_at, updated_at, expires_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(&note.id)
        .bind(owner)
        .bind(&note.bot)
        .bind(&note.text)
        .bind(essential)
        .bind(origin)
        .bind(now)
        .bind(now)
        .bind(expires_at)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO notes_fts (folded, note) VALUES (?, ?)").bind(crate::search::indexed(&note.text)).bind(&note.id).execute(&mut *tx).await?;
    let entry = Entry { note: &note.id, owner, bot: note.bot.as_deref(), action: "write", before: None, after: Some(&note.text), by: origin };
    crate::note_history::record(&mut *tx, entry).await?;
    Ok((note, true))
}

/// Brings back a forgotten note under its own id, as the person's, so what pointed at it points at it again.
pub async fn bring_back(hub: &Hub, owner: &str, scope: Scope<'_>, id: &str, text: &str) -> Result<Note> {
    let text = clean(text)?;
    let mut conn = hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM notes WHERE owner = ? AND bot IS ?").bind(owner).bind(scope.bot()).fetch_one(&mut *tx).await?;
    if count >= PER_SCOPE {
        return Err(Error::Refused(Text::with(Key::NotesFull, [("max", PER_SCOPE.to_string())])));
    }
    if let Some(bot) = scope.bot() {
        let here: Option<i64> = sqlx::query_scalar("SELECT 1 FROM bots WHERE id = ?").bind(bot).fetch_optional(&mut *tx).await?;
        if here.is_none() {
            return Err(Error::Refused(Key::NoteChangedSince.into()));
        }
    }
    let now = crate::now_ms();
    let note = Note { id: id.into(), bot: scope.bot().map(Into::into), text, essential: false, origin: "person".into(), updated_at: now, expires_at: None, source: None };
    sqlx::query("INSERT INTO notes (id, owner, bot, text, essential, origin, created_at, updated_at) VALUES (?, ?, ?, ?, 0, 'person', ?, ?)")
        .bind(&note.id)
        .bind(owner)
        .bind(&note.bot)
        .bind(&note.text)
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO notes_fts (folded, note) VALUES (?, ?)").bind(crate::search::indexed(&note.text)).bind(&note.id).execute(&mut *tx).await?;
    let entry = Entry { note: &note.id, owner, bot: note.bot.as_deref(), action: "write", before: None, after: Some(&note.text), by: "person" };
    crate::note_history::record(&mut tx, entry).await?;
    tx.commit().await?;
    Ok(note)
}

/// Changes a note's text, whether it is always given, or when it ends (`Some(None)` removes the end).
pub async fn update(hub: &Hub, id: &str, text: Option<&str>, essential: Option<bool>, origin: &str, expires: Option<Option<i64>>) -> Result<Note> {
    change(hub, id, text, essential, origin, expires, None).await
}

/// Who a review writes for. It may change only what an agent wrote, never what the person wrote or pinned, and only
/// in the notes the bot sees for that person.
#[derive(Clone, Copy)]
pub struct Reviewer<'a> {
    pub owner: &'a str,
    pub bot: &'a str,
    /// Who the note's history names: `review` or `tidy`.
    pub by: &'a str,
    /// The text each note had when the model read it, when the model took long enough for a note to change meanwhile:
    /// one changed since, or not read, is left as it is, so newer words are never put back to what the model saw.
    pub seen: Option<&'a std::collections::HashMap<String, String>>,
}

impl Reviewer<'_> {
    /// Whether a review may change or forget this note, read at the moment of the change.
    fn may(&self, owner: &str, note: &Note) -> bool {
        owner == self.owner
            && note.bot.as_deref().is_none_or(|b| b == self.bot)
            && note.origin == "bot"
            && !note.essential
            && self.seen.is_none_or(|seen| seen.get(&note.id) == Some(&note.text))
    }
}

/// Changes the text of a note a review may change; the person's own and pinned notes are refused.
pub async fn update_for_review(hub: &Hub, who: Reviewer<'_>, id: &str, text: &str) -> Result<Note> {
    change(hub, id, Some(text), None, "bot", None, Some(who)).await
}

async fn change(hub: &Hub, id: &str, text: Option<&str>, essential: Option<bool>, origin: &str, expires: Option<Option<i64>>, guard: Option<Reviewer<'_>>) -> Result<Note> {
    let mut conn = hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    let note = change_in(&mut tx, id, text, essential, origin, expires, guard).await?;
    tx.commit().await?;
    Ok(note)
}

/// As [`update`], within a transaction of the caller's, which looked at the note or keeps something of its own with it.
pub(crate) async fn change_in(
    tx: &mut sqlx::SqliteConnection,
    id: &str,
    text: Option<&str>,
    essential: Option<bool>,
    origin: &str,
    expires: Option<Option<i64>>,
    guard: Option<Reviewer<'_>>,
) -> Result<Note> {
    let text = text.map(|t| clean(&kept(t, origin))).transpose()?;
    let Some(row) = sqlx::query(&format!("SELECT owner, {COLUMNS} FROM notes WHERE id = ?")).bind(id).fetch_optional(&mut *tx).await? else {
        return Err(Error::Refused(Key::NoSuchNote.into()));
    };
    let owner: String = row.get("owner");
    let mut note = note_from(&row);
    if guard.is_some_and(|g| !g.may(&owner, &note)) {
        return Err(Error::Refused(Key::NoSuchNote.into()));
    }
    let before = note.text.clone();
    let scope = match note.bot.as_deref() {
        Some(b) => Scope::Bot(b),
        None => Scope::Person,
    };
    if let Some(t) = text {
        note.text = t;
    }
    if let Some(e) = essential {
        note.essential = e;
    }
    if let Some(e) = expires {
        note.expires_at = e;
    }
    if note.essential && essential_bytes(&mut *tx, &owner, scope, Some(id)).await? + note.text.len() as u64 > scope.budget() {
        return Err(over_budget(scope));
    }
    // New words are not what the old message taught, whoever wrote them (the person, a tidy-up, a meeting): the
    // caller that knows where they came from keeps that afterwards. Pinning or an end leaves the words as they were.
    let rewritten = before != note.text;
    if rewritten {
        note.source = None;
    }
    note.origin = origin.into();
    note.updated_at = crate::now_ms();
    if rewritten {
        sqlx::query("UPDATE notes SET source_chat = NULL, source_message = NULL, source_at = NULL WHERE id = ?").bind(id).execute(&mut *tx).await?;
    }
    sqlx::query("UPDATE notes SET text = ?, essential = ?, origin = ?, updated_at = ?, expires_at = ? WHERE id = ?")
        .bind(&note.text)
        .bind(note.essential)
        .bind(&note.origin)
        .bind(note.updated_at)
        .bind(note.expires_at)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM notes_fts WHERE note = ?").bind(id).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO notes_fts (folded, note) VALUES (?, ?)").bind(crate::search::indexed(&note.text)).bind(id).execute(&mut *tx).await?;
    if before != note.text {
        let by = guard.map_or(origin, |g| g.by);
        let entry = Entry { note: id, owner: &owner, bot: note.bot.as_deref(), action: "update", before: Some(&before), after: Some(&note.text), by };
        crate::note_history::record(&mut *tx, entry).await?;
    }
    Ok(note)
}

/// Forgets a note; returns it, or `None` when there was none. `by` is who the history names: `person` or `bot`.
pub async fn delete(hub: &Hub, id: &str, by: &str) -> anyhow::Result<Option<Note>> {
    remove(hub, id, None, by).await
}

/// Forgets a note a review may forget; `None` when there is none, or it is the person's own or pinned.
pub async fn delete_for_review(hub: &Hub, who: Reviewer<'_>, id: &str) -> anyhow::Result<Option<Note>> {
    remove(hub, id, Some(who), who.by).await
}

async fn remove(hub: &Hub, id: &str, guard: Option<Reviewer<'_>>, by: &str) -> anyhow::Result<Option<Note>> {
    let mut conn = hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    let Some(row) = sqlx::query(&format!("SELECT owner, {COLUMNS} FROM notes WHERE id = ?")).bind(id).fetch_optional(&mut *tx).await? else {
        return Ok(None);
    };
    if guard.is_some_and(|g| !g.may(&row.get::<String, _>("owner"), &note_from(&row))) {
        return Ok(None);
    }
    sqlx::query("DELETE FROM notes WHERE id = ?").bind(id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM notes_fts WHERE note = ?").bind(id).execute(&mut *tx).await?;
    let note = note_from(&row);
    let owner: String = row.get("owner");
    let entry = Entry { note: id, owner: &owner, bot: note.bot.as_deref(), action: "forget", before: Some(&note.text), after: None, by };
    crate::note_history::record(&mut tx, entry).await?;
    tx.commit().await?;
    Ok(Some(note))
}

/// The FTS5 query: any word of `query`, words of six letters or more also by their stem. `None` without a word.
pub fn match_any(query: &str) -> Option<String> {
    let mut terms: Vec<String> = vec![];
    for word in fold(query).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        // Chinese, Japanese and Korean letters are indexed one by one: the word is asked for as them side by side.
        let apart = crate::search::indexed(word);
        if apart.contains(' ') {
            terms.push(format!("\"{}\"", apart.split_whitespace().collect::<Vec<_>>().join(" ")));
            continue;
        }
        terms.push(format!("\"{word}\""));
        let letters: Vec<char> = word.chars().collect();
        if letters.len() >= 6 {
            let stem: String = letters.iter().take((letters.len() - 3).max(4)).collect();
            terms.push(format!("\"{stem}\"*"));
        }
    }
    terms.dedup();
    (!terms.is_empty()).then(|| terms.join(" OR "))
}

/// The notes `person` sees with `bot` that match `query`, best first: the bot's notes and the person's own.
pub async fn search(read: &SqlitePool, person: &str, bot: &str, query: &str, limit: i64) -> anyhow::Result<Vec<Note>> {
    let Some(expr) = match_any(query) else { return Ok(vec![]) };
    let rows = sqlx::query(&format!(
        "SELECT {} FROM notes_fts f JOIN notes n ON n.id = f.note
         WHERE notes_fts MATCH ? AND (n.bot = ? OR n.bot IS NULL) AND n.owner = ? AND (n.expires_at IS NULL OR n.expires_at > ?)
         ORDER BY f.rank, n.updated_at DESC LIMIT ?",
        COLUMNS.split(", ").map(|c| format!("n.{c}")).collect::<Vec<_>>().join(", ")
    ))
    .bind(expr)
    .bind(bot)
    .bind(person)
    .bind(crate::now_ms())
    .bind(limit)
    .fetch_all(read)
    .await?;
    Ok(rows.iter().map(note_from).collect())
}

/// The notes `person` sees with `bot` that name `site` (a host like example.com), newest first, those given always
/// left out as the bot has them already.
pub async fn naming(read: &SqlitePool, person: &str, bot: &str, site: &str, limit: i64) -> anyhow::Result<Vec<Note>> {
    let rows = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM notes WHERE instr(lower(text), ?) > 0 AND essential = 0 AND (bot = ? OR bot IS NULL) AND owner = ?
         AND (expires_at IS NULL OR expires_at > ?) ORDER BY updated_at DESC LIMIT ?"
    ))
    .bind(site.to_lowercase())
    .bind(bot)
    .bind(person)
    .bind(crate::now_ms())
    .bind(limit)
    .fetch_all(read)
    .await?;
    Ok(rows.iter().map(note_from).collect())
}

/// The words of a note as they are kept: what a bot or a review writes has what looks like a key, a token or a
/// password hidden first. A bot that read a key in a file or a mail does not get to keep it, and a note is handed to
/// every later turn. What the person writes themselves is theirs to keep.
///
/// Narrower than what logs are cleaned with: a note is prose, and "a Bearer token in the header" or "the cache
/// key=user_id" must stay readable. Hidden are a word shaped like a provider's key, the value of a `password=`,
/// `token=` or `secret=`, what follows `password:` (or `şifre:`, `parola:`, `token:`, `secret:`, `pin:`, `api key:`),
/// in the same word or the next one, and a private key block.
pub(crate) fn kept(text: &str, origin: &str) -> String {
    if origin == "person" {
        return text.to_owned();
    }
    let mut in_key = false;
    let mut lines = vec![];
    for line in text.split('\n') {
        let begins = line.contains("-----BEGIN") && line.contains("PRIVATE KEY");
        if begins || in_key {
            in_key = !line.contains("-----END") || begins && line.matches("-----").count() < 4;
            lines.push("***".to_owned());
            continue;
        }
        let mut words: Vec<String> = vec![];
        let mut hide_next = false;
        let mut prev = String::new();
        for word in line.split(' ') {
            let lower = word.to_lowercase();
            let value_at = ["password=", "passwd=", "token=", "secret=", "api_key=", "apikey="]
                .iter()
                .chain(SECRET_LABELS)
                .find_map(|name| lower.find(name).map(|i| i + name.len()))
                .filter(|&at| at < lower.len() && lower.is_char_boundary(at) && word.is_char_boundary(at));
            if std::mem::take(&mut hide_next) && !word.is_empty() || engine::output::looks_like_key(word) {
                words.push("***".into());
            } else if let Some(at) = value_at.filter(|_| lower.len() == word.len()) {
                words.push(format!("{}***", &word[..at]));
            } else {
                hide_next = SECRET_LABELS.contains(&lower.as_str()) || (lower == "key:" && prev == "api");
                words.push(word.to_owned());
            }
            prev = lower;
        }
        lines.push(words.join(" "));
    }
    lines.join("\n")
}

/// Labels whose value is a secret, written `label: value` or `label:value`.
const SECRET_LABELS: &[&str] = &["password:", "passwd:", "şifre:", "şifresi:", "parola:", "parolası:", "token:", "secret:", "pin:", "apikey:", "api_key:"];

/// How long the uses of a note in a chat are kept: the chat's review reads them, and runs at least every few weeks.
const USES_KEPT: i64 = 30 * 86_400_000;

/// Records that a search returned these notes, or that they were handed to the bot, in `chat` when there is one.
pub async fn mark_used(hub: &Hub, ids: &[&str], chat: Option<&str>) -> anyhow::Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let now = crate::now_ms();
    let mut conn = hub.writer().await;
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    for id in ids {
        sqlx::query("UPDATE notes SET used_at = ? WHERE id = ?").bind(now).bind(id).execute(&mut *tx).await?;
        if let Some(chat) = chat {
            sqlx::query("INSERT INTO note_uses (note, chat, at) SELECT ?, ?, ? WHERE EXISTS (SELECT 1 FROM chats WHERE id = ?)")
                .bind(id)
                .bind(chat)
                .bind(now)
                .bind(chat)
                .execute(&mut *tx)
                .await?;
        }
    }
    sqlx::query("DELETE FROM note_uses WHERE at < ?").bind(now - USES_KEPT).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

/// Records the message a bot learned the note from: the latest one counts, as the note now says what it taught. The
/// person's own note keeps none, and a message of another chat than the note's owner's is not taken.
pub async fn set_source(hub: &Hub, id: &str, source: &protocol::NoteSource) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE notes SET source_chat = ?, source_message = ?, source_at = ?
          WHERE id = ? AND origin = 'bot' AND owner = (SELECT owner FROM chats WHERE id = ?)",
    )
    .bind(&source.chat)
    .bind(&source.message)
    .bind(source.at)
    .bind(id)
    .bind(&source.chat)
    .execute(&mut *hub.writer().await)
    .await?;
    Ok(())
}

/// Keeps the person's message that started this turn as where the note was learned; a note written or rewritten in a
/// turn no person's message started keeps none (a rewrite dropped the old one). A note is still saved when this
/// fails: where it came from is a help to the person, not part of the note.
pub async fn learned_here(app: &crate::App, chat: &str, note: &str) {
    let kept = async {
        if let Some(source) = turn_source(app, chat).await? {
            set_source(&app.hub, note, &source).await?;
        }
        anyhow::Ok(())
    };
    if let Err(e) = kept.await {
        tracing::warn!(note, "cannot keep where a note was learned: {e:#}");
    }
}

/// The person's message that started the turn now working in `chat`: their latest before it started. `None` when
/// no person's message started it (a follow-up, a routine, another bot, work coming back), as a message the person
/// wrote earlier is not what the bot learned from then.
pub async fn turn_source(app: &crate::App, chat: &str) -> anyhow::Result<Option<protocol::NoteSource>> {
    // Words a published page brought in are a visitor's, not the person's.
    if !app.runners.started_by_person(chat) || app.runners.woken_by_page(chat) {
        return Ok(None);
    }
    let Some(turn) = app.hub.running_turn(chat).await else { return Ok(None) };
    let row: Option<(String, i64)> = sqlx::query_as(
        "SELECT id, created_at FROM messages WHERE chat = ? AND author_kind = 'person'
           AND created_at <= (SELECT started_at FROM turns WHERE id = ?)
         ORDER BY created_at DESC, rowid DESC LIMIT 1",
    )
    .bind(chat)
    .bind(turn)
    .fetch_optional(&app.hub.read)
    .await?;
    Ok(row.map(|(message, at)| protocol::NoteSource { chat: chat.into(), message, at }))
}

/// What each of these notes said before its latest change, for those changed within the history's keeping time.
/// Only a bot's own changes count: words the person took out of a note are not given back to the bot.
pub async fn earlier(read: &SqlitePool, ids: &[&str]) -> anyhow::Result<std::collections::HashMap<String, String>> {
    let mut out = std::collections::HashMap::new();
    for id in ids {
        let before: Option<Option<String>> = sqlx::query_scalar(
            "SELECT CASE WHEN by = 'person' THEN NULL ELSE before END FROM note_history
              WHERE note = ? AND action = 'update' ORDER BY at DESC, rowid DESC LIMIT 1",
        )
        .bind(id)
        .fetch_optional(read)
        .await?;
        if let Some(Some(b)) = before {
            out.insert((*id).to_owned(), b);
        }
    }
    Ok(out)
}

/// When a note ends, from what an agent gave as `until`: a date `YYYY-MM-DD` (the end of that day in the server's time
/// zone) or a full RFC 3339 time. Empty is no end. A time that has passed is refused: the note would be gone at once.
pub async fn parse_until(app: &crate::App, until: &str) -> anyhow::Result<Option<i64>> {
    let until = until.trim();
    if until.is_empty() {
        return Ok(None);
    }
    let ms = if let Ok(date) = until.parse::<jiff::civil::Date>() {
        let (_, zone) = crate::usage::zone(app).await?;
        zone.to_timestamp(date.at(23, 59, 59, 0))?.as_millisecond()
    } else if let Ok(at) = until.parse::<jiff::Timestamp>() {
        at.as_millisecond()
    } else {
        anyhow::bail!("until is a date like 2026-03-31 or a full time like 2026-03-31T18:00:00+03:00, not {until}");
    };
    anyhow::ensure!(ms > crate::now_ms(), "until is in the past; give a later time, or leave it out for a note that does not end");
    Ok(Some(ms))
}

/// Whether `person`, talking with `bot`, may see and change `note`. Notes are the person's own, also those about
/// a bot's work: on a shared bot each person's are apart.
pub fn visible(note: &Note, owner: &str, person: &str, bot: &str) -> bool {
    owner == person && note.bot.as_deref().is_none_or(|b| b == bot)
}

/// The notes always given to `bot` working for `person`, as a part of its instructions; `None` without any.
pub async fn context(read: &SqlitePool, person: &str, bot: &str) -> anyhow::Result<Option<String>> {
    let rows = sqlx::query(&format!(
        "SELECT {COLUMNS} FROM notes WHERE essential = 1 AND (bot = ? OR bot IS NULL) AND owner = ?
           AND (expires_at IS NULL OR expires_at > ?) ORDER BY bot IS NULL, updated_at, id"
    ))
    .bind(bot)
    .bind(person)
    .bind(crate::now_ms())
    .fetch_all(read)
    .await?;
    let notes: Vec<Note> = rows.iter().map(note_from).collect();
    Ok(render(&notes))
}

fn render(notes: &[Note]) -> Option<String> {
    if notes.is_empty() {
        return None;
    }
    let mut out = String::from(
        "# Notes you keep\n\nThese notes are always given to you. Find your other notes with the memory_search tool; \
         save, change and forget notes with memory_write and memory_forget; flag what you needed but could not find, \
         or a note you saw contradicted, with memory_flag.\n",
    );
    for (title, about_bot) in [("About your work", true), ("About the person you work for", false)] {
        let part: Vec<&Note> = notes.iter().filter(|n| n.bot.is_some() == about_bot).collect();
        if part.is_empty() {
            continue;
        }
        out.push_str(&format!("\n## {title}\n\n"));
        for n in part {
            out.push_str(&format!("- (note {}) {}\n", n.id, n.text.replace('\n', " ")));
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_bot_writes_keeps_no_key_but_the_person_s_own_words_stay() {
        let said = "The deploy key is sk-ant-api03-abcdefghijklmnop and the DB password=hunter22";
        let kept_by_bot = kept(said, "bot");
        assert!(!kept_by_bot.contains("abcdefghijklmnop") && !kept_by_bot.contains("hunter22"), "{kept_by_bot}");
        assert!(kept_by_bot.starts_with("The deploy key is"));
        assert_eq!(kept(said, "person"), said);
        assert_eq!(kept("Ada drinks tea.", "bot"), "Ada drinks tea.");
        // Prose about keys is no key.
        for prose in ["The API needs a Bearer token in the Authorization header.", "Set the cache key=user_id before a run."] {
            assert_eq!(kept(prose, "bot"), prose);
        }
        // The word after `password:` goes even when it was prose: a password is not told from a word.
        assert_eq!(kept("The router password: Kestane42", "bot"), "The router password: ***");
        assert_eq!(kept("Wi-Fi şifre: Kestane42 olarak değişti", "bot"), "Wi-Fi şifre: *** olarak değişti");
        // Written without a space, or under another label a secret goes by.
        assert_eq!(kept("Wi-Fi password:Kestane42 now", "bot"), "Wi-Fi password:*** now");
        assert_eq!(kept("CI token: abc123 and pin: 4821", "bot"), "CI token: *** and pin: ***");
        assert_eq!(kept("The api key: xyz789 works", "bot"), "The api key: *** works");
        assert_eq!(kept("The door key: under the mat", "bot"), "The door key: under the mat");
        assert_eq!(kept("key:\n-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----\nafter", "bot"), "key:\n***\n***\n***\nafter");
    }

    #[test]
    fn long_words_also_match_by_their_stem() {
        assert_eq!(match_any("Kestaneler İzmir").unwrap(), r#""kestaneler" OR "kestane"* OR "izmir""#);
        assert_eq!(match_any("kebap").unwrap(), r#""kebap""#);
        // Six letters keep a stem of four.
        assert_eq!(match_any("ağaçlı").unwrap(), r#""ağaçli" OR "ağaç"*"#);
        assert_eq!(match_any("\" * -"), None);
    }

    #[test]
    fn the_context_lists_bot_notes_then_the_persons() {
        let note = |id: &str, bot: Option<&str>, text: &str| Note {
            id: id.into(),
            bot: bot.map(Into::into),
            text: text.into(),
            essential: true,
            origin: "person".into(),
            updated_at: 0,
            expires_at: None,
            source: None,
        };
        assert_eq!(render(&[]), None);
        let text = render(&[note("a", Some("b"), "Reports go out on Fridays."), note("p", None, "Ada\nprefers Turkish.")]).unwrap();
        let work = text.find("About your work").unwrap();
        let person = text.find("About the person").unwrap();
        assert!(work < person);
        assert!(text.contains("- (note p) Ada prefers Turkish."));
    }
}
