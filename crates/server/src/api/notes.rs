//! What a bot keeps: its skills, notes, tasks, meetings, follow-ups and tables.

use super::*;

/// A bot's skills; anyone who may talk with the bot sees which it has.
pub(super) async fn list_skills(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<Vec<protocol::Skill>>, Failure> {
    let bot = usable_bot(&app, &me, &bot, Use::Talk).await?;
    Ok(Json(crate::skill_layers::list(&app, &bot.id).await?))
}

/// A skill's instructions, for those who may change the bot.
pub(super) async fn get_skill(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path((bot, name)): Path<(String, String)>,
) -> Result<Json<protocol::SkillText>, Failure> {
    let bot = usable_bot(&app, &me, &bot, Use::Edit).await?;
    let data = app.config.data_dir.clone();
    let found = tokio::task::spawn_blocking(move || crate::skills::get(&data, &bot.id, &name)).await.map_err(anyhow::Error::from)??;
    found.map(Json).ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchSkill.into()))
}

/// Writes a skill into the bot's folder, where both CLIs find it on their next start.
pub(super) async fn put_skill(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path((bot, name)): Path<(String, String)>,
    skill: Body<protocol::PutSkill>,
) -> Result<Json<protocol::SkillText>, Failure> {
    let skill = body(skill)?;
    let bot = usable_bot(&app, &me, &bot, Use::Edit).await?;
    let description = crate::skills::check(&name, &skill.description, &skill.body).map_err(bad)?;
    if crate::skill_layers::locked(&app, &bot.id, &name).await? {
        return Err(crate::skill_layers::is_locked());
    }
    let data = app.config.data_dir.clone();
    let (id, n, d, b) = (bot.id.clone(), name.clone(), description.clone(), skill.body.clone());
    tokio::task::spawn_blocking(move || crate::skills::put(&data, &id, &n, &d, &b)).await.map_err(anyhow::Error::from)??;
    Ok(Json(protocol::SkillText { name, description, body: skill.body.trim_end().to_owned() }))
}

/// `GET /api/skill-suggestions`: the skills bots proposed to the person, which wait for their answer.
pub(super) async fn list_skill_suggestions(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<Vec<protocol::SkillSuggestion>>, Failure> {
    Ok(Json(crate::skill_suggestions::list(&app, &me.id).await?))
}

/// `POST /api/skill-suggestions/{id}/accept`: writes the proposed skill, as the person changed it if they did (the body
/// may be empty). It is checked again as a direct write is, so a proposal cannot do what the person could not.
pub(super) async fn accept_skill_suggestion(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    given: axum::body::Bytes,
) -> Result<Json<protocol::SkillText>, Failure> {
    let edit: protocol::AcceptSkillSuggestion =
        if given.iter().all(u8::is_ascii_whitespace) { Default::default() } else { serde_json::from_slice(&given).map_err(|e| bad(Text::Raw(e.to_string())))? };
    let Some(found) = crate::skill_suggestions::get(&app, &me.id, &id).await? else {
        return Err(crate::skill_suggestions::failure(crate::skill_suggestions::Refused::NotFound));
    };
    usable_bot(&app, &me, &found.bot, Use::Edit).await?;
    crate::skill_suggestions::accept(&app, &me.id, &found, edit).await.map(Json).map_err(crate::skill_suggestions::failure)
}

/// `POST /api/skill-suggestions/{id}/dismiss`.
pub(super) async fn dismiss_skill_suggestion(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    crate::skill_suggestions::dismiss(&app, &me.id, &id).await.map_err(crate::skill_suggestions::failure)?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn delete_skill(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path((bot, name)): Path<(String, String)>,
) -> Result<StatusCode, Failure> {
    let bot = usable_bot(&app, &me, &bot, Use::Edit).await?;
    if crate::skill_layers::locked(&app, &bot.id, &name).await? {
        return Err(crate::skill_layers::is_locked());
    }
    if crate::skill_layers::take(&app, &bot.id, &name).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchSkill.into()))
    }
}

/// The person's own notes, seen by all their bots.
pub(super) async fn person_notes(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::Notes>, Failure> {
    Ok(Json(crate::notes::list(&app.hub.read, &me.id, crate::notes::Scope::Person).await?))
}

pub(super) async fn bot_notes(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(bot): Path<String>,
) -> Result<Json<protocol::Notes>, Failure> {
    usable_bot(&app, &me, &bot, Use::Talk).await?;
    Ok(Json(crate::notes::list(&app.hub.read, &me.id, crate::notes::Scope::Bot(&bot)).await?))
}

pub(super) async fn new_person_note(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    b: Body<protocol::NewNote>,
) -> Result<Json<protocol::Note>, Failure> {
    let new = body(b)?;
    add_note(&app, &me, crate::notes::Scope::Person, new).await
}

pub(super) async fn new_bot_note(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(bot): Path<String>,
    b: Body<protocol::NewNote>,
) -> Result<Json<protocol::Note>, Failure> {
    let new = body(b)?;
    usable_bot(&app, &me, &bot, Use::Talk).await?;
    add_note(&app, &me, crate::notes::Scope::Bot(&bot), new).await
}

pub(super) async fn add_note(app: &App, me: &Person, scope: crate::notes::Scope<'_>, new: protocol::NewNote) -> Result<Json<protocol::Note>, Failure> {
    let (mut note, created) = crate::notes::create(&app.hub, &me.id, scope, &new.text, new.essential, "person", None).await?;
    app.memory_work.notes_changed();
    // The same text was saved already, searchable: the person now wants it always given.
    if !created && new.essential && !note.essential {
        note = crate::notes::update(&app.hub, &note.id, None, Some(true), "person", None).await?;
    }
    Ok(Json(note))
}

/// A note of the person's, or not found.
pub(super) async fn own_note(app: &App, me: &Person, id: &str) -> Result<protocol::Note, Failure> {
    match crate::notes::get(&app.hub.read, id).await? {
        Some((owner, note)) if owner == me.id => Ok(note),
        _ => Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchNote.into())),
    }
}

