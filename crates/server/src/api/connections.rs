//! Connections: Telegram and other chat apps, sites the bots sign in to, and the vault.

use super::*;

/// A bot's Telegram link; only the bot's owner connects it, since the messages from there are theirs.
pub(super) async fn telegram_link(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<Option<protocol::TelegramLink>>, Failure> {
    own_bot(&app, &me, &bot).await?;
    Ok(Json(crate::telegram::get(&app, &bot).await?))
}

pub(super) async fn connect_telegram(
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

pub(super) async fn pair_telegram(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<protocol::TelegramLink>, Failure> {
    own_bot(&app, &me, &bot).await?;
    Ok(Json(crate::telegram::pair(&app, &bot).await?))
}

pub(super) async fn disconnect_telegram(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<StatusCode, Failure> {
    own_bot(&app, &me, &bot).await?;
    crate::telegram::disconnect(&app, &bot).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// A bot's Slack, Discord or Teams link; like Telegram's, only the bot's owner connects it.
pub(super) async fn chat_app_kind(kind: &str) -> Result<crate::chatapp::Kind, Failure> {
    crate::chatapp::Kind::parse(kind).ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Text::with(Key::ChatAppNotLinked, [("app", kind.to_owned())])))
}

pub(super) async fn chat_app_link(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path((bot, kind)): Path<(String, String)>) -> Result<Json<Option<protocol::ChatAppLink>>, Failure> {
    let kind = chat_app_kind(&kind).await?;
    own_bot(&app, &me, &bot).await?;
    Ok(Json(crate::chatapp::get(&app, &bot, kind).await?))
}

pub(super) async fn connect_chat_app(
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

pub(super) async fn pair_chat_app(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path((bot, kind)): Path<(String, String)>) -> Result<Json<protocol::ChatAppLink>, Failure> {
    let kind = chat_app_kind(&kind).await?;
    own_bot(&app, &me, &bot).await?;
    Ok(Json(crate::chatapp::pair(&app, &bot, kind).await?))
}

pub(super) async fn disconnect_chat_app(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path((bot, kind)): Path<(String, String)>) -> Result<StatusCode, Failure> {
    let kind = chat_app_kind(&kind).await?;
    own_bot(&app, &me, &bot).await?;
    crate::chatapp::disconnect(&app, &bot, kind).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn list_connections(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    headers: HeaderMap,
) -> Result<Json<protocol::Connections>, Failure> {
    Ok(Json(crate::connections::list(&app, &me, locale_of(&headers)).await?))
}

pub(super) async fn new_connection(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    b: Body<protocol::NewConnection>,
) -> Result<Json<protocol::Connection>, Failure> {
    let made = crate::connections::create(&app, &me, body(b)?).await?;
    crate::access_log::record(&app, Some(&who_is(&me)), "connection.added", &made.id, Some(&made.name), &[]).await;
    Ok(Json(made))
}

pub(super) async fn edit_connection(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    b: Body<protocol::EditConnection>,
) -> Result<Json<protocol::Connection>, Failure> {
    Ok(Json(crate::connections::edit(&app, &me, &id, body(b)?).await?))
}

pub(super) async fn delete_connection(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    crate::connections::delete(&app, &me, &id).await?;
    crate::access_log::record(&app, Some(&who_is(&me)), "connection.deleted", &id, None, &[]).await;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn refresh_connection(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::Connection>, Failure> {
    Ok(Json(crate::connections::refresh(&app, &me, &id).await?))
}

pub(super) async fn connection_sign_in(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::SignInUrl>, Failure> {
    Ok(Json(crate::connections::sign_in(&app, &me, &id).await?))
}

pub(super) async fn connection_code_begin(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> Result<Json<protocol::CodeSignIn>, Failure> {
    Ok(Json(crate::connections::sign_in_code::begin(&app, &me, &id, locale_of(&headers)).await?))
}

pub(super) async fn connection_code(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
) -> Result<Json<protocol::CodeSignIn>, Failure> {
    Ok(Json(crate::connections::sign_in_code::state(&app, &me, &id, locale_of(&headers)).await?))
}

pub(super) async fn connection_code_end(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    crate::connections::sign_in_code::end(&app, &me, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn connection_sign_out(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::Connection>, Failure> {
    Ok(Json(crate::connections::sign_out(&app, &me, &id).await?))
}

pub(super) async fn connection_callback(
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

pub(super) async fn vault_keys(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::VaultKeys>, Failure> {
    Ok(Json(crate::vault::list(&app, &me).await?))
}

pub(super) async fn new_vault_key(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<protocol::NewVaultKey>) -> Result<Json<protocol::VaultKey>, Failure> {
    Ok(Json(crate::vault::add(&app, &me, body(b)?).await?))
}

pub(super) async fn vault_logins(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::VaultLogins>, Failure> {
    Ok(Json(crate::vault_logins::list(&app, &me).await?))
}

pub(super) async fn new_vault_login(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<protocol::NewVaultLogin>) -> Result<Json<protocol::VaultLogin>, Failure> {
    Ok(Json(crate::vault_logins::add(&app, &me, body(b)?).await?))
}

pub(super) async fn vault_contacts(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::ContactList>, Failure> {
    Ok(Json(crate::contact_details::list(&app, &me).await?))
}

pub(super) async fn save_vault_contact(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<protocol::NewContactDetails>) -> Result<Json<protocol::ContactDetails>, Failure> {
    Ok(Json(crate::contact_details::save(&app, &me, body(b)?).await?))
}

pub(super) async fn vault_apis(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::ApiDocumentList>, Failure> {
    Ok(Json(crate::api_documents::list(&app, &me).await?))
}

pub(super) async fn save_vault_api(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<protocol::NewApiDocument>) -> Result<Json<protocol::ApiDocument>, Failure> {
    Ok(Json(crate::api_documents::save(&app, &me, body(b)?).await?))
}

pub(super) async fn refresh_vault_api(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<Json<protocol::ApiDocument>, Failure> {
    Ok(Json(crate::api_documents::refresh(&app, &me, &id).await?))
}

pub(super) async fn delete_vault_api(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    crate::api_documents::delete(&app, &me, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn vault_cards(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::PaymentCardList>, Failure> {
    Ok(Json(crate::payment_cards::list(&app, &me).await?))
}

pub(super) async fn save_vault_card(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<protocol::NewPaymentCard>) -> Result<Json<protocol::PaymentCard>, Failure> {
    Ok(Json(crate::payment_cards::save(&app, &me, body(b)?).await?))
}

pub(super) async fn delete_vault_card(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    crate::payment_cards::delete(&app, &me, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn delete_vault_contact(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    crate::contact_details::delete(&app, &me, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn import_vault_logins(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, b: Body<protocol::VaultImport>) -> Result<Json<protocol::VaultImportResult>, Failure> {
    Ok(Json(crate::vault_import::run(&app, &me, body(b)?).await?))
}

pub(super) async fn delete_vault_login(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    crate::vault_logins::delete(&app, &me, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn delete_vault_key(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(id): Path<String>) -> Result<StatusCode, Failure> {
    crate::vault::delete(&app, &me, &id).await?;
    Ok(StatusCode::NO_CONTENT)
}
