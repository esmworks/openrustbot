//! `GET /api/bots/{bot}/library`: the files and pages in the caller's own chats with a bot, and the files of the bot's
//! folder they may see (`folder`), newest first. Files sent in a chat are read from its messages, so every one listed
//! is one `GET /api/files/{id}` gives the caller.

use crate::App;
use crate::api::{Failure, usable_bot};
use crate::hub::Use;
use axum::Json;
use axum::extract::{Path, State};
use protocol::{CardSpec, FileInfo, Library, LibraryItem, LibraryKind, Part, Person};
use sqlx::Row;
use std::collections::HashSet;
use std::sync::Arc;

mod folder;
mod folders;
pub use folder::{download, file, sees_in_bot_folder};
pub use folders::change as change_folders;

/// The most of each kind listed: the newest, so a long-used bot's library stays quick to read and to draw.
const MOST: i64 = 300;

pub async fn list(
    State(app): State<Arc<App>>,
    axum::Extension(me): axum::Extension<Person>,
    Path(bot): Path<String>,
) -> Result<Json<Library>, Failure> {
    usable_bot(&app, &me, &bot, Use::Talk).await?;
    Ok(Json(read(&app, &me.id, &bot).await?))
}

/// The library of `person`'s chats with `bot`.
pub async fn read(app: &App, person: &str, bot: &str) -> anyhow::Result<Library> {
    let mut items = Vec::new();
    // Files go in messages of the person's or of this bot (a chat with others in it has their messages too). The
    // filter on the stored JSON only narrows the rows; each is read whole below.
    let rows = sqlx::query(
        "SELECT m.parts, m.author_kind, m.chat, m.created_at FROM messages m JOIN chats c ON c.id = m.chat
          WHERE c.owner = ? AND c.bot = ? AND m.parts LIKE '%\"kind\":\"file\"%'
            AND (m.author_kind = 'person' OR (m.author_kind = 'bot' AND m.author_id = ?))
          ORDER BY m.created_at DESC LIMIT ?",
    )
    .bind(person)
    .bind(bot)
    .bind(bot)
    .bind(MOST)
    .fetch_all(&app.hub.read)
    .await?;
    for r in rows {
        let parts: Vec<Part> = serde_json::from_str(&r.get::<String, _>(0)).unwrap_or_default();
        let by_bot = r.get::<String, _>(1) == "bot";
        let (chat, at): (String, i64) = (r.get(2), r.get(3));
        for part in parts {
            if let Part::File { id, name, mime, size } = part {
                items.push(LibraryItem {
                    kind: LibraryKind::File,
                    name: name.clone(),
                    by_bot,
                    chat: Some(chat.clone()),
                    at,
                    file: Some(FileInfo { id, name, mime, size }),
                    link: None,
                });
            }
        }
    }
    // A page shown again keeps one entry, its newest.
    let rows = sqlx::query(
        "SELECT k.spec, k.chat, k.created_at FROM cards k JOIN chats c ON c.id = k.chat
          WHERE c.owner = ? AND c.bot = ? AND k.bot = ? AND k.spec LIKE '%\"kind\":\"page\"%'
          ORDER BY k.created_at DESC LIMIT ?",
    )
    .bind(person)
    .bind(bot)
    .bind(bot)
    .bind(MOST)
    .fetch_all(&app.hub.read)
    .await?;
    let mut pages = HashSet::new();
    for r in rows {
        let Ok(CardSpec::Page { title, link, .. }) = serde_json::from_str::<CardSpec>(&r.get::<String, _>(0)) else { continue };
        if !pages.insert(link.clone()) {
            continue;
        }
        items.push(LibraryItem {
            kind: LibraryKind::Page,
            name: title,
            by_bot: true,
            chat: Some(r.get(1)),
            at: r.get(2),
            file: None,
            link: Some(link),
        });
    }
    let sight = folder::Sight::of(app, person, bot).await?;
    let root = crate::project_dir::bot_dir(&app.config.data_dir, bot);
    // Walking a folder is plain work on the disk, kept off the threads that answer requests.
    items.extend(tokio::task::spawn_blocking(move || folder::read(&root, &sight, MOST as usize)).await?);
    // An entry put in a folder stays in it when newer ones push it past the newest listed.
    let listed: HashSet<String> = items.iter().map(LibraryItem::key).collect();
    let placed = folders::placement(app, person, bot).await?;
    let older: Vec<&String> = placed.keys().filter(|k| !listed.contains(*k)).collect();
    items.extend(folders::older_placed(app, person, bot, &older).await?);
    items.sort_by_key(|i| std::cmp::Reverse(i.at));
    let folders = folders::of(app, person, bot).await?;
    // An entry no longer in the library (its message deleted) keeps no place.
    let keys: HashSet<String> = items.iter().map(LibraryItem::key).collect();
    let placement = folders::placement(app, person, bot).await?.into_iter().filter(|(item, _)| keys.contains(item)).collect();
    Ok(Library { items, folders, placement })
}
