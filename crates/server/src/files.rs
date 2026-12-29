//! Files people send with their messages. Each is kept once under `<data>/files/<sha256>`, and the database holds
//! only who sent it, under what name and type. An agent gets a copy in a folder it reaches and the path in its prompt.

use crate::{App, new_id, now_ms};
use futures_util::StreamExt;
use protocol::FileInfo;
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use tokio::io::AsyncWriteExt;

/// The largest file taken.
pub const MAX_BYTES: u64 = 25 << 20;
/// The most files one message carries.
pub const MAX_PER_MESSAGE: usize = 10;
/// What one person's files may come to in a day: uploads never sent, or a client or a bot saving in a loop, would
/// otherwise fill the server's disk.
pub const DAY_BYTES: u64 = 2 << 30;
/// How long a file no message carries is kept: it was uploaded for a message that was never sent.
const UNSENT_KEEP_MS: i64 = 7 * 86_400_000;
/// Files no message carries removed at one look; the rest go at the next.
const UNSENT_PER_LOOK: usize = 200;
const UNSENT_EVERY: std::time::Duration = std::time::Duration::from_secs(6 * 3600);
/// The most bytes a name takes: it is written as one folder entry, which Linux and macOS keep to 255 bytes, and 200
/// letters outside ASCII take more.
const NAME_BYTES: usize = 240;

/// Held while the bytes of a new file are put in place and its row written, and while the bytes of deleted files are
/// checked and removed: a file saved while the last other one with its bytes is deleted would otherwise find the
/// bytes there, and have them removed under it before its row is written.
static BYTES: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(|| tokio::sync::Mutex::new(()));

pub enum Refused {
    TooLarge,
    BadName,
    /// Nothing came: a file of no bytes is kept by no one on purpose, and a bot reading it learns nothing.
    Empty,
    /// The owner's files reached [`DAY_BYTES`] today.
    DayFull,
    Other(anyhow::Error),
}

impl From<anyhow::Error> for Refused {
    fn from(e: anyhow::Error) -> Self {
        Refused::Other(e)
    }
}

impl From<std::io::Error> for Refused {
    fn from(e: std::io::Error) -> Self {
        Refused::Other(e.into())
    }
}

impl From<sqlx::Error> for Refused {
    fn from(e: sqlx::Error) -> Self {
        Refused::Other(e.into())
    }
}

fn dir(app: &App) -> PathBuf {
    app.config.data_dir.join("files")
}

/// Removes a file's bytes; [`BYTES`] is held, and no file has them.
async fn remove_bytes(app: &App, sha256: &str) {
    if let Err(e) = tokio::fs::remove_file(dir(app).join(sha256)).await
        && e.kind() != std::io::ErrorKind::NotFound
    {
        tracing::warn!("cannot remove a deleted file's bytes: {e}");
    }
}

/// Removes the bytes of deleted files, by content hash, that no file has any more.
pub async fn remove_unused(app: &App, hashes: Vec<String>) -> anyhow::Result<()> {
    if hashes.is_empty() {
        return Ok(());
    }
    let _held = BYTES.lock().await;
    for sha in hashes {
        if !app.hub.file_bytes_used(&sha).await? {
            remove_bytes(app, &sha).await;
        }
    }
    Ok(())
}

/// What an upload is written to before it has its name.
pub const UPLOAD_PREFIX: &str = ".upload-";

/// Removes uploads a stopped server left half written.
pub fn clear_leftovers(data_dir: &Path) -> std::io::Result<()> {
    let Ok(entries) = std::fs::read_dir(data_dir.join("files")) else { return Ok(()) };
    for e in entries.flatten() {
        if e.file_name().to_string_lossy().starts_with(UPLOAD_PREFIX) {
            std::fs::remove_file(e.path())?;
        }
    }
    Ok(())
}

/// An upload being written, removed when it is dropped before it was put in place: an upload stopped part-way (the
/// client went away and its request with it) leaves nothing behind until the next start.
struct Upload(Option<PathBuf>);

impl Upload {
    fn path(&self) -> &Path {
        self.0.as_deref().unwrap_or(Path::new(""))
    }

    /// The upload was put in place or removed: nothing is left to clear.
    fn placed(&mut self) {
        self.0 = None;
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        if let Some(path) = self.0.take()
            && let Err(e) = std::fs::remove_file(&path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!("cannot remove an upload that stopped: {e}");
        }
    }
}

