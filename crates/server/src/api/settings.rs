//! Settings: AI providers and models, usage, the server's settings and limits, the browser and the bot's computer.

use super::*;

/// The model providers, and which of them the person gave a key for. Keys are never sent back. OpenCode Go is a
/// subscription of an OpenCode account, which signs in under the subscriptions with its models and its meter; a key for
/// it is shown only to who gave one before or needs one ([`needs_go_key`]).
pub(super) async fn list_providers(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<Vec<protocol::Provider>>, Failure> {
    let keys = app.hub.provider_keys(&me.id).await?;
    let go = keys.contains_key(protocol::plan::OPENCODE_GO) || needs_go_key(&app, &me.id).await?;
    let list = engine::codezal::PROVIDERS
        .iter()
        .filter(|(id, _)| *id != protocol::plan::OPENCODE_GO || go)
        .map(|(id, name)| {
            let given = keys.get(*id);
            // A key sealed under another secret key (a restore without it) reads as not set.
            let set = given.is_some_and(|(sealed, _)| app.secrets.open(sealed, &crate::secrets::provider_bound(&me.id, id)).is_some());
            protocol::Provider { id: (*id).into(), name: (*name).into(), set, base_url: given.and_then(|(_, u)| u.clone()) }
        })
        .collect();
    Ok(Json(list))
}

/// Whether something of `person`'s runs on OpenCode Go by key and would ask for one: a bot of theirs, or what the
/// server's settings choose for new bots or as the fallback.
async fn needs_go_key(app: &App, person: &str) -> anyhow::Result<bool> {
    let on_go = |model: &str| engine::codezal::split_model(model).is_some_and(|(provider, _)| provider == protocol::plan::OPENCODE_GO);
    if crate::usage::setting(app, "fallback_model").await?.is_some_and(|m| on_go(m.trim())) {
        return Ok(true);
    }
    if crate::usage::new_bot_default(app).await?.is_some_and(|(engine, model)| engine == "codezal" && model.is_some_and(|m| on_go(&m))) {
        return Ok(true);
    }
    let models: Vec<String> = sqlx::query_scalar("SELECT model FROM bots WHERE owner = ? AND engine = 'codezal' AND model IS NOT NULL").bind(person).fetch_all(&app.hub.read).await?;
    Ok(models.iter().any(|m| on_go(m)))
}

/// `GET /api/models/claude`: the models a Claude bot can be given.
pub(super) async fn claude_models(State(app): State<AppState>, headers: HeaderMap) -> Json<protocol::ModelList> {
    Json(crate::models::claude(&app, locale_of(&headers)).await)
}

/// Whose models are asked for: an added account's id; without it the server's own sign-in's.
#[derive(serde::Deserialize)]
pub(super) struct OnAccount {
    account: Option<String>,
}

async fn account_of(app: &App, engine: &str, on: OnAccount) -> Result<String, Failure> {
    crate::models::account_for(app, engine, on.account.as_deref()).await?.ok_or_else(crate::ai_accounts::no_such)
}

/// `GET /api/models/codex?account=`: the models a Codex bot can be given.
pub(super) async fn codex_models(State(app): State<AppState>, headers: HeaderMap, axum::extract::Query(on): axum::extract::Query<OnAccount>) -> Result<Json<protocol::ModelList>, Failure> {
    let account = account_of(&app, "codex", on).await?;
    Ok(Json(crate::models::codex(&app, &account, locale_of(&headers)).await))
}

/// `GET /api/models/{agent}?account=`: the models of one of the other coding agents, as the agent lists them.
pub(super) async fn agent_models(State(app): State<AppState>, headers: HeaderMap, Path(agent): Path<String>, axum::extract::Query(on): axum::extract::Query<OnAccount>) -> Result<Json<protocol::ModelList>, Failure> {
    let Some(spec) = engine::agents::spec(&agent) else {
        return Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Text::with(Key::UnknownEngine, [("engine", agent)])));
    };
    let account = account_of(&app, spec.id, on).await?;
    Ok(Json(crate::models::agent(&app, spec, &account, locale_of(&headers)).await))
}

/// `GET /api/agents`: the other coding agents this server can run, and which of them are installed on it.
pub(super) async fn list_agents(State(app): State<AppState>) -> Json<Vec<protocol::AgentInfo>> {
    Json(
        engine::agents::AGENTS
            .iter()
            .map(|a| protocol::AgentInfo { id: a.id.into(), name: a.name.into(), installed: app.config.agents.installed(a) })
            .collect(),
    )
}

/// `GET /api/providers/{provider}/models`: the models the person's key for the provider can use.
pub(super) async fn provider_models(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(provider): Path<String>,
    headers: HeaderMap,
) -> Result<Json<protocol::ModelList>, Failure> {
    let name = known_provider(&provider)?;
    Ok(Json(crate::models::provider(&app, &me.id, &provider, name, locale_of(&headers)).await))
}

pub(super) fn known_provider(id: &str) -> Result<&'static str, Failure> {
    engine::codezal::PROVIDERS
        .iter()
        .find(|(p, _)| *p == id)
        .map(|(_, name)| *name)
        .ok_or_else(|| Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchProvider.into()))
}

pub(super) async fn set_provider(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(provider): Path<String>,
    b: Body<protocol::SetProvider>,
) -> Result<Json<protocol::Provider>, Failure> {
    let name = known_provider(&provider)?;
    let given = body(b)?;
    let key = crate::secrets::pasted(given.key.as_deref().unwrap_or("")).filter(|k| k.len() <= 1000).ok_or_else(|| bad(Key::ProviderKeyShape))?;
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
    let base_url = match base_url {
        Some(u) => Some(crate::models::listing_address(&app, u, &key).await),
        None => None,
    };
    let sealed = app.secrets.seal(&key, &crate::secrets::provider_bound(&me.id, &provider));
    app.hub.put_provider_key(&me.id, &provider, &sealed, base_url.as_deref()).await?;
    app.models.forget(&me.id).await;
    reload_codezal_chats(&app, &me).await?;
    Ok(Json(protocol::Provider { id: provider, name: name.into(), set: true, base_url }))
}

