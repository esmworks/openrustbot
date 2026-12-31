//! Bots and their groups: making, changing and deleting them, their starters, places, limits and who they are shared with.

use super::*;
use crate::bot_versions::{By, by};

/// The longest instructions a bot takes, in characters, whichever way they are written: on its page, by a bot, by the
/// bot itself or in a document. One number, so no way refuses what another takes.
pub(crate) const INSTRUCTIONS_MAX: usize = 32_000;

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
    // An emoji stays short; a drawn face is named (`object:watering-can`), and a kept picture by its hash
    // (`picture:<16 hex>`), which run a little longer.
    let face = avatar.as_deref().is_some_and(|a| a.starts_with("object:") || a.starts_with(crate::bot_pictures::PREFIX));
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
    if long(instructions, INSTRUCTIONS_MAX) {
        return Err(bad(Text::with(Key::InstructionsLength, [("max", INSTRUCTIONS_MAX.to_string())])));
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
pub(crate) fn check_codezal_model(engine: &str, model: &Option<String>) -> Result<(), Failure> {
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

pub(crate) async fn own_bot(app: &App, me: &Person, bot: &str) -> Result<protocol::Bot, Failure> {
    match app.hub.bot(bot).await? {
        Some((owner, b)) if owner == me.id => Ok(b),
        _ => Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchBot.into())),
    }
}

/// A group given by id must be the person's own folder; an empty id means none. A new bot starts outside the spaces.
pub(super) fn own_group(app: &App, me: &Person, group: &Option<String>) -> Result<(), Failure> {
    match group.as_deref() {
        None | Some("") => Ok(()),
        Some(id) if app.hub.is_space(id) => Err(bad(Key::NewBotPrivate)),
        Some(id) if app.hub.group_owner(id).as_deref() == Some(me.id.as_str()) => Ok(()),
        Some(_) => Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchGroup.into())),
    }
}

pub(super) async fn create_bot(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    headers: HeaderMap,
    b: Body<CreateBot>,
) -> Result<Json<protocol::Created>, Failure> {
    let new = body(b)?;
    let set_up = new.set_up && new.instructions.as_deref().is_none_or(|i| i.trim().is_empty());
    let made = by(By::person(&me.id), make_bot(&app, &me, new)).await?;
    if set_up {
        let language = locale_of(&headers).english_name();
        crate::self_setup::start(&app, &made.chat.id, &made.bot.name, &me.id, language).await?;
    }
    Ok(Json(made))
}

/// Checks a new bot's fields and makes it, with its first chat.
pub(crate) async fn make_bot(app: &App, me: &Person, new: CreateBot) -> Result<protocol::Created, Failure> {
    make(app, me, new, false).await
}

/// As [`make_bot`], for the bot everyone has (`assistant`).
pub(crate) async fn make_assistant_bot(app: &App, me: &Person, new: CreateBot) -> anyhow::Result<protocol::Created> {
    make(app, me, new, true).await.map_err(|f| anyhow::anyhow!(f.2.render(i18n::Locale::En)))
}

async fn make(app: &App, me: &Person, mut new: CreateBot, assistant: bool) -> Result<protocol::Created, Failure> {
    // Here and not only at the routes: bots and team files make bots too.
    if app.hub.is_guest(&me.id) {
        return Err(crate::guests::only_talks());
    }
    new.name = name(&new.name, Key::BotNameLength, 80)?;
    check_bot_fields(&new.avatar, &new.color, &new.description, &new.instructions, &new.model)?;
    crate::bot_pictures::check(app, new.avatar.as_deref()).await?;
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
    // Found first and saved with the bot, so nothing can fail once there is a bot.
    let account = crate::account_logins::standing_in(app, engine).await?;
    let made = app.hub.create_bot_as(&me.id, &new, engine, account, assistant).await?;
    crate::new_bot_skills::give(app, &me.id, &made.bot.id).await;
    crate::skill_layers::settle_or_log(app, &made.bot.id).await;
    Ok(made)
}

/// `GET /api/catalog`: the ready-made bots and the catalog's skills, in the language the app asks in.
pub(super) async fn catalog(headers: HeaderMap) -> Json<protocol::Catalog> {
    Json(crate::catalog::catalog(locale_of(&headers)))
}

