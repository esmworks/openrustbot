//! The files of a bot's folder, for its library. The folder is shared by everyone who uses the bot, so each person
//! sees what is theirs in it: the folders of their own chats (`threads/<chat>`), which Leaf Bot kept and an import
//! brings over. One who may change the bot also sees the rest of it: the bot's own work (`files`, `apps`), and the
//! folders of chats no one has here any more. The folder of another person's chat, the files people sent (listed
//! from their messages instead), the bot's home (its tools' caches), cloned projects and anything hidden stay out.

use crate::App;
use crate::api::{Failure, usable_bot};
use crate::hub::Use;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use i18n::{Key, Text};
use protocol::{ErrorCode, FileInfo, LibraryItem, LibraryKind, Person};
use sqlx::Row;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

/// Folders a tool fills and rebuilds, thousands of files no one made by hand.
const REBUILT: [&str; 4] = ["node_modules", "__pycache__", "target", "venv"];
/// Empty files a command's sandbox leaves where it guarded a name; one with something in it is listed.
const SANDBOX_STUBS: [&str; 5] = ["package.json", "package-lock.json", "yarn.lock", "pnpm-lock.yaml", "bunfig.toml"];
/// How deep the walk goes and how many entries it looks at, so a folder full of cloned projects stays quick to read.
const DEPTH: usize = 8;
const VISITS: usize = 50_000;
/// The largest file given whole; a larger one is fetched from the bot's computer instead.
const GIVE_MAX: u64 = 100 << 20;

/// What of the bot's folder one person may see.
pub(super) struct Sight {
    /// They may change the bot.
    whole: bool,
    mine: HashSet<String>,
    others: HashSet<String>,
}

impl Sight {
    pub(super) async fn of(app: &App, person: &str, bot: &str) -> anyhow::Result<Sight> {
        let whole = app.hub.use_of(person, bot).is_some_and(|u| u >= Use::Edit);
        let (mut mine, mut others) = (HashSet::new(), HashSet::new());
        for r in sqlx::query("SELECT id, owner FROM chats WHERE bot = ?").bind(bot).fetch_all(&app.hub.read).await? {
            let (id, owner): (String, String) = (r.get(0), r.get(1));
            if owner == person || app.hub.can_see(person, &id).await { mine.insert(id) } else { others.insert(id) };
        }
        Ok(Sight { whole, mine, others })
    }

    /// Whether the entry at `parts` (from the bot's folder down), a folder or a file, is one the person may see.
    fn shows(&self, parts: &[&str]) -> bool {
        if parts.iter().any(|p| p.starts_with('.') || REBUILT.contains(p)) {
            return false;
        }
        match parts {
            [] | ["threads"] => true,
            // The files people sent are listed from their messages; the home is the tools' caches; what a person's
            // connections answered is theirs (`big_results`).
            ["attachments", ..] | ["home", ..] | [crate::big_results::FOLDER, ..] => false,
            ["threads", _, "tool-results", ..] => false,
            ["threads", chat, ..] if self.mine.contains(*chat) => true,
            ["threads", chat, ..] if self.others.contains(*chat) => false,
            _ => self.whole,
        }
    }

    /// The person's chat whose folder holds `parts`.
    fn chat(&self, parts: &[&str]) -> Option<String> {
        match parts {
            ["threads", chat, _, ..] if self.mine.contains(*chat) => Some((*chat).to_owned()),
            _ => None,
        }
    }
}

/// The files of `root` the person may see, newest first, at most `most`.
pub(super) fn read(root: &std::path::Path, sight: &Sight, most: usize) -> Vec<LibraryItem> {
    let mut found = vec![];
    let mut visits = 0;
    let mut stack = vec![(root.to_path_buf(), vec![])];
    while let Some((dir, parts)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            visits += 1;
            if visits > VISITS {
                break;
            }
            let Ok(name) = entry.file_name().into_string() else { continue };
            let mut here: Vec<String> = parts.clone();
            here.push(name.clone());
            let refs: Vec<&str> = here.iter().map(String::as_str).collect();
            // A link is not followed: it could lead out of the folder, or into a part the person may not see.
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_symlink() || !sight.shows(&refs) {
                continue;
            }
            if kind.is_dir() {
                // A cloned project is thousands of files the bot fetched, not made: the library leaves it out whole.
                if here.len() < DEPTH && !entry.path().join(".git").exists() {
                    stack.push((entry.path(), here));
                }
            } else if kind.is_file() {
                let Ok(meta) = entry.metadata() else { continue };
                if meta.len() == 0 && SANDBOX_STUBS.contains(&name.as_str()) {
                    continue;
                }
                let at = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
                found.push(LibraryItem {
                    kind: LibraryKind::Folder,
                    by_bot: true,
                    chat: sight.chat(&refs),
                    at,
                    file: Some(FileInfo { id: here.join("/"), name: name.clone(), mime: mime_of(&name).to_owned(), size: meta.len() }),
                    link: None,
                    name,
                });
            }
        }
    }
    found.sort_by_key(|i| std::cmp::Reverse(i.at));
    found.truncate(most);
    found
}

