//! HTTP routes and the WebSocket.
//!
//! Every `/api` route but `/api/health` and the two that make a device session needs `Authorization: Bearer` with
//! the owner's access key or a device's session token; neither is read from the URL. `Host` must be a name the server answers to, so a web page cannot reach it through DNS
//! rebinding; a request with an `Origin` header must come from such a name too (`Origin: null` is refused).
//! Native clients send no `Origin`.

use crate::App;
use crate::runner::Command;
use axum::extract::ws::{Message as WsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use i18n::{Key, Locale, Text};
use protocol::{ApiError, Author, ChatMessage, ClientMsg, CreateBot, EditChat, EditGroup, ErrorCode, Part, Person, SendMessage, ServerMsg, UpdateBot};
use crate::access::Caller;
use crate::hub::Use;
use std::sync::Arc;
use std::time::Duration;

pub(crate) type AppState = Arc<App>;

pub fn router(app: AppState) -> Router {
    let api = Router::new()
        .route("/api/state", get(state))
        .route("/api/chats/{chat}/messages", post(send_message))
        .route("/api/chats/{chat}/stop", post(stop))
        .route("/api/chats/{chat}/continue", post(continue_turn))
        .route("/api/chats/{chat}", axum::routing::patch(edit_chat).delete(delete_chat))
        .route("/api/chats/{chat}/fresh", post(start_chat_over))
        .route("/api/chats/{chat}/next", post(crate::next_message::post_next))
        .route("/api/group-chats", post(create_group_chat))
        .route("/api/chats/{chat}/members", axum::routing::put(set_group_members))
        .route("/api/chats/{chat}/pin", axum::routing::put(set_pin))
        .route("/api/messages/{message}", axum::routing::delete(delete_message))
        .route("/api/messages/{message}/reaction", axum::routing::put(set_reaction))
        .route("/api/messages/{message}/rewind", post(rewind))
        .route("/api/messages/{message}/fork", post(fork))
        .route("/api/bots", post(create_bot))
        .route("/api/bots/{bot}", axum::routing::patch(update_bot))
        .route("/api/bots/{bot}/chats", post(create_chat).delete(delete_other_chats))
        .route("/api/bots/{bot}/shares", get(bot_shares).put(set_bot_shares))
        .route("/api/groups", post(create_group))
        .route("/api/places", axum::routing::put(set_places))
        .route("/api/groups/{group}", axum::routing::patch(update_group).delete(delete_group))
        .route("/api/groups/{group}/members", axum::routing::put(crate::spaces::set_members))
        .route("/api/groups/{group}/join", post(crate::spaces::join))
        .route("/api/groups/{group}/leave", post(crate::spaces::leave))
        .route("/api/groups/{group}/requests/{person}", post(crate::spaces::answer))
        .route("/api/notes", get(person_notes).post(new_person_note))
        .route("/api/bots/{bot}/notes", get(bot_notes).post(new_bot_note))
        .route("/api/notes/{note}", axum::routing::patch(edit_note).delete(forget_note))
        .route("/api/notes/history", get(crate::note_history::get_history))
        .route("/api/link-preview", get(crate::link_preview::get_preview))
        .route("/api/notes/history/{id}/restore", post(crate::note_history::post_restore))
        .route("/api/whatsapp", get(crate::whatsapp::get))
        .route("/api/whatsapp/links", post(crate::whatsapp::post_new))
        .route("/api/whatsapp/links/{id}", axum::routing::patch(crate::whatsapp::patch).delete(crate::whatsapp::delete))
        .route("/api/whatsapp/links/{id}/link", post(crate::whatsapp::post_link))
        .route("/api/whatsapp/links/{id}/chats", get(crate::whatsapp::chats::get).put(crate::whatsapp::chats::put))
        .route("/api/whatsapp/drafts", get(crate::whatsapp::drafts::get))
        .route("/api/whatsapp/drafts/{id}", axum::routing::delete(crate::whatsapp::drafts::delete))
        .route("/api/whatsapp/drafts/{id}/send", post(crate::whatsapp::drafts::post_send))
        .route("/api/memory", get(crate::memory_settings::get).patch(crate::memory_settings::edit))
        .route("/api/mail", get(crate::mail_recipients::get).put(crate::mail_recipients::put))
        .route("/api/profile", get(crate::profile::get).put(crate::profile::put))
        .route("/api/profile/photo", get(crate::profile::get_photo).put(crate::profile::put_photo))
        .route("/api/voice", get(crate::voice_settings::get).patch(crate::voice_settings::edit))
        .route("/api/media", get(crate::media_settings::get).patch(crate::media_settings::edit))
        .route("/api/transcribe", get(crate::transcribe::available).post(crate::transcribe::post))
        .route("/api/speech", post(crate::speech::post))
        .route("/api/routines", get(list_routines))
        .route("/api/routines/upcoming", get(crate::routine_upcoming::get_upcoming))
        .route("/api/bots/{bot}/routines", post(new_routine))
        .route("/api/routines/{routine}", axum::routing::patch(edit_routine).delete(delete_routine))
        .route("/api/routines/{routine}/run", post(run_routine))
        .route("/api/routines/{routine}/copy", post(copy_routine))
        .route("/api/routines/{routine}/runs", get(routine_runs))
        .route("/api/routines/{routine}/runs/{run}/retry", post(retry_routine_run))
        .route("/api/routines/health", get(routines_health))
        .route("/api/routines/{routine}/health", get(routine_health))
        .route("/api/routines/{routine}/findings", post(act_on_finding))
        .route("/api/routines/{routine}/versions", get(routine_versions))
        .route("/api/routines/{routine}/trials", get(routine_trials).post(start_routine_trial))
        .route("/api/routines/{routine}/waiting", post(answer_routine))
        .route("/api/routines/{routine}/webhook", post(new_routine_webhook).delete(drop_routine_webhook))
        .route("/api/access-log", get(access_log))
        .route("/api/routine-feed", get(routine_feed).post(new_routine_feed).delete(drop_routine_feed))
        .route("/api/meetings", get(list_meetings).post(new_meeting))
        .route("/api/meetings/{id}", get(get_meeting).delete(delete_meeting))
        .route("/api/meetings/{id}/minutes", post(rewrite_meeting))
        .route("/api/meetings/{id}/tasks", post(meeting_tasks))
        .route("/api/bots/{bot}/followups", get(bot_followups))
        .route("/api/bots/{bot}/mail", get(crate::bot_mail::get_mailbox).put(crate::bot_mail::put_mailbox))
        .route("/api/bots/{bot}/second-rules", get(crate::second_yes::get_rules).put(crate::second_yes::put_rules))
        .route("/api/second-yes", get(crate::second_yes::get_waiting))
        .route("/api/second-yes/{id}", post(crate::second_yes::post_answer))
        .route("/api/mail-relay", get(crate::bot_mail::get_settings).put(crate::bot_mail::put_settings))
        .route("/api/rules", get(crate::person_rules::get_rules).put(crate::person_rules::put_rules))
        .route("/api/memory-flags", get(crate::memory_flags::get_flags))
        .route("/api/promises", get(crate::promises::get_open))
        .route("/api/promises/{id}/done", post(crate::promises::post_done))
        .route("/api/memory-flags/{id}/answer", post(crate::memory_flags::post_answer))
        .route("/api/memory-flags/{id}/dismiss", post(crate::memory_flags::post_dismiss))
        .route("/api/doctor", get(crate::doctor::get_report))
        .route("/api/doctor/repair", post(crate::doctor::post_repair))
        .route("/api/mail-relay/secret", post(crate::bot_mail::post_secret))
        .route("/api/bots/{bot}/actions", get(crate::bot_actions::page))
        .route("/api/bots/{bot}/actions/csv", get(crate::bot_actions::page_csv))
        .route("/api/bots/{bot}/review", get(crate::conversation_reviews::asked).put(crate::conversation_reviews::ask))
        .route("/api/bots/{bot}/reviews", get(crate::conversation_reviews::looks))
        .route("/api/bots/{bot}/reviews/csv", get(crate::conversation_reviews::looks_csv))
        .route("/api/bots/{bot}/library", get(crate::library::list))
        .route("/api/bots/{bot}/library/file", get(crate::library::file))
        .route("/api/bots/{bot}/library/folders", post(crate::library::change_folders))
        .route("/api/followups/{id}", axum::routing::delete(drop_followup))
        .route("/api/chats/{chat}/threads", get(chat_threads))
        .route("/api/chats/{chat}/file", get(crate::chat_file::file))
        .route("/api/threads/{id}/stop", post(stop_thread))
        .route("/api/bots/{bot}/tables", get(bot_tables))
        .route("/api/tables/{id}/rows", get(crate::table_routes::rows).post(crate::table_routes::add))
        .route("/api/tables/{id}/rows/{row}", axum::routing::patch(crate::table_routes::update).delete(crate::table_routes::delete))
        .route("/api/tables/{id}/csv", get(crate::table_routes::csv))
        .route("/api/tables/{id}", axum::routing::delete(delete_table))
        .route("/api/apps", get(crate::apps::list_route))
        .route("/api/apps/{id}/save", post(crate::apps::save_route))
        .route("/api/apps/{id}", axum::routing::delete(crate::apps::delete_route))
        .route("/api/today", get(today))
        .route("/api/today/routine-ideas/decline", post(decline_routine_idea))
        .route("/api/usage", get(usage_report))
        .route("/api/usage/csv", get(usage_csv))
        .route("/api/search", get(search_messages))
        .route("/api/settings", get(server_settings).patch(edit_server_settings))
        .route("/api/browser", get(browser_status))
        .route("/api/computer", get(computer_status).patch(edit_computer))
        .route("/api/bots/{bot}/computer/reset", post(reset_computer))
        .route("/api/bots/{bot}/computer", get(crate::computer::screen::state))
        .route("/api/bots/{bot}/computer/wake", post(crate::computer::screen::wake))
        .route("/api/bots/{bot}/computer/control", post(crate::computer::screen::control))
        .route("/api/bots/{bot}/computer/screen", get(crate::computer::screen::screen))
        .route(&protocol::computer::browser_screen_path("{bot}"), get(crate::browser_screen::screen))
        .route("/api/bots/{bot}/computer/keys", get(crate::computer::keys::keys))
        .route(protocol::computer::THIS_MAC_PATH, get(crate::this_mac::socket))
        .route(protocol::computer::ENGINE_PATH, get(crate::engine_link::socket))
        .route(crate::exit_link::PATH, get(crate::exit_link::socket))
        .route("/api/bots/{bot}/limits", get(bot_limits).put(set_bot_limits))
        .route("/api/bots/{bot}/instructions/check", post(crate::instructions_doc::check_now))
        .route("/api/bots/{bot}/instructions/accept", post(crate::instructions_doc::accept_waiting))
        .route("/api/bots/{bot}/instructions/decline", post(crate::instructions_doc::decline_waiting))
        .route("/api/bots/{bot}/telegram", get(telegram_link).put(connect_telegram).delete(disconnect_telegram))
        .route("/api/bots/{bot}/telegram/pair", post(pair_telegram))
        .route("/api/bots/{bot}/chat-apps/{kind}", get(chat_app_link).put(connect_chat_app).delete(disconnect_chat_app))
        .route("/api/bots/{bot}/chat-apps/{kind}/pair", post(pair_chat_app))
        .route("/api/connections", get(list_connections).post(new_connection))
        .route("/api/connections/{connection}", axum::routing::patch(edit_connection).delete(delete_connection))
        .route("/api/connections/{connection}/refresh", post(refresh_connection))
        .route("/api/connections/{connection}/signin", post(connection_sign_in))
        .route("/api/connections/{connection}/signout", post(connection_sign_out))
        .route("/api/vault/keys", get(vault_keys).post(new_vault_key))
        .route("/api/vault/keys/{key}", axum::routing::delete(delete_vault_key))
        .route("/api/vault/logins", get(vault_logins).post(new_vault_login))
        .route("/api/vault/logins/import", axum::routing::post(import_vault_logins))
        .route("/api/vault/contacts", get(vault_contacts).post(save_vault_contact))
        .route("/api/vault/contacts/{contact}", axum::routing::delete(delete_vault_contact))
        .route("/api/vault/cards", get(vault_cards).post(save_vault_card))
        .route("/api/vault/cards/{card}", axum::routing::delete(delete_vault_card))
        .route("/api/vault/apis", get(vault_apis).post(save_vault_api))
        .route("/api/vault/apis/{api}", axum::routing::delete(delete_vault_api))
        .route("/api/vault/apis/{api}/refresh", axum::routing::post(refresh_vault_api))
        .route("/api/vault/logins/{login}", axum::routing::delete(delete_vault_login))
        .route("/api/import/leafbot/file", axum::routing::put(crate::leafbot_import::upload))
        .route("/api/import/leafbot", get(crate::leafbot_import::status).post(crate::leafbot_import::start))
        .route("/api/push", get(push_list))
        .route("/api/push/device", axum::routing::put(push_register))
        .route("/api/push/devices/{device}", axum::routing::patch(push_level).delete(push_remove))
        .route("/api/push/mutes/{bot}", axum::routing::put(push_mute).delete(push_unmute))
        .route("/api/push/test", post(push_test))
        .route("/api/chats/{chat}/activity", axum::routing::put(start_activity))
        .route("/api/people/{person}/limits", get(person_limits).put(set_person_limits))
        .route("/api/tasks", get(list_tasks).post(new_task))
        .route("/api/tasks/{task}", axum::routing::patch(edit_task).delete(delete_task))
        .route("/api/tasks/{task}/comments", post(comment_task))
        .route("/api/catalog", get(catalog))
        .route("/api/catalog/starters/{starter}", post(add_starter))
        .route("/api/providers", get(list_providers))
        .route("/api/providers/{provider}", axum::routing::put(set_provider).delete(delete_provider))
        .route("/api/providers/{provider}/models", get(provider_models))
        .route("/api/models/claude", get(claude_models))
        .route("/api/models/codex", get(codex_models))
        .route("/api/models/{agent}", get(agent_models))
        .route("/api/agents", get(list_agents))
        .route(crate::browser_profiles::PATH, get(crate::browser_profiles::list_route).post(crate::browser_profiles::create_route))
        .route(crate::browser_profiles::ONE, axum::routing::patch(crate::browser_profiles::rename_route).delete(crate::browser_profiles::delete_route))
        .route("/api/accounts", get(crate::ai_accounts::list_route).post(crate::ai_accounts::create_route))
        .route("/api/accounts/{id}", axum::routing::patch(crate::ai_accounts::edit_route).delete(crate::ai_accounts::delete_route))
        .route("/api/subscriptions", get(crate::subscriptions::list_route))
        .route("/api/subscriptions/{id}/sign-in", post(crate::subscriptions::start_route).delete(crate::subscriptions::cancel_route))
        .route("/api/subscriptions/{id}/code", post(crate::subscriptions::code_route))
        .route("/api/subscriptions/{id}/sign-out", post(crate::subscriptions::sign_out_route))
        .route("/api/people", get(list_people))
        .route("/api/skill-suggestions", get(list_skill_suggestions))
        .route("/api/skill-suggestions/{id}/accept", post(accept_skill_suggestion))
        .route("/api/skill-suggestions/{id}/dismiss", post(dismiss_skill_suggestion))
        .route("/api/bots/{bot}/skills", get(list_skills))
        .route("/api/bots/{bot}/skills/{name}", get(get_skill).put(put_skill).delete(delete_skill))
        .route("/api/files", post(upload_file))
        .route("/api/cards/{card}/answer", post(answer_card))
        .route("/api/cards/{card}/skip", post(skip_card))
        .route("/api/files/{file}", get(download_file))
        .route("/api/pair", post(new_pair_code))
        .route("/api/sessions", get(list_sessions))
        .route("/api/sessions/{session}", axum::routing::delete(end_session))
        .route("/api/link", get(link_status).post(link).delete(unlink))
        .route("/api/account/invites", get(list_invites).post(new_invite))
        .route("/api/account/invites/{invite}", axum::routing::delete(revoke_invite))
        .route("/api/account/members/{person}", axum::routing::patch(set_member_role).delete(remove_member))
        .route(protocol::WS_PATH, get(ws))
        .merge(crate::password_managers::routes())
        .merge(crate::db_seal::routes())
        .merge(crate::ask_api::routes())
        .merge(crate::routine_pause::routes())
        .route_layer(middleware::from_fn_with_state(app.clone(), authenticate));
    Router::new()
        .route("/api/health", get(health))
        .route("/api/sessions/pair", post(pair))
        .route("/api/sessions/ticket", post(ticket))
        // Azure Bot Service calls this; the Bot Framework's signed token stands for the access key.
        .route("/api/teams/{bot}/messages", post(crate::teams::messages))
        // The token in the path stands for the access key, for one routine only.
        .route("/api/hooks/routines/{routine}/{token}", post(routine_hook))
        // A mail relay cannot send the access key: its own secret stands for it, for handing over mail only.
        .route(crate::bot_mail::IN_PATH, post(crate::bot_mail::inbound).layer(axum::extract::DefaultBodyLimit::max(crate::bot_mail::MESSAGE_MAX)))
        // A calendar app cannot send the access key: the secret in the path stands for the person's routine calendar.
        .route("/api/feeds/routines/{file}", get(routine_feed_file))
        // A script asks a bot with an ask key, which stands for its person on this route alone; see `ask_api`.
        .merge(crate::ask_api::ask_route())
        .route(crate::mcp::PATH, post(crate::mcp::handle))
        .route(crate::mcp::CONNECTION_PATH, post(crate::mcp::handle_connection))
        // The browser comes back here from a sign-in; the single-use `state` it carries stands for the person.
        .route(crate::connections::CALLBACK_PATH, get(connection_callback))
        .merge(api)
        .layer(middleware::from_fn_with_state(app.clone(), check_host))
        // A bot's page, outside the checks above: it runs in an origin of its own, so its requests carry
        // `Origin: null`. Its token stands for the person for that page only; the host is checked there.
        .route(crate::apps::PAGE_PATH, get(crate::apps::serve_page))
        .route(crate::apps::STATE_PATH, post(crate::apps::page_state))
        // The page's own bot's tables, by the same token; see `page_tables`.
        .route(crate::apps::TABLES_PATH, get(crate::page_tables::list))
        .route(crate::apps::ROWS_PATH, get(crate::page_tables::rows))
        .route(crate::apps::ROW_ADD_PATH, post(crate::page_tables::add))
        .route(crate::apps::ROW_UPDATE_PATH, post(crate::page_tables::update))
        .route(crate::apps::ROW_DELETE_PATH, post(crate::page_tables::delete))
        // The page's words to its bot, by the same token; see `apps::tell`.
        .route(crate::apps::tell::PATH, post(crate::apps::tell::tell))
        // The ask box the server adds to the page, and the version it watches for; see `apps::ask`.
        .route(crate::apps::ask::PATH, post(crate::apps::ask::ask))
        .route(crate::apps::ask::VERSION_PATH, get(crate::apps::ask::version))
        .layer(middleware::from_fn(localize))
        .with_state(app)
}

pub struct Failure(pub(crate) StatusCode, pub(crate) ErrorCode, pub(crate) Text);

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let mut response = (self.0, Json(ApiError { code: self.1, message: self.2.render(Locale::En) })).into_response();
        // `localize` puts it in the language the request asked for.
        response.extensions_mut().insert(Localizable(self.1, self.2));
        response
    }
}