/// Makes the person a bot from a ready-made one: its words, its skills in its folder, and its routines switched
/// off, so nothing runs before the person has looked at it.
pub(super) async fn add_starter(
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
    let mut made = by(By::person(&me.id), make_bot(&app, &me, new)).await?;
    if starter.browser {
        let change = UpdateBot { browser: Some(true), ..Default::default() };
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

pub(super) async fn update_bot(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(bot): Path<String>,
    b: Body<UpdateBot>,
) -> Result<Json<protocol::Bot>, Failure> {
    let updated = by(By::person(&me.id), change_bot(&app, &me, &caller, &bot, body(b)?)).await?;
    // Where the bot works on its owner's computer is the owner's, as in `/api/state`.
    if updated.owner.as_deref() != Some(me.id.as_str()) {
        return Ok(Json(protocol::Bot { group: None, project_dir: None, locked_dirs: vec![], ..updated }));
    }
    Ok(Json(updated))
}

/// Checks a change to a bot and makes it, with what follows from it: chats started again, a computer stopped,
/// held words handed over. The app's page and the bots' own tools change bots through this.
pub(crate) async fn change_bot(app: &App, me: &Person, caller: &Caller, bot: &str, mut change: UpdateBot) -> Result<protocol::Bot, Failure> {
    let bot = bot.to_owned();
    // On a server elsewhere every bot has a computer, and apps from before still send their switch, so what they say
    // is let go. On the desktop app's own server the owner gives a bot its computer or takes it; its files stay.
    if !app.config.local {
        change.computer = None;
    }
    let current = usable_bot(app, me, &bot, Use::Edit).await?;
    // The group is the owner's sidebar; archiving changes the bot for everyone. Anyone who may edit it may pause it.
    let for_everyone = change.archived.is_some() || change.browser.is_some() || change.computer.is_some() || change.computer_image.is_some()
        || change.approval.is_some() || change.allow_rules.is_some() || change.ask_rules.is_some() || change.block_rules.is_some() || change.project_dir.is_some()
        || change.locked_dirs.is_some() || change.folder_only.is_some() || change.reviewer.is_some() || change.account.is_some() || change.backup_accounts.is_some() || change.backup_at_left.is_some() || change.browser_profile.is_some();
    if current.owner.as_deref() != Some(me.id.as_str()) && for_everyone {
        return Err(Failure(StatusCode::FORBIDDEN, ErrorCode::Forbidden, Key::OwnerOnlyBot.into()));
    }
    if current.assistant && change.archived == Some(true) {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::AssistantStays.into()));
    }
    if current.assistant && change.group.as_deref().is_some_and(|g| !g.is_empty()) {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::AssistantPrivate.into()));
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
            if !is_admin(caller) {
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
    crate::bot_pictures::check(app, change.avatar.as_deref()).await?;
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
    let new_doc = change.instructions_url.clone().filter(|u| !u.is_empty() && current.instructions_doc.as_ref().is_none_or(|d| d.url != *u));
    if let Some(mode) = change.approval.as_deref() && !matches!(mode, "full" | "ask" | "plan" | crate::approval_judge::MODE) {
        return Err(bad(Key::ApprovalBadMode));
    }
    // A plan to approve first is Claude's: the other agents have no plan to show.
    if change.approval.as_deref().or(current.approval.as_deref()) == Some("plan") && !matches!(engine.as_str(), "claude" | "script") {
        return Err(bad(Text::with(Key::ApprovalPlanClaudeOnly, [("engine", engine.clone())])));
    }
    let asks = crate::approval_judge::asks_first(change.approval.as_deref().or(current.approval.as_deref()));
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
    let mut updated = app.hub.update_bot(&bot, &change).await.map_err(crate::bot_versions::failed)?;
    crate::bot_pictures::face_changed(app, current.avatar.as_deref(), change.avatar.as_deref()).await;
    // Switched to full access, what the bot waits on would not be asked now.
    if change.approval.as_deref() == Some("full") && current.approval.is_some() {
        crate::approvals::allow_on_full_access(app, &bot).await;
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
        || change.locked_dirs.is_some() || change.folder_only.is_some() || change.account.is_some() || change.backup_accounts.is_some() || change.backup_at_left.is_some();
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
        ("reviewer", change.reviewer.is_some()),
        ("account", change.account.is_some()),
        ("backupAccounts", change.backup_accounts.is_some() || change.backup_at_left.is_some()),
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
        crate::bot_chats_follow::follow(app, &bot, paused, paused_at).await;
    }
    Ok(updated)
}

