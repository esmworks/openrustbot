//! A file a bot names in its reply, by the path it wrote: the app shows a picture or a video there and opens it when
//! pressed, as it does a file the bot sent. The bot writes the path as its agent sees it, a full path on this computer
//! or one relative to its working folder, so the file is looked for only in the folders that chat's agent is given:
//! the bot's own folder (each person seeing of it what the library shows them, and their own part of `attachments`),
//! the project folder, and the shared folder of the person whose chat it is. A group chat's agents have only the
//! group's folder; for its owner alone, the folders its bots work in at their desks (`group_chats::desks`) are looked
//! in too, as what they answer from there names files in those.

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
    /// The bot's own folder, shared by everyone who uses the bot, and the bot.
    Bot(PathBuf, String),
    /// A folder that is the person's whole: the project, their shared folder, a group chat's own.
    Whole(PathBuf),
}

impl Root {
    fn dir(&self) -> &FsPath {
        match self {
            Root::Bot(d, _) | Root::Whole(d) => d,
        }
    }
}

/// The folders of each agent whose words `chat` holds, its working folder first: a relative path is read from that.
/// `path` is given in each way the bot may have written it: of the bots at desks, the one that wrote it last comes
/// first, as each reads a relative path from a folder of its own.
async fn agents(app: &App, me: &Person, chat: &ChatRow, path: &[String; 3]) -> anyhow::Result<Vec<Vec<Root>>> {
    if !chat.group {
        return Ok(vec![roots(app, chat).await]);
    }
    let mut out = vec![vec![Root::Whole(crate::project_dir::group_dir(&app.config.data_dir, &chat.id))]];
    if chat.owner != me.id {
        return Ok(out);
    }
    for desk in crate::group_chats::desks::that_wrote(app, &chat.id, path).await? {
        if let Some(desk) = app.hub.chat(&desk).await? {
            out.push(roots(app, &desk).await);
        }
    }
    Ok(out)
}

/// The folders the agent of `chat`, which is no group chat, works in.
async fn roots(app: &App, chat: &ChatRow) -> Vec<Root> {
    let own = crate::project_dir::bot_dir(&app.config.data_dir, &chat.bot.id);
    let folders = crate::project_dir::reachable(app, chat).await;
    folders.into_iter().map(|d| if d == own { Root::Bot(d, chat.bot.id.clone()) } else { Root::Whole(d) }).collect()
}

/// Where the file at `path` really is, when it is in one of an agent's folders and the person may have it, with the
/// path it was asked by. Seen where it really is, so a link inside a folder cannot hand out a file outside it.
async fn found(app: &App, me: &Person, roots: &[Root], path: &str) -> anyhow::Result<Option<(PathBuf, PathBuf)>> {
    let asked = match roots.first() {
        Some(work) if !path.starts_with('/') => work.dir().join(path),
        _ => PathBuf::from(path),
    };
    let Ok(real) = tokio::fs::canonicalize(&asked).await else { return Ok(None) };
    for root in roots {
        let Ok(dir) = tokio::fs::canonicalize(root.dir()).await else { continue };
        let Some(inside) = real.strip_prefix(&dir).ok().and_then(|r| r.iter().map(|p| p.to_str()).collect::<Option<Vec<_>>>()) else {
            continue;
        };
        let allowed = match root {
            Root::Whole(_) => !inside.iter().any(|p| p.starts_with('.')),
            Root::Bot(_, bot) => crate::library::sees_in_bot_folder(app, &me.id, bot, &inside).await?,
        };
        if allowed {
            return Ok(Some((asked, real)));
        }
    }
    Ok(None)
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

/// What a web address escapes in a path; a `%` too, as one in a name is then no escape.
const IN_ADDRESS: &percent_encoding::AsciiSet =
    &percent_encoding::CONTROLS.add(b' ').add(b'"').add(b'<').add(b'>').add(b'`').add(b'{').add(b'}').add(b'|').add(b'^').add(b'[').add(b']').add(b'%');

/// `path` as it is, with its spaces escaped, and escaped whole. The apps ask for a link's target with its escapes
/// read, but the bot's words hold it as the bot wrote it, and a file saved from a web address may have the escapes
/// in its very name.
fn spellings(path: &str) -> [String; 3] {
    [path.to_owned(), path.replace(' ', "%20"), percent_encoding::utf8_percent_encode(path, IN_ADDRESS).to_string()]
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
    let paths = spellings(path);
    let mut there = None;
    'found: for roots in agents(&app, &me, &chat, &paths).await? {
        for path in &paths {
            there = found(&app, &me, &roots, path).await?;
            if there.is_some() {
                break 'found;
            }
        }
    }
    let (asked, real) = there.ok_or_else(missing)?;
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
    use super::{same_file, spellings, written};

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
    fn a_path_is_looked_for_as_it_is_and_as_a_link_or_an_address_escapes_it() {
        assert_eq!(spellings("out/yeni çizelge (1).csv"), ["out/yeni çizelge (1).csv", "out/yeni%20çizelge%20(1).csv", "out/yeni%20%C3%A7izelge%20(1).csv"]);
        assert_eq!(spellings("out/50%.csv")[2], "out/50%25.csv");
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
