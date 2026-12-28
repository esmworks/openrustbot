//! Deleting an archived bot for good, by its owner: its chats with everyone, its routines, notes, files, browser and
//! computer go with it. Nothing brings it back, so it is archived first, and no bot's tool reaches this.
//!
//! What stays is not the bot's: a project folder it worked in, the group chats other bots are in, the tasks on a
//! person's board (nobody's until given again), the pages a person keeps, and what was spent.

use crate::App;
use crate::api::{AppState, Failure, own_bot, remove_chats, who_is};
use crate::chatapp::{self, Kind};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use i18n::Key;
use protocol::{EditTask, ErrorCode, Person, TaskStatus};
use std::collections::BTreeMap;

/// `DELETE /api/bots/{bot}`.
pub async fn delete_route(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<StatusCode, Failure> {
    let found = own_bot(&app, &me, &bot).await?;
    if found.assistant {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::AssistantStays.into()));
    }
    if found.archived != Some(true) {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::BotDeleteArchivedOnly.into()));
    }
    // On a task of its own: a client that goes away halfway does not leave a bot with half of what it had.
    let (work, who) = (app.clone(), who_is(&me));
    tokio::spawn(async move { delete(&work, &who, &found).await }).await.map_err(anyhow::Error::from)??;
    Ok(StatusCode::NO_CONTENT)
}

/// Deletes `bot`, which its owner archived. Each step can be done again: one that fails leaves the bot in the archive,
/// to delete once more.
async fn delete(app: &App, by: &Person, bot: &protocol::Bot) -> anyhow::Result<()> {
    let id = bot.id.as_str();
    // Nothing may reach the bot or work for it while what it had goes.
    crate::telegram::disconnect(app, id).await?;
    for kind in [Kind::Slack, Kind::Discord, Kind::Teams] {
        chatapp::disconnect(app, id, kind).await?;
    }
    let routines: Vec<(String, String)> =
        sqlx::query_as("SELECT owner, id FROM routines WHERE bot = ?1 OR chat IN (SELECT id FROM chats WHERE bot = ?1 AND group_chat = 0)").bind(id).fetch_all(&app.hub.read).await?;
    for (owner, routine) in routines {
        crate::routines::delete(app, &owner, &routine).await?;
    }
    let mut chats: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (owner, chat) in app.hub.chats_going_with(id).await? {
        chats.entry(owner).or_default().push(chat);
    }
    for chat in chats.values().flatten() {
        app.runners.close(chat).await;
    }
    // A group chat's runner keeps an agent of each bot open; one at rest starts again without this one, and one at
    // work closes it when it comes to rest.
    let rooms = app.hub.rooms_of(id).await?;
    for room in &rooms {
        if !app.hub.running(room).await {
            app.runners.close(room).await;
        }
    }
    free_tasks(app, id).await?;
    for (owner, theirs) in &chats {
        remove_chats(app, owner, theirs).await?;
    }
    app.browsers.close(id).await;
    let seats = crate::agent_records::of_leaving(app, &rooms, &[id.to_owned()]).await?;
    app.hub.delete_bot(id).await?;
    crate::agent_records::forget(app, seats).await;
    let who = Person { id: by.id.clone(), name: by.name.clone() };
    crate::access_log::record(app, Some(&who), "bot.deleted", id, Some(&bot.name), &[]).await;
    // The bot is gone by now: what cannot be removed is logged, and is no reason to say it is still there.
    crate::bot_pictures::face_changed(app, bot.avatar.as_deref(), Some("")).await;
    if app.computers.bin().is_ok()
        && let Err(e) = app.computers.remove(app, id, true).await
    {
        tracing::warn!(bot = id, "a deleted bot's computer stays: {e:#}");
    }
    crate::browser_sync::forget(app, &format!("own-{id}")).await;
    remove_folders(app, id, &rooms).await;
    Ok(())
}

/// The tasks given to `bot` stay on their boards with nobody on them; one it was working on waits to be started again.
async fn free_tasks(app: &App, bot: &str) -> anyhow::Result<()> {
    let tasks: Vec<(String, String, String)> = sqlx::query_as("SELECT owner, id, status FROM tasks WHERE bot = ?").bind(bot).fetch_all(&app.hub.read).await?;
    for (owner, task, status) in tasks {
        let status = (status == TaskStatus::InProgress.as_str()).then_some(TaskStatus::Todo);
        let change = EditTask { bot: Some(String::new()), status, ..Default::default() };
        if let Err(e) = crate::tasks::edit(app, &owner, &task, &change, false).await {
            anyhow::bail!("a task of the bot could not be taken from it: {e:?}");
        }
    }
    Ok(())
}

/// The bot's folders in the server's data, never its project folder: that is the person's. In each of `rooms`, the group
/// chats it was in, it had a private folder with its home; its own chats took theirs with them.
async fn remove_folders(app: &App, bot: &str, rooms: &[String]) {
    let data = &app.config.data_dir;
    let own = crate::project_dir::bot_dir(data, bot);
    crate::agent_records::forget_folder(app, own.clone()).await;
    let mut gone = vec![crate::turn_files::repo_of(app, &own), own, data.join("browser-downloads").join(bot), data.join("computer-exits").join(bot)];
    gone.extend(rooms.iter().map(|room| data.join("private").join(room).join(bot)));
    // A browser folder for each profile the bot was ever on: the id alone, or before a dash.
    if let Ok(mut all) = tokio::fs::read_dir(data.join("browsers")).await {
        while let Ok(Some(folder)) = all.next_entry().await {
            if folder.file_name().to_str().and_then(|n| n.strip_prefix(bot)).is_some_and(|rest| rest.is_empty() || rest.starts_with('-')) {
                gone.push(folder.path());
            }
        }
    }
    for dir in gone {
        if let Err(e) = tokio::fs::remove_dir_all(&dir).await
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(bot, "cannot remove a deleted bot's folder: {e}");
        }
    }
}
