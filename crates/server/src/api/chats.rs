//! Chats: making, editing, pinning, forking, deleting and searching them, group chats and threads.

use super::*;

/// A chat the person may still write in: theirs, with a bot they may still use.
pub(super) async fn writable_chat(app: &App, me: &Person, chat: &str) -> Result<crate::hub::ChatRow, Failure> {
    let chat = member_chat(app, me, chat).await?;
    if chat.group && chat.owner != me.id {
        return Err(not_found());
    }
    if app.hub.use_of(&me.id, &chat.bot.id).is_none() {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::NoLongerShared.into()));
    }
    Ok(chat)
}

/// Deletes the person's chats with a bot but the one they wrote in last and those its routines run in.
pub(super) async fn delete_other_chats(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(bot): Path<String>,
) -> Result<Json<protocol::DeletedChats>, Failure> {
    usable_bot(&app, &me, &bot, Use::Talk).await?;
    let chats = app.hub.other_chats(&me.id, &bot).await?;
    for chat in &chats {
        app.runners.close(chat).await;
    }
    remove_chats(&app, &me.id, &chats).await?;
    Ok(Json(protocol::DeletedChats { chats }))
}

/// Deletes a person's chats whose runners are closed, with what only they had on the disk: the agent's private
/// folder and the bytes of their files.
pub(crate) async fn remove_chats(app: &crate::App, person: &str, chats: &[String]) -> anyhow::Result<()> {
    // The threads opened from a chat go with it: their chats are kept out of sight, so nothing else would delete them.
    let mut chats = chats.to_vec();
    for thread in app.hub.thread_chats_of(&chats).await? {
        app.runners.close(&thread).await;
        chats.push(thread);
    }
    let chats = &chats[..];
    let sessions = crate::agent_records::of_chats(app, person, chats).await?;
    // A finished run that wrote in a chat that goes is shown in its routine's own chat instead.
    sqlx::query("UPDATE routine_runs SET chat = NULL WHERE chat IN (SELECT value FROM json_each(?))")
        .bind(serde_json::to_string(chats)?)
        .execute(&mut *app.hub.writer().await)
        .await?;
    let hashes = app.hub.delete_chats(person, chats).await?;
    for chat in chats {
        crate::chat_gone::forget(app, chat);
        // A group chat's bots also worked in a folder of the chat's own, and shared one at their desks.
        let data = &app.config.data_dir;
        // What Claude noted on the folders made for this chat alone.
        for dir in [crate::project_dir::group_dir(data, chat), crate::project_dir::desks_dir(data, chat), crate::project_dir::guest_dir(data, chat)] {
            if dir.is_dir() {
                crate::agent_records::forget_folder(app, dir).await;
            }
        }
        for dir in [data.join("private").join(chat), crate::project_dir::group_dir(data, chat), crate::project_dir::desks_dir(data, chat)] {
            if let Err(e) = tokio::fs::remove_dir_all(&dir).await
                && e.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(chat, "cannot remove a deleted chat's folder: {e}");
            }
        }
    }
    crate::agent_records::forget(app, sessions).await;
    crate::files::remove_unused(app, hashes).await
}

pub(super) async fn create_chat(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(bot): Path<String>,
    b: Body<EditChat>,
) -> Result<Json<protocol::Chat>, Failure> {
    let edit = body(b)?;
    let bot = usable_bot(&app, &me, &bot, Use::Talk).await?;
    if bot.archived == Some(true) {
        return Err(bad(Key::BotArchived));
    }
    let title = match &edit.title {
        Some(t) => name(t, Key::ChatTitleLength, 120)?,
        None => bot.name.clone(),
    };
    Ok(Json(app.hub.create_chat(&me.id, &bot.id, &title).await?))
}

/// `PATCH /api/chats/{chat}`: a new title, icon, place on top, archive or snooze for one of the person's chats.
pub(super) async fn edit_chat(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(chat): Path<String>,
    b: Body<EditChat>,
) -> Result<Json<protocol::Chat>, Failure> {
    Ok(Json(crate::chats::edit(&app, &me, &chat, body(b)?).await?))
}