#[derive(Clone)]
struct Localizable(ErrorCode, Text);

/// Sends an error's text in the language the request asks for (`Accept-Language`); English otherwise.
async fn localize(req: Request, next: Next) -> Response {
    let locale = req.headers().get(header::ACCEPT_LANGUAGE).and_then(|h| h.to_str().ok()).map(Locale::from_accept_language).unwrap_or_default();
    let mut response = next.run(req).await;
    if locale == Locale::En {
        return response;
    }
    let Some(Localizable(code, text)) = response.extensions_mut().remove::<Localizable>() else { return response };
    let status = response.status();
    let mut localized = (status, Json(ApiError { code, message: text.render(locale) })).into_response();
    for (name, value) in response.headers() {
        if name != header::CONTENT_LENGTH {
            localized.headers_mut().entry(name).or_insert(value.clone());
        }
    }
    localized
}

impl From<anyhow::Error> for Failure {
    fn from(e: anyhow::Error) -> Self {
        tracing::error!("request failed: {e:#}");
        Failure(StatusCode::INTERNAL_SERVER_ERROR, ErrorCode::Internal, Key::Internal.into())
    }
}

impl From<crate::notes::Error> for Failure {
    fn from(e: crate::notes::Error) -> Self {
        match e {
            crate::notes::Error::Refused(why) => bad(why),
            crate::notes::Error::Other(e) => e.into(),
        }
    }
}

fn not_found() -> Failure {
    Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchChat.into())
}

pub(crate) fn bad(message: impl Into<Text>) -> Failure {
    Failure(StatusCode::BAD_REQUEST, ErrorCode::BadRequest, message.into())
}

pub(crate) type Body<T> = Result<Json<T>, axum::extract::rejection::JsonRejection>;

pub(crate) fn body<T>(b: Body<T>) -> Result<T, Failure> {
    // The JSON reader's own words, which have no catalog entry.
    b.map(|Json(v)| v).map_err(|e| bad(Text::Raw(e.body_text())))
}

/// Trims a name and checks its length; names show in the sidebar.
pub(crate) fn name(value: &str, what: Key, max: usize) -> Result<String, Failure> {
    let v = value.trim();
    if v.is_empty() || v.chars().count() > max {
        return Err(bad(Text::with(what, [("max", max.to_string())])));
    }
    Ok(v.to_owned())
}

/// Checks the optional bot fields; an empty string is allowed (it clears the field on update).
pub(crate) fn check_bot_fields(
    avatar: &Option<String>,
    color: &Option<String>,
    description: &Option<String>,
    instructions: &Option<String>,
    model: &Option<String>,
) -> Result<(), Failure> {
    let long = |v: &Option<String>, max: usize| v.as_ref().is_some_and(|s| s.chars().count() > max);
    // An emoji stays short; a drawn face is named (`object:watering-can`), which can run a little longer.
    let face = avatar.as_deref().is_some_and(|a| a.starts_with("object:"));
    if long(avatar, if face { 32 } else { 16 }) {
        return Err(bad(Key::AvatarLength));
    }
    // Empty clears it; otherwise `#rrggbb`, which every client can draw.
    if color.as_deref().is_some_and(|c| !c.is_empty() && !is_hex_color(c)) {
        return Err(bad(Key::BotColor));
    }
    if long(description, 500) {
        return Err(bad(Key::DescriptionLength));
    }
    if long(instructions, 20_000) {
        return Err(bad(Key::InstructionsLength));
    }
    if long(model, 100) || model.as_ref().is_some_and(|m| m.chars().any(char::is_whitespace)) {
        return Err(bad(Key::ModelName));
    }
    Ok(())
}

/// `#` and six hex digits.
pub(crate) fn is_hex_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// A codezal bot's model names its provider: `openrouter/moonshotai/kimi-k2`.
fn check_codezal_model(engine: &str, model: &Option<String>) -> Result<(), Failure> {
    match model.as_deref().map(str::trim) {
        Some(m) if engine == "codezal" && !m.is_empty() && engine::codezal::split_model(m).is_none() => {
            let providers = ("providers", engine::codezal::PROVIDERS.iter().map(|(p, _)| *p).collect::<Vec<_>>().join(", "));
            Err(bad(match m.split_once('/') {
                Some((provider, id)) if !provider.is_empty() && !id.is_empty() => {
                    Text::with(Key::CodezalNoProvider, [("provider", provider.to_owned()), providers])
                }
                _ => Text::with(Key::CodezalModelShape, [providers]),
            }))
        }
        _ => Ok(()),
    }
}

/// A bot the person may use at least as `need` asks: their own, or one shared with them.
pub(crate) async fn usable_bot(app: &App, me: &Person, bot: &str, need: Use) -> Result<protocol::Bot, Failure> {
    let found = app.hub.bot(bot).await?;
    match (found, app.hub.use_of(&me.id, bot)) {
        (Some((_, b)), Some(u)) if u >= need => Ok(b),
        (Some(_), Some(_)) => Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::SharedToTalk.into())),
        _ => Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchBot.into())),
    }
}

/// A chat the person may still write in: theirs, with a bot they may still use.
async fn writable_chat(app: &App, me: &Person, chat: &str) -> Result<crate::hub::ChatRow, Failure> {
    let chat = visible_chat(app, me, chat).await?;
    if app.hub.use_of(&me.id, &chat.bot.id).is_none() {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::NoLongerShared.into()));
    }
    Ok(chat)
}

pub(crate) async fn own_bot(app: &App, me: &Person, bot: &str) -> Result<protocol::Bot, Failure> {
    match app.hub.bot(bot).await? {
        Some((owner, b)) if owner == me.id => Ok(b),
        _ => Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchBot.into())),
    }
}

/// A group given by id must be the person's own folder; an empty id means none. A new bot starts outside the spaces.
fn own_group(app: &App, me: &Person, group: &Option<String>) -> Result<(), Failure> {
    match group.as_deref() {
        None | Some("") => Ok(()),
        Some(id) if app.hub.is_space(id) => Err(bad(Key::NewBotPrivate)),
        Some(id) if app.hub.group_owner(id).as_deref() == Some(me.id.as_str()) => Ok(()),
        Some(_) => Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchGroup.into())),
    }
}

async fn create_bot(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    headers: HeaderMap,
    b: Body<CreateBot>,
) -> Result<Json<protocol::Created>, Failure> {
    let new = body(b)?;
    let set_up = new.set_up && new.instructions.as_deref().is_none_or(|i| i.trim().is_empty());
    let made = make_bot(&app, &me, new).await?;
    if set_up {
        let language = locale_of(&headers).english_name();
        crate::self_setup::start(&app, &made.chat.id, &made.bot.name, &me.id, language).await?;
    }
    Ok(Json(made))
}

/// Checks a new bot's fields and makes it, with its first chat.
pub(crate) async fn make_bot(app: &App, me: &Person, mut new: CreateBot) -> Result<protocol::Created, Failure> {
    new.name = name(&new.name, Key::BotNameLength, 80)?;
    check_bot_fields(&new.avatar, &new.color, &new.description, &new.instructions, &new.model)?;
    own_group(app, me, &new.group)?;
    let none_if_empty = |v: &mut Option<String>| {
        if v.as_deref().is_some_and(|s| s.trim().is_empty()) {
            *v = None;
        }
    };
    for v in [&mut new.group, &mut new.avatar, &mut new.instructions, &mut new.model] {
        none_if_empty(v);
    }
    let default_engine = match app.config.engine {
        crate::EngineChoice::Script => "script",
        crate::EngineChoice::Claude(_) => "claude",
    };
    // A bot that names neither engine nor model starts on what the server's settings choose for new bots.
    let chosen = if new.engine.as_deref().is_none_or(str::is_empty) && new.model.is_none() {
        // A chosen agent the server no longer has is passed over for the server's own engine: the person named none.
        crate::usage::new_bot_default(app).await?.filter(|(engine, _)| engine::agents::spec(engine).is_none_or(|spec| app.config.agents.installed(spec)))
    } else {
        None
    };
    if let Some((engine, model)) = &chosen {
        new.engine = Some(engine.clone());
        new.model = model.clone();
    }
    let engine = match new.engine.as_deref() {
        None | Some("") => default_engine,
        Some(e @ ("claude" | "codezal" | "codex" | "script")) => e,
        // Another coding agent. The creator is the bot's owner, who alone may choose such an engine. One the server
        // does not have is refused here rather than at the bot's first message.
        Some(e) if let Some(spec) = engine::agents::spec(e) => {
            if !app.config.agents.installed(spec) {
                return Err(bad(Text::with(Key::AgentNotInstalled, [("agent", spec.name.to_owned())])));
            }
            e
        }
        // The engine API-key bots ran on before codezal; an app that still sends it gets the engine that replaced it.
        Some("pi") => "codezal",
        Some(other) => return Err(bad(Text::with(Key::UnknownEngine, [("engine", other.to_owned())]))),
    };
    check_codezal_model(engine, &new.model)?;
    Ok(app.hub.create_bot(&me.id, &new, engine).await?)
}

fn locale_of(headers: &HeaderMap) -> Locale {
    headers.get(header::ACCEPT_LANGUAGE).and_then(|h| h.to_str().ok()).map(Locale::from_accept_language).unwrap_or_default()
}

/// `GET /api/catalog`: the ready-made bots and the catalog's skills, in the language the app asks in.
async fn catalog(headers: HeaderMap) -> Json<protocol::Catalog> {
    Json(crate::catalog::catalog(locale_of(&headers)))
}

/// Makes the person a bot from a ready-made one: its words, its skills in its folder, and its routines switched
/// off, so nothing runs before the person has looked at it.
async fn add_starter(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    headers: HeaderMap,
    b: Body<protocol::AddStarter>,
) -> Result<Json<protocol::Created>, Failure> {
    let given = body(b)?;
    let locale = locale_of(&headers);
    let starter = crate::catalog::starter(&id, locale).ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchStarter.into()))?;
    let new = CreateBot {
        name: starter.name.clone(),
        group: given.group,
        avatar: starter.avatar.clone(),
        color: starter.color.clone(),
        description: Some(starter.description.clone()),
        instructions: Some(starter.instructions.clone()),
        ..Default::default()
    };
    let mut made = make_bot(&app, &me, new).await?;
    if starter.manager || starter.browser {
        let change = UpdateBot { manager: starter.manager.then_some(true), browser: starter.browser.then_some(true), ..Default::default() };
        made.bot = app.hub.update_bot(&made.bot.id, &change).await?;
    }
    for name in &starter.skills {
        let Some(skill) = crate::catalog::skill(name, locale) else { continue };
        let (data, bot) = (app.config.data_dir.clone(), made.bot.id.clone());
        tokio::task::spawn_blocking(move || crate::skills::put(&data, &bot, &skill.name, &skill.description, &skill.body))
            .await
            .map_err(anyhow::Error::from)??;
    }
    let timezone = given.timezone.filter(|t| crate::schedule::time_zone(t).is_ok()).unwrap_or_else(|| "UTC".into());
    for r in starter.routines {
        let new = protocol::NewRoutine { name: r.name, prompt: r.prompt, schedule: r.schedule, timezone: timezone.clone(), enabled: Some(false), steps: None, settings: None, layout: None, notes: None };
        let routine = crate::routines::create(&app, &me.id, &made.bot, &new).await?;
        crate::access_log::routine(&app, Some(&who_is(&me)), &routine, None, false).await;
    }
    Ok(Json(made))
}

async fn update_bot(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(bot): Path<String>,
    b: Body<UpdateBot>,
) -> Result<Json<protocol::Bot>, Failure> {
    let updated = change_bot(&app, &me, &caller, &bot, body(b)?).await?;
    // Where the bot works on its owner's computer is the owner's, as in `/api/state`.
    if updated.owner.as_deref() != Some(me.id.as_str()) {
        return Ok(Json(protocol::Bot { group: None, project_dir: None, locked_dirs: vec![], ..updated }));
    }
    Ok(Json(updated))
}

