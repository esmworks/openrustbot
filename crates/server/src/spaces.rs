//! Team spaces over HTTP. The owner and the admins make, change and delete spaces and say who is in them; anyone may
//! join an open space, ask to join a closed one, and leave. A secret space is not there for those who do not see it.
//!
//! Where a bot may go is decided here too: a new bot starts in its owner's own list; a folder takes only its owner's
//! own bots; a space takes a bot its owner put there while in the space, or one the owner or an admin put there; and a
//! bot leaves a space for its owner's list at its owner's or a manager's hand.

use crate::App;
use crate::access::Caller;
use crate::api::{Body, Failure, bad, body, name};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use i18n::Key;
use protocol::{AnswerSpaceRequest, EditGroup, ErrorCode, Group, Joined, Person, SetSpaceMembers, SpaceKind, account::Role};
use std::sync::Arc;

type AppState = Arc<App>;

/// Most people a space holds.
const MEMBERS_MAX: usize = 500;

fn manages(caller: &Caller) -> bool {
    matches!(caller.role, Role::Owner | Role::Admin)
}

fn forbidden(key: Key) -> Failure {
    Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, key.into())
}

fn no_such_group() -> Failure {
    Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchGroup.into())
}

fn managers_only(caller: &Caller) -> Result<(), Failure> {
    if manages(caller) { Ok(()) } else { Err(forbidden(Key::SpacesManagersOnly)) }
}

/// The group must be a space the person sees.
fn seen_space(app: &App, me: &Person, group: &str) -> Result<(), Failure> {
    if app.hub.is_space(group) && app.hub.sees_group(&me.id, group) { Ok(()) } else { Err(no_such_group()) }
}

fn kind_given(kind: Option<SpaceKind>) -> Result<Option<SpaceKind>, Failure> {
    match kind {
        Some(SpaceKind::Unknown) => Err(bad(Key::SpaceKind)),
        k => Ok(k),
    }
}

/// `POST /api/groups` with a `kind`: a new space.
pub(crate) async fn create(app: &App, caller: &Caller, edit: EditGroup) -> Result<Group, Failure> {
    managers_only(caller)?;
    let kind = kind_given(edit.kind)?.unwrap_or(SpaceKind::Secret);
    let n = name(edit.name.as_deref().unwrap_or(""), Key::GroupNameLength, 60)?;
    Ok(app.hub.create_space(&caller.person.id, &n, kind, edit.members_edit.unwrap_or(false)).await?)
}

/// `PATCH /api/groups/{group}` on a space.
pub(crate) async fn update(app: &App, caller: &Caller, group: &str, mut edit: EditGroup) -> Result<Group, Failure> {
    seen_space(app, &caller.person, group)?;
    managers_only(caller)?;
    let kind = kind_given(edit.kind)?;
    if let Some(n) = &edit.name {
        edit.name = Some(name(n, Key::GroupNameLength, 60)?);
    }
    if edit.name.is_some() || edit.position.is_some() {
        app.hub.update_group(group, &edit).await?;
    }
    Ok(app.hub.set_space_rules(group, kind, edit.members_edit).await?)
}

/// `PATCH /api/groups/{group}` with a `kind` on the person's own folder: the folder becomes a space. Only those who
/// manage the server make spaces, so only they turn a folder into one.
pub(crate) async fn from_folder(app: &App, caller: &Caller, group: &str, edit: EditGroup) -> Result<Group, Failure> {
    managers_only(caller)?;
    let kind = kind_given(edit.kind)?.unwrap_or(SpaceKind::Secret);
    if let Some(n) = &edit.name {
        let n = name(n, Key::GroupNameLength, 60)?;
        app.hub.update_group(group, &EditGroup { name: Some(n), ..Default::default() }).await?;
    }
    Ok(app.hub.folder_to_space(group, &caller.person.id, kind, edit.members_edit.unwrap_or(false)).await?)
}

