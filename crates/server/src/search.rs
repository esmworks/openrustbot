//! Text search over messages with SQLite FTS5.
//!
//! FTS5's `unicode61` tokenizer lowercases `I` to `i` and leaves `ı` and `İ` apart, so Turkish words would
//! miss each other (`IŞIK` vs `ışık`). Text and queries are folded first: every form of the letter i becomes
//! `i`, then the rest is lowercased; the tokenizer then drops the other diacritics (ş, ğ, ç, ö, ü).

use sqlx::SqlitePool;

pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            'I' | 'ı' | 'İ' => out.push('i'),
            // A combining dot above left over from lowercasing `İ` elsewhere.
            '\u{0307}' => {}
            _ => out.extend(ch.to_lowercase()),
        }
    }
    out
}

/// Chinese, Japanese and Korean letters: written without spaces between words, so each is a word to the index. The
/// same ranges are in the migration that indexes such text again (`0103_search_cjk.sql`).
pub(crate) fn is_cjk(c: char) -> bool {
    matches!(c, '\u{2E80}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7AF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF66}'..='\u{FF9F}')
}

/// What a search index keeps of `text`: [`fold`]ed, with each Chinese, Japanese and Korean letter set apart, so a word
/// inside a run of them is found (a query asks for its letters side by side).
pub fn indexed(text: &str) -> String {
    let folded = fold(text);
    if !folded.chars().any(is_cjk) {
        return folded;
    }
    let mut out = String::with_capacity(folded.len() * 2);
    for c in folded.chars() {
        if is_cjk(c) {
            out.push(' ');
            out.push(c);
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out
}

/// Indexes again the rows a migration listed because [`indexed`] now reads them differently; runs as the database
/// opens, once.
pub(crate) async fn refold(conn: &mut sqlx::SqliteConnection) -> anyhow::Result<()> {
    use sqlx::Row;
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT kind, id FROM search_refold").fetch_all(&mut *conn).await?;
    if rows.is_empty() {
        return Ok(());
    }
    let mut tx = sqlx::Connection::begin(&mut *conn).await?;
    for (kind, id) in &rows {
        match kind.as_str() {
            "message" => {
                let text: Option<String> = sqlx::query_scalar("SELECT text FROM messages WHERE id = ?").bind(id).fetch_optional(&mut *tx).await?;
                sqlx::query("DELETE FROM messages_fts WHERE message = ?").bind(id).execute(&mut *tx).await?;
                if let Some(text) = text.filter(|t| !t.is_empty()) {
                    sqlx::query("INSERT INTO messages_fts (folded, message) VALUES (?, ?)").bind(indexed(&text)).bind(id).execute(&mut *tx).await?;
                }
            }
            "note" => {
                let text: Option<String> = sqlx::query_scalar("SELECT text FROM notes WHERE id = ?").bind(id).fetch_optional(&mut *tx).await?;
                sqlx::query("DELETE FROM notes_fts WHERE note = ?").bind(id).execute(&mut *tx).await?;
                if let Some(text) = text {
                    sqlx::query("INSERT INTO notes_fts (folded, note) VALUES (?, ?)").bind(indexed(&text)).bind(id).execute(&mut *tx).await?;
                }
            }
            "meeting" => {
                if let Some(r) = sqlx::query("SELECT title, minutes, transcript FROM meetings WHERE id = ?").bind(id).fetch_optional(&mut *tx).await? {
                    let minutes = r.get::<Option<String>, _>(1).and_then(|m| serde_json::from_str(&m).ok());
                    crate::meetings::index(&mut tx, id, &r.get::<String, _>(0), minutes.as_ref(), &r.get::<String, _>(2)).await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
                }
            }
            "steps" => {
                let parts: Option<String> = sqlx::query_scalar("SELECT parts FROM messages WHERE id = ?").bind(id).fetch_optional(&mut *tx).await?;
                let parts: Vec<protocol::Part> = parts.and_then(|p| serde_json::from_str(&p).ok()).unwrap_or_default();
                crate::step_search::keep(&mut tx, id, &parts).await?;
            }
            _ => {}
        }
        sqlx::query("DELETE FROM search_refold WHERE kind = ? AND id = ?").bind(kind).bind(id).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    tracing::info!("indexed {} rows for the searches of this version", rows.len());
    Ok(())
}

/// [`fold`] with the diacritics taken off too (`ş` as `s`), as FTS5 compares words, for matching text in memory.
pub fn loose(text: &str) -> String {
    use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
    fold(text).nfd().filter(|c| !is_combining_mark(*c)).collect()
}

/// A message found by [`in_bot_chats`].
pub struct Hit {
    pub id: String,
    pub chat_title: String,
    pub author_kind: String,
    /// The message is the prompt a routine sent in the person's name.
    pub by_routine: bool,
    pub text: String,
    pub created_at: i64,
    /// The chat's bot, when the search was not kept to one.
    pub bot_name: Option<String>,
}

/// Which messages [`in_bot_chats`] looks through: `person`'s chats with `bot`, or with any of their bots when none
/// (never a group's or a guest's then), written at `since` or later.
pub struct Find<'a> {
    pub bot: Option<&'a str>,
    pub person: &'a str,
    pub since: i64,
    pub limit: i64,
    /// Only this chat.
    pub chat: Option<&'a str>,
}

/// The FTS5 query for every word of `query`, each quoted; none when it holds no word.
pub(crate) fn match_terms(query: &str) -> Option<String> {
    terms(query, "")
}

/// As [`match_terms`], each word also matching the longer words it begins, for a search typed letter by letter. A
/// search of a single letter matches only that word: as the start of a word it would match nearly every message,
/// each ranked. A letter after other words narrows them as it is typed.
fn prefix_terms(query: &str) -> Option<String> {
    let folded = fold(query);
    let words: Vec<&str> = folded.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let lone_letter = matches!(words.as_slice(), [only] if only.chars().count() == 1);
    terms(query, if lone_letter { "" } else { "*" })
}

/// The FTS5 query for any word of `query` or a longer word it begins, for a search that found nothing with every word.
/// Words of one or two letters are left out: as the start of a word they match nearly every message.
pub(crate) fn any_terms(query: &str) -> Option<String> {
    let folded = fold(query);
    let long: Vec<&str> = folded.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2).collect();
    let each: Vec<String> = long.iter().filter_map(|w| terms(w, "*")).collect();
    (!each.is_empty()).then(|| each.join(" OR "))
}

fn terms(query: &str, after: &str) -> Option<String> {
    // A word with Chinese, Japanese or Korean letters is asked for as its letters side by side, as they are indexed.
    let terms: Vec<String> = fold(query)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{}\"{after}", indexed(w).split_whitespace().collect::<Vec<_>>().join(" ")))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