/// Checks a change to a bot and makes it, with what follows from it: chats started again, a computer stopped,
/// held words handed over. The app's page and a manager bot's tools change bots through this.
pub(crate) async fn change_bot(app: &App, me: &Person, caller: &Caller, bot: &str, mut change: UpdateBot) -> Result<protocol::Bot, Failure> {
    let bot = bot.to_owned();
    // On a server elsewhere every bot has a computer, and apps from before still send their switch, so what they say
    // is let go. On the desktop app's own server the owner gives a bot its computer or takes it; its files stay.
    if !app.config.local {
        change.computer = None;
    }
    let current = usable_bot(app, me, &bot, Use::Edit).await?;
    // The group is the owner's sidebar; archiving and the manager's reach change the bot for everyone. Anyone who
    // may edit it may pause it.
    let for_everyone = change.archived.is_some() || change.manager.is_some() || change.browser.is_some() || change.computer.is_some() || change.computer_image.is_some()
        || change.approval.is_some() || change.allow_rules.is_some() || change.ask_rules.is_some() || change.block_rules.is_some() || change.project_dir.is_some() || change.reports_to.is_some()
        || change.locked_dirs.is_some() || change.folder_only.is_some() || change.reviewer.is_some() || change.account.is_some() || change.backup_accounts.is_some() || change.browser_profile.is_some();
    if current.owner.as_deref() != Some(me.id.as_str()) && for_everyone {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::OwnerOnlyBot.into()));
    }
    if let Some(to) = &change.group {
        crate::spaces::check_place(app, caller, &current, to)?;
    }
    // A bot moves to the other engine with a model that engine runs; `pi` is what the engine was called before.
    change.engine = match change.engine.as_deref() {
        None => None,
        Some("pi") => Some("codezal".into()),
        Some(e @ ("claude" | "codezal" | "codex" | "script")) => Some(e.into()),
        // These agents run commands as the server's user without a sandbox, so only the owner puts a bot on one.
        Some(e) if engine::agents::spec(e).is_some() => {
            if current.owner.as_deref() != Some(me.id.as_str()) {
                return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::AgentOwnerOnly.into()));
            }
            Some(e.into())
        }
        Some(other) => return Err(bad(Text::with(Key::UnknownEngine, [("engine", other.to_owned())]))),
    };
    let engine = change.engine.clone().or_else(|| current.engine.clone()).unwrap_or_default();
    if engine == "codezal" && change.engine.is_some() && change.model.as_deref().is_none_or(|m| m.trim().is_empty()) {
        let providers = ("providers", engine::codezal::PROVIDERS.iter().map(|(p, _)| *p).collect::<Vec<_>>().join(", "));
        return Err(bad(Text::with(Key::CodezalModelShape, [providers])));
    }
    check_codezal_model(&engine, &change.model)?;
    crate::ai_accounts::check_change(app, &current, &engine, &mut change).await?;
    if let Some(effort) = change.effort.as_deref().filter(|e| !e.is_empty() && !protocol::EFFORTS.contains(e)) {
        let efforts = ("efforts", protocol::EFFORTS.join(", "));
        return Err(bad(Text::with(Key::UnknownEffort, [("effort", effort.to_owned()), efforts])));
    }
    if let Some(n) = &change.name {
        change.name = Some(name(n, Key::BotNameLength, 80)?);
    }
    if let Some(image) = change.computer_image.as_deref().map(str::trim).filter(|i| !i.is_empty()).filter(|i| !crate::computer::valid_image(i)) {
        return Err(bad(Text::with(Key::ComputerBadImage, [("image", image.to_owned())])));
    }
    if let Some(written) = change.project_dir.as_deref().filter(|d| !d.trim().is_empty()) {
        // A place on the server's computer: given by the one who runs the server or administers it.
        if current.project_dir.as_deref() != Some(written) {
            if !is_manager(caller) {
                return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::ProjectDirAdminOnly.into()));
            }
            let home = engine::platform::home().unwrap_or_default();
            let dir = crate::project_dir::check(written, &home, &app.config.data_dir).map_err(bad)?;
            change.project_dir = Some(dir.display().to_string());
        }
    }
    if let Some(list) = change.locked_dirs.take() {
        change.locked_dirs = Some(crate::project_dir::locked(&list).map_err(bad)?);
    }
    check_bot_fields(&change.avatar, &change.color, &change.description, &change.instructions, &change.model)?;
    if change.voice.as_deref().is_some_and(|v| v.chars().count() > 100 || v.chars().any(char::is_control)) {
        return Err(bad(Key::VoiceName));
    }
    if let Some(url) = change.instructions_url.as_mut().filter(|u| !u.trim().is_empty()) {
        *url = crate::instructions_doc::address(url).map_err(bad)?;
        // The document is read as the bot's owner, who may reach addresses on the server's own network, and its text
        // comes back to whoever edits the bot: only the owner points it at a new address.
        if current.owner.as_deref() != Some(me.id.as_str()) && current.instructions_doc.as_ref().map(|d| d.url.as_str()) != Some(url.as_str()) {
            return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::OwnerOnlyBot.into()));
        }
    }
    // Instructions that come from a document change only by taking its text, so what the bot follows is what the
    // document says.
    let linked = change.instructions_url.as_deref().map_or(current.instructions_doc.is_some(), |u| !u.trim().is_empty());
    if linked && change.instructions.is_some() {
        return Err(bad(Key::InstructionsFromDoc));
    }
    if let Some(profile) = &change.browser_profile {
        crate::browser_profiles::check(app, &me.id, profile).await?;
    }
    if change.reviewer.as_deref().is_some_and(|r| !crate::reviewer::known(r)) {
        return Err(bad(Key::ReviewerUnknown));
    }
    if let Some(manager) = change.reports_to.as_deref().filter(|m| !m.is_empty()) {
        let manages = change.manager.unwrap_or(current.manager == Some(true));
        let target = app.hub.bot(manager).await?;
        let fits = target.as_ref().is_some_and(|(owner, m)| *owner == me.id && m.manager == Some(true) && m.archived != Some(true) && m.id != bot);
        if manages || !fits {
            return Err(bad(if manages { Key::ReportsToFromManager } else { Key::ReportsToNotManager }));
        }
    }
    let new_doc = change.instructions_url.clone().filter(|u| !u.is_empty() && current.instructions_doc.as_ref().is_none_or(|d| d.url != *u));
    if let Some(mode) = change.approval.as_deref() && !matches!(mode, "full" | "ask" | "plan") {
        return Err(bad(Key::ApprovalBadMode));
    }
    // A plan to approve first is Claude's: the other agents have no plan to show.
    if change.approval.as_deref().or(current.approval.as_deref()) == Some("plan") && !matches!(engine.as_str(), "claude" | "script") {
        return Err(bad(Text::with(Key::ApprovalPlanClaudeOnly, [("engine", engine.clone())])));
    }
    let asks = change.approval.as_deref().or(current.approval.as_deref()) == Some("ask");
    if asks && !crate::approvals::can_ask(&engine) {
        return Err(bad(Text::with(Key::ApprovalEngineCannotAsk, [("engine", engine.clone())])));
    }
    if let Some(rules) = &change.allow_rules {
        change.allow_rules = Some(crate::approvals::clean_rules(rules, true).map_err(bad)?);
    }
    if let Some(rules) = &change.ask_rules {
        change.ask_rules = Some(crate::approvals::clean_rules(rules, false).map_err(bad)?);
    }
    if let Some(rules) = &change.block_rules {
        change.block_rules = Some(crate::approvals::clean_rules(rules, false).map_err(bad)?);
    }
    let paused_at = app.hub.paused_at(&bot).await?;
    let mut updated = app.hub.update_bot(&bot, &change).await?;
    // Switched to full access, what the bot waits on would not be asked now.
    if change.approval.as_deref() == Some("full") && matches!(current.approval.as_deref(), Some("ask" | "plan")) {
        crate::approvals::allow_on_full_access(app, &bot).await;
    }
    // A manager's tools follow its team, so the managers the bot leaves and joins start their chats again.
    if let Some(manager) = &change.reports_to {
        for m in [current.reports_to.as_deref(), Some(manager.as_str())].into_iter().flatten().filter(|m| !m.is_empty()) {
            for chat in app.hub.bot_chats(m).await? {
                if let Some(row) = app.hub.chat(&chat).await? {
                    app.runners.reload(&row).await;
                }
            }
        }
    }
    // A bot made a manager goes up among its owner's pinned faces, where the shield shows whose chats it may read.
    if change.manager == Some(true) && current.manager != Some(true) {
        pin_last(app, &me.id, &bot).await?;
    }
    // A document given is read at once, so the person sees what it says.
    if new_doc.is_some() {
        match crate::instructions_doc::check(app, &bot).await {
            Ok(Some(read)) => updated = read,
            Ok(None) => {}
            Err(e) => tracing::warn!(bot, "cannot read an instructions document: {e:#}"),
        }
    }
    // A running agent keeps the instructions and model it started with until it is started again. Paused, the
    // running turns stop and what is written waits; resumed, it starts.
    let paused = change.paused.filter(|p| Some(*p) != current.paused.or(Some(false)));
    let restarts = change.instructions.is_some() || change.model.is_some() || change.engine.is_some() || change.effort.is_some() || change.browser.is_some() || change.computer.is_some() || change.approval.is_some() || change.project_dir.is_some()
        || change.locked_dirs.is_some() || change.folder_only.is_some() || change.account.is_some() || change.backup_accounts.is_some();
    // A browser that moves to another profile closes, so no page keeps the sign-ins of the one it left.
    let moved = change.browser_profile.is_some() && crate::browser_profiles::place(&me.id, &current.id, updated.browser_profile.as_deref()) != crate::browser_profiles::place(&me.id, &current.id, current.browser_profile.as_deref());
    if change.browser == Some(false) || moved {
        app.browsers.close(&bot).await;
    }
    if change.computer == Some(false) {
        app.computers.stop(app, &bot).await;
    }
    // Archiving stops the computer; its files stay.
    if change.archived == Some(true) {
        app.computers.stop(app, &bot).await;
        // What it was doing stops too, as an archived bot takes no work.
        for chat in app.hub.bot_chats(&bot).await? {
            app.runners.stop(&chat).await;
        }
    }
    let access: Vec<String> = [
        ("approval", change.approval.is_some()),
        ("allowRules", change.allow_rules.is_some()),
        ("askRules", change.ask_rules.is_some()),
        ("blockRules", change.block_rules.is_some()),
        ("projectDir", change.project_dir.is_some()),
        ("lockedDirs", change.locked_dirs.is_some()),
        ("folderOnly", change.folder_only.is_some()),
        ("manager", change.manager.is_some()),
        ("reportsTo", change.reports_to.is_some()),
        ("reviewer", change.reviewer.is_some()),
        ("account", change.account.is_some()),
        ("backupAccounts", change.backup_accounts.is_some()),
        ("browserProfile", change.browser_profile.is_some()),
        ("archived", change.archived.is_some()),
    ]
    .into_iter()
    .filter(|(_, changed)| *changed)
    .map(|(f, _)| f.to_owned())
    .collect();
    if !access.is_empty() {
        let who = protocol::Person { id: me.id.clone(), name: me.name.clone() };
        crate::access_log::record(app, Some(&who), "bot.access", &bot, Some(&updated.name), &access).await;
    }
    if restarts || change.name.is_some() || paused.is_some() {
        for chat in app.hub.bot_chats(&bot).await? {
            if let Some(row) = app.hub.chat(&chat).await? {
                if paused == Some(true) {
                    app.runners.stop(&row.id).await;
                }
                app.runners.reload(&row).await;
                if paused == Some(false)
                    && let Some(since) = paused_at
                {
                    hand_held_words(app, &row, since).await?;
                }
            }
        }
    }
    Ok(updated)
}

/// Pins `bot` last among `person`'s pinned bots, unless it is pinned already.
async fn pin_last(app: &App, person: &str, bot: &str) -> anyhow::Result<()> {
    let places = app.hub.places(person).await?;
    if places.iter().any(|p| p.bot == bot && p.pinned) {
        return Ok(());
    }
    let position = places.iter().filter(|p| p.pinned).map(|p| p.position + 1).max().unwrap_or(0);
    app.hub.set_places(person, &[protocol::BotPlace { bot: bot.to_owned(), pinned: true, position }]).await?;
    Ok(())
}

/// A bot as `me` sees it: where it works on its owner's computer, and the owner's sidebar, are the owner's.
pub(crate) fn seen_by(me: &Person, bot: protocol::Bot) -> protocol::Bot {
    if bot.owner.as_deref() == Some(me.id.as_str()) { bot } else { protocol::Bot { group: None, project_dir: None, locked_dirs: vec![], ..bot } }
}

/// Gives a bot what was written to it in a chat that nothing answered since `since`: while it was paused, or while the
/// server stopped with the words waiting. Words that wait together are answered in one turn.
pub(crate) async fn hand_held_words(app: &App, chat: &crate::hub::ChatRow, since: i64) -> anyhow::Result<()> {
    app.this_mac.handing_held(&chat.id);
    for (author, parts) in app.hub.unanswered_since(&chat.id, since).await? {
        let mut words = vec![];
        let mut files = vec![];
        for part in parts {
            match part {
                protocol::Part::Text { text } => words.push(text),
                protocol::Part::File { id, .. } => files.extend(crate::files::get(app, &author, &id).await?),
                _ => {}
            }
        }
        let handed = crate::files::hand_to_agent(app, chat, &author, &files).await?;
        app.runners.send(chat, Command::Message(format!("{}{handed}", words.join("\n")).trim_start().to_owned())).await;
    }
    Ok(())
}

/// Deletes the person's chats with a bot but the one they wrote in last and those its routines run in.
async fn delete_other_chats(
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
    // A finished run that wrote in a chat that goes is shown in its routine's own chat instead.
    sqlx::query("UPDATE routine_runs SET chat = NULL WHERE chat IN (SELECT value FROM json_each(?))")
        .bind(serde_json::to_string(chats)?)
        .execute(&mut *app.hub.writer().await)
        .await?;
    let hashes = app.hub.delete_chats(person, chats).await?;
    for chat in chats {
        // A group chat's bots also worked in a folder of the chat's own.
        for dir in [app.config.data_dir.join("private").join(chat), app.config.data_dir.join("group-workspaces").join(chat)] {
            if let Err(e) = tokio::fs::remove_dir_all(&dir).await
                && e.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(chat, "cannot remove a deleted chat's folder: {e}");
            }
        }
    }
    for sha in hashes {
        if !app.hub.file_bytes_used(&sha).await? {
            crate::files::remove_bytes(app, &sha).await;
        }
    }
    Ok(())
}