pub(super) async fn list_tasks(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::Tasks>, Failure> {
    Ok(Json(protocol::Tasks { tasks: crate::tasks::list(&app, &me.id).await? }))
}

pub(super) async fn new_task(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    b: Body<protocol::NewTask>,
) -> Result<Json<protocol::Task>, Failure> {
    let new = body(b)?;
    Ok(Json(crate::tasks::create(&app, &me.id, &new, None, true).await?))
}

/// One of the person's tasks, or not found.
pub(super) async fn own_task(app: &App, me: &Person, id: &str) -> Result<protocol::Task, Failure> {
    crate::tasks::get(app, &me.id, id).await?.ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchTask.into()))
}

pub(super) async fn edit_task(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    b: Body<protocol::EditTask>,
) -> Result<Json<protocol::Task>, Failure> {
    let change = body(b)?;
    let task = own_task(&app, &me, &id).await?;
    Ok(Json(crate::tasks::edit(&app, &me.id, &task.id, &change, true).await?))
}

pub(super) async fn delete_task(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    let task = own_task(&app, &me, &id).await?;
    crate::tasks::delete(&app, &me.id, &task.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn comment_task(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    b: Body<protocol::NewTaskComment>,
) -> Result<Json<protocol::Task>, Failure> {
    let new = body(b)?;
    let task = own_task(&app, &me, &id).await?;
    Ok(Json(crate::tasks::comment(&app, &me.id, &task.id, &new.text, None).await?))
}

pub(super) async fn edit_note(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    b: Body<protocol::EditNote>,
) -> Result<Json<protocol::Note>, Failure> {
    let edit = body(b)?;
    own_note(&app, &me, &id).await?;
    let note = crate::notes::update(&app.hub, &id, edit.text.as_deref(), edit.essential, "person", None).await?;
    app.memory_work.notes_changed();
    Ok(Json(note))
}

pub(super) async fn forget_note(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    own_note(&app, &me, &id).await?;
    crate::notes::delete(&app.hub, &id, "person").await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn own_meeting(app: &App, me: &Person, id: &str) -> Result<protocol::Meeting, Failure> {
    crate::meetings::get(app, &me.id, id).await?.ok_or(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchMeeting.into()))
}

/// `GET /api/meetings`: the person's meetings, the latest first, without their transcripts.
pub(super) async fn list_meetings(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::Meetings>, Failure> {
    Ok(Json(protocol::Meetings { meetings: crate::meetings::list(&app, &me.id).await? }))
}

/// `POST /api/meetings`: saves the meeting and has its bot write the minutes.
pub(super) async fn new_meeting(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<protocol::NewMeeting>) -> Result<Json<protocol::Meeting>, Failure> {
    let new = body(b)?;
    Ok(Json(crate::meetings::create(&app, &me.id, &new).await?))
}

pub(super) async fn get_meeting(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::Meeting>, Failure> {
    Ok(Json(own_meeting(&app, &me, &id).await?))
}

pub(super) async fn delete_meeting(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    if crate::meetings::remove(&app, &me.id, &id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchMeeting.into()))
    }
}

/// `POST /api/meetings/{id}/minutes`: has the bot write the minutes again.
pub(super) async fn rewrite_meeting(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::Meeting>, Failure> {
    own_meeting(&app, &me, &id).await?;
    Ok(Json(crate::meetings::rewrite(&app, &me.id, &id).await?))
}

/// `POST /api/meetings/{id}/tasks`: puts action items of the minutes on the person's board.
pub(super) async fn meeting_tasks(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    b: Body<protocol::MeetingTasks>,
) -> Result<Json<protocol::Meeting>, Failure> {
    let which = body(b)?;
    own_meeting(&app, &me, &id).await?;
    Ok(Json(crate::meetings::make_tasks(&app, &me.id, &id, &which.actions).await?))
}

/// `GET /api/bots/{bot}/followups`: what the person's bot keeps for itself to come back to.
pub(super) async fn bot_followups(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(bot): Path<String>,
) -> Result<Json<protocol::FollowUps>, Failure> {
    own_bot(&app, &me, &bot).await?;
    Ok(Json(protocol::FollowUps { follow_ups: crate::followups::list(&app, &me.id, &bot).await? }))
}

/// `DELETE /api/followups/{id}`: the person drops an open follow-up of their own.
pub(super) async fn drop_followup(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    if crate::followups::drop_one(&app, &me.id, None, &id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchFollowup.into()))
    }
}

/// `GET /api/bots/{bot}/tables`: the tables the person's bot keeps its data in.
pub(super) async fn bot_tables(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<protocol::BotTables>, Failure> {
    own_bot(&app, &me, &bot).await?;
    Ok(Json(protocol::BotTables { tables: crate::tables::list(&app, &me.id, &bot).await? }))
}

/// `DELETE /api/tables/{id}`: the person drops a table with its rows; a bot cannot. Tiles that read it show nothing.
pub(super) async fn delete_table(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    if crate::tables::delete(&app, &me.id, &id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchTable.into()))
    }
}