/// The type a file's name says it is, for the filters and for the app that opens it.
fn mime_of(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "heic" => "image/heic",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "ogg" | "opus" => "audio/ogg",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "pdf" => "application/pdf",
        "html" | "htm" => "text/html",
        "md" | "markdown" => "text/markdown",
        "csv" => "text/csv",
        "txt" | "log" => "text/plain",
        "json" => "application/json",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

#[derive(serde::Deserialize)]
pub struct FileQuery {
    path: String,
}

/// `GET /api/bots/{bot}/library/file?path=`: a file of the bot's folder the library lists for the caller. It is always
/// a download, never shown as a page.
pub async fn file(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    Path(bot): Path<String>,
    Query(q): Query<FileQuery>,
) -> Result<Response, Failure> {
    usable_bot(&app, &me, &bot, Use::Talk).await?;
    let missing = || Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchFile.into());
    let parts: Vec<&str> = q.path.split('/').collect();
    if parts.iter().any(|p| p.is_empty() || *p == "." || *p == ".." || p.contains(['\\', '\0'])) {
        return Err(missing());
    }
    let sight = Sight::of(&app, &me.id, &bot).await?;
    if !sight.shows(&parts) {
        return Err(missing());
    }
    let root = crate::project_dir::bot_dir(&app.config.data_dir, &bot);
    let path: PathBuf = parts.iter().fold(root.clone(), |p, part| p.join(part));
    // Seen again where it really is, so a link inside cannot hand out a file outside the folder or someone else's.
    let (Ok(real), Ok(real_root)) = (tokio::fs::canonicalize(&path).await, tokio::fs::canonicalize(&root).await) else {
        return Err(missing());
    };
    let Some(inside) = real.strip_prefix(&real_root).ok().and_then(|r| r.iter().map(|p| p.to_str()).collect::<Option<Vec<_>>>()) else {
        return Err(missing());
    };
    if !sight.shows(&inside) {
        return Err(missing());
    }
    let meta = tokio::fs::metadata(&real).await.map_err(|_| missing())?;
    if !meta.is_file() {
        return Err(missing());
    }
    if meta.len() > GIVE_MAX {
        return Err(Failure(StatusCode::PAYLOAD_TOO_LARGE, ErrorCode::BadRequest, Text::with(Key::FileTooLarge, [("mb", (GIVE_MAX >> 20).to_string())])));
    }
    let bytes = tokio::fs::read(&real).await.map_err(anyhow::Error::from)?;
    Ok(download(parts.last().copied().unwrap_or("file"), bytes))
}

/// A file handed over as a download under `name`, with the type its name says: never shown as a page.
pub fn download(name: &str, bytes: Vec<u8>) -> Response {
    let encoded: String =
        name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    (
        [
            (header::CONTENT_TYPE, mime_of(name).to_owned()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename*=UTF-8''{encoded}")),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
        ],
        bytes,
    )
        .into_response()
}

/// Whether `person` may take the entry at `parts` (from the bot's folder down) of a bot they use: what the library
/// shows them, and their own part of `attachments`, where the files they sent and the files made for them are.
pub async fn sees_in_bot_folder(app: &App, person: &str, bot: &str, parts: &[&str]) -> anyhow::Result<bool> {
    if app.hub.use_of(person, bot).is_none() {
        return Ok(false);
    }
    if let ["attachments", whose, _, ..] = parts {
        return Ok(*whose == person && !parts.iter().any(|p| p.starts_with('.')));
    }
    Ok(Sight::of(app, person, bot).await?.shows(parts))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sight(whole: bool) -> Sight {
        Sight { whole, mine: ["c-mine".to_owned()].into(), others: ["c-other".to_owned()].into() }
    }

    #[test]
    fn each_person_sees_their_own_chats_and_one_who_changes_the_bot_the_rest() {
        for whole in [false, true] {
            let s = sight(whole);
            assert!(s.shows(&["threads", "c-mine", "rapor.pdf"]));
            assert!(!s.shows(&["threads", "c-other", "rapor.pdf"]));
            assert!(!s.shows(&["threads", "c-mine", "tool-results", "x.txt"]));
            assert!(!s.shows(&["mcp-results", "p-someone", "gmail.search.1.x.txt"]), "a person's connection answers");
            assert!(!s.shows(&["attachments", "me", "f1", "a.png"]));
            assert!(!s.shows(&["home", ".cache", "x"]));
            assert!(!s.shows(&["threads", "c-mine", "app", "node_modules", "x.js"]));
            assert!(!s.shows(&["threads", "c-mine", ".git", "HEAD"]));
            assert_eq!(s.shows(&["files", "teklif.xlsx"]), whole);
            assert_eq!(s.shows(&["threads", "c-gone", "eski.md"]), whole);
        }
    }
}