async fn create_chat(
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
async fn edit_chat(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(chat): Path<String>,
    b: Body<EditChat>,
) -> Result<Json<protocol::Chat>, Failure> {
    Ok(Json(crate::chats::edit(&app, &me, &chat, body(b)?).await?))
}

/// `POST /api/chats/{chat}/fresh`: the chat's bot starts over, its messages stay.
async fn start_chat_over(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(chat): Path<String>) -> Result<StatusCode, Failure> {
    crate::chats::start_over(&app, &me, &chat).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Pins, unpins and orders bots in the person's own sidebar; any bot they may use, theirs or shared with them.
async fn set_places(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    b: Body<protocol::SetPlaces>,
) -> Result<Json<Vec<protocol::BotPlace>>, Failure> {
    let set = body(b)?;
    if set.places.len() > 1000 {
        return Err(Failure(StatusCode::BAD_REQUEST, ErrorCode::BadRequest, Key::TooManyPlaces.into()));
    }
    for place in &set.places {
        if app.hub.use_of(&me.id, &place.bot).is_none() {
            return Err(not_found());
        }
    }
    Ok(Json(app.hub.set_places(&me.id, &set.places).await?))
}

async fn create_group(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    axum::Extension(caller): axum::Extension<Caller>,
    b: Body<EditGroup>,
) -> Result<Json<protocol::Group>, Failure> {
    let edit = body(b)?;
    if edit.kind.is_some() {
        return Ok(Json(crate::spaces::create(&app, &caller, edit).await?));
    }
    if edit.members_edit.is_some() {
        return Err(bad(Key::NotASpace));
    }
    let n = name(edit.name.as_deref().unwrap_or(""), Key::GroupNameLength, 60)?;
    Ok(Json(app.hub.create_group(&me.id, &n, edit.position).await?))
}

async fn update_group(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(group): Path<String>,
    b: Body<EditGroup>,
) -> Result<Json<protocol::Group>, Failure> {
    let mut edit = body(b)?;
    if app.hub.is_space(&group) {
        return Ok(Json(crate::spaces::update(&app, &caller, &group, edit).await?));
    }
    own_group(&app, &me, &Some(group.clone()))?;
    if edit.kind.is_some() {
        return Ok(Json(crate::spaces::from_folder(&app, &caller, &group, edit).await?));
    }
    if edit.members_edit.is_some() {
        return Err(bad(Key::NotASpace));
    }
    if let Some(n) = &edit.name {
        edit.name = Some(name(n, Key::GroupNameLength, 60)?);
    }
    Ok(Json(app.hub.update_group(&group, &edit).await?))
}

async fn delete_group(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(group): Path<String>,
) -> Result<StatusCode, Failure> {
    if app.hub.is_space(&group) {
        crate::spaces::delete(&app, &caller, &group).await?;
        return Ok(StatusCode::NO_CONTENT);
    }
    own_group(&app, &me, &Some(group.clone()))?;
    app.hub.delete_group(&group).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Whether `host` (a `Host` header, or an origin's host part) is a name this server answers to.
fn allowed_host(app: &App, host: &str) -> bool {
    let public = app.config.public_url.as_deref().map(public_host);
    let name = host_name(host);
    matches!(name, "127.0.0.1" | "localhost" | "[::1]") || app.config.extra_hosts.iter().any(|h| h == name) || public == Some(name)
}

/// Whether the request's `Host` is a name this server answers to, so a web page cannot reach it through DNS rebinding.
pub(crate) fn host_allowed(app: &App, headers: &HeaderMap) -> bool {
    allowed_host(app, headers.get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or(""))
}

async fn check_host(State(app): State<AppState>, req: Request, next: Next) -> Response {
    let allowed = |host: &str| allowed_host(&app, host);
    let headers = req.headers();
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or("");
    if !allowed(host) {
        return Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::UnknownHost.into()).into_response();
    }
    if let Some(origin) = headers.get(header::ORIGIN) {
        let origin = origin.to_str().unwrap_or("null");
        let host_part = origin.strip_prefix("http://").or_else(|| origin.strip_prefix("https://"));
        if !host_part.is_some_and(allowed) {
            return Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::FromWebPage.into())
                .into_response();
        }
    }
    next.run(req).await
}

/// `https://bots.example.com:8443/x` → `bots.example.com`.
fn public_host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    host_name(rest.split('/').next().unwrap_or(rest))
}

/// `example.com:8080` → `example.com`; `[::1]:8080` → `[::1]`.
fn host_name(host: &str) -> &str {
    if host.starts_with('[') {
        return host.find(']').map(|i| &host[..=i]).unwrap_or(host);
    }
    host.rsplit_once(':').map(|(h, _)| h).unwrap_or(host)
}

/// Finds who the bearer key belongs to, the owner's access key or a device's session, and passes the person on to
/// the handler. The person is read each time, so a changed name or role shows at once.
async fn authenticate(State(app): State<AppState>, mut req: Request, next: Next) -> Response {
    let refused = || Failure(StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized, Key::KeyNeeded.into()).into_response();
    let Some(given) = bearer(req.headers()) else { return refused() };
    let caller = if same(given.as_bytes(), app.access_key.as_bytes()) {
        crate::access::owner(&app).await
    } else {
        match crate::access::by_token(&app, given).await {
            Ok(Some(c)) => Ok(c),
            Ok(None) => return refused(),
            Err(e) => Err(e),
        }
    };
    let caller = match caller {
        Ok(c) => c,
        Err(e) => return Failure::from(e).into_response(),
    };
    // The language the person's app speaks, for what the server says to them outside a request (card buttons).
    if let Some(lang) = req.headers().get(header::ACCEPT_LANGUAGE).and_then(|h| h.to_str().ok()) {
        app.locales.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(caller.person.id.clone(), Locale::from_accept_language(lang));
    }
    req.extensions_mut().insert(caller.person.clone());
    req.extensions_mut().insert(caller);
    next.run(req).await
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::AUTHORIZATION)?.to_str().ok()?.strip_prefix("Bearer ")
}

/// Compares without stopping at the first difference, so the time taken says nothing about the key.
pub(crate) fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "ok": true, "version": env!("CARGO_PKG_VERSION"), "protocol": protocol::PROTOCOL_VERSION }))
}

async fn state(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::ServerState>, Failure> {
    Ok(Json(protocol::ServerState {
        bots: app.hub.bots(&me.id).await?,
        groups: app.hub.groups(&me.id).await?,
        chats: app.hub.chats(&me.id).await?,
        routines: crate::routines::list(&app, &me.id).await?,
        people: crate::access::people(&app).await?,
        places: app.hub.places(&me.id).await?,
        me,
        server_version: env!("CARGO_PKG_VERSION").into(),
    }))
}

pub(crate) async fn visible_chat(app: &App, me: &Person, chat: &str) -> Result<crate::hub::ChatRow, Failure> {
    match app.hub.chat(chat).await? {
        Some(c) if c.owner == me.id => Ok(c),
        _ => Err(not_found()),
    }
}

/// A chat the person is in: their own, or a group chat they were added to. Most routes want `visible_chat`, the
/// person's own; a group's members only write in it and stop its turn.
pub(crate) async fn member_chat(app: &App, me: &Person, chat: &str) -> Result<crate::hub::ChatRow, Failure> {
    match app.hub.chat(chat).await? {
        Some(c) if app.hub.can_see(&me.id, &c.id).await => Ok(c),
        _ => Err(not_found()),
    }
}

/// `POST /api/group-chats`.
async fn create_group_chat(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<protocol::CreateGroupChat>) -> Result<Json<protocol::Chat>, Failure> {
    Ok(Json(crate::group_chats::create(&app, &me, body(b)?).await?))
}

/// `PUT /api/chats/{chat}/members`.
async fn set_group_members(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(chat): Path<String>,
    b: Body<protocol::SetGroupMembers>,
) -> Result<Json<protocol::Chat>, Failure> {
    let chat = member_chat(&app, &me, &chat).await?;
    Ok(Json(crate::group_chats::set_members(&app, &me, &chat, body(b)?).await?))
}

/// `DELETE /api/chats/{chat}`. The person's own chat goes with all it holds. A group chat's owner deletes it for
/// everyone, a member leaves it.
async fn delete_chat(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(chat): Path<String>) -> Result<StatusCode, Failure> {
    let chat = member_chat(&app, &me, &chat).await?;
    if !chat.group {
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

async fn send_message(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(chat): Path<String>,
    body: Result<Json<SendMessage>, axum::extract::rejection::JsonRejection>,
) -> Result<Json<protocol::Sent>, Failure> {
    let Json(body) = body.map_err(|e| Failure(StatusCode::BAD_REQUEST, ErrorCode::BadRequest, Text::Raw(e.body_text())))?;
    let text = body.text.trim();
    if (text.is_empty() && body.files.is_empty()) || body.client_nonce.is_empty() || body.client_nonce.len() > 100 {
        return Err(Failure(StatusCode::BAD_REQUEST, ErrorCode::BadRequest, Key::TextNeeded.into()));
    }
    if body.files.len() > crate::files::MAX_PER_MESSAGE {
        return Err(bad(Text::with(Key::TooManyFiles, [("max", crate::files::MAX_PER_MESSAGE.to_string())])));
    }
    let chat = member_chat(&app, &me, &chat).await?;
    if chat.group {
        return crate::group_chats::deliver(&app, &me, &chat, &body.client_nonce, text, !body.files.is_empty()).await.map(Json);
    }
    let chat = writable_chat(&app, &me, &chat.id).await?;
    // Only the sender's own files go with a message.
    let mut files = vec![];
    for id in &body.files {
        let found = crate::files::get(&app, &me.id, id).await?;
        files.push(found.ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchFile.into()))?);
    }
    deliver(&app, &me, &chat, &body.client_nonce, text, files, body.reply_to.as_deref()).await.map(Json)
}

/// Saves a person's message to a chat they may write to and hands it to the bot, the same way whichever way it
/// came (the app, Telegram): an archived bot takes none, a waiting card takes the words, a reached spending limit
/// refuses them, a paused bot keeps them, and a nonce seen before starts no second turn.
pub(crate) async fn deliver(
    app: &App,
    me: &Person,
    chat: &crate::hub::ChatRow,
    nonce: &str,
    text: &str,
    files: Vec<(protocol::FileInfo, std::path::PathBuf)>,
    reply_to: Option<&str>,
) -> Result<protocol::Sent, Failure> {
    let looked_at = (chat.owner == me.id).then(|| app.browsers.looked_at_note(&chat.bot.id)).flatten();
    deliver_with(app, me, chat, nonce, text, files, reply_to, looked_at.as_deref()).await
}

/// [`deliver`], with `aside` put before the words the bot reads (not before those saved in the chat): where the
/// message was written, when that changes how the bot should answer.
#[expect(clippy::too_many_arguments, reason = "the message's parts, each needed where it is written")]
pub(crate) async fn deliver_with(
    app: &App,
    me: &Person,
    chat: &crate::hub::ChatRow,
    nonce: &str,
    text: &str,
    files: Vec<(protocol::FileInfo, std::path::PathBuf)>,
    reply_to: Option<&str>,
    aside: Option<&str>,
) -> Result<protocol::Sent, Failure> {
    if chat.archived {
        return Err(bad(Key::BotArchived));
    }
    let infos: Vec<protocol::FileInfo> = files.iter().map(|f| f.0.clone()).collect();
    // A voice note is also given as the words said, saved with the message so the person sees them too. A message
    // seen before (a retry) is not transcribed again, and a note that cannot be transcribed changes nothing.
    let words;
    let text = if files.iter().any(|f| crate::transcribe::is_voice_note(&f.0.name)) && !crate::chatapp_in::seen(app, &chat.id, nonce).await? {
        words = crate::transcribe::with_lines(text, &crate::transcribe::voice_note_lines(app, &me.id, &files).await);
        words.as_str()
    } else {
        text
    };
    // The copies are made before the message is saved: once it is, a retry with the same nonce starts no turn.
    let handed = crate::files::hand_to_agent(app, chat, &me.id, &files).await?;
    // While a card waits, the turn waits on it: words written without files answer the card, not a new turn.
    let waiting = app.hub.waiting_card(&chat.id).await?;
    // A secret written here would be saved as a message; it goes to its card.
    if waiting.as_ref().is_some_and(crate::cards::is_secret) {
        return Err(bad(Key::CardSecret));
    }
    // Words never answer an approval for someone else: a member of a group chat writes to the chat, not to the card.
    let waiting = waiting.filter(|c| infos.is_empty() && (!crate::cards::is_approval(c) || chat.owner == me.id));
    // Said at once, rather than as a failed turn after the message; the runner checks again for every turn.
    if waiting.is_none() && chat.bot.paused != Some(true) && let Some(why) = crate::usage::reached(app, chat).await? {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, why));
    }
    // The words answer a bot's message of this chat: the bot is shown which, since it may be far back.
    let quoted = match reply_to {
        Some(id) => match app.hub.message(id).await? {
            Some(m) if m.chat == chat.id && matches!(m.author, Author::Bot { .. }) => {
                let words: Vec<&str> = m.parts.iter().filter_map(|p| match p {
                    Part::Text { text } => Some(text.as_str()),
                    _ => None,
                }).collect();
                let files: Vec<&str> = m.parts.iter().filter_map(|p| if let Part::File { name, .. } = p { Some(name.as_str()) } else { None }).collect();
                // What the apps show over the reply: the words, or the file's name when the message is only a file.
                let shown = if words.is_empty() { files.join(", ") } else { words.join(" ") };
                // The bot is told the files the message carried too, so a reply to a file quotes something.
                let told = words.iter().map(|w| (*w).to_owned()).chain(files.iter().map(|f| format!("[file: {f}]"))).collect::<Vec<_>>().join("\n\n");
                Some((protocol::Quoted { id: m.id.clone(), text: crate::hub::excerpt(&shown, 160) }, told))
            }
            _ => return Err(bad(Key::ReplyBotOnly)),
        },
        None => None,
    };
    let sent = app.hub.add_person_message_with(&chat.id, me, nonce, text, &infos, quoted.as_ref().map(|q| q.0.clone())).await?;
    // "stop" alone while a turn runs is the Stop button, from places that have none (`stop_words`). A script's question
    // through the ask API is always a question.
    if sent.created
        && infos.is_empty()
        && !nonce.starts_with(crate::ask_api::NONCE_PREFIX)
        && crate::stop_words::is_stop(text)
        && app.hub.running_turn(&chat.id).await.is_some()
    {
        app.runners.send(chat, Command::Stop).await;
        crate::routine_command::stop_in_chat(app, &chat.id).await;
        return Ok(sent);
    }
    if sent.created {
        let answered = match &waiting {
            Some(card) => crate::cards::answer_with_text(app, card, text).await.unwrap_or_else(|e| {
                // The words are saved; they go to the bot as a message instead.
                tracing::error!(card = card.id, "cannot answer a card with the words written: {e:#}");
                false
            }),
            // A routine's run that waits here for the person's reply takes the words, without files, as theirs.
            None if chat.owner == me.id && infos.is_empty() => crate::routine_wait_events::take_reply(app, &chat.id, text).await,
            None => false,
        };
        // A paused bot's words wait in the chat; resuming hands them over, also after a restart.
        if !answered && chat.bot.paused != Some(true) {
            let said = format!("{text}{handed}").trim_start().to_owned();
            let said = match &quoted {
                Some((_, words)) => replying(words, &said),
                None => said,
            };
            let said = format!("{}{said}", aside.unwrap_or_default());
            // A question through the ask API waits for the turn that answers it (`ask_api`), so it is not steered into one
            // already going.
            let steer = !nonce.starts_with(crate::ask_api::NONCE_PREFIX);
            app.runners.send(chat, Command::Said { text: said, message: sent.message.id.clone(), steer }).await;
        }
    }
    Ok(sent)
}

/// The person's words answering one of the bot's earlier messages, `words`, quoted before them so the bot knows
/// which. A long message is cut: the bot can read the rest in its session.
fn replying(words: &str, said: &str) -> String {
    let mut quote: String = words.chars().take(1500).collect();
    if quote.len() < words.len() {
        quote.push('…');
    }
    let quote: Vec<String> = quote.lines().map(|l| format!("> {l}")).collect();
    format!("The person is replying to this message of yours:\n{}\n\n{said}", quote.join("\n"))
}

