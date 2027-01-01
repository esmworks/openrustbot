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

mod bots;
mod chats;
mod connections;
mod messages;
mod notes;
mod people;
mod routines;
mod settings;
mod socket;
pub(crate) use bots::*;
pub(crate) use chats::*;
use connections::*;
pub(crate) use messages::*;
use notes::*;
pub(crate) use notes::own_task;
pub(crate) use people::*;
use routines::*;
pub(crate) use routines::own_routine;
use settings::*;
use socket::*;

pub(crate) type AppState = Arc<App>;

pub fn router(app: AppState) -> Router {
    let api = Router::new()
        .route("/api/state", get(state))
        .route("/api/chats/{chat}/messages", post(send_message))
        .route("/api/chats/{chat}/stop", post(stop))
        .route("/api/chats/{chat}/background/{work}/stop", post(stop_background))
        .route("/api/chats/{chat}/continue", post(continue_turn))
        .route("/api/chats/{chat}", axum::routing::patch(edit_chat).delete(delete_chat))
        .route("/api/chats/{chat}/fresh", post(start_chat_over))
        .route("/api/chats/{chat}/next", post(crate::next_message::post_next))
        .route("/api/group-chats", post(create_group_chat))
        .route("/api/chats/{chat}/members", axum::routing::put(set_group_members))
        .route("/api/chats/{chat}/connections", axum::routing::put(set_group_connections))
        .route("/api/chats/{chat}/brief", axum::routing::put(set_group_brief))
        .route("/api/chats/{chat}/routing", axum::routing::put(set_group_routing))
        .route("/api/chats/{chat}/together", axum::routing::put(set_together))
        .route("/api/chats/{chat}/typing", post(set_typing))
        .route("/api/chats/{chat}/read", axum::routing::put(set_read))
        .route("/api/chats/{chat}/pin", axum::routing::put(set_pin))
        .route("/api/messages/{message}", axum::routing::delete(delete_message))
        .route("/api/messages/{message}/reaction", axum::routing::put(set_reaction))
        .route("/api/messages/{message}/rewind", post(rewind))
        .route("/api/messages/{message}/now", post(send_now))
        .route("/api/messages/{message}/fork", post(fork))
        .route("/api/bots", post(create_bot))
        .route("/api/bots/{bot}", axum::routing::patch(update_bot).delete(crate::bot_delete::delete_route))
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
        .route("/api/bots/{bot}/picture", axum::routing::put(crate::bot_pictures::put))
        .route("/api/bot-pictures/draw", post(crate::bot_pictures::draw))
        .route("/api/bot-pictures/{hash}", get(crate::bot_pictures::get))
        .route("/api/media", get(crate::media_settings::get).patch(crate::media_settings::edit))
        .merge(crate::voice_settings::routes())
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
        .route("/api/routines/{routine}/alerts/close", post(close_alert))
        .route("/api/routines/{routine}/alerts/later", post(put_off_alert))
        .route("/api/routines/{routine}/findings", post(act_on_finding))
        .route("/api/routines/{routine}/versions", get(routine_versions))
        .route("/api/routines/{routine}/trials", get(routine_trials).post(start_routine_trial))
        .route("/api/routines/{routine}/waiting", post(answer_routine))
        .route("/api/routines/{routine}/webhook", post(new_routine_webhook).delete(drop_routine_webhook))
        .route("/api/routines/{routine}/whatsapp-recipients", get(crate::whatsapp::recipients::get).put(crate::whatsapp::recipients::put))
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
        .route("/api/loose-ends/{id}/done", post(crate::loose_ends::post_done))
        .route("/api/loose-ends/{id}/later", post(crate::loose_ends::post_later))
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
        .route("/api/connections/{connection}/signin/code", post(connection_code_begin).get(connection_code).delete(connection_code_end))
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
        .route("/api/import/transfer/file", axum::routing::put(crate::transfer_import::upload))
        .route("/api/import/transfer", get(crate::transfer_import::status).post(crate::transfer_import::start))
        .route("/api/push", get(push_list))
        .route("/api/push/device", axum::routing::put(push_register))
        .route("/api/push/devices/{device}", axum::routing::patch(push_level).delete(push_remove))
        .route("/api/push/mutes/{bot}", axum::routing::put(push_mute).delete(push_unmute))
        .route("/api/push/away", axum::routing::put(push_away))
        .route("/api/push/choices", axum::routing::put(push_choices))
        .route(PUSH_COMPUTER, post(push_computer))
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
        .route(crate::new_bot_skills::PATH, get(crate::new_bot_skills::list_route))
        .route(crate::new_bot_skills::ONE, axum::routing::put(crate::new_bot_skills::give_route).delete(crate::new_bot_skills::leave_route))
        .route(crate::skill_layers::PATH, get(crate::skill_layers::list_route))
        .route(crate::skill_layers::ONE, axum::routing::put(crate::skill_layers::put_route).delete(crate::skill_layers::delete_route))
        .route(crate::skill_layers::ON, post(crate::skill_layers::on_route))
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
        .route("/api/bots/{bot}/skill-history", get(crate::skill_history::list_route))
        .route("/api/bots/{bot}/skills/{name}/restore", post(crate::skill_history::restore_route))
        .route("/api/learned", get(crate::learned::route))
        .route("/api/bots/{bot}/skills/{name}", get(get_skill).put(put_skill).delete(delete_skill))
        .route("/api/files", post(upload_file))
        .route("/api/cards/{card}/answer", post(answer_card))
        .route("/api/cards/{card}/skip", post(skip_card))
        .route("/api/files/{file}", get(crate::file_download::download_file))
        .route("/api/files/{file}/cells", post(crate::sheet_edit::change_cells))
        .route("/api/pair", post(new_pair_code))
        .route("/api/sessions", get(list_sessions))
        .route("/api/sessions/{session}", axum::routing::delete(end_session))
        .route("/api/link", get(link_status).post(link).delete(unlink))
        .route("/api/account/invites", get(list_invites).post(new_invite))
        .route("/api/account/invites/{invite}", axum::routing::delete(revoke_invite))
        .route("/api/account/members/{person}", axum::routing::patch(set_member_role).delete(remove_member))
        .route(protocol::WS_PATH, get(ws))
        .merge(crate::password_managers::routes())
        .merge(crate::vault_access::routes())
        .merge(crate::bot_webhooks::routes())
        .merge(crate::person_goal::routes())
        .merge(crate::delegation::routes())
        .merge(crate::task_checks::routes())
        .merge(crate::task_worktrees::routes())
        .merge(crate::bot_admin::routes())
        .merge(crate::guests::routes())
        .merge(crate::templates::routes())
        .merge(crate::bot_links::routes())
        .merge(crate::bot_versions::routes())
        .merge(crate::instruction_suggestions::routes())
        .merge(crate::behaviour_cases::routes())
        .merge(crate::run_lessons::routes())
        .merge(crate::github_issues::routes())
        .merge(crate::local_events::routes())
        .merge(crate::fallback_chain::routes())
        .merge(crate::second_factor::routes())
        .merge(crate::db_seal::routes())
        .merge(crate::problems::routes())
        .merge(crate::ask_api::routes())
        .merge(crate::turn_skill::routes())
        .merge(crate::routine_pause::routes())
        .route_layer(middleware::from_fn_with_state(app.clone(), authenticate));
    Router::new()
        .route("/api/health", get(health))
        .route("/api/sessions/pair", post(pair))
        .route("/api/sessions/key", post(session_with_key))
        .route("/api/sessions/ticket", post(ticket))
        // Azure Bot Service calls this; the Bot Framework's signed token stands for the access key.
        .route("/api/teams/{bot}/messages", post(crate::teams::messages))
        // The token in the path stands for the access key, for one routine only.
        .route("/api/hooks/routines/{routine}/{token}", post(routine_hook))
        // The same for one address of a bot; see `bot_webhooks`.
        .route(crate::bot_webhooks::CALL_PATH, post(crate::bot_webhooks::called))
        .route(crate::github_issues::CALL_PATH, post(crate::github_issues::called))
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
        .merge(api.layer(crate::compress::layer()))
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
    // The new body is plain JSON: the old one's length and packing (`compress`) do not describe it.
    for (name, value) in response.headers() {
        if name != header::CONTENT_LENGTH && name != header::CONTENT_ENCODING {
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

pub(crate) fn locale_of(headers: &HeaderMap) -> Locale {
    headers.get(header::ACCEPT_LANGUAGE).and_then(|h| h.to_str().ok()).map(Locale::from_accept_language).unwrap_or_default()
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
    let caller = if let Some(via) = app.keys.via(given) {
        if let Err(refused) = crate::second_factor::key_opens(&app, via).await {
            return refused.into_response();
        }
        crate::access::owner(&app, via).await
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
    if app.hub.is_guest(&caller.person.id) {
        let path = req.extensions().get::<axum::extract::MatchedPath>().map(axum::extract::MatchedPath::as_str);
        if !crate::guests::may(req.method(), path, req.headers().contains_key(header::UPGRADE)) {
            return crate::guests::only_talks().into_response();
        }
    }
    // The language this device speaks: its notices are in it, and, as the device used last, what the server says to
    // the person outside a request (card buttons, bots). A computer's word that it is in use, in any app, is not use of
    // this one.
    if req.uri().path() != PUSH_COMPUTER
        && let Some(lang) = req.headers().get(header::ACCEPT_LANGUAGE).and_then(|h| h.to_str().ok())
    {
        crate::locales::heard(&app, &caller, lang);
    }
    req.extensions_mut().insert(caller.person.clone());
    req.extensions_mut().insert(caller);
    next.run(req).await
}

/// Where a desktop app says its computer is in use.
const PUSH_COMPUTER: &str = "/api/push/computer";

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
    // Without one the rest of the state still stands, and the next read tries again.
    // Nor is a guest given one: it would be a bot of their own.
    if app.config.assistants
        && !app.hub.is_guest(&me.id)
        && let Err(e) = crate::assistant::ensure(&app, &me).await
    {
        tracing::warn!(person = me.id, "cannot give a person their assistant: {e:#}");
    }
    Ok(Json(protocol::ServerState {
        bots: app.hub.bots(&me.id).await?,
        groups: app.hub.groups(&me.id).await?,
        chats: app.hub.chats(&me.id).await?,
        routines: crate::routines::list(&app, &me.id).await?,
        people: crate::guests::people_for(&app, &me.id).await?,
        places: app.hub.places(&me.id).await?,
        me,
        server_version: env!("CARGO_PKG_VERSION").into(),
    }))
}

pub(crate) fn is_admin(caller: &Caller) -> bool {
    matches!(caller.role, protocol::account::Role::Owner | protocol::account::Role::Admin)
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