/// A file name as it may be shown and written into a folder: no path, no control characters, at most 200 characters.
/// Its letters are composed (NFC), as a Mac sends `é` as `e` and an accent, so the same name typed elsewhere matches.
pub fn clean_name(name: &str) -> Option<String> {
    use unicode_normalization::UnicodeNormalization;
    let name: String = name.trim().nfc().collect();
    let name = name.as_str();
    let ok = !name.is_empty()
        && name.chars().count() <= 200
        && !name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':'))
        && name != "."
        && name != ".."
        && !name.starts_with('.');
    ok.then(|| shortened(name))
}

/// `name` cut to [`NAME_BYTES`], keeping its extension, so it can be written as a folder entry.
fn shortened(name: &str) -> String {
    if name.len() <= NAME_BYTES {
        return name.to_owned();
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && ext.len() < 20 => (stem, name.get(stem.len()..).unwrap_or_default()),
        _ => (name, ""),
    };
    let room = NAME_BYTES - ext.len();
    let mut cut = String::new();
    for c in stem.chars() {
        if cut.len() + c.len_utf8() > room {
            break;
        }
        cut.push(c);
    }
    format!("{}{ext}", cut.trim_end())
}

/// A media type as the client gave it, when it looks like one; `application/octet-stream` otherwise.
pub fn clean_mime(mime: Option<&str>) -> String {
    let m = mime.unwrap_or("").split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let ok = m.len() <= 100
        && m.split_once('/').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
        && m.chars().all(|c| c.is_ascii_alphanumeric() || "/.+-_".contains(c));
    if ok { m } else { "application/octet-stream".into() }
}

/// Saves what the body holds, checking its size as it comes.
pub async fn save(app: &App, owner: &str, name: &str, mime: Option<&str>, body: axum::body::Body) -> Result<FileInfo, Refused> {
    let name = clean_name(name).ok_or(Refused::BadName)?;
    let today: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(size), 0) FROM files WHERE owner = ? AND created_at > ?")
        .bind(owner)
        .bind(now_ms() - 86_400_000)
        .fetch_one(&app.hub.read)
        .await?;
    if u64::try_from(today).unwrap_or(0) >= DAY_BYTES {
        return Err(Refused::DayFull);
    }
    let dir = dir(app);
    tokio::fs::create_dir_all(&dir).await?;
    let mut temp = Upload(Some(dir.join(format!("{UPLOAD_PREFIX}{}", new_id()))));
    let mut file = tokio::fs::File::create(temp.path()).await?;
    let (mut hash, mut size) = (Sha256::new(), 0u64);
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| Refused::Other(anyhow::anyhow!("reading the upload: {e}")))?;
        size += chunk.len() as u64;
        if size > MAX_BYTES {
            return Err(Refused::TooLarge);
        }
        hash.update(&chunk);
        file.write_all(&chunk).await?;
    }
    if size == 0 {
        return Err(Refused::Empty);
    }
    file.sync_all().await?;
    drop(file);
    let sha: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    let info = FileInfo { id: new_id(), name, mime: clean_mime(mime), size };
    // The bytes are put in place and the row written under one hold, so deleted files' bytes are not removed between.
    let _held = BYTES.lock().await;
    let kept = dir.join(&sha);
    if tokio::fs::try_exists(&kept).await? {
        tokio::fs::remove_file(temp.path()).await?;
    } else {
        tokio::fs::rename(temp.path(), &kept).await?;
    }
    temp.placed();
    let mut w = app.hub.writer().await;
    sqlx::query("INSERT INTO files (id, owner, sha256, name, mime, size, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)")
        .bind(&info.id)
        .bind(owner)
        .bind(&sha)
        .bind(&info.name)
        .bind(&info.mime)
        .bind(size as i64)
        .bind(now_ms())
        .execute(&mut *w)
        .await?;
    Ok(info)
}

/// `owner`'s file `id`, and where its bytes are.
pub async fn get(app: &App, owner: &str, id: &str) -> anyhow::Result<Option<(FileInfo, PathBuf)>> {
    let row = sqlx::query("SELECT name, mime, size, sha256 FROM files WHERE id = ? AND owner = ?").bind(id).bind(owner).fetch_optional(&app.hub.read).await?;
    Ok(row.map(|r| {
        let info = FileInfo { id: id.into(), name: r.get(0), mime: r.get(1), size: r.get::<i64, _>(2) as u64 };
        (info, dir(app).join(r.get::<String, _>(3)))
    }))
}