/// A bot as `me` sees it: where it works on its owner's computer, and the owner's sidebar, are the owner's.
pub(crate) fn seen_by(me: &Person, bot: protocol::Bot) -> protocol::Bot {
    if bot.owner.as_deref() == Some(me.id.as_str()) { bot } else { protocol::Bot { group: None, project_dir: None, locked_dirs: vec![], ..bot } }
}

/// Pins, unpins and orders bots in the person's own sidebar; any bot they may use, theirs or shared with them.
pub(super) async fn set_places(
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

pub(super) async fn create_group(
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

pub(super) async fn update_group(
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

pub(super) async fn delete_group(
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

/// A bot's limits are for its owner, and for the server's owner and admins, who answer for what it spends.
pub(super) async fn limited_bot(app: &App, caller: &Caller, bot: &str) -> Result<(), Failure> {
    match app.hub.bot(bot).await? {
        Some((owner, _)) if owner == caller.person.id || is_admin(caller) => Ok(()),
        _ => Err(Failure(StatusCode::NOT_FOUND, ErrorCode::NotFound, Key::NoSuchBot.into())),
    }
}

pub(super) async fn bot_limits(State(app): State<AppState>, axum::Extension(caller): axum::Extension<Caller>, Path(bot): Path<String>) -> Result<Json<protocol::Limits>, Failure> {
    limited_bot(&app, &caller, &bot).await?;
    Ok(Json(crate::usage::of_bot(&app, &bot).await?))
}

pub(super) async fn set_bot_limits(
    State(app): State<AppState>,
    axum::Extension(caller): axum::Extension<Caller>,
    Path(bot): Path<String>,
    b: Body<protocol::SetLimits>,
) -> Result<Json<protocol::Limits>, Failure> {
    let limits = body(b)?;
    limited_bot(&app, &caller, &bot).await?;
    Ok(Json(crate::usage::set_bot(&app, &bot, limits).await?))
}

pub(super) async fn bot_shares(State(app): State<AppState>, axum::Extension(me): axum::Extension<Person>, Path(bot): Path<String>) -> Result<Json<protocol::BotShares>, Failure> {
    let bot = own_bot(&app, &me, &bot).await?;
    Ok(Json(protocol::BotShares { shares: bot.shares, ..Default::default() }))
}

/// Shares the bot with people of the server, or with everyone; the list replaces the one before.
pub(super) async fn set_bot_shares(
    State(app): State<AppState>,
    axum::Extension(me): axum::Extension<Person>,
    Path(bot): Path<String>,
    b: Body<protocol::BotShares>,
) -> Result<Json<protocol::Bot>, Failure> {
    let given = body(b)?;
    let current = own_bot(&app, &me, &bot).await?;
    if current.assistant && !given.shares.is_empty() {
        return Err(Failure(StatusCode::CONFLICT, ErrorCode::Conflict, Key::AssistantPrivate.into()));
    }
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
    // The first share opens the main chat too, before anyone has the bot; one shared before stays as its owner said. Not
    // to a guest: they came for the bot, not for what its owner wrote to it.
    if given.together
        && !shares.iter().any(|(p, _)| app.hub.is_guest(p))
        && !shares.is_empty()
        && current.shares.is_empty()
        && let Some(main) = app.hub.open_main_together(&me.id, &bot).await?
    {
        crate::person_goal::stopped(&app, &main).await;
    }
    let updated = app.hub.set_shares(&bot, &shares).await?;
    let fields: Vec<String> = shares.iter().map(|(p, level)| format!("{}:{}", if p == "*" { "everyone" } else { p }, serde_json::to_value(level).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default())).collect();
    crate::access_log::record(&app, Some(&who_is(&me)), "bot.sharing", &bot, Some(&updated.name), &fields).await;
    Ok(Json(updated))
}