/// What [`Find`] asks of a message `m` of a chat `c`, its fields bound from `?2` on in the order its searches name them.
pub(crate) const IN_SCOPE: &str = "c.owner = ?2 AND m.created_at >= ?3
           AND (c.bot = ?4 OR (?4 IS NULL AND c.group_chat = 0 AND c.id NOT IN (SELECT chat FROM guest_chats)
                AND (c.thread_of IS NULL OR c.thread_of NOT IN (SELECT chat FROM guest_chats))))
           AND (?6 IS NULL OR c.id = ?6)";

/// Whether a message `m` is the prompt a routine sent in the person's name: its nonce is the run's id, with the place
/// after it for a later step of a chain.
pub(crate) const BY_ROUTINE: &str =
    "(m.author_kind = 'person' AND EXISTS (SELECT 1 FROM routine_runs r WHERE r.id = substr(m.client_nonce, 1, 36)))";
/// How such a prompt is marked where a bot reads it, so it is not taken for what the person said or agreed to.
pub(crate) const ROUTINE_MARK: &str = " (the prompt of a routine, not typed by them now)";

/// A row of [`in_bot_chats`]: a [`Hit`]'s fields in their order.
type HitRow = (String, String, String, bool, String, i64, Option<String>);

/// Messages of the chats `find` names that hold every word of `query`, best match first; with `any`, those that hold
/// one of its words or a longer word it begins.
pub async fn in_bot_chats(read: &SqlitePool, query: &str, find: &Find<'_>, any: bool) -> anyhow::Result<Vec<Hit>> {
    let terms = if any { any_terms(query) } else { match_terms(query) };
    let Some(terms) = terms else { return Ok(vec![]) };
    let rows: Vec<HitRow> = sqlx::query_as(&format!(
        "SELECT m.id, c.title, m.author_kind, {BY_ROUTINE}, m.text, m.created_at, b.name
         FROM messages_fts f JOIN messages m ON m.id = f.message JOIN chats c ON c.id = m.chat LEFT JOIN bots b ON b.id = c.bot
         WHERE messages_fts MATCH ?1 AND {IN_SCOPE}
         ORDER BY f.rank LIMIT ?5"
    ))
    .bind(terms)
    .bind(find.person)
    .bind(find.since)
    .bind(find.bot)
    .bind(find.limit)
    .bind(find.chat)
    .fetch_all(read)
    .await?;
    let named = find.bot.is_none();
    Ok(rows
        .into_iter()
        .map(|(id, chat_title, author_kind, by_routine, text, created_at, bot)| Hit {
            id,
            chat_title,
            author_kind,
            by_routine,
            text,
            created_at,
            bot_name: bot.filter(|_| named),
        })
        .collect())
}