/// A message of one of the person's own chats, with its chat.
async fn visible_message(app: &App, me: &Person, id: &str) -> Result<(ChatMessage, crate::hub::ChatRow), Failure> {
    let message = app.hub.message(id).await?.ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchMessage.into()))?;
    let chat = visible_chat(app, me, &message.chat).await?;
    Ok((message, chat))
}

pub(crate) fn busy(key: Key) -> Failure {
    Failure(StatusCode::CONFLICT, ErrorCode::Busy, key.into())
}

/// Deletes a message from the chat. The bot's session keeps what it already read; the person's message the
/// running turn is still answering stays until it is answered, and one still waiting for its turn is taken back.
async fn delete_message(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    let (message, chat) = visible_message(&app, &me, &id).await?;
    // A message waiting in the queue (behind a turn, or while the bot's accounts rest) is taken out of it, so the
    // bot does not answer words that are gone.
    // A newer bot message does not mean this one was read: it may wait behind a routine's run.
    if matches!(message.author, Author::Person { .. }) && !app.runners.unqueue(&chat.id, &id).await && app.hub.running(&chat.id).await && !app.hub.answered(&chat.id, &id).await? {
        return Err(busy(Key::MessageUnanswered));
    }
    let hashes = app.hub.delete_messages(&chat.id, &[id]).await?;
    crate::files::remove_unused(&app, hashes).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Puts one emoji on a bot's message, or takes it off; the bot hears of it (`reactions`).
async fn set_reaction(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    b: Body<protocol::SetReaction>,
) -> Result<Json<ChatMessage>, Failure> {
    let set = body(b)?;
    let (message, _) = visible_message(&app, &me, &id).await?;
    if !matches!(message.author, Author::Bot { .. }) {
        return Err(bad(Key::ReactBotOnly));
    }
    let emoji = set.emoji.as_deref().map(str::trim).filter(|e| !e.is_empty());
    if emoji.is_some_and(|e| !crate::reactions::one_emoji(e)) {
        return Err(bad(Key::OneEmoji));
    }
    let message = app.hub.set_reaction(&id, emoji).await?;
    crate::reactions::changed(&app, &id);
    Ok(Json(message))
}

/// Pins a message of the chat over it, or unpins.
async fn set_pin(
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

/// Takes back the person's own message and everything after it, and gives its words back to write again. The
/// bot's session starts over, told what is left of the chat.
async fn rewind(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::Rewound>, Failure> {
    let (message, chat) = visible_message(&app, &me, &id).await?;
    if chat.group {
        return Err(bad(Key::GroupChatNotForGroup));
    }
    if !matches!(&message.author, Author::Person { id, .. } if *id == me.id) {
        return Err(bad(Key::OwnMessageOnly));
    }
    // A message still waiting for its turn comes back to be written again, alone: the turn running and what was
    // written after it go on.
    let mut files = Vec::new();
    let mut routines = Vec::new();
    if app.runners.unqueue(&chat.id, &id).await {
        let hashes = app.hub.delete_messages(&chat.id, std::slice::from_ref(&id)).await?;
        crate::files::remove_unused(&app, hashes).await?;
    } else if app.hub.running(&chat.id).await {
        return Err(busy(Key::ChatBusy));
    } else {
        // The threads its turns opened are stopped, so none comes back later with work the person took back.
        crate::threads::stop_since(&app, &chat.id, message.created_at).await?;
        // The files the turns from it on changed go back first, while their looks are still the chat's.
        files = crate::turn_files::rewind(&app, &chat.id, message.created_at).await;
        routines = crate::routine_undo::rewind(&app, &chat.id, message.created_at).await;
        let hashes = app.hub.rewind(&chat.id, &id).await?;
        crate::files::remove_unused(&app, hashes).await?;
        if let Some(row) = app.hub.chat(&chat.id).await? {
            app.runners.reload(&row).await;
        }
    }
    let text = message.parts.iter().filter_map(|p| match p {
        Part::Text { text } => Some(text.as_str()),
        _ => None,
    });
    Ok(Json(protocol::Rewound { text: text.collect::<Vec<_>>().join("\n"), files, routines }))
}

/// A new chat with the same bot holding the chat up to and including this message; its own session is told what
/// was said.
async fn fork(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::Chat>, Failure> {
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

/// Answers a card of one of the person's chats; only what the saved card offers is taken.
async fn answer_card(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(card): Path<String>,
    answer: Body<protocol::AnswerCard>,
) -> Result<Json<protocol::Card>, Failure> {
    let answer = body(answer)?;
    card_settled(crate::cards::settle(&app, &me.id, &card, Some(&answer.values)).await?)
}

/// Closes a card without answering it; the bot learns it was skipped.
async fn skip_card(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(card): Path<String>) -> Result<Json<protocol::Card>, Failure> {
    card_settled(crate::cards::settle(&app, &me.id, &card, None).await?)
}

fn card_settled(r: Result<protocol::Card, crate::cards::Refused>) -> Result<Json<protocol::Card>, Failure> {
    use crate::cards::Refused;
    match r {
        Ok(card) => Ok(Json(card)),
        Err(Refused::NotFound) => Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchCard.into())),
        Err(Refused::Closed) => Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::CardClosed.into())),
        Err(Refused::NotYours) => Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::ApprovalOwnerOnly.into())),
        Err(Refused::Invalid(why)) => Err(bad(why)),
    }
}

/// A bot's skills; anyone who may talk with the bot sees which it has.
async fn list_skills(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<Vec<protocol::Skill>>, Failure> {
    let bot = usable_bot(&app, &me, &bot, Use::Talk).await?;
    let data = app.config.data_dir.clone();
    Ok(Json(tokio::task::spawn_blocking(move || crate::skills::list(&data, &bot.id)).await.map_err(anyhow::Error::from)??))
}

/// A skill's instructions, for those who may change the bot.
async fn get_skill(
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
async fn put_skill(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path((bot, name)): Path<(String, String)>,
    skill: Body<protocol::PutSkill>,
) -> Result<Json<protocol::SkillText>, Failure> {
    let skill = body(skill)?;
    let bot = usable_bot(&app, &me, &bot, Use::Edit).await?;
    let description = crate::skills::check(&name, &skill.description, &skill.body).map_err(bad)?;
    let data = app.config.data_dir.clone();
    let (id, n, d, b) = (bot.id.clone(), name.clone(), description.clone(), skill.body.clone());
    tokio::task::spawn_blocking(move || crate::skills::put(&data, &id, &n, &d, &b)).await.map_err(anyhow::Error::from)??;
    Ok(Json(protocol::SkillText { name, description, body: skill.body.trim_end().to_owned() }))
}

/// `GET /api/skill-suggestions`: the skills bots proposed to the person, which wait for their answer.
async fn list_skill_suggestions(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<Vec<protocol::SkillSuggestion>>, Failure> {
    Ok(Json(crate::skill_suggestions::list(&app, &me.id).await?))
}

/// `POST /api/skill-suggestions/{id}/accept`: writes the proposed skill, as the person changed it if they did (the body
/// may be empty). It is checked again as a direct write is, so a proposal cannot do what the person could not.
async fn accept_skill_suggestion(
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
async fn dismiss_skill_suggestion(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    crate::skill_suggestions::dismiss(&app, &me.id, &id).await.map_err(crate::skill_suggestions::failure)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_skill(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path((bot, name)): Path<(String, String)>,
) -> Result<StatusCode, Failure> {
    let bot = usable_bot(&app, &me, &bot, Use::Edit).await?;
    let data = app.config.data_dir.clone();
    if tokio::task::spawn_blocking(move || crate::skills::remove(&data, &bot.id, &name)).await.map_err(anyhow::Error::from)?? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchSkill.into()))
    }
}

/// `POST /api/files?name=<name>`: the body is the file, its type in `Content-Type`.
async fn upload_file(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    axum::extract::Query(query): axum::extract::Query<FileQuery>,
    headers: HeaderMap,
    body: axum::body::Body,
) -> Result<Json<protocol::FileInfo>, Failure> {
    let mime = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok());
    match crate::files::save(&app, &me.id, &query.name, mime, body).await {
        Ok(info) => Ok(Json(info)),
        Err(crate::files::Refused::TooLarge) => Err(Failure(
            StatusCode::PAYLOAD_TOO_LARGE,
            ErrorCode::BadRequest,
            Text::with(Key::FileTooLarge, [("mb", (crate::files::MAX_BYTES >> 20).to_string())]),
        )),
        Err(crate::files::Refused::BadName) => Err(bad(Key::FileName)),
        Err(crate::files::Refused::Empty) => Err(bad(Key::FileEmpty)),
        Err(crate::files::Refused::Other(e)) => Err(e.into()),
    }
}

#[derive(serde::Deserialize)]
struct FileQuery {
    #[serde(default)]
    name: String,
}

/// `GET /api/files/{file}`: the file, for its sender only. It is always a download, never shown as a page.
async fn download_file(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Response, Failure> {
    let Some((info, path)) = crate::files::get(&app, &me.id, &id).await? else {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchFile.into()));
    };
    // A file is at most `files::MAX_BYTES`, so it is read whole, and the part a player seeks to is cut from it.
    let mut bytes = tokio::fs::read(&path).await.map_err(anyhow::Error::from)?;
    let len = bytes.len() as u64;
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let (status, content_range) = match crate::files::wanted(range, len) {
        crate::files::Wanted::Whole => (StatusCode::OK, None),
        crate::files::Wanted::Part(start, end) => {
            bytes = bytes.get(start as usize..=end as usize).unwrap_or_default().to_vec();
            (StatusCode::PARTIAL_CONTENT, Some(format!("bytes {start}-{end}/{len}")))
        }
        crate::files::Wanted::Beyond => {
            return Ok((StatusCode::RANGE_NOT_SATISFIABLE, [(header::CONTENT_RANGE, format!("bytes */{len}"))]).into_response());
        }
    };
    let encoded: String = info
        .name
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-._".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    let mut response = (
        status,
        [
            (header::CONTENT_TYPE, info.mime.clone()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename*=UTF-8''{encoded}")),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
            (header::ACCEPT_RANGES, "bytes".to_owned()),
        ],
        bytes,
    )
        .into_response();
    if let Some(r) = content_range.and_then(|r| header::HeaderValue::from_str(&r).ok()) {
        response.headers_mut().insert(header::CONTENT_RANGE, r);
    }
    Ok(response)
}

async fn stop(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(chat): Path<String>) -> Result<StatusCode, Failure> {
    let chat = member_chat(&app, &me, &chat).await?;
    app.runners.send(&chat, Command::Stop).await;
    // A routine's command step has no turn to stop: it is stopped here.
    crate::routine_command::stop_in_chat(&app, &chat.id).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn continue_turn(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(chat): Path<String>,
) -> Result<StatusCode, Failure> {
    let chat = writable_chat(&app, &me, &chat).await?;
    if app.hub.chats(&me.id).await?.iter().any(|c| c.id == chat.id && c.running_turn.is_some()) {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Busy, Key::TurnRunning.into()));
    }
    app.runners.send(&chat, Command::Continue).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn ws(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, upgrade: WebSocketUpgrade) -> Response {
    // A client only says `subscribe` here, so a larger message is refused before it is held whole in memory.
    upgrade.max_message_size(WS_IN_MAX).max_frame_size(WS_IN_MAX).on_upgrade(move |socket| async move {
        if let Err(e) = stream(app, caller, socket).await {
            tracing::debug!("socket closed: {e:#}");
        }
    })
}

/// The most a client may send in one message on the live feed.
const WS_IN_MAX: usize = 64 * 1024;

/// Waits for `subscribe`, sends `hello` with the backlog and running turns, then the live feed.
async fn stream(app: AppState, caller: Caller, mut socket: WebSocket) -> anyhow::Result<()> {
    let me = caller.person.clone();
    let mut access = app.access_changed.subscribe();
    let since = loop {
        let first = tokio::time::timeout(Duration::from_secs(10), socket.recv()).await?;
        match first {
            Some(Ok(WsMessage::Text(t))) => match serde_json::from_str::<ClientMsg>(t.as_str())? {
                ClientMsg::Subscribe { since } => break since,
            },
            Some(Ok(WsMessage::Ping(_) | WsMessage::Pong(_))) => continue,
            _ => anyhow::bail!("expected subscribe"),
        }
    };
    let shows = |msg: &ServerMsg| app.hub.shows(&me.id, msg);
    // A bot or a group as this person is told it, as in `/api/state`: someone else's folder and computer left out,
    // and the requests to join a space only for those who answer them.
    let text = |msg: &ServerMsg| -> anyhow::Result<String> {
        Ok(match app.hub.seen_by(&me.id, msg) {
            Some(seen) => serde_json::to_string(&seen)?,
            None => serde_json::to_string(msg)?,
        })
    };
    let (first, mut feed) = app.hub.subscribe(since).await?;
    let server_rev = match first.first() {
        Some(ServerMsg::Hello { rev, .. }) => *rev,
        _ => 0,
    };
    let first: Vec<&ServerMsg> = first.iter().filter(|m| shows(m)).collect();
    // `hello` names the last change this person is sent now, not the server's last: a client waits until it has
    // reached that rev, and one of someone else's changes would never come. A `since` past the server's own last
    // change was kept from another history (the data folder was reset, or another server took this address), so
    // `hello` then names the server's rev, lower than `since`, for the client to drop what it kept and start over.
    let caught_up = first.iter().filter_map(|m| m.rev()).max().unwrap_or(since.unwrap_or(0).min(server_rev));
    for msg in first {
        let msg = match msg {
            ServerMsg::Hello { min_app, server_version, .. } => {
                &ServerMsg::Hello { rev: caught_up, min_app: min_app.clone(), server_version: server_version.clone() }
            }
            other => other,
        };
        socket.send(WsMessage::Text(text(msg)?.into())).await?;
    }
    // The computers' states keep no place in the feed's order; an app that just connected is given them whole.
    for state in app.computers.states() {
        let msg = ServerMsg::Computer { state };
        if shows(&msg) {
            socket.send(WsMessage::Text(text(&msg)?.into())).await?;
        }
    }
    // Nor do the accounts' plans: the last of each heard, and the sign-in's and Antigravity's asked for anew when stale.
    for (account, plan) in app.plan.all() {
        let msg = ServerMsg::Plan { account, plan };
        if shows(&msg) {
            socket.send(WsMessage::Text(text(&msg)?.into())).await?;
        }
    }
    app.plan.refresh(&app, protocol::DEFAULT_ACCOUNT);
    app.plan.refresh_antigravity(&app);
    app.plan.refresh_codex(&app);
    app.plan.refresh_opencode_go(&app, &me.id);
    // A session made from a ticket ends with its lease; the socket goes with it.
    let lease = caller.expires_at.map(|at| Duration::from_millis((at - crate::now_ms()).max(0) as u64));
    let lease_end = tokio::time::sleep(lease.unwrap_or(Duration::from_secs(86_400 * 365)));
    tokio::pin!(lease_end);
    let mut ping = tokio::time::interval(Duration::from_secs(25));
    ping.tick().await;
    let mut stopping = app.stopping.subscribe();
    loop {
        tokio::select! {
            _ = async { stopping.wait_for(|s| *s).await.map(|_| ()) } => {
                let _ = socket.send(WsMessage::Close(None)).await;
                return Ok(());
            }
            () = &mut lease_end, if lease.is_some() => {
                let _ = socket.send(WsMessage::Close(None)).await;
                return Ok(());
            }
            // A session ended or a person was removed: a socket that may no longer stay closes.
            Ok(()) = access.changed() => {
                if !crate::access::still_valid(&app, &caller).await? {
                    let _ = socket.send(WsMessage::Close(None)).await;
                    return Ok(());
                }
            }
            msg = feed.recv() => match msg {
                Ok(msg) => {
                    if shows(&msg) {
                        socket.send(WsMessage::Text(text(&msg)?.into())).await?;
                    }
                }
                // Too slow to keep up: close, and the client catches up with `since` on reconnect.
                Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => anyhow::bail!("client lagged by {n} events"),
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return Ok(()),
            },
            incoming = socket.recv() => match incoming {
                Some(Ok(WsMessage::Close(_))) | None => return Ok(()),
                Some(Err(e)) => return Err(e.into()),
                Some(Ok(_)) => {}
            },
            _ = ping.tick() => socket.send(WsMessage::Ping(Vec::new().into())).await?,
        }
    }
}

