//! A file a bot names in its reply, by the path it wrote: the app shows a picture or a video there and opens it when
//! pressed, as it does a file the bot sent. The bot writes the path as its agent sees it, a full path on this computer
//! or one relative to its working folder, so the file is looked for only in the folders that chat's agent is given:
//! the bot's own folder (each person seeing of it what the library shows them, and their own part of `attachments`),
//! the project folder, and the shared folder of the person whose chat it is. A group chat's agents have only the
//! group's folder.

use crate::App;
use crate::api::{Failure, member_chat};
use crate::hub::ChatRow;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use i18n::{Key, Text};
use protocol::{ErrorCode, Person};
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;

/// The largest file given whole, as a bot folder's file in the library.
const GIVE_MAX: u64 = 100 << 20;

/// A folder the chat's agent is given, and how much of it the person may take.
enum Root {
    /// The bot's own folder, shared by everyone who uses the bot.
    Bot(PathBuf),
    /// A folder that is the person's whole: the project, their shared folder, a group chat's own.
    Whole(PathBuf),
}

impl Root {
    fn dir(&self) -> &FsPath {
        match self {
            Root::Bot(d) | Root::Whole(d) => d,
        }
    }
}

/// The folders `chat`'s agent works in, its working folder first: a relative path is read from that.
fn roots(data_dir: &FsPath, chat: &ChatRow) -> Vec<Root> {
    if chat.group {
        return vec![Root::Whole(crate::project_dir::group_dir(data_dir, &chat.id))];
    }
    let own = crate::project_dir::bot_dir(data_dir, &chat.bot.id);
    let place = crate::project_dir::place(data_dir, chat);
    std::iter::once(place.workdir).chain(place.extra).map(|d| if d == own { Root::Bot(d) } else { Root::Whole(d) }).collect()
}

/// `path` as the bot wrote it, without a `file://` before it, and only when it names no way up and nothing odd.
fn written(path: &str) -> Option<&str> {
    let path = path.trim();
    let path = path.strip_prefix("file://").unwrap_or(path);
    let clean = !path.is_empty()
        && !path.ends_with('/')
        && !path.chars().any(|c| c.is_control() || c == '\\')
        && path.split('/').all(|p| p != "..");
    clean.then_some(path)
}

#[derive(serde::Deserialize)]
pub struct FileQuery {
    path: String,
}

/// `GET /api/chats/{chat}/file?path=`: the file a bot named in `chat`, found in that chat's folders. Always a
/// download, never shown as a page.
pub async fn file(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    Path(chat): Path<String>,
    Query(q): Query<FileQuery>,
) -> Result<Response, Failure> {
    let chat = member_chat(&app, &me, &chat).await?;
    let missing = || Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchFile.into());
    let path = written(&q.path).ok_or_else(missing)?;
    let roots = roots(&app.config.data_dir, &chat);
    let asked = match roots.first() {
        Some(work) if !path.starts_with('/') => work.dir().join(path),
        _ => PathBuf::from(path),
    };
    // Seen where it really is, so a link inside a folder cannot hand out a file outside it.
    let real = tokio::fs::canonicalize(&asked).await.map_err(|_| missing())?;
    let mut allowed = false;
    for root in &roots {
        let Ok(dir) = tokio::fs::canonicalize(root.dir()).await else { continue };
        let Some(inside) = real.strip_prefix(&dir).ok().and_then(|r| r.iter().map(|p| p.to_str()).collect::<Option<Vec<_>>>()) else {
            continue;
        };
        allowed = match root {
            Root::Whole(_) => !inside.iter().any(|p| p.starts_with('.')),
            Root::Bot(_) => crate::library::sees_in_bot_folder(&app, &me.id, &chat.bot.id, &inside).await?,
        };
        if allowed {
            break;
        }
    }
    if !allowed {
        return Err(missing());
    }
    // The bot works in these folders and could put a link on the way between the look above and the read. So the
    // file is opened first, and read only when the path still leads to that very file, where it was looked at.
    let mut opened = tokio::fs::File::open(&real).await.map_err(|_| missing())?;
    let meta = opened.metadata().await.map_err(|_| missing())?;
    let again = tokio::fs::canonicalize(&asked).await.map_err(|_| missing())?;
    let there = tokio::fs::metadata(&again).await.map_err(|_| missing())?;
    if again != real || !same_file(&meta, &there) || !meta.is_file() {
        return Err(missing());
    }
    if meta.len() > GIVE_MAX {
        return Err(Failure(StatusCode::PAYLOAD_TOO_LARGE, ErrorCode::BadRequest, Text::with(Key::FileTooLarge, [("mb", (GIVE_MAX >> 20).to_string())])));
    }
    let mut bytes = Vec::new();
    tokio::io::AsyncReadExt::read_to_end(&mut tokio::io::AsyncReadExt::take(&mut opened, GIVE_MAX), &mut bytes).await.map_err(anyhow::Error::from)?;
    let name = real.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    Ok(crate::library::download(name, bytes))
}

/// Whether two looks at a file found the same file, not another one put on its path between them.
#[cfg(unix)]
fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

#[cfg(not(unix))]
fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
    a.len() == b.len() && a.modified().ok() == b.modified().ok() && a.created().ok() == b.created().ok()
}

#[cfg(test)]
mod tests {
    use super::{same_file, written};

    #[test]
    fn a_file_put_on_the_path_after_it_was_opened_is_not_the_one_opened() {
        let dir = tempfile::tempdir().unwrap();
        let (path, other) = (dir.path().join("x.png"), dir.path().join("y.png"));
        std::fs::write(&path, "checked").unwrap();
        std::fs::write(&other, "checked").unwrap();
        let opened = std::fs::File::open(&path).unwrap().metadata().unwrap();
        assert!(same_file(&opened, &std::fs::metadata(&path).unwrap()));
        std::fs::rename(&other, &path).unwrap();
        assert!(!same_file(&opened, &std::fs::metadata(&path).unwrap()), "another file now at the path");
    }

    #[test]
    fn a_path_is_taken_as_written_but_never_one_that_goes_up() {
        assert_eq!(written(" /data/shared/p/video.mp4 "), Some("/data/shared/p/video.mp4"));
        assert_eq!(written("file:///data/x.png"), Some("/data/x.png"));
        assert_eq!(written("out/kapak.png"), Some("out/kapak.png"));
        assert_eq!(written("/data/shared/p/../q/x.png"), None);
        assert_eq!(written("reports/"), None);
        assert_eq!(written("a\\b.png"), None);
        assert_eq!(written(""), None);
    }
}