pub(super) async fn delete_provider(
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
pub(super) async fn reload_codezal_chats(app: &App, me: &Person) -> Result<(), Failure> {
    for chat in app.hub.engine_chats(&me.id, "codezal").await? {
        if let Some(row) = app.hub.chat(&chat).await? {
            app.runners.reload(&row).await;
        }
    }
    Ok(())
}

#[derive(serde::Deserialize)]
pub(super) struct UsageQuery {
    #[serde(default)]
    days: Option<u32>,
    #[serde(default)]
    bot: Option<String>,
}

/// The owner and the admins see the whole server; anyone else the turns that worked for them.
pub(super) async fn usage_report(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    axum::extract::Query(q): axum::extract::Query<UsageQuery>,
) -> Result<Json<protocol::UsageReport>, Failure> {
    let days = q.days.unwrap_or(30);
    if !crate::usage::REPORT_DAYS.contains(&days) {
        return Err(bad(Key::UsageDays));
    }
    let bot = q.bot.as_deref().filter(|b| !b.is_empty());
    Ok(Json(crate::usage::report(&app, &caller.person.id, is_admin(&caller), days, bot).await?))
}

/// The same days' turns as CSV, a line for each day, bot, routine and model; private like the report.
pub(super) async fn usage_csv(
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
    let only = (!is_admin(&caller)).then_some(caller.person.id.as_str());
    let bot = q.bot.as_deref().filter(|b| !b.is_empty());
    let mut r = crate::usage_routines::csv(&app, only, bot, since, &tz).await?.into_response();
    r.headers_mut().insert(axum::http::header::CONTENT_TYPE, axum::http::HeaderValue::from_static("text/csv; charset=utf-8"));
    r.headers_mut().insert(axum::http::header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-store"));
    Ok(r)
}

pub(super) async fn server_settings(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>) -> Result<Json<protocol::ServerSettings>, Failure> {
    let mut settings = crate::usage::settings(&app).await?;
    // What the server spends is not a guest's to know.
    if app.hub.is_guest(&me.id) {
        (settings.daily_limit_usd, settings.monthly_limit_usd, settings.plans_monthly_usd) = (None, None, None);
    }
    Ok(Json(settings))
}

pub(super) async fn edit_server_settings(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    b: Body<protocol::EditServerSettings>,
) -> Result<Json<protocol::ServerSettings>, Failure> {
    let edit = body(b)?;
    if !is_admin(&caller) {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::SettingsManagersOnly.into()));
    }
    let mut fields = crate::access_log::fields_of(&edit);
    if let Some(change) = &edit.features {
        fields.retain(|f| f != "features");
        fields.extend(crate::features::fields_of(change));
    }
    let saved = crate::usage::edit_settings(&app, edit).await?;
    crate::access_log::record(&app, Some(&who_is(&caller.person)), "settings.changed", "settings", None, &fields).await;
    Ok(Json(saved))
}

/// Whether this server can run the browsers bots are given.
pub(super) async fn browser_status(headers: HeaderMap) -> Json<protocol::BrowserStatus> {
    Json(crate::browser::status(locale_of(&headers)))
}

/// Whether this server can run the computers bots are given.
pub(super) async fn computer_status(State(app): State<AppState>, headers: HeaderMap) -> Json<protocol::ComputerStatus> {
    let mut status = app.computers.status(locale_of(&headers)).await;
    status.sleep_minutes = crate::computer::sleep::minutes(&app).await;
    Json(status)
}

/// How long the computers of the desktop app's own server stay on unused; a manager's to change, as it holds for
/// every bot's computer.
pub(super) async fn edit_computer(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    headers: HeaderMap,
    b: Body<protocol::EditComputerSettings>,
) -> Result<Json<protocol::ComputerStatus>, Failure> {
    let edit = body(b)?;
    if !is_admin(&caller) {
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
pub(super) async fn reset_computer(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<StatusCode, Failure> {
    own_bot(&app, &me, &bot).await?;
    app.computers.remove(&app, &bot, true).await.map_err(|e| bad(Text::with(Key::ComputerResetFailed, [("why", e.to_string())])))?;
    Ok(StatusCode::NO_CONTENT)
}

/// A person sees their own limit; the owner and the admins see and set everyone's.
pub(super) async fn person_limits(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, Path(person): Path<String>) -> Result<Json<protocol::Limits>, Failure> {
    if person != caller.person.id && !is_admin(&caller) {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::SettingsManagersOnly.into()));
    }
    Ok(Json(crate::usage::of_person(&app, &person).await?))
}

pub(super) async fn set_person_limits(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(person): Path<String>,
    b: Body<protocol::SetLimits>,
) -> Result<Json<protocol::Limits>, Failure> {
    let limits = body(b)?;
    if !is_admin(&caller) {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::SettingsManagersOnly.into()));
    }
    let fields = crate::access_log::fields_of(&limits);
    let saved = crate::usage::set_person(&app, &person, limits).await?;
    let name = app.hub.person(&person).await.ok().flatten().map(|p| p.name);
    crate::access_log::record(&app, Some(&who_is(&caller.person)), "person.limits", &person, name.as_deref(), &fields).await;
    Ok(Json(saved))
}