/// File `id` and where its bytes are, whoever sent it: for a file found in a message of a chat the caller may read,
/// such as one a member sent in the person's group chat, which is the member's file.
pub(crate) async fn get_sent(app: &App, id: &str) -> anyhow::Result<Option<(FileInfo, PathBuf)>> {
    let row = sqlx::query("SELECT name, mime, size, sha256 FROM files WHERE id = ?").bind(id).fetch_optional(&app.hub.read).await?;
    Ok(row.map(|r| {
        let info = FileInfo { id: id.into(), name: r.get(0), mime: r.get(1), size: r.get::<i64, _>(2) as u64 };
        (info, dir(app).join(r.get::<String, _>(3)))
    }))
}

/// File `id` as `person` may read it: their own, or one in a message of a shared chat they read (`hub::together`), which
/// is its sender's, or one a person sent in a group chat they are in. Not one a bot sent there: it comes from a desk
/// where the bot worked for the chat's owner alone, who has it as their own.
pub async fn readable(app: &App, person: &str, id: &str) -> anyhow::Result<Option<(FileInfo, PathBuf)>> {
    if let Some(own) = get(app, person, id).await? {
        return Ok(Some(own));
    }
    let (chats, groups) = (app.hub.shared_chats_of(person), app.hub.group_chats_of(person));
    if chats.is_empty() && groups.is_empty() {
        return Ok(None);
    }
    let there: Option<i64> = sqlx::query_scalar(
        "SELECT 1 FROM messages m, json_each(m.parts) p
           WHERE (m.chat IN (SELECT value FROM json_each(?)) OR m.author_kind = 'person' AND m.chat IN (SELECT value FROM json_each(?))) AND m.parts LIKE '%\"file\"%'
           AND json_extract(p.value, '$.kind') = 'file' AND json_extract(p.value, '$.id') = ? LIMIT 1",
    )
    .bind(serde_json::to_string(&chats)?)
    .bind(serde_json::to_string(&groups)?)
    .bind(id)
    .fetch_optional(&app.hub.read)
    .await?;
    if there.is_some() { get_sent(app, id).await } else { Ok(None) }
}

/// Copies the files where `chat`'s agent reads them (see [`crate::project_dir::attachments_home`]), and says where they
/// are, as a line to add to the prompt: by a path in its working folder, or the full path when they are beside it.
pub async fn hand_to_agent(app: &App, chat: &crate::hub::ChatRow, owner: &str, files: &[(FileInfo, PathBuf)]) -> anyhow::Result<String> {
    if files.is_empty() {
        return Ok(String::new());
    }
    let (home, working) = crate::project_dir::attachments_home(&app.config.data_dir, chat);
    let mut lines = vec![];
    for (rel, info) in copy_for_agent(&home, owner, files).await?.iter().zip(files.iter().map(|f| &f.0)) {
        let shown = if working { rel.clone() } else { home.join(rel) };
        lines.push(format!("- {} ({}, {} bytes)", shown.display(), info.mime, info.size));
    }
    let where_ = if working { ", in your working folder" } else { "" };
    Ok(format!("\n\n{}{where_}:\n{}", engine::pictures::FILES_HEADER, lines.join("\n")))
}

/// Copies the files into `home`, each under `attachments/<owner>/<id>/<name>`, and gives those paths: a folder may be
/// shared by everyone who uses the bot, so each person's files go in a folder of their own.
pub async fn copy_for_agent(home: &Path, owner: &str, files: &[(FileInfo, PathBuf)]) -> anyhow::Result<Vec<PathBuf>> {
    let mut paths = vec![];
    for (info, path) in files {
        let rel = Path::new("attachments").join(owner).join(&info.id).join(&info.name);
        let folder = real_folder(home, &["attachments", owner, &info.id]).await?;
        let to = folder.join(&info.name);
        // A copy is kept when it is a plain file of the file's size: not a link, nor one cut short by a stop.
        let kept = tokio::fs::symlink_metadata(&to).await.is_ok_and(|m| m.is_file() && m.len() == info.size);
        if !kept {
            // Copied beside it and renamed over it, which replaces a link rather than writing where it leads.
            let mut temp = Upload(Some(folder.join(format!("{UPLOAD_PREFIX}{}", new_id()))));
            tokio::fs::copy(path, temp.path()).await?;
            tokio::fs::rename(temp.path(), &to).await?;
            temp.placed();
        }
        paths.push(rel);
    }
    Ok(paths)
}

/// The folder `parts` below `home`, each made where it is missing and each a real folder. The server writes there as
/// itself, past the agent's walls, and the agent can change what is in its folder: a link it put on the way could
/// lead anywhere, so it is refused.
pub(crate) async fn real_folder(home: &Path, parts: &[&str]) -> anyhow::Result<PathBuf> {
    tokio::fs::create_dir_all(home).await?;
    let mut dir = home.to_path_buf();
    for part in parts {
        dir.push(part);
        match tokio::fs::create_dir(&dir).await {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e.into()),
            _ => {}
        }
        if !tokio::fs::symlink_metadata(&dir).await?.is_dir() {
            anyhow::bail!("{} is not a folder", dir.display());
        }
    }
    Ok(dir)
}