/// The model providers, and which of them the person gave a key for. Keys are never sent back.
async fn list_providers(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<Vec<protocol::Provider>>, Failure> {
    let keys = app.hub.provider_keys(&me.id).await?;
    let list = engine::codezal::PROVIDERS
        .iter()
        .map(|(id, name)| {
            let given = keys.get(*id);
            // A key sealed under another secret key (a restore without it) reads as not set.
            let set = given.is_some_and(|(sealed, _)| app.secrets.open(sealed, &crate::secrets::provider_bound(&me.id, id)).is_some());
            protocol::Provider { id: (*id).into(), name: (*name).into(), set, base_url: given.and_then(|(_, u)| u.clone()) }
        })
        .collect();
    Ok(Json(list))
}

/// `GET /api/models/claude`: the models a Claude bot can be given.
async fn claude_models(State(app): State<AppState>, headers: HeaderMap) -> Json<protocol::ModelList> {
    Json(crate::models::claude(&app, locale_of(&headers)).await)
}

/// `GET /api/models/codex`: the models a Codex bot can be given.
async fn codex_models(State(app): State<AppState>, headers: HeaderMap) -> Json<protocol::ModelList> {
    Json(crate::models::codex(&app, locale_of(&headers)).await)
}

/// `GET /api/models/{agent}`: the models of one of the other coding agents, as the agent lists them.
async fn agent_models(State(app): State<AppState>, headers: HeaderMap, Path(agent): Path<String>) -> Result<Json<protocol::ModelList>, Failure> {
    let Some(spec) = engine::agents::spec(&agent) else {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Text::with(Key::UnknownEngine, [("engine", agent)])));
    };
    Ok(Json(crate::models::agent(&app, spec, locale_of(&headers)).await))
}

/// `GET /api/agents`: the other coding agents this server can run, and which of them are installed on it.
async fn list_agents(State(app): State<AppState>) -> Json<Vec<protocol::AgentInfo>> {
    Json(
        engine::agents::AGENTS
            .iter()
            .map(|a| protocol::AgentInfo { id: a.id.into(), name: a.name.into(), installed: app.config.agents.installed(a) })
            .collect(),
    )
}

/// `GET /api/providers/{provider}/models`: the models the person's key for the provider can use.
async fn provider_models(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(provider): Path<String>,
    headers: HeaderMap,
) -> Result<Json<protocol::ModelList>, Failure> {
    let name = known_provider(&provider)?;
    Ok(Json(crate::models::provider(&app, &me.id, &provider, name, locale_of(&headers)).await))
}

fn known_provider(id: &str) -> Result<&'static str, Failure> {
    engine::codezal::PROVIDERS
        .iter()
        .find(|(p, _)| *p == id)
        .map(|(_, name)| *name)
        .ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchProvider.into()))
}

async fn set_provider(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(provider): Path<String>,
    b: Body<protocol::SetProvider>,
) -> Result<Json<protocol::Provider>, Failure> {
    let name = known_provider(&provider)?;
    let given = body(b)?;
    let key = given.key.as_deref().map(str::trim).unwrap_or("");
    if key.chars().count() > 1000 || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(bad(Key::ProviderKeyShape));
    }
    let custom = provider == "custom";
    if key.is_empty() && !custom {
        return Err(bad(Key::ProviderKeyNeeded));
    }
    let base_url = given.base_url.as_deref().map(str::trim).filter(|u| !u.is_empty());
    match (custom, base_url) {
        (true, None) => return Err(bad(Key::EndpointNeedsAddress)),
        (true, Some(u)) => {
            let fine = (u.starts_with("http://") || u.starts_with("https://")) && u.len() <= 500 && !u.chars().any(|c| c.is_whitespace() || c.is_control());
            if !fine {
                return Err(bad(Key::EndpointAddress));
            }
        }
        (false, Some(_)) => return Err(bad(Text::with(Key::ProviderHasAddress, [("provider", name.to_string())]))),
        (false, None) => {}
    }
    let sealed = app.secrets.seal(key, &crate::secrets::provider_bound(&me.id, &provider));
    app.hub.put_provider_key(&me.id, &provider, &sealed, base_url).await?;
    app.models.forget(&me.id).await;
    reload_codezal_chats(&app, &me).await?;
    Ok(Json(protocol::Provider { id: provider, name: name.into(), set: true, base_url: base_url.map(Into::into) }))
}

async fn delete_provider(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(provider): Path<String>,
) -> Result<Json<protocol::Provider>, Failure> {
    let name = known_provider(&provider)?;
    if app.hub.delete_provider_key(&me.id, &provider).await? {
        app.models.forget(&me.id).await;
        reload_codezal_chats(&app, &me).await?;
    }
    Ok(Json(protocol::Provider { id: provider, name: name.into(), set: false, base_url: None }))
}

/// Running codezal agents keep the key they started with; they are started again with the new one.
async fn reload_codezal_chats(app: &App, me: &Person) -> Result<(), Failure> {
    for chat in app.hub.engine_chats(&me.id, "codezal").await? {
        if let Some(row) = app.hub.chat(&chat).await? {
            app.runners.reload(&row).await;
        }
    }
    Ok(())
}

/// The person's own notes, seen by all their bots.
async fn person_notes(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::Notes>, Failure> {
    Ok(Json(crate::notes::list(&app.hub.read, &me.id, crate::notes::Scope::Person).await?))
}

async fn bot_notes(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(bot): Path<String>,
) -> Result<Json<protocol::Notes>, Failure> {
    usable_bot(&app, &me, &bot, Use::Talk).await?;
    Ok(Json(crate::notes::list(&app.hub.read, &me.id, crate::notes::Scope::Bot(&bot)).await?))
}

async fn new_person_note(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    b: Body<protocol::NewNote>,
) -> Result<Json<protocol::Note>, Failure> {
    let new = body(b)?;
    add_note(&app, &me, crate::notes::Scope::Person, new).await
}

async fn new_bot_note(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(bot): Path<String>,
    b: Body<protocol::NewNote>,
) -> Result<Json<protocol::Note>, Failure> {
    let new = body(b)?;
    usable_bot(&app, &me, &bot, Use::Talk).await?;
    add_note(&app, &me, crate::notes::Scope::Bot(&bot), new).await
}

async fn add_note(app: &App, me: &Person, scope: crate::notes::Scope<'_>, new: protocol::NewNote) -> Result<Json<protocol::Note>, Failure> {
    let (mut note, created) = crate::notes::create(&app.hub, &me.id, scope, &new.text, new.essential, "person", None).await?;
    app.memory_work.notes_changed();
    // The same text was saved already, searchable: the person now wants it always given.
    if !created && new.essential && !note.essential {
        note = crate::notes::update(&app.hub, &note.id, None, Some(true), "person", None).await?;
    }
    if note.essential {
        crate::notes::restart_agents(app, &me.id, note.bot.as_deref()).await?;
    }
    Ok(Json(note))
}

/// A note of the person's, or not found.
async fn own_note(app: &App, me: &Person, id: &str) -> Result<protocol::Note, Failure> {
    match crate::notes::get(&app.hub.read, id).await? {
        Some((owner, note)) if owner == me.id => Ok(note),
        _ => Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchNote.into())),
    }
}

async fn list_tasks(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::Tasks>, Failure> {
    Ok(Json(protocol::Tasks { tasks: crate::tasks::list(&app, &me.id).await? }))
}

async fn new_task(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    b: Body<protocol::NewTask>,
) -> Result<Json<protocol::Task>, Failure> {
    let new = body(b)?;
    Ok(Json(crate::tasks::create(&app, &me.id, &new, None, true).await?))
}

/// One of the person's tasks, or not found.
async fn own_task(app: &App, me: &Person, id: &str) -> Result<protocol::Task, Failure> {
    crate::tasks::get(app, &me.id, id).await?.ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchTask.into()))
}

async fn edit_task(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    b: Body<protocol::EditTask>,
) -> Result<Json<protocol::Task>, Failure> {
    let change = body(b)?;
    let task = own_task(&app, &me, &id).await?;
    Ok(Json(crate::tasks::edit(&app, &me.id, &task.id, &change, true).await?))
}

async fn delete_task(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    let task = own_task(&app, &me, &id).await?;
    crate::tasks::delete(&app, &me.id, &task.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn comment_task(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    b: Body<protocol::NewTaskComment>,
) -> Result<Json<protocol::Task>, Failure> {
    let new = body(b)?;
    let task = own_task(&app, &me, &id).await?;
    Ok(Json(crate::tasks::comment(&app, &me.id, &task.id, &new.text, None).await?))
}

async fn edit_note(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    b: Body<protocol::EditNote>,
) -> Result<Json<protocol::Note>, Failure> {
    let edit = body(b)?;
    let before = own_note(&app, &me, &id).await?;
    let note = crate::notes::update(&app.hub, &id, edit.text.as_deref(), edit.essential, "person", None).await?;
    app.memory_work.notes_changed();
    if before.essential || note.essential {
        crate::notes::restart_agents(&app, &me.id, note.bot.as_deref()).await?;
    }
    Ok(Json(note))
}

async fn forget_note(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    own_note(&app, &me, &id).await?;
    if let Some(note) = crate::notes::delete(&app.hub, &id, "person").await?
        && note.essential
    {
        crate::notes::restart_agents(&app, &me.id, note.bot.as_deref()).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn own_routine(app: &App, me: &Person, id: &str) -> Result<protocol::Routine, Failure> {
    match crate::routines::get(app, id).await? {
        Some((owner, r)) if owner == me.id => Ok(r),
        _ => Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchRoutine.into())),
    }
}

async fn list_routines(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<Vec<protocol::Routine>>, Failure> {
    Ok(Json(crate::routines::list(&app, &me.id).await?))
}

async fn new_routine(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(bot): Path<String>,
    b: Body<protocol::NewRoutine>,
) -> Result<Json<protocol::Routine>, Failure> {
    let new = body(b)?;
    let bot = own_bot(&app, &me, &bot).await?;
    let made = crate::routines::create(&app, &me.id, &bot, &new).await?;
    crate::access_log::routine(&app, Some(&who_is(&me)), &made, None, false).await;
    Ok(Json(made))
}

async fn edit_routine(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    b: Body<protocol::EditRoutine>,
) -> Result<Json<protocol::Routine>, Failure> {
    let change = body(b)?;
    let routine = own_routine(&app, &me, &id).await?;
    let before = routine.clone();
    let changed = crate::routines::edit(&app, &me.id, routine, &change).await?;
    crate::access_log::routine(&app, Some(&who_is(&me)), &changed, Some(&before), false).await;
    Ok(Json(changed))
}

async fn delete_routine(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    crate::routines::delete(&app, &me.id, &id).await?;
    crate::access_log::routine(&app, Some(&who_is(&me)), &routine, None, true).await;
    Ok(StatusCode::NO_CONTENT)
}

/// A copy of the routine, off, to change into a new one.
async fn copy_routine(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::Routine>, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    let copy = crate::routine_copy::copy(&app, &me.id, &routine, None).await?;
    crate::access_log::routine(&app, Some(&who_is(&me)), &copy, None, false).await;
    Ok(Json(copy))
}

/// The body is optional: an empty one runs with the routine's own values.
async fn run_routine(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Result<Json<protocol::RoutineRun>, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    let ask: protocol::RunRoutine = if body.iter().all(u8::is_ascii_whitespace) {
        Default::default()
    } else if body.trim_ascii_start().first() == Some(&b'{') {
        serde_json::from_slice(&body).map_err(|e| bad(Text::with(Key::RoutineRunBody, [("why", e.to_string())])))?
    } else {
        // Plain words are what the run is given, as a script that has text at hand sends it.
        protocol::RunRoutine { given: Some(String::from_utf8_lossy(&body).into_owned()), ..Default::default() }
    };
    Ok(Json(crate::routines::run_now(&app, &me.id, &routine, &ask.inputs, ask.given.as_deref()).await?))
}

async fn routine_versions(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
) -> Result<Json<protocol::RoutineVersions>, Failure> {
    own_routine(&app, &me, &id).await?;
    Ok(Json(protocol::RoutineVersions { versions: crate::routines::versions(&app, &id).await? }))
}

async fn routine_trials(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
) -> Result<Json<protocol::RoutineTrials>, Failure> {
    own_routine(&app, &me, &id).await?;
    Ok(Json(protocol::RoutineTrials { trials: crate::routine_trials::trials(&app, &id).await? }))
}

/// Starts a rehearsal of the routine, or advice on it; the answer comes in the trial's chat and its row.
async fn start_routine_trial(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    Json(body): Json<protocol::StartTrial>,
) -> Result<Json<protocol::RoutineTrial>, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    Ok(Json(crate::routine_trials::start_trial(&app, &me.id, &routine, &body).await?))
}

/// The answer to the routine's run that waits at a wait or approval step.
async fn answer_routine(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    Json(body): Json<protocol::AnswerRun>,
) -> Result<StatusCode, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    match body.change.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        Some(change) => crate::routines::ask_change(&app, &routine, change).await?,
        None => crate::routines::answer(&app, &routine, body.yes).await?,
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn routine_feed(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::RoutineFeed>, Failure> {
    Ok(Json(crate::routine_feed::get(&app, &me.id).await?))
}

async fn new_routine_feed(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::RoutineFeed>, Failure> {
    Ok(Json(crate::routine_feed::renew(&app, &me.id).await?))
}

async fn drop_routine_feed(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::RoutineFeed>, Failure> {
    crate::routine_feed::drop(&app, &me.id).await?;
    Ok(Json(protocol::RoutineFeed::default()))
}

async fn routine_feed_file(State(app): State<AppState>, Path(file): Path<String>) -> Result<axum::response::Response, Failure> {
    let gone = || Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchRoutine.into());
    let token = file.strip_suffix(".ics").ok_or_else(gone)?;
    let person = crate::routine_feed::person_of(&app, token).await?.ok_or_else(gone)?;
    let name = Text::from(Key::RoutineFeedName).render(app.locale_of(&person));
    let body = crate::routine_feed::calendar(&app, &person, crate::now_ms(), &name).await?;
    Ok(([(axum::http::header::CONTENT_TYPE, "text/calendar; charset=utf-8"), (axum::http::header::CACHE_CONTROL, "no-store")], body).into_response())
}

async fn new_routine_webhook(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
) -> Result<Json<protocol::Routine>, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    Ok(Json(crate::routines::set_webhook(&app, &me.id, routine).await?))
}

async fn drop_routine_webhook(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
) -> Result<Json<protocol::Routine>, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    Ok(Json(crate::routines::clear_webhook(&app, &me.id, routine).await?))
}

/// A run started from outside: the token is checked before the body is read, and the body (plain words, at most
/// [`crate::routines::GIVEN_MAX`] characters) goes to the run as data.
/// The deliveries of routine webhooks seen lately, so one a sender sends again runs once.
static HOOK_DELIVERIES: std::sync::LazyLock<crate::hook_signature::Seen> = std::sync::LazyLock::new(Default::default);

async fn routine_hook(
    State(app): State<AppState>,
    Path((id, token)): Path<(String, String)>,
    headers: axum::http::HeaderMap,
    body: axum::body::Body,
) -> Result<axum::response::Response, Failure> {
    let gone = || Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchRoutine.into());
    let Some((owner, routine)) = crate::routines::get(&app, &id).await? else { return Err(gone()) };
    let Some(kept) = routine.webhook.as_deref() else { return Err(gone()) };
    if !same(kept.as_bytes(), token.as_bytes()) {
        return Err(gone());
    }
    // From outside a routine runs only when it would run at its time: switched on, of a bot not archived, and of a
    // person still on the server.
    let removed: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM people WHERE id = ? AND removed_at IS NOT NULL)")
        .bind(&owner)
        .fetch_one(&app.hub.read)
        .await
        .map_err(anyhow::Error::from)?;
    if removed {
        return Err(gone());
    }
    if !routine.enabled {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::RoutineOff.into()));
    }
    if matches!(app.hub.bot(&routine.bot).await?, Some((_, b)) if b.archived == Some(true)) {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::BotArchived.into()));
    }
    let limit = crate::routines::GIVEN_MAX * 4;
    let bytes = axum::body::to_bytes(body, limit)
        .await
        .map_err(|_| Failure(StatusCode::PAYLOAD_TOO_LARGE, ErrorCode::BadRequest, Text::with(Key::HookTooLong, [("max", crate::routines::GIVEN_MAX.to_string())])))?;
    if let Some(secret) = routine.settings.hook_secret.as_deref()
        && !crate::hook_signature::holds(secret, &headers, &bytes, crate::now_ms() / 1000)
    {
        return Err(Failure(StatusCode::UNAUTHORIZED, ErrorCode::Unauthorized, Key::HookSignature.into()));
    }
    // GitHub's first call to a new address only checks it is there; it starts nothing.
    if headers.get("x-github-event").is_some_and(|e| e == "ping") {
        return Ok((StatusCode::OK, Json(serde_json::json!({ "pong": true }))).into_response());
    }
    let given = crate::routines::given_cut(&String::from_utf8_lossy(&bytes));
    // A run that waits for a call takes one its step's filter passes, before the routine's own filter is asked.
    let event = crate::hook_signature::event_header(&headers);
    if let Some(run) = crate::routine_wait_events::take_hook(&app, &routine.id, &bytes, event.as_deref(), &given).await {
        return Ok((StatusCode::ACCEPTED, Json(serde_json::json!({ "run": run }))).into_response());
    }
    // A call the routine's filter turns away is answered, so its sender does not send it again, and runs nothing.
    if let Some(filter) = routine.settings.hook_filter.as_deref()
        && !crate::routine_filter::passes(filter, |field| crate::hook_signature::call_values(&bytes, event.as_deref(), field))
    {
        return Ok((StatusCode::OK, Json(serde_json::json!({ "filtered": true }))).into_response());
    }
    // A delivery sent again (the sender did not hear the first answer) is answered as taken, and not run twice.
    if let Some(delivery) = crate::hook_signature::delivery(&headers, &bytes)
        && !HOOK_DELIVERIES.first(&routine.id, &delivery, crate::now_ms())
    {
        return Ok((StatusCode::OK, Json(serde_json::json!({ "repeated": true }))).into_response());
    }
    if routine.settings.hook_post {
        return match crate::routine_hook_post::post(&app, &routine, &given).await {
            Ok(run) => Ok((StatusCode::ACCEPTED, Json(run)).into_response()),
            Err(e) => Err(e.into()),
        };
    }
    match crate::routines::run_from_hook(&app, &owner, &routine, given).await {
        Ok(Some(run)) => Ok((StatusCode::ACCEPTED, Json(run)).into_response()),
        Ok(None) => Ok((StatusCode::ACCEPTED, Json(serde_json::json!({ "queued": true }))).into_response()),
        Err(crate::notes::Error::Refused(why)) => Err(Failure(StatusCode::TOO_MANY_REQUESTS, ErrorCode::Busy, why)),
        Err(e) => Err(e.into()),
    }
}