/// Message ids whose text holds every word of `query`, best match first.
pub async fn messages(read: &SqlitePool, query: &str, limit: i64) -> anyhow::Result<Vec<String>> {
    let Some(terms) = match_terms(query) else { return Ok(vec![]) };
    let rows: Vec<(String,)> =
        sqlx::query_as("SELECT message FROM messages_fts WHERE messages_fts MATCH ? ORDER BY rank LIMIT ?")
            .bind(terms)
            .bind(limit)
            .fetch_all(read)
            .await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

/// A message of one of a person's chats found by [`for_person`], with a piece of its text around the first word
/// looked for.
pub struct PersonHit {
    pub chat: String,
    pub message: String,
    pub author_kind: String,
    pub snippet: String,
    /// The first matched words as the message writes them.
    pub matched: Option<String>,
    pub created_at: i64,
    /// The id of the file the hit is, when it is a file sent with the message.
    pub file: Option<String>,
}

/// Messages of the chats `person` can see (the ones they own and the group chats they are in) that hold every word
/// of `query` or a longer word it begins, best match first.
pub async fn for_person(read: &SqlitePool, query: &str, person: &str, shared: &[String], limit: i64) -> anyhow::Result<Vec<PersonHit>> {
    let Some(terms) = prefix_terms(query) else { return Ok(vec![]) };
    let rows: Vec<(String, String, String, String, i64)> = sqlx::query_as(
        "SELECT m.chat, m.id, m.author_kind, m.text, m.created_at
         FROM messages_fts f JOIN messages m ON m.id = f.message JOIN chats c ON c.id = m.chat
         WHERE messages_fts MATCH ?
           AND (c.owner = ? OR c.id IN (SELECT chat FROM group_chat_members WHERE person = ?) OR c.id IN (SELECT value FROM json_each(?)))
           AND c.id NOT IN (SELECT desk FROM group_chat_bots WHERE desk IS NOT NULL)
         ORDER BY f.rank LIMIT ?",
    )
    .bind(terms)
    .bind(person)
    .bind(person)
    .bind(serde_json::to_string(shared)?)
    .bind(limit)
    .fetch_all(read)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(chat, message, author_kind, text, created_at)| PersonHit {
            snippet: snippet(&text, query, SNIPPET_CHARS),
            matched: matched(&text, query),
            chat,
            message,
            author_kind,
            created_at,
            file: None,
        })
        .collect())
}

/// A file part of a message: its chat, message, author kind, file id and name, and when it was sent.
type FileRow = (String, String, String, Option<String>, Option<String>, i64);

/// How many of the newest files sent in the person's chats a search of file names looks through.
const FILES_LOOKED_AT: i64 = 2000;

/// Files sent in the chats `person` can see whose name holds every word of `query` (each word may begin a longer
/// one), the newest first.
pub async fn files_for_person(read: &SqlitePool, query: &str, person: &str, shared: &[String], limit: usize) -> anyhow::Result<Vec<PersonHit>> {
    let words: Vec<String> = loose(query).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect();
    if words.is_empty() {
        return Ok(vec![]);
    }
    let rows: Vec<FileRow> = sqlx::query_as(
        "SELECT m.chat, m.id, m.author_kind, json_extract(j.value, '$.id'), json_extract(j.value, '$.name'), m.created_at
         FROM messages m JOIN chats c ON c.id = m.chat, json_each(m.parts) j
         WHERE m.parts LIKE '%\"file\"%' AND json_extract(j.value, '$.kind') = 'file'
           AND (c.owner = ? OR c.id IN (SELECT chat FROM group_chat_members WHERE person = ?) OR c.id IN (SELECT value FROM json_each(?)))
           AND c.id NOT IN (SELECT desk FROM group_chat_bots WHERE desk IS NOT NULL)
         ORDER BY m.created_at DESC LIMIT ?",
    )
    .bind(person)
    .bind(person)
    .bind(serde_json::to_string(shared)?)
    .bind(FILES_LOOKED_AT)
    .fetch_all(read)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(chat, message, author_kind, id, name, created_at)| {
            let (id, name) = (id.filter(|i| !i.is_empty())?, name?);
            let folded = loose(&name);
            let names: Vec<&str> = folded.split(|c: char| !c.is_alphanumeric()).collect();
            words.iter().all(|w| names.iter().any(|n| n.starts_with(w.as_str()))).then_some(PersonHit {
                chat,
                message,
                author_kind,
                snippet: name,
                matched: None,
                created_at,
                file: Some(id),
            })
        })
        .take(limit)
        .collect())
}