/// Removes the files no message carries once they are [`UNSENT_KEEP_MS`] old, every few hours: they were uploaded for
/// a message that was never sent, and nothing else removes them.
pub fn spawn_upkeep(app: Arc<App>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut stopping = app.stopping.subscribe();
        loop {
            let stop = tokio::select! {
                _ = tokio::time::sleep(UNSENT_EVERY) => false,
                _ = stopping.wait_for(|s| *s) => true,
            };
            if stop {
                return;
            }
            match remove_unsent(&app, now_ms()).await {
                Ok(0) => {}
                Ok(n) => tracing::info!("removed {n} files uploaded for messages never sent"),
                Err(e) => tracing::warn!("cannot remove files uploaded for messages never sent: {e:#}"),
            }
        }
    })
}

/// Removes up to [`UNSENT_PER_LOOK`] files older than [`UNSENT_KEEP_MS`] that no message carries, and their bytes when
/// no other file has them; how many went.
pub async fn remove_unsent(app: &App, now: i64) -> anyhow::Result<usize> {
    let before = now - UNSENT_KEEP_MS;
    let sent: std::collections::HashSet<String> = sqlx::query_scalar::<_, Option<String>>(
        "SELECT DISTINCT json_extract(p.value, '$.id') FROM messages m, json_each(m.parts) p
          WHERE m.parts LIKE '%\"kind\":\"file\"%' AND json_extract(p.value, '$.kind') = 'file'",
    )
    .fetch_all(&app.hub.read)
    .await?
    .into_iter()
    .flatten()
    .collect();
    let old: Vec<String> = sqlx::query_scalar("SELECT id FROM files WHERE created_at < ? ORDER BY created_at").bind(before).fetch_all(&app.hub.read).await?;
    let unsent: Vec<String> = old.into_iter().filter(|id| !sent.contains(id)).take(UNSENT_PER_LOOK).collect();
    if unsent.is_empty() {
        return Ok(0);
    }
    // Looked at again as it is deleted: a message sent since the first look keeps its file.
    let hashes: Vec<String> = sqlx::query_scalar(
        "DELETE FROM files WHERE id IN (SELECT value FROM json_each(?)) AND created_at < ?
            AND NOT EXISTS (SELECT 1 FROM messages m WHERE m.parts LIKE '%\"id\":\"' || files.id || '\"%')
          RETURNING sha256",
    )
    .bind(serde_json::to_string(&unsent)?)
    .bind(before)
    .fetch_all(&mut *app.hub.writer().await)
    .await?;
    let gone = hashes.len();
    remove_unused(app, hashes).await?;
    Ok(gone)
}

/// What a download's `Range` header asks for of a file of `len` bytes.
#[derive(Debug, PartialEq, Eq)]
pub enum Wanted {
    Whole,
    /// The bytes from the first to the second, both kept.
    Part(u64, u64),
    /// A range that begins past the end: answered 416.
    Beyond,
}