async fn retry_routine_run(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path((id, run)): Path<(String, String)>,
) -> Result<Json<protocol::RoutineRun>, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    match crate::routines::retry(&app, &routine, &run).await {
        Ok(run) => Ok(Json(run)),
        Err(crate::notes::Error::Refused(why)) => Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, why)),
        Err(e) => Err(e.into()),
    }
}

async fn routine_runs(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
) -> Result<Json<protocol::RoutineRuns>, Failure> {
    own_routine(&app, &me, &id).await?;
    Ok(Json(protocol::RoutineRuns { runs: crate::routines::runs(&app, &id, 50).await? }))
}

async fn routine_health(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
) -> Result<Json<protocol::RoutineHealth>, Failure> {
    own_routine(&app, &me, &id).await?;
    Ok(Json(crate::routines::health(&app, &id).await?))
}

/// Hides or mends one of a routine's findings; the routine's health after it.
async fn act_on_finding(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    Json(action): Json<protocol::FindingAction>,
) -> Result<Json<protocol::RoutineHealth>, Failure> {
    let routine = own_routine(&app, &me, &id).await?;
    crate::routine_health::act(&app, &me.id, routine, &action).await?;
    Ok(Json(crate::routines::health(&app, &id).await?))
}

/// The person's routines whose runs need a look.
async fn routines_health(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::RoutinesHealth>, Failure> {
    Ok(Json(crate::routine_health::of_owner(&app, &me.id).await?))
}

async fn own_meeting(app: &App, me: &Person, id: &str) -> Result<protocol::Meeting, Failure> {
    crate::meetings::get(app, &me.id, id).await?.ok_or(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchMeeting.into()))
}

/// `GET /api/meetings`: the person's meetings, the latest first, without their transcripts.
async fn list_meetings(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::Meetings>, Failure> {
    Ok(Json(protocol::Meetings { meetings: crate::meetings::list(&app, &me.id).await? }))
}

/// `POST /api/meetings`: saves the meeting and has its bot write the minutes.
async fn new_meeting(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<protocol::NewMeeting>) -> Result<Json<protocol::Meeting>, Failure> {
    let new = body(b)?;
    Ok(Json(crate::meetings::create(&app, &me.id, &new).await?))
}

async fn get_meeting(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::Meeting>, Failure> {
    Ok(Json(own_meeting(&app, &me, &id).await?))
}

async fn delete_meeting(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    if crate::meetings::remove(&app, &me.id, &id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchMeeting.into()))
    }
}

/// `POST /api/meetings/{id}/minutes`: has the bot write the minutes again.
async fn rewrite_meeting(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::Meeting>, Failure> {
    own_meeting(&app, &me, &id).await?;
    Ok(Json(crate::meetings::rewrite(&app, &me.id, &id).await?))
}

/// `POST /api/meetings/{id}/tasks`: puts action items of the minutes on the person's board.
async fn meeting_tasks(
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
async fn bot_followups(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(bot): Path<String>,
) -> Result<Json<protocol::FollowUps>, Failure> {
    own_bot(&app, &me, &bot).await?;
    Ok(Json(protocol::FollowUps { follow_ups: crate::followups::list(&app, &me.id, &bot).await? }))
}

/// `DELETE /api/followups/{id}`: the person drops an open follow-up of their own.
async fn drop_followup(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    if crate::followups::drop_one(&app, &me.id, None, &id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchFollowup.into()))
    }
}

/// `GET /api/chats/{chat}/threads`: the threads the person's bot opened from the chat.
async fn chat_threads(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(chat): Path<String>) -> Result<Json<protocol::Threads>, Failure> {
    visible_chat(&app, &me, &chat).await?;
    Ok(Json(protocol::Threads { threads: crate::threads::of_chat(&app, &chat).await? }))
}

/// `POST /api/threads/{id}/stop`: the person stops a thread that works; it ends as stopped and reports nothing.
async fn stop_thread(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    if crate::threads::stop(&app, &me.id, &id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchThread.into()))
    }
}

/// `GET /api/bots/{bot}/tables`: the tables the person's bot keeps its data in.
async fn bot_tables(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<protocol::BotTables>, Failure> {
    own_bot(&app, &me, &bot).await?;
    Ok(Json(protocol::BotTables { tables: crate::tables::list(&app, &me.id, &bot).await? }))
}

/// `DELETE /api/tables/{id}`: the person drops a table with its rows; a bot cannot. Tiles that read it show nothing.
async fn delete_table(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    if crate::tables::delete(&app, &me.id, &id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchTable.into()))
    }
}

/// `GET /api/today?since=<unix ms>`: the person's day from the time the app gives, its own midnight. Without one,
/// the last day.
async fn today(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    axum::extract::Query(query): axum::extract::Query<TodayQuery>,
) -> Result<Json<protocol::Today>, Failure> {
    let since = query.since.unwrap_or_else(|| crate::now_ms() - 24 * 3600 * 1000);
    let mut day = crate::today::of(&app, &caller.person.id, since, query.tz.as_deref()).await?;
    day.second = crate::second_yes::waiting_for(&app, &caller.person.id, caller.role).await?;
    if is_manager(&caller) {
        day.arrivals = crate::today_ideas::arrivals(&app, &caller.person.id, crate::now_ms()).await?;
    }
    Ok(Json(day))
}

async fn decline_routine_idea(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    Json(no): Json<protocol::DeclineRoutineIdea>,
) -> Result<StatusCode, Failure> {
    crate::today_ideas::decline(&app, &caller.person.id, &no.bot, &no.text).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) fn is_manager(caller: &Caller) -> bool {
    matches!(caller.role, protocol::account::Role::Owner | protocol::account::Role::Admin)
}

#[derive(serde::Deserialize)]
struct SearchQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    limit: Option<i64>,
}

/// The most hits one search sends back.
const SEARCH_MAX: i64 = 50;

/// The most files a search gives besides its messages.
const FILE_HITS: usize = 5;

async fn search_messages(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    axum::extract::Query(q): axum::extract::Query<SearchQuery>,
) -> Result<Json<protocol::MessageHits>, Failure> {
    let limit = q.limit.unwrap_or(20).clamp(1, SEARCH_MAX);
    let mut hits = crate::search::for_person(&app.hub.read, &q.q, &caller.person.id, limit).await?;
    // Files sent in the chats, by name: a file is often remembered by its name rather than by what was said with it.
    // Files by name are an extra: when they cannot be read, the messages found still come back.
    match crate::search::files_for_person(&app.hub.read, &q.q, &caller.person.id, (limit as usize).min(FILE_HITS)).await {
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

#[derive(serde::Deserialize)]
struct UsageQuery {
    #[serde(default)]
    days: Option<u32>,
    #[serde(default)]
    bot: Option<String>,
}

/// The owner and the admins see the whole server; anyone else the turns that worked for them.
async fn usage_report(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    axum::extract::Query(q): axum::extract::Query<UsageQuery>,
) -> Result<Json<protocol::UsageReport>, Failure> {
    let days = q.days.unwrap_or(30);
    if !crate::usage::REPORT_DAYS.contains(&days) {
        return Err(bad(Key::UsageDays));
    }
    let bot = q.bot.as_deref().filter(|b| !b.is_empty());
    Ok(Json(crate::usage::report(&app, &caller.person.id, is_manager(&caller), days, bot).await?))
}

/// The same days' turns as CSV, a line for each day, bot, routine and model; private like the report.
async fn usage_csv(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    axum::extract::Query(q): axum::extract::Query<UsageQuery>,
) -> Result<axum::response::Response, Failure> {
    use axum::response::IntoResponse;
    let days = q.days.unwrap_or(30);
    if !crate::usage::REPORT_DAYS.contains(&days) {
        return Err(bad(Key::UsageDays));
    }
    let (_, tz) = crate::usage::zone(&app).await?;
    let today = jiff::Timestamp::now().to_zoned_datetime(tz.clone()).date();
    let first = today.checked_sub(jiff::Span::new().days(i64::from(days.saturating_sub(1)))).unwrap_or(today);
    let since = first.to_zoned_datetime(tz.clone()).map(|z| z.timestamp().as_millisecond()).unwrap_or(0);
    let only = (!is_manager(&caller)).then_some(caller.person.id.as_str());
    let bot = q.bot.as_deref().filter(|b| !b.is_empty());
    let mut r = crate::usage_routines::csv(&app, only, bot, since, &tz).await?.into_response();
    r.headers_mut().insert(axum::http::header::CONTENT_TYPE, axum::http::HeaderValue::from_static("text/csv; charset=utf-8"));
    r.headers_mut().insert(axum::http::header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store"));
    Ok(r)
}

async fn server_settings(State(app): State<AppState>) -> Result<Json<protocol::ServerSettings>, Failure> {
    Ok(Json(crate::usage::settings(&app).await?))
}

async fn edit_server_settings(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    b: Body<protocol::EditServerSettings>,
) -> Result<Json<protocol::ServerSettings>, Failure> {
    let edit = body(b)?;
    if !is_manager(&caller) {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::SettingsManagersOnly.into()));
    }
    let fields = crate::access_log::fields_of(&edit);
    let saved = crate::usage::edit_settings(&app, edit).await?;
    crate::access_log::record(&app, Some(&who_is(&caller.person)), "settings.changed", "settings", None, &fields).await;
    Ok(Json(saved))
}

/// A bot's limits are for its owner, and for the server's owner and admins, who answer for what it spends.
async fn limited_bot(app: &App, caller: &Caller, bot: &str) -> Result<(), Failure> {
    match app.hub.bot(bot).await? {
        Some((owner, _)) if owner == caller.person.id || is_manager(caller) => Ok(()),
        _ => Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchBot.into())),
    }
}

async fn bot_limits(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, Path(bot): Path<String>) -> Result<Json<protocol::Limits>, Failure> {
    limited_bot(&app, &caller, &bot).await?;
    Ok(Json(crate::usage::of_bot(&app, &bot).await?))
}

async fn set_bot_limits(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(bot): Path<String>,
    b: Body<protocol::SetLimits>,
) -> Result<Json<protocol::Limits>, Failure> {
    let limits = body(b)?;
    limited_bot(&app, &caller, &bot).await?;
    Ok(Json(crate::usage::set_bot(&app, &bot, limits).await?))
}

/// Whether this server can run the browsers bots are given.
async fn browser_status(headers: HeaderMap) -> Json<protocol::BrowserStatus> {
    Json(crate::browser::status(locale_of(&headers)))
}

/// Whether this server can run the computers bots are given.
async fn computer_status(State(app): State<AppState>, headers: HeaderMap) -> Json<protocol::ComputerStatus> {
    let mut status = app.computers.status(locale_of(&headers)).await;
    status.sleep_minutes = crate::computer::sleep::minutes(&app).await;
    Json(status)
}

/// How long the computers of the desktop app's own server stay on unused; a manager's to change, as it holds for
/// every bot's computer.
async fn edit_computer(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    headers: HeaderMap,
    b: Body<protocol::EditComputerSettings>,
) -> Result<Json<protocol::ComputerStatus>, Failure> {
    let edit = body(b)?;
    if !is_manager(&caller) {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::SettingsManagersOnly.into()));
    }
    if !app.config.local {
        return Err(bad(Key::ComputerSleepLocalOnly));
    }
    if !crate::computer::sleep::allowed(edit.sleep_minutes) {
        return Err(bad(Key::ComputerSleepRange));
    }
    crate::computer::sleep::set(&app, edit.sleep_minutes).await?;
    Ok(computer_status(State(app), headers).await)
}