/// `POST /api/chats/{chat}/fresh`: the chat's bot starts over, its messages stay.
pub(super) async fn start_chat_over(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(chat): Path<String>) -> Result<StatusCode, Failure> {
    crate::chats::start_over(&app, &me, &chat).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn visible_chat(app: &App, me: &Person, chat: &str) -> Result<crate::hub::ChatRow, Failure> {
    match app.hub.chat(chat).await? {
        Some(c) if c.owner == me.id => Ok(c),
        _ => Err(not_found()),
    }
}

/// A chat the person is in: their own, a group chat they were added to, or the shared chat of a bot shared with them.
/// Most routes want `visible_chat`, the person's own; the others only write in it and stop its turn.
pub(crate) async fn member_chat(app: &App, me: &Person, chat: &str) -> Result<crate::hub::ChatRow, Failure> {
    match app.hub.chat(chat).await? {
        Some(c) if app.hub.can_see(&me.id, &c.id).await => Ok(c),
        _ => Err(not_found()),
    }
}

/// `POST /api/group-chats`.
pub(super) async fn create_group_chat(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<protocol::CreateGroupChat>) -> Result<Json<protocol::Chat>, Failure> {
    Ok(Json(crate::group_chats::create(&app, &me, body(b)?).await?))
}

/// `PUT /api/chats/{chat}/members`.
pub(super) async fn set_group_members(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(chat): Path<String>,
    b: Body<protocol::SetGroupMembers>,
) -> Result<Json<protocol::Chat>, Failure> {
    let chat = member_chat(&app, &me, &chat).await?;
    Ok(Json(crate::group_chats::set_members(&app, &me, &chat, body(b)?).await?))
}

/// `PUT /api/chats/{chat}/connections`.
pub(super) async fn set_group_connections(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(chat): Path<String>,
    b: Body<protocol::SetGroupConnections>,
) -> Result<Json<protocol::Chat>, Failure> {
    let chat = member_chat(&app, &me, &chat).await?;
    Ok(Json(crate::group_chats::connections::set(&app, &me, &chat, body(b)?).await?))
}

/// `PUT /api/chats/{chat}/brief`.
pub(super) async fn set_group_brief(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(chat): Path<String>,
    b: Body<protocol::SetGroupBrief>,
) -> Result<Json<protocol::Chat>, Failure> {
    let chat = member_chat(&app, &me, &chat).await?;
    Ok(Json(crate::group_chats::brief::set(&app, &me, &chat, body(b)?).await?))
}

/// `PUT /api/chats/{chat}/routing`.
pub(super) async fn set_group_routing(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(chat): Path<String>,
    b: Body<protocol::GroupRoute>,
) -> Result<Json<protocol::Chat>, Failure> {
    let chat = member_chat(&app, &me, &chat).await?;
    Ok(Json(crate::group_chats::route::set(&app, &me, &chat, body(b)?).await?))
}

/// `DELETE /api/chats/{chat}`. The person's own chat goes with all it holds. A group chat's owner deletes it for
/// everyone, a member leaves it.
pub(super) async fn delete_chat(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(chat): Path<String>) -> Result<StatusCode, Failure> {
    let chat = member_chat(&app, &me, &chat).await?;
    if !chat.group {
        // Someone the chat is shared with does not delete it, nor leave it while they have the bot.
        visible_chat(&app, &me, &chat.id).await?;
        crate::chats::delete(&app, &me, &chat.id).await?;
        return Ok(StatusCode::NO_CONTENT);
    }
    if chat.owner == me.id {
        app.runners.close(&chat.id).await;
        remove_chats(&app, &me.id, std::slice::from_ref(&chat.id)).await?;
    } else {
        app.hub.leave_group_chat(&chat.id, &me.id).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /api/chats/{chat}/together`: whether those the bot is shared with read and write in the chat too. Only for the
/// person's own chat with a bot of their own.
pub(super) async fn set_together(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(chat): Path<String>,
    b: Body<protocol::SetTogether>,
) -> Result<Json<protocol::Chat>, Failure> {
    let set = body(b)?;
    let chat = visible_chat(&app, &me, &chat).await?;
    own_bot(&app, &me, &chat.bot.id).await?;
    let private = chat.group || chat.guest.is_some() || chat.bot.assistant;
    let plain = app.hub.chats(&me.id).await?.into_iter().find(|c| c.id == chat.id).is_some_and(|c| {
        c.routine.is_none() && c.task.is_none() && c.meeting.is_none() && c.thread_of.is_none() && c.from_bot.is_none()
    });
    if set.together && (private || !plain) {
        return Err(bad(Key::ChatNotTogether));
    }
    let made = app.hub.set_together(&chat.id, set.together).await?;
    if set.together {
        crate::person_goal::stopped(&app, &chat.id).await;
    }
    let how = if set.together { "chat:shared" } else { "chat:private" };
    crate::access_log::record(&app, Some(&who_is(&me)), "bot.sharing", &chat.bot.id, Some(&chat.bot.name), &[how.to_owned()]).await;
    Ok(Json(made))
}

/// `POST /api/chats/{chat}/typing`: tells the others who read the chat that the person writes in it, or stopped. Kept
/// nowhere: the apps let it go by themselves (`ServerMsg::Typing`), and in a chat of the person's own no one is told.
pub(super) async fn set_typing(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(chat): Path<String>,
    b: Body<protocol::SetTyping>,
) -> Result<StatusCode, Failure> {
    let on = body(b)?.on;
    let chat = member_chat(&app, &me, &chat).await?;
    app.hub.announce(ServerMsg::Typing { chat: chat.id, person: me, on });
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /api/chats/{chat}/read`: how far the person has read the chat, which their other devices are told.
pub(super) async fn set_read(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(chat): Path<String>,
    b: Body<protocol::ReadChat>,
) -> Result<StatusCode, Failure> {
    let at = body(b)?.at;
    let chat = member_chat(&app, &me, &chat).await?;
    app.hub.set_read(&me.id, &chat.id, at).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Pins a message of the chat over it, or unpins.
pub(super) async fn set_pin(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(chat): Path<String>,
    b: Body<protocol::SetPin>,
) -> Result<Json<protocol::Chat>, Failure> {
    let set = body(b)?;
    let chat = visible_chat(&app, &me, &chat).await?;
    if let Some(id) = &set.message {
        let (message, _) = visible_message(&app, &me, id).await?;
        if message.chat != chat.id {
            return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchMessage.into()));
        }
    }
    Ok(Json(app.hub.set_pin(&chat.id, set.message.as_deref()).await?))
}

/// A new chat with the same bot holding the chat up to and including this message; its own session is told what
/// was said.
pub(super) async fn fork(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::Chat>, Failure> {
    let (_, chat) = visible_message(&app, &me, &id).await?;
    if chat.group {
        return Err(bad(Key::GroupChatNotForGroup));
    }
    // A copy would run with the owner's tools, on what a guest wrote.
    if chat.guest.is_some() {
        return Err(bad(Key::GuestChatNotForked));
    }
    let chat = writable_chat(&app, &me, &chat.id).await?;
    if chat.archived {
        return Err(bad(Key::BotArchived));
    }
    let title = app.hub.chats(&me.id).await?.into_iter().find(|c| c.id == chat.id).map(|c| c.title).unwrap_or_default();
    Ok(Json(app.hub.fork(&me.id, &chat.id, &id, &title).await?))
}

/// `GET /api/chats/{chat}/threads`: the threads the person's bot opened from the chat.
pub(super) async fn chat_threads(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(chat): Path<String>) -> Result<Json<protocol::Threads>, Failure> {
    visible_chat(&app, &me, &chat).await?;
    Ok(Json(protocol::Threads { threads: crate::threads::of_chat(&app, &chat).await? }))
}

/// `POST /api/threads/{id}/stop`: the person stops a thread that works; it ends as stopped and reports nothing.
pub(super) async fn stop_thread(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    if crate::threads::stop(&app, &me.id, &id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchThread.into()))
    }
}

#[derive(serde::Deserialize)]
pub(super) struct SearchQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    limit: Option<i64>,
}