/// `DELETE /api/groups/{group}` on a space: its bots go back to their owners' own lists.
pub(crate) async fn delete(app: &App, caller: &Caller, group: &str) -> Result<(), Failure> {
    seen_space(app, &caller.person, group)?;
    managers_only(caller)?;
    Ok(app.hub.delete_group(group).await?)
}

/// `PUT /api/groups/{group}/members`.
pub(crate) async fn set_members(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(group): Path<String>,
    b: Body<SetSpaceMembers>,
) -> Result<Json<Group>, Failure> {
    let set = body(b)?;
    seen_space(&app, &caller.person, &group)?;
    managers_only(&caller)?;
    if set.people.len() > MEMBERS_MAX {
        return Err(bad(i18n::Text::with(Key::SpaceMembersMax, [("max", MEMBERS_MAX.to_string())])));
    }
    let known = crate::access::people(&app).await?;
    let mut people: Vec<String> = Vec::with_capacity(set.people.len());
    for p in set.people {
        if !known.iter().any(|k| k.id == p) {
            return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchPersonHere.into()));
        }
        if app.hub.is_guest(&p) {
            return Err(bad(Key::GuestNotHere));
        }
        if !people.contains(&p) {
            people.push(p);
        }
    }
    Ok(Json(app.hub.set_space_members(&group, &people).await?))
}

/// `POST /api/groups/{group}/join`: in at once to an open space, or for those who manage the server; else a request.
pub(crate) async fn join(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, Path(group): Path<String>) -> Result<Json<Joined>, Failure> {
    seen_space(&app, &caller.person, &group)?;
    Ok(Json(Joined { state: app.hub.join_space(&group, &caller.person.id, manages(&caller)).await? }))
}

/// `POST /api/groups/{group}/leave`: out of the space, or the request to join it taken back. Chats with its bots stay
/// the person's to read.
pub(crate) async fn leave(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, Path(group): Path<String>) -> Result<Json<Group>, Failure> {
    seen_space(&app, &caller.person, &group)?;
    Ok(Json(app.hub.leave_space(&group, &caller.person.id).await?))
}

/// `POST /api/groups/{group}/requests/{person}`.
pub(crate) async fn answer(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path((group, person)): Path<(String, String)>,
    b: Body<AnswerSpaceRequest>,
) -> Result<StatusCode, Failure> {
    let answer = body(b)?;
    seen_space(&app, &caller.person, &group)?;
    managers_only(&caller)?;
    if !app.hub.answer_space_request(&group, &person, answer.allow).await? {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchSpaceRequest.into()));
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Whether `bot` may move to `to` (a group's id; empty for its owner's own list) at the caller's hand. The caller may
/// already change the bot.
pub(crate) fn check_place(app: &App, caller: &Caller, bot: &protocol::Bot, to: &str) -> Result<(), Failure> {
    let me = &caller.person.id;
    let from = bot.group.as_deref().unwrap_or("");
    if from == to {
        return Ok(());
    }
    let mine = bot.owner.as_deref() == Some(me.as_str());
    let from_space = !from.is_empty() && app.hub.is_space(from);
    // Leaving a space for the owner's list or a folder: a bot that is not theirs stays with whoever placed it.
    if from_space && !mine && !manages(caller) {
        return Err(forbidden(Key::PrivateNotYours));
    }
    if to.is_empty() {
        return if mine || from_space { Ok(()) } else { Err(forbidden(Key::OwnerOnlyBot)) };
    }
    if app.hub.is_space(to) {
        if !app.hub.sees_group(me, to) {
            return Err(no_such_group());
        }
        return if manages(caller) || (mine && app.hub.in_space(me, to)) { Ok(()) } else { Err(forbidden(Key::SpaceNotYours)) };
    }
    match app.hub.group_owner(to) {
        Some(o) if o == *me && mine => Ok(()),
        Some(o) if o == *me => Err(forbidden(Key::FolderNotYours)),
        _ => Err(no_such_group()),
    }
}
