//! People: who they are, their devices and sessions, pairing, invites, roles, the access log and push.

use super::*;
use axum::http::Extensions;

pub(crate) fn who_is(me: &Person) -> protocol::Person {
    protocol::Person { id: me.id.clone(), name: me.name.clone() }
}

/// The record of changes to who may do what, for the server's managers.
pub(super) async fn access_log(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, axum::extract::Query(q): axum::extract::Query<BeforeQuery>) -> Result<Json<protocol::AccessChanges>, Failure> {
    if !is_admin(&caller) {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::SettingsManagersOnly.into()));
    }
    Ok(Json(crate::access_log::list(&app, q.before).await?))
}

#[derive(serde::Deserialize)]
pub(super) struct BeforeQuery {
    #[serde(default)]
    before: Option<i64>,
}

pub(super) async fn list_people(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<Vec<protocol::PersonInfo>>, Failure> {
    Ok(Json(crate::guests::people_for(&app, &me.id).await?))
}

pub(super) async fn new_pair_code(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, bytes: axum::body::Bytes) -> Result<Json<protocol::account::PairCode>, Failure> {
    crate::second_factor::passes(&app, &caller, crate::second_factor::code_of(&bytes)?.as_deref()).await?;
    Ok(Json(crate::access::pair_code(&app, &caller).await?))
}

pub(super) async fn pair(State(app): State<AppState>, extensions: Extensions, headers: HeaderMap, b: Body<protocol::PairDevice>) -> Result<Json<protocol::DeviceToken>, Failure> {
    let given = body(b)?;
    Ok(Json(limited(&app, &extensions, &headers, crate::access::pair(&app, &given)).await?))
}

/// The access key and, when it is asked for, a code of the owner's authenticator app, traded for a session.
pub(super) async fn session_with_key(State(app): State<AppState>, extensions: Extensions, headers: HeaderMap, b: Body<protocol::KeyDevice>) -> Result<Json<protocol::DeviceToken>, Failure> {
    let given = body(b)?;
    Ok(Json(limited(&app, &extensions, &headers, crate::second_factor::with_key(&app, &given)).await?))
}

/// Lets a device in unless its place on the network brought too many wrong codes and keys; this one counts among them
/// unless it turns out to be none.
async fn limited(app: &App, extensions: &Extensions, headers: &HeaderMap, way_in: impl Future<Output = Result<protocol::DeviceToken, Failure>>) -> Result<protocol::DeviceToken, Failure> {
    let place = crate::pair_tries::place(extensions, headers);
    let Some(one) = app.pair_tries.take(place, crate::now_ms()) else {
        return Err(Failure(StatusCode::TOO_MANY_REQUESTS, ErrorCode::Unauthorized, Key::PairTooMany.into()));
    };
    let done = way_in.await;
    if !matches!(&done, Err(Failure(StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized, _))) {
        app.pair_tries.give_back(&one);
    } else if one.last {
        let from = place.map(|p| p.to_string());
        crate::access_log::record(app, None, "device.refused", "pairing", from.as_deref(), &[]).await;
    }
    done
}

pub(super) async fn ticket(State(app): State<AppState>, b: Body<protocol::TicketDevice>) -> Result<Json<protocol::DeviceToken>, Failure> {
    Ok(Json(crate::access::exchange(&app, &body(b)?).await?))
}

pub(super) async fn list_sessions(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<protocol::ServerSessions>, Failure> {
    Ok(Json(protocol::ServerSessions { sessions: crate::access::sessions(&app, &caller).await? }))
}

pub(super) async fn end_session(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, Path(session): Path<String>) -> Result<StatusCode, Failure> {
    crate::access::end_session(&app, &caller, &session).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn link_status(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<protocol::LinkStatus>, Failure> {
    if caller.role != protocol::account::Role::Owner {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::OwnerOnlyLinkView.into()));
    }
    Ok(Json(crate::access::status(&app).await))
}

pub(super) async fn link(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, b: Body<protocol::LinkAccount>) -> Result<Json<protocol::LinkStatus>, Failure> {
    Ok(Json(crate::access::link(&app, &caller, &body(b)?).await?))
}

pub(super) async fn unlink(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>) -> Result<StatusCode, Failure> {
    crate::access::unlink(&app, &caller).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn list_invites(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<protocol::account::HostInvites>, Failure> {
    Ok(Json(crate::hosted::invites(&app, &caller).await?))
}

/// The invite's mail comes in the language the person who sends it reads the app in.
pub(super) async fn new_invite(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    headers: axum::http::HeaderMap,
    b: Body<protocol::account::NewInvite>,
) -> Result<(StatusCode, Json<protocol::account::HostInviteMade>), Failure> {
    let lang = headers.get(header::ACCEPT_LANGUAGE).and_then(|v| v.to_str().ok()).map(|v| if v.trim_start().starts_with("tr") { "tr" } else { "en" });
    let made = crate::hosted::invite(&app, &caller, &body(b)?, lang).await?;
    crate::access_log::record(&app, Some(&who_is(&caller.person)), "person.invited", "invite", None, &[]).await;
    Ok((StatusCode::CREATED, Json(made)))
}

pub(super) async fn revoke_invite(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, Path(invite): Path<String>) -> Result<StatusCode, Failure> {
    crate::hosted::revoke_invite(&app, &caller, &invite).await?;
    crate::access_log::record(&app, Some(&who_is(&caller.person)), "invite.revoked", &invite, None, &[]).await;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn set_member_role(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(person): Path<String>,
    b: Body<protocol::account::EditMember>,
) -> Result<StatusCode, Failure> {
    let edit = body(b)?;
    crate::hosted::set_role(&app, &caller, &person, &edit).await?;
    let name = app.hub.person(&person).await.ok().flatten().map(|p| p.name);
    let role = serde_json::to_value(edit.role).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    crate::access_log::record(&app, Some(&who_is(&caller.person)), "person.role", &person, name.as_deref(), &[format!("role:{role}")]).await;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn remove_member(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, Path(person): Path<String>) -> Result<StatusCode, Failure> {
    let name = app.hub.person(&person).await.ok().flatten().map(|p| p.name);
    crate::hosted::remove(&app, &caller, &person).await?;
    crate::access_log::record(&app, Some(&who_is(&caller.person)), "person.removed", &person, name.as_deref(), &[]).await;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn push_list(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<protocol::PushDevices>, Failure> {
    Ok(Json(crate::push::list(&app, &caller).await?))
}

pub(super) async fn push_register(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, b: Body<protocol::PushRegister>) -> Result<Json<protocol::PushDevice>, Failure> {
    Ok(Json(crate::push::register(&app, &caller, body(b)?).await?))
}

pub(super) async fn push_level(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(device): Path<String>,
    b: Body<protocol::EditPushDevice>,
) -> Result<StatusCode, Failure> {
    crate::push::set_level(&app, &caller, &device, body(b)?.level).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn push_remove(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, Path(device): Path<String>) -> Result<StatusCode, Failure> {
    crate::push::remove(&app, &caller, &device).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /api/push/mutes/{bot}` with a `PushMute` (`until` in ms), or no body to mute for good.
pub(super) async fn push_mute(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(bot): Path<String>,
    b: Option<Json<protocol::PushMute>>,
) -> Result<StatusCode, Failure> {
    let until = b.and_then(|Json(m)| m.until);
    crate::push::mute(&app, &caller, &bot, Some(until)).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn push_unmute(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, Path(bot): Path<String>) -> Result<StatusCode, Failure> {
    crate::push::mute(&app, &caller, &bot, None).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn push_away(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, b: Body<protocol::PushAway>) -> Result<Json<protocol::PushAway>, Failure> {
    Ok(Json(crate::push_away::choose(&app, &caller, body(b)?).await?))
}

pub(super) async fn push_computer(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, b: Body<protocol::AtComputer>) -> Result<Json<protocol::AtComputerKept>, Failure> {
    Ok(Json(crate::push_away::at_computer(&app, &caller, &body(b)?).await?))
}

pub(super) async fn push_test(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<serde_json::Value>, Failure> {
    let sent = crate::push::test(&app, &caller).await?;
    Ok(Json(serde_json::json!({ "sent": sent })))
}

pub(super) async fn start_activity(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(chat): Path<String>,
    b: Body<protocol::ActivityStart>,
) -> Result<Json<protocol::ActivityStarted>, Failure> {
    Ok(Json(crate::push::start_activity(&app, &caller, &chat, body(b)?).await?))
}

pub(super) async fn push_choices(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, b: Body<protocol::EditNoticeChoice>) -> Result<Json<Vec<protocol::NoticeChoice>>, Failure> {
    Ok(Json(crate::push_kinds::choose(&app, &caller, body(b)?).await?))
}