/// Reads a `Range: bytes=…` header, as a video player sends one to seek. Only one range is served; a list of them, or
/// anything not understood, gets the whole file, which the standard allows.
pub fn wanted(range: Option<&str>, len: u64) -> Wanted {
    let Some(spec) = range.and_then(|r| r.trim().strip_prefix("bytes=")) else { return Wanted::Whole };
    if spec.contains(',') {
        return Wanted::Whole;
    }
    let Some((from, to)) = spec.split_once('-') else { return Wanted::Whole };
    let (from, to) = (from.trim(), to.trim());
    match (from.parse::<u64>(), to.parse::<u64>()) {
        // The last `to` bytes.
        (Err(_), Ok(last)) if from.is_empty() => match last {
            0 => Wanted::Beyond,
            _ if len == 0 => Wanted::Beyond,
            _ => Wanted::Part(len.saturating_sub(last), len - 1),
        },
        (Ok(start), _) if start >= len => Wanted::Beyond,
        (Ok(start), Err(_)) if to.is_empty() => Wanted::Part(start, len - 1),
        (Ok(start), Ok(end)) if end >= start => Wanted::Part(start, end.min(len - 1)),
        _ => Wanted::Whole,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_inside_their_folder() {
        assert_eq!(clean_name(" rapor 2026.pdf ").as_deref(), Some("rapor 2026.pdf"));
        assert_eq!(clean_name("çizim.png").as_deref(), Some("çizim.png"));
        assert_eq!(clean_name("c\u{327}izim.png").as_deref(), Some("çizim.png"), "a Mac's decomposed letters are composed");
        for bad in ["", "..", ".", "../x", "a/b", "a\\b", ".env", "a\nb", "C:x", &"a".repeat(201)] {
            assert_eq!(clean_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_name_long_in_bytes_is_cut_before_its_extension() {
        let long = format!("{}.pdf", "ş".repeat(150));
        let short = clean_name(&long).unwrap();
        assert!(short.len() <= NAME_BYTES && short.ends_with(".pdf") && short.starts_with("şş"), "{short}");
        let plain = "a".repeat(200);
        assert_eq!(clean_name(&plain).as_deref(), Some(plain.as_str()), "a name that fits stays");
        assert!(clean_name(&"日".repeat(200)).unwrap().len() <= NAME_BYTES);
    }

    #[tokio::test]
    async fn the_agent_gets_its_copy_without_any_link_it_left_written_through() {
        let dir = tempfile::tempdir().unwrap();
        let (home, outside) = (dir.path().join("bot"), dir.path().join("outside"));
        std::fs::create_dir_all(&outside).unwrap();
        let source = dir.path().join("bytes");
        std::fs::write(&source, b"the file").unwrap();
        let info = FileInfo { id: "f1".into(), name: "a.txt".into(), mime: "text/plain".into(), size: 8 };
        let files = [(info.clone(), source.clone())];

        // A copy cut short is made again.
        std::fs::create_dir_all(home.join("attachments/p1/f1")).unwrap();
        std::fs::write(home.join("attachments/p1/f1/a.txt"), b"the").unwrap();
        copy_for_agent(&home, "p1", &files).await.unwrap();
        assert_eq!(std::fs::read(home.join("attachments/p1/f1/a.txt")).unwrap(), b"the file");

        #[cfg(unix)]
        {
            // A link where the file goes is replaced, not written through.
            std::fs::remove_file(home.join("attachments/p1/f1/a.txt")).unwrap();
            std::os::unix::fs::symlink(outside.join("planted"), home.join("attachments/p1/f1/a.txt")).unwrap();
            copy_for_agent(&home, "p1", &files).await.unwrap();
            assert!(!outside.join("planted").exists());
            assert!(!std::fs::symlink_metadata(home.join("attachments/p1/f1/a.txt")).unwrap().file_type().is_symlink());
            // A link on the way is refused.
            std::os::unix::fs::symlink(&outside, home.join("attachments/p2")).unwrap();
            assert!(copy_for_agent(&home, "p2", &files).await.is_err());
            assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0, "nothing is written outside");
        }
    }

    #[test]
    fn an_upload_dropped_part_way_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".upload-x");
        std::fs::write(&path, b"half").unwrap();
        drop(Upload(Some(path.clone())));
        assert!(!path.exists());
        std::fs::write(&path, b"whole").unwrap();
        let mut placed = Upload(Some(path.clone()));
        placed.placed();
        drop(placed);
        assert!(path.exists(), "one put in place stays");
    }

    #[test]
    fn types_are_kept_only_when_they_look_like_one() {
        assert_eq!(clean_mime(Some("image/PNG")), "image/png");
        assert_eq!(clean_mime(Some("text/plain; charset=utf-8")), "text/plain");
        assert_eq!(clean_mime(Some("text/html<script>")), "application/octet-stream");
        assert_eq!(clean_mime(None), "application/octet-stream");
    }

    #[test]
    fn a_player_gets_the_part_it_seeks_to() {
        assert_eq!(wanted(None, 100), Wanted::Whole);
        assert_eq!(wanted(Some("bytes=0-9"), 100), Wanted::Part(0, 9));
        assert_eq!(wanted(Some("bytes=90-"), 100), Wanted::Part(90, 99));
        assert_eq!(wanted(Some("bytes=-10"), 100), Wanted::Part(90, 99));
        assert_eq!(wanted(Some("bytes=-500"), 100), Wanted::Part(0, 99));
        assert_eq!(wanted(Some("bytes=50-500"), 100), Wanted::Part(50, 99));
        assert_eq!(wanted(Some("bytes=100-"), 100), Wanted::Beyond);
        assert_eq!(wanted(Some("bytes=-0"), 100), Wanted::Beyond);
        for whole in ["bytes=0-1,5-6", "items=0-1", "bytes=9-3", "bytes=x-y", "bytes=5"] {
            assert_eq!(wanted(Some(whole), 100), Wanted::Whole, "{whole}");
        }
    }
}