/// The most hits one search sends back.
pub(super) const SEARCH_MAX: i64 = 50;

/// The most files a search gives besides its messages.
pub(super) const FILE_HITS: usize = 5;

pub(super) async fn search_messages(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    axum::extract::Query(q): axum::extract::Query<SearchQuery>,
) -> Result<Json<protocol::MessageHits>, Failure> {
    let limit = q.limit.unwrap_or(20).clamp(1, SEARCH_MAX);
    let shared = app.hub.together_with(&caller.person.id);
    let mut hits = crate::search::for_person(&app.hub.read, &q.q, &caller.person.id, &shared, limit).await?;
    // Files sent in the chats, by name: a file is often remembered by its name rather than by what was said with it.
    // Files by name are an extra: when they cannot be read, the messages found still come back.
    match crate::search::files_for_person(&app.hub.read, &q.q, &caller.person.id, &shared, (limit as usize).min(FILE_HITS)).await {
        Ok(files) => hits.extend(files),
        Err(e) => tracing::warn!("cannot search files by name: {e:#}"),
    }
    Ok(Json(protocol::MessageHits {
        hits: hits
            .into_iter()
            .map(|h| protocol::MessageHit {
                chat: h.chat,
                message: h.message,
                author_kind: h.author_kind,
                snippet: h.snippet,
                matched: h.matched,
                created_at: h.created_at,
                file: h.file,
            })
            .collect(),
    }))
}