/// How many characters of a message a hit shows.
pub const SNIPPET_CHARS: usize = 160;

/// The text folded the way FTS5 sees it, letter by letter: [`fold`] and the diacritics taken off, each folded letter
/// with the place of the letter it came from.
fn fold_marked(text: &str) -> (Vec<char>, Vec<usize>) {
    use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
    let mut folded = vec![];
    let mut from = vec![];
    let mut one = [0u8; 4];
    for (at, ch) in text.chars().enumerate() {
        for c in fold(ch.encode_utf8(&mut one)).nfd().filter(|c| !is_combining_mark(*c)) {
            folded.push(c);
            from.push(at);
        }
    }
    (folded, from)
}

/// Where the first word of `query` (or the start of a longer word) is in `text`: the place of its first letter and
/// the letter after it, counted in characters of `text`.
fn first_match(text: &str, query: &str) -> Option<(usize, usize)> {
    let (folded, from) = fold_marked(text);
    let words: Vec<Vec<char>> = fold_marked(query)
        .0
        .split(|c| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_vec())
        .collect();
    let (at, len) = words
        .iter()
        .filter_map(|w| folded.windows(w.len()).position(|win| win == w.as_slice()).map(|i| (i, w.len())))
        .min()?;
    Some((*from.get(at)?, *from.get(at + len - 1)? + 1))
}

/// The words of `text` that matched `query` first, as they are written there, for the app to light in the chat.
pub fn matched(text: &str, query: &str) -> Option<String> {
    let (start, end) = first_match(text, query)?;
    Some(text.chars().skip(start).take(end - start).collect())
}