/// Removes the bot's computer together with the files in it; the owner's alone.
async fn reset_computer(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<StatusCode, Failure> {
    own_bot(&app, &me, &bot).await?;
    app.computers.remove(&app, &bot, true).await.map_err(|e| bad(Text::with(Key::ComputerResetFailed, [("why", e.to_string())])))?;
    Ok(StatusCode::NO_CONTENT)
}

/// A bot's Telegram link; only the bot's owner connects it, since the messages from there are theirs.
async fn telegram_link(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<Option<protocol::TelegramLink>>, Failure> {
    own_bot(&app, &me, &bot).await?;
    Ok(Json(crate::telegram::get(&app, &bot).await?))
}

async fn connect_telegram(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(bot): Path<String>,
    b: Body<protocol::ConnectTelegram>,
) -> Result<Json<protocol::TelegramLink>, Failure> {
    let given = body(b)?;
    let found = own_bot(&app, &me, &bot).await?;
    if found.archived == Some(true) {
        return Err(bad(Key::BotArchived));
    }
    Ok(Json(crate::telegram::connect(&app, &me, &bot, &given.token).await?))
}

async fn pair_telegram(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<protocol::TelegramLink>, Failure> {
    own_bot(&app, &me, &bot).await?;
    Ok(Json(crate::telegram::pair(&app, &bot).await?))
}

async fn disconnect_telegram(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<StatusCode, Failure> {
    own_bot(&app, &me, &bot).await?;
    crate::telegram::disconnect(&app, &bot).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A bot's Slack, Discord or Teams link; like Telegram's, only the bot's owner connects it.
async fn chat_app_kind(kind: &str) -> Result<crate::chatapp::Kind, Failure> {
    crate::chatapp::Kind::parse(kind).ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Text::with(Key::ChatAppNotLinked, [("app", kind.to_owned())])))
}

async fn chat_app_link(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path((bot, kind)): Path<(String, String)>) -> Result<Json<Option<protocol::ChatAppLink>>, Failure> {
    let kind = chat_app_kind(&kind).await?;
    own_bot(&app, &me, &bot).await?;
    Ok(Json(crate::chatapp::get(&app, &bot, kind).await?))
}

async fn connect_chat_app(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path((bot, kind)): Path<(String, String)>,
    b: Body<protocol::ConnectChatApp>,
) -> Result<Json<protocol::ChatAppLink>, Failure> {
    let kind = chat_app_kind(&kind).await?;
    let given = body(b)?;
    let found = own_bot(&app, &me, &bot).await?;
    if found.archived == Some(true) {
        return Err(bad(Key::BotArchived));
    }
    Ok(Json(crate::chatapp::connect(&app, &me, &bot, kind, &given).await?))
}

async fn pair_chat_app(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path((bot, kind)): Path<(String, String)>) -> Result<Json<protocol::ChatAppLink>, Failure> {
    let kind = chat_app_kind(&kind).await?;
    own_bot(&app, &me, &bot).await?;
    Ok(Json(crate::chatapp::pair(&app, &bot, kind).await?))
}

async fn disconnect_chat_app(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path((bot, kind)): Path<(String, String)>) -> Result<StatusCode, Failure> {
    let kind = chat_app_kind(&kind).await?;
    own_bot(&app, &me, &bot).await?;
    crate::chatapp::disconnect(&app, &bot, kind).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A person sees their own limit; the owner and the admins see and set everyone's.
async fn person_limits(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, Path(person): Path<String>) -> Result<Json<protocol::Limits>, Failure> {
    if person != caller.person.id && !is_manager(&caller) {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::SettingsManagersOnly.into()));
    }
    Ok(Json(crate::usage::of_person(&app, &person).await?))
}

async fn set_person_limits(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(person): Path<String>,
    b: Body<protocol::SetLimits>,
) -> Result<Json<protocol::Limits>, Failure> {
    let limits = body(b)?;
    if !is_manager(&caller) {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::SettingsManagersOnly.into()));
    }
    let fields = crate::access_log::fields_of(&limits);
    let saved = crate::usage::set_person(&app, &person, limits).await?;
    let name = app.hub.person(&person).await.ok().flatten().map(|p| p.name);
    crate::access_log::record(&app, Some(&who_is(&caller.person)), "person.limits", &person, name.as_deref(), &fields).await;
    Ok(Json(saved))
}

#[derive(serde::Deserialize)]
struct TodayQuery {
    #[serde(default)]
    since: Option<i64>,
    /// The person's time zone, so the rhythm of what they send by hand is read on their clock.
    #[serde(default)]
    tz: Option<String>,
}

async fn bot_shares(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<protocol::BotShares>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    Ok(Json(protocol::BotShares { shares: bot.shares }))
}

/// Shares the bot with people of the server, or with everyone; the list replaces the one before.
async fn set_bot_shares(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(bot): Path<String>,
    b: Body<protocol::BotShares>,
) -> Result<Json<protocol::Bot>, Failure> {
    let given = body(b)?;
    own_bot(&app, &me, &bot).await?;
    let people = crate::access::people(&app).await?;
    let mut shares: Vec<(String, protocol::ShareLevel)> = vec![];
    for share in given.shares {
        if share.level == protocol::ShareLevel::Unknown {
            return Err(bad(Key::ShareKind));
        }
        let person = match share.person {
            None => "*".to_owned(),
            Some(p) if p == me.id => return Err(bad(Key::BotYours)),
            Some(p) if people.iter().any(|x| x.id == p) => p,
            Some(_) => return Err(bad(Key::NoSuchPersonHere)),
        };
        match shares.iter_mut().find(|(p, _)| *p == person) {
            Some(s) => s.1 = s.1.max_level(share.level),
            None => shares.push((person, share.level)),
        }
    }
    let updated = app.hub.set_shares(&bot, &shares).await?;
    let fields: Vec<String> = shares.iter().map(|(p, level)| format!("{}:{}", if p == "*" { "everyone" } else { p }, serde_json::to_value(level).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default())).collect();
    crate::access_log::record(&app, Some(&who_is(&me)), "bot.sharing", &bot, Some(&updated.name), &fields).await;
    Ok(Json(updated))
}

pub(crate) fn who_is(me: &Person) -> protocol::Person {
    protocol::Person { id: me.id.clone(), name: me.name.clone() }
}

/// The record of changes to who may do what, for the server's managers.
async fn access_log(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, axum::extract::Query(q): axum::extract::Query<BeforeQuery>) -> Result<Json<protocol::AccessChanges>, Failure> {
    if !is_manager(&caller) {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::SettingsManagersOnly.into()));
    }
    Ok(Json(crate::access_log::list(&app, q.before).await?))
}

#[derive(serde::Deserialize)]
struct BeforeQuery {
    #[serde(default)]
    before: Option<i64>,
}

async fn list_people(State(app): State<AppState>) -> Result<Json<Vec<protocol::PersonInfo>>, Failure> {
    Ok(Json(crate::access::people(&app).await?))
}

async fn new_pair_code(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<protocol::account::PairCode>, Failure> {
    Ok(Json(crate::access::pair_code(&app, &caller).await?))
}

async fn pair(State(app): State<AppState>, b: Body<protocol::PairDevice>) -> Result<Json<protocol::DeviceToken>, Failure> {
    Ok(Json(crate::access::pair(&app, &body(b)?).await?))
}

async fn ticket(State(app): State<AppState>, b: Body<protocol::TicketDevice>) -> Result<Json<protocol::DeviceToken>, Failure> {
    Ok(Json(crate::access::exchange(&app, &body(b)?).await?))
}

async fn list_sessions(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<protocol::ServerSessions>, Failure> {
    Ok(Json(protocol::ServerSessions { sessions: crate::access::sessions(&app, &caller).await? }))
}

async fn end_session(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, Path(session): Path<String>) -> Result<StatusCode, Failure> {
    crate::access::end_session(&app, &caller, &session).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn link_status(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<protocol::LinkStatus>, Failure> {
    if caller.role != protocol::account::Role::Owner {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::OwnerOnlyLinkView.into()));
    }
    Ok(Json(crate::access::status(&app).await))
}

async fn link(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, b: Body<protocol::LinkAccount>) -> Result<Json<protocol::LinkStatus>, Failure> {
    Ok(Json(crate::access::link(&app, &caller, &body(b)?).await?))
}

async fn unlink(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>) -> Result<StatusCode, Failure> {
    crate::access::unlink(&app, &caller).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_invites(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<protocol::account::HostInvites>, Failure> {
    Ok(Json(crate::hosted::invites(&app, &caller).await?))
}

/// The invite's mail comes in the language the person who sends it reads the app in.
async fn new_invite(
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

async fn revoke_invite(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, Path(invite): Path<String>) -> Result<StatusCode, Failure> {
    crate::hosted::revoke_invite(&app, &caller, &invite).await?;
    crate::access_log::record(&app, Some(&who_is(&caller.person)), "invite.revoked", &invite, None, &[]).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn set_member_role(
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

async fn remove_member(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, Path(person): Path<String>) -> Result<StatusCode, Failure> {
    let name = app.hub.person(&person).await.ok().flatten().map(|p| p.name);
    crate::hosted::remove(&app, &caller, &person).await?;
    crate::access_log::record(&app, Some(&who_is(&caller.person)), "person.removed", &person, name.as_deref(), &[]).await;
    Ok(StatusCode::NO_CONTENT)
}

// ---- Connections and the vault --------------------------------------------------------------------------------

async fn list_connections(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    headers: HeaderMap,
) -> Result<Json<protocol::Connections>, Failure> {
    Ok(Json(crate::connections::list(&app, &me, locale_of(&headers)).await?))
}

async fn new_connection(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    b: Body<protocol::NewConnection>,
) -> Result<Json<protocol::Connection>, Failure> {
    let made = crate::connections::create(&app, &me, body(b)?).await?;
    crate::access_log::record(&app, Some(&who_is(&me)), "connection.added", &made.id, Some(&made.name), &[]).await;
    Ok(Json(made))
}

async fn edit_connection(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    b: Body<protocol::EditConnection>,
) -> Result<Json<protocol::Connection>, Failure> {
    Ok(Json(crate::connections::edit(&app, &me, &id, body(b)?).await?))
}

async fn delete_connection(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    crate::connections::delete(&app, &me, &id).await?;
    crate::access_log::record(&app, Some(&who_is(&me)), "connection.deleted", &id, None, &[]).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn refresh_connection(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::Connection>, Failure> {
    Ok(Json(crate::connections::refresh(&app, &me, &id).await?))
}

async fn connection_sign_in(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::SignInUrl>, Failure> {
    Ok(Json(crate::connections::sign_in(&app, &me, &id).await?))
}

async fn connection_sign_out(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::Connection>, Failure> {
    Ok(Json(crate::connections::sign_out(&app, &me, &id).await?))
}

async fn connection_callback(
    State(app): State<AppState>,
    axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>,
) -> Response {
    let outcome = crate::connections::finish_sign_in(&app, &query).await;
    let status = if outcome.is_ok() { StatusCode::OK } else { StatusCode::BAD_REQUEST };
    let page = crate::sign_in_page::render(&outcome);
    let mut response = (status, axum::response::Html(page)).into_response();
    // The page holds nothing to keep, and no other page may frame it.
    response.headers_mut().insert(header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store"));
    response.headers_mut().insert("content-security-policy", axum::http::HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'"));
    response.headers_mut().insert("referrer-policy", axum::http::HeaderValue::from_static("no-referrer"));
    response
}

async fn vault_keys(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::VaultKeys>, Failure> {
    Ok(Json(crate::vault::list(&app, &me).await?))
}

async fn new_vault_key(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<protocol::NewVaultKey>) -> Result<Json<protocol::VaultKey>, Failure> {
    Ok(Json(crate::vault::add(&app, &me, body(b)?).await?))
}

async fn vault_logins(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::VaultLogins>, Failure> {
    Ok(Json(crate::vault_logins::list(&app, &me).await?))
}

async fn new_vault_login(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<protocol::NewVaultLogin>) -> Result<Json<protocol::VaultLogin>, Failure> {
    Ok(Json(crate::vault_logins::add(&app, &me, body(b)?).await?))
}

async fn vault_contacts(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::ContactList>, Failure> {
    Ok(Json(crate::contact_details::list(&app, &me).await?))
}

async fn save_vault_contact(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<protocol::NewContactDetails>) -> Result<Json<protocol::ContactDetails>, Failure> {
    Ok(Json(crate::contact_details::save(&app, &me, body(b)?).await?))
}

async fn vault_apis(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::ApiDocumentList>, Failure> {
    Ok(Json(crate::api_documents::list(&app, &me).await?))
}

async fn save_vault_api(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<protocol::NewApiDocument>) -> Result<Json<protocol::ApiDocument>, Failure> {
    Ok(Json(crate::api_documents::save(&app, &me, body(b)?).await?))
}

async fn refresh_vault_api(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::ApiDocument>, Failure> {
    Ok(Json(crate::api_documents::refresh(&app, &me, &id).await?))
}

async fn delete_vault_api(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    crate::api_documents::delete(&app, &me, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn vault_cards(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::PaymentCardList>, Failure> {
    Ok(Json(crate::payment_cards::list(&app, &me).await?))
}

async fn save_vault_card(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<protocol::NewPaymentCard>) -> Result<Json<protocol::PaymentCard>, Failure> {
    Ok(Json(crate::payment_cards::save(&app, &me, body(b)?).await?))
}

async fn delete_vault_card(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    crate::payment_cards::delete(&app, &me, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_vault_contact(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    crate::contact_details::delete(&app, &me, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn import_vault_logins(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<protocol::VaultImport>) -> Result<Json<protocol::VaultImportResult>, Failure> {
    Ok(Json(crate::vault_import::run(&app, &me, body(b)?).await?))
}

async fn delete_vault_login(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    crate::vault_logins::delete(&app, &me, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_vault_key(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    crate::vault::delete(&app, &me, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn push_list(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<protocol::PushDevices>, Failure> {
    Ok(Json(crate::push::list(&app, &caller).await?))
}

async fn push_register(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, b: Body<protocol::PushRegister>) -> Result<Json<protocol::PushDevice>, Failure> {
    Ok(Json(crate::push::register(&app, &caller, body(b)?).await?))
}

async fn push_level(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(device): Path<String>,
    b: Body<protocol::EditPushDevice>,
) -> Result<StatusCode, Failure> {
    crate::push::set_level(&app, &caller, &device, body(b)?.level).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn push_remove(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, Path(device): Path<String>) -> Result<StatusCode, Failure> {
    crate::push::remove(&app, &caller, &device).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /api/push/mutes/{bot}` with a `PushMute` (`until` in ms), or no body to mute for good.
async fn push_mute(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(bot): Path<String>,
    b: Option<Json<protocol::PushMute>>,
) -> Result<StatusCode, Failure> {
    let until = b.and_then(|Json(m)| m.until);
    crate::push::mute(&app, &caller, &bot, Some(until)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn push_unmute(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, Path(bot): Path<String>) -> Result<StatusCode, Failure> {
    crate::push::mute(&app, &caller, &bot, None).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn push_test(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>) -> Result<Json<serde_json::Value>, Failure> {
    let sent = crate::push::test(&app, &caller).await?;
    Ok(Json(serde_json::json!({ "sent": sent })))
}

async fn start_activity(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(chat): Path<String>,
    b: Body<protocol::ActivityStart>,
) -> Result<Json<protocol::ActivityStarted>, Failure> {
    Ok(Json(crate::push::start_activity(&app, &caller, &chat, body(b)?).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_names_drop_the_port() {
        assert_eq!(host_name("127.0.0.1:7420"), "127.0.0.1");
        assert_eq!(host_name("[::1]:7420"), "[::1]");
        assert_eq!(host_name("localhost"), "localhost");
    }

    #[test]
    fn keys_compare_whole() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"ab"));
    }
}