/// At most `width` characters of `text` on one line, starting a little before the first place any word of `query`
/// is, cut at spaces and marked with "…" where text was left out.
pub fn snippet(text: &str, query: &str, width: usize) -> String {
    let chars: Vec<char> = text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).collect();
    let first = first_match(text, query).map(|m| m.0).unwrap_or(0);
    let mut start = first.saturating_sub(width / 3);
    if start > 0 {
        // Begin at a word, unless that would leave the found word out.
        if let Some(space) = chars.get(start..first).and_then(|s| s.iter().position(|c| *c == ' ')) {
            start += space + 1;
        }
    }
    let mut end = (start + width).min(chars.len());
    if end < chars.len() && let Some(space) = chars.get(first.max(start)..end).and_then(|s| s.iter().rposition(|c| *c == ' ')) {
        end = first.max(start) + space;
    }
    // `start..end` always lies within `chars`; the empty fallback only keeps the function total.
    let body: String = chars.get(start..end).unwrap_or_default().iter().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    let lead = if start > 0 { "…" } else { "" };
    let tail = if end < chars.len() { "…" } else { "" };
    format!("{lead}{body}{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_every_i_together() {
        assert_eq!(fold("IŞIK"), fold("ışık"));
        assert_eq!(fold("İstanbul"), fold("istanbul"));
        assert_eq!(fold("ISTANBUL"), "istanbul");
        assert_eq!(loose("IŞIK Çağrı"), loose("isik cagri"));
    }

    #[test]
    fn a_snippet_shows_the_word_looked_for() {
        let long = format!("{} Kombi arızası için servis çağrıldı. {}", "önce ".repeat(60), "sonra ".repeat(60));
        let got = snippet(&long, "ARIZA", 60);
        assert!(got.starts_with('…') && got.ends_with('…'), "{got}");
        assert!(got.contains("arızası"), "{got}");
        assert!(got.chars().count() <= 62, "{got}");
        assert_eq!(snippet("Kısa\nbir   metin", "yok", 60), "Kısa bir metin");
        assert_eq!(snippet("IŞIK açık", "acik", 60), "IŞIK açık");
        assert_eq!(matched("Kombi arızası için", "ARIZ").as_deref(), Some("arız"));
        assert_eq!(matched("İstanbul'da", "istan").as_deref(), Some("İstan"));
        assert_eq!(matched("başka", "yok"), None);
    }

    #[tokio::test]
    async fn turkish_words_find_each_other_through_fts5() {
        let dir = tempfile::tempdir().unwrap();
        let (mut writer, read) = crate::db::open(dir.path(), &[7; 32]).await.unwrap();
        for (id, text) in [("m1", "IŞIK açık mı?"), ("m2", "İstanbul'da güzel bir gün"), ("m3", "nothing here")] {
            sqlx::query("INSERT INTO messages_fts (folded, message) VALUES (?, ?)")
                .bind(fold(text))
                .bind(id)
                .execute(&mut writer)
                .await
                .unwrap();
        }
        assert_eq!(messages(&read, "ışık", 10).await.unwrap(), ["m1"]);
        assert_eq!(messages(&read, "acik", 10).await.unwrap(), ["m1"]);
        assert_eq!(messages(&read, "istanbul GÜZEL", 10).await.unwrap(), ["m2"]);
        assert_eq!(messages(&read, "ISTANBUL", 10).await.unwrap(), ["m2"]);
        assert!(messages(&read, "\"", 10).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_word_inside_chinese_japanese_or_korean_text_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let (mut writer, read) = crate::db::open(dir.path(), &[7; 32]).await.unwrap();
        for (id, text) in [("m1", "今日は食べ物の話をしましょう"), ("m2", "LP食べ放題プラン"), ("m3", "회의록을 정리했습니다"), ("m4", "物を食べた")] {
            sqlx::query("INSERT INTO messages_fts (folded, message) VALUES (?, ?)").bind(indexed(text)).bind(id).execute(&mut writer).await.unwrap();
        }
        assert_eq!(messages(&read, "食べ物", 10).await.unwrap(), ["m1"], "the letters side by side, not each anywhere");
        assert_eq!(messages(&read, "lp 食べ", 10).await.unwrap(), ["m2"]);
        assert_eq!(messages(&read, "회의록", 10).await.unwrap(), ["m3"]);
        assert_eq!(indexed("IŞIK"), fold("IŞIK"), "other text is as before");
    }

    #[tokio::test]
    async fn text_indexed_before_is_indexed_again_as_the_database_opens() {
        let dir = tempfile::tempdir().unwrap();
        let (mut writer, read) = crate::db::open(dir.path(), &[7; 32]).await.unwrap();
        sqlx::query("PRAGMA foreign_keys = OFF").execute(&mut writer).await.unwrap();
        for (id, text) in [("m1", "今日は食べ物の話"), ("m2", "ışık açık")] {
            sqlx::query("INSERT INTO messages (id, chat, author_kind, author_id, parts, text, status, created_at, rev) VALUES (?, 'c', 'person', 'p', '[]', ?, 'done', 1, 1)")
                .bind(id)
                .bind(text)
                .execute(&mut writer)
                .await
                .unwrap();
            // As an older server indexed it.
            sqlx::query("INSERT INTO messages_fts (folded, message) VALUES (?, ?)").bind(fold(text)).bind(id).execute(&mut writer).await.unwrap();
        }
        assert!(messages(&read, "食べ物", 10).await.unwrap().is_empty());
        // The migration's list, as it is made on a database that already holds these.
        sqlx::raw_sql("DROP TABLE search_refold").execute(&mut writer).await.unwrap();
        sqlx::raw_sql(include_str!("../migrations/0103_search_cjk.sql")).execute(&mut writer).await.unwrap();
        let listed: Vec<String> = sqlx::query_scalar("SELECT id FROM search_refold").fetch_all(&mut writer).await.unwrap();
        assert_eq!(listed, ["m1"], "only the text with such letters");
        refold(&mut writer).await.unwrap();
        assert_eq!(messages(&read, "食べ物", 10).await.unwrap(), ["m1"]);
        assert_eq!(messages(&read, "ışık", 10).await.unwrap(), ["m2"]);
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM search_refold").fetch_one(&mut writer).await.unwrap();
        assert_eq!(left, 0);
    }
}
