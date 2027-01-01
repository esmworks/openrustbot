//! The OpenRustBot server: HTTP API, live events over WebSocket, SQLite storage and one turn runner per chat.

pub mod access;
pub mod access_keys;
pub mod pair_tries;
pub mod second_factor;
mod advisor;
mod agent_secrets;
pub mod account_logins;
mod account_upkeep;
pub mod ai_accounts;
mod answer_pieces;
mod code_fence;
mod command_words;
pub mod api;
pub mod api_documents;
pub mod approval_judge;
pub mod approval_words;
pub mod approvals;
pub mod assistant;
mod awaited_mail;
pub use crashes::redact;
pub mod background_work;
pub mod backup;
pub mod big_results;
pub mod bot_actions;
mod bot_answers;
mod bot_chats;
mod bot_chats_follow;
pub mod bot_mail;
pub mod google_schema;
pub mod second_yes;
pub mod turn_files;
pub mod turn_goal;
pub mod turn_proof;
pub mod canary;
mod look_reads;
pub mod lookalike;
pub mod memory_tidy;
pub mod note_history;
pub mod doctor;
pub mod problems;
pub mod person_goal;
pub mod person_hours;
pub mod person_rules;
pub mod memory_flags;
pub mod link_preview;
pub mod ask_api;
pub mod ask_mcp;
mod asked_words;
pub mod turn_context;
mod turn_info;
mod turn_notices;
mod unanswered_words;
pub mod next_message;
pub mod posted;
pub mod note_sources;
pub mod loose_ends;
mod beside_chat;
mod earlier_today;
mod chat_search;
mod correction_words;
mod locales;
pub mod promises;
pub mod proactivity;
pub mod routine_upcoming;
pub mod today_read;
mod bot_delete;
pub mod bot_making;
mod bot_managing;
mod bot_read;
mod setting_places;
mod memory_meaning;
mod memory_recall;
pub mod memory_quiet;
mod memory_review;
pub mod memory_settings;
mod work_back;
pub mod work_finder;
mod work_news;
mod work_unheard;
pub mod profile;
mod memory_work;
mod behaviour_cases;
mod instruction_review;
mod instruction_suggestions;
pub mod run_lessons;
mod github_issues;
mod one_shot;
mod dia;
mod kolaybi;
mod outlook;
pub mod browser;
pub mod browser_check;
mod browser_identity;
mod browser_layers;
mod browser_picked;
mod browser_point;
mod browser_forget;
mod browser_press;
pub mod browser_requests;
pub mod browser_steps;
pub mod browser_tabs;
mod browser_seen;
mod early_backup;
mod early_summary;
mod new_bot_skills;
mod browser_watch;
pub mod browser_tools;
mod browser_retry;
pub mod browser_card;
pub mod browser_contact;
pub mod browser_downloads;
pub mod browser_log;
pub mod browser_login;
pub mod browser_upkeep;
mod browser_move;
mod browser_shell;
pub mod catalog;
pub mod computer;
pub mod card_place;
pub mod cards;
pub mod connection_catalog;
mod connection_client;
mod connection_edit;
mod connection_files;
mod connection_requests;
mod connection_tools;
pub mod connections;
pub mod contact_details;
pub mod conversation_reviews;
pub mod apps;
pub mod db;
pub mod db_seal;
mod browser_devtools;
mod browser_end;
mod browser_exit;
mod browser_frames;
pub mod browser_screen;
mod browser_profiles;
mod browser_reader;
mod browser_sync;
mod exit_link;
pub mod files;
mod compress;
mod file_download;
pub mod fallback;
pub mod features;
pub mod fetch;
pub mod followup_tools;
pub mod followup_watch;
pub mod followups;
pub mod gmail;
mod gmail_files;
mod gmail_mailbox;
mod gmail_reply;
mod gmail_settings;
mod agent_records;
mod bot_list;
pub mod long_calls;
mod here_tools;
mod mail_card;
mod mail_words;
pub mod mail_recipients;
pub mod hosted;
pub mod group_chats;
mod guests;
pub mod hub;
pub mod leafbot;
pub mod leafbot_import;
pub mod transfer;
pub mod transfer_import;
/// The languages a report can be read in.
pub use i18n::Locale;
pub mod mcp;
pub mod meetings;
pub mod password_manager_drivers;
pub mod password_managers;
pub mod payment_cards;
pub mod threads;
pub mod mcp_client;
pub mod mcp_retry;
pub mod models;
pub mod notes;
pub mod oauth;
pub mod out_of_steps;
pub mod outbound;
pub mod outage_retry;
pub mod outside_read;
pub mod routine_finish;
pub mod turn_skill;
pub mod routine_alerts;
pub mod send_edit;
pub mod writing_voice;
pub mod timed_allow;
pub mod word_answer;
mod pdf_read;
mod shell_tools;
mod paid_media;
mod chat_file;
mod chat_gone;
mod made_files;
mod ooxml;
mod documents;
mod image_create;
mod bot_pictures;
mod video_create;
mod media_settings;
mod files_search;
mod service_addresses;
mod sheet_edit;
mod slides;
pub mod plain_reads;
pub mod plan;
pub mod plan_gate;
mod plan_value;
pub mod project_dir;
pub mod push;
pub mod push_away;
mod push_kinds;
pub mod relay_host;
pub mod routine_trials;
pub mod reviewer;
pub mod routine_holds;
pub mod routine_tools;
pub mod routine_ask;
pub mod routine_calendar;
pub mod routine_checks;
pub mod routine_files;
pub mod routine_page_diff;
pub mod routine_undo;
pub mod routine_outside;
mod routine_cache;
pub mod routine_conditions;
pub mod routine_copy;
pub mod routine_hook_post;
pub mod routine_gate;
pub mod routine_health;
mod routine_mend;
pub mod routine_queue;
pub mod routine_repeats;
mod repeat_watch;
mod clock;
pub mod routine_session;
pub mod routine_backoff;
pub mod routine_pause;
pub mod routine_retry;
pub mod routine_run_list;
pub mod routine_rhythm;
pub mod routine_wait_events;
pub mod routine_command;
mod routine_scripting;
pub mod routine_filter;
pub mod routine_mail;
pub mod routine_model;
pub mod routine_triggers;
pub mod routine_whatsapp;
pub mod routines;
mod routine_records;
mod routine_rules;
mod routine_scheduler;
mod routine_start;
mod routine_waits;
mod routine_walk;
pub mod run_place;
pub mod runner;
mod handoff_steps;
mod near_names;
mod cut_turn;
mod quiet_hold;
pub mod reactions;
mod runner_agent;
mod runner_command;
mod runner_ends;
mod runner_leave;
mod runner_recap;
mod runner_titled;
mod runner_unasked;
pub mod restart_turns;
mod runner_watch;
pub mod schedule;
pub mod search;
pub mod self_setup;
pub mod tables;
pub mod this_mac;
pub mod engine_link;
pub mod browser_engine;
mod engine_install;
pub mod page_tables;
pub mod table_routes;
pub mod secrets;
pub mod show_cards;
pub mod show_items;
pub mod skill_shape;
pub mod skill_finder;
pub mod skill_history;
pub mod skill_layers;
pub mod learned;
pub mod skill_suggestions;
mod sign_in_page;
pub mod site_connections;
pub mod talk_style;
pub mod skills;
pub mod spaces;
pub mod subscriptions;
pub mod task_links;
mod task_tools;
pub mod tasks;
pub mod today;
pub mod today_ideas;
pub mod workspace_upkeep;
pub mod usage;
pub mod usage_routines;
pub mod vault;
pub mod bot_webhooks;
mod hook_calls;
pub mod delegation;
mod task_checks;
pub mod task_worktrees;
pub mod bot_admin;
mod template_check;
mod template_export;
pub mod bot_links;
pub mod bot_match;
pub mod bot_versions;
mod local_events;
pub mod trigger_spool;
pub mod templates;
mod templates_ready;
pub mod fallback_chain;
pub mod vault_access;
pub mod vault_import;
pub mod vault_logins;
pub mod vault_notes;
pub mod voice_settings;
mod call;
mod call_gemini;
mod call_openai;
pub mod web_fetch;
pub mod webhook_try;
pub mod prices;
pub mod telegram;
mod telegram_html;
pub mod whatsapp;
pub mod chatapp;
mod chatapp_guests;
mod chatapp_in;
mod chatapp_out;
mod chatapp_outage;
pub mod chats;
mod discord;
mod slack;
mod slack_text;
mod hook_signature;
pub mod routine_feed;
pub mod access_log;
mod chatapp_tools;
mod waits;
mod teams;
pub mod instructions_doc;
mod credits;
pub mod left_running;
mod runner_queue;
pub mod waiting_messages;
mod step_search;
pub mod library;
mod limit_watch;
pub mod stop_words;
pub mod tools;
pub mod tool_catalog;
mod speech;
mod transcribe;
pub mod totp;
pub mod turn_limit;
pub mod turn_trouble;
mod x_repost;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

/// Which agent answers in the chats.
#[derive(Debug, Clone)]
pub enum EngineChoice {
    /// Writes the person's text back; for tests and client work without spending real turns.
    Script,
    Claude(engine::claude::ClaudeConfig),
}

#[derive(Debug, Clone)]
pub struct Config {
    pub data_dir: PathBuf,
    pub listen: SocketAddr,
    pub engine: EngineChoice,
    /// Host names a client may use besides the loopback names, e.g. the Mac's address on the local network.
    pub extra_hosts: Vec<String>,
    /// An agent process with no turn for this long is closed; the next message starts it again.
    pub idle_close: std::time::Duration,
    /// The access key; read from or written to `<data_dir>/access-key` when not given.
    pub access_key: Option<String>,
    /// How bots on the `codezal` engine are started.
    pub codezal: engine::codezal::CodezalConfig,
    /// How bots on the `codex` engine are started.
    pub codex: engine::codex::CodexConfig,
    /// How bots on the other coding agents (OpenCode, Gemini CLI, …) are started.
    pub agents: engine::agents::AgentsConfig,
    /// The key provider keys are sealed with (32 bytes, base64); read from or written to `<data_dir>/secret-key`
    /// when not given.
    pub secret_key: Option<String>,
    /// The address phones are given in the QR code and the account service hands out, like
    /// `https://bots.example.com`. Its host name is accepted like `extra_hosts`.
    pub public_url: Option<String>,
    /// How often the member list is read from the account service while the server is linked.
    pub access_poll: std::time::Duration,
    /// How long a bot's call waits on a card, each time and in all.
    pub card_waits: cards::Waits,
    /// The desktop app's own server, on the computer the person sits at (`STARTED_BY_DESKTOP`). There the bots read
    /// pages without a browser where they can, and browse in the Chrome on this computer rather than waking their own
    /// computer for it; a server elsewhere is left as it is.
    pub local: bool,
    /// The signalling relay devices reach the server through when it is linked to openrustbot.com and has no address
    /// of its own. Without it, openrustbot.com's relay, and only for a link to openrustbot.com's account service: a link to
    /// another account service has no relay that knows its tickets.
    pub relay: Option<String>,
    /// Another account service that takes reports of problems, for tests; without it only openrustbot.com's does.
    pub reports: Option<String>,
    /// How long the person's emoji on a bot's message stays put before the bot is told of it ([`reactions::WAIT`]).
    pub reaction_wait: std::time::Duration,
    /// Where live voice calls connect instead of their provider's own address (`ws://127.0.0.1:…`), for tests.
    pub live_origin: Option<String>,
    /// Whether everyone is given an assistant when their app comes ([`assistant`]); a test about other bots leaves it
    /// out.
    pub assistants: bool,
}

pub struct App {
    pub config: Config,
    pub hub: hub::Hub,
    pub runners: runner::Runners,
    /// The access key and the key for programs on this machine.
    pub keys: access_keys::Keys,
    pub pair_tries: pair_tries::Tries,
    pub owner: protocol::Person,
    /// Set when the server stops; open WebSockets close on it, so the graceful shutdown does not wait on them.
    pub stopping: tokio::sync::watch::Sender<bool>,
    /// Set when the server was told to stop and waits for the turns running to end ([`serve`]): no new turn starts
    /// but a bot's question to another bot.
    pub draining: tokio::sync::watch::Sender<bool>,
    /// The CLIs the server program is still installing, by name ([`App::wait_for_install`]); a turn started on one
    /// meanwhile would find no agent to run.
    pub installing: tokio::sync::watch::Sender<std::collections::BTreeSet<String>>,
    /// Why a pinned CLI could not be installed, by its name, as the subscriptions show it.
    pub install_errors: std::sync::Mutex<std::collections::HashMap<String, String>>,
    /// The screen of this machine, offered by the desktop app to the bots chosen on it.
    pub this_mac: this_mac::ThisMac,
    /// The browser engine the desktop app lends this computer's own server.
    pub engine_link: engine_link::EngineLink,
    /// The keys of the agent processes for `/mcp`.
    pub mcp_keys: mcp::Keys,
    pub long_calls: long_calls::LongCalls,
    /// Where the agents reach `/mcp`: the bound port on the loopback address. Set once the server listens.
    pub mcp_url: std::sync::OnceLock<String>,
    /// Seals and opens the provider keys.
    pub secrets: secrets::Sealer,
    /// Wakes the routine scheduler when a routine changes.
    pub routines_changed: tokio::sync::Notify,
    /// What the memory worker has to do (`memory_work`): wakes it when a note was written or a chat is due for review.
    pub memory_work: memory_work::Queue,
    /// The reading of GitHub issues (`github_issues`).
    pub(crate) github: github_issues::Reading,
    /// Wakes the look at what a person said against a bot's work (`instruction_review`).
    pub(crate) instruction_signals: tokio::sync::Notify,
    /// The link to the account service.
    pub link: tokio::sync::Mutex<access::LinkState>,
    /// Goes up when a session ends or a person is removed; open WebSockets then check they may stay.
    pub access_changed: tokio::sync::watch::Sender<u64>,
    /// Wakes the member list reader.
    pub access_wake: tokio::sync::Notify,
    /// For the account service.
    pub http: reqwest::Client,
    /// The port the server listens on, once it does.
    pub port: std::sync::OnceLock<u16>,
    /// The model lists the picker was given lately.
    pub models: models::Kept,
    /// What models cost, for turns their engine did not price.
    pub prices: prices::Prices,
    /// The server's own problems heard and not yet written down.
    pub problems: tokio::sync::Mutex<problems::Unwritten>,
    /// The Telegram pollers and "typing" signs running now.
    pub telegram: telegram::Telegram,
    /// The people's linked WhatsApp devices running now.
    pub whatsapp: whatsapp::WhatsApp,
    /// The Slack, Discord and Teams links' listeners and "typing" signs running now.
    pub chatapps: chatapp::ChatApps,
    /// The remote MCP connections' sessions and sign-ins under way.
    pub connections: connections::Connections,
    /// The language each person's device used last asked for, kept with the device's in `device_locales` (`locales.rs`).
    pub locales: std::sync::Mutex<std::collections::HashMap<String, i18n::Locale>>,
    /// The language each of the people's devices asks in, which `locales` above follows (`locales.rs`).
    pub(crate) device_locales: locales::Devices,
    /// Notices told already and the Live Activities followed.
    pub push: push::Push,
    /// The computers people are at, which keep their phones quiet.
    pub push_away: push_away::Computers,
    /// The browsers bots have been given, running now.
    pub browsers: browser::Browsers,
    /// The computers bots have been given, as far as this server knows them.
    pub computers: computer::Computers,
    /// The computers people offer as the way out for their bots' browsers.
    pub exits: Arc<exit_link::Exits>,
    /// The sign-ins the bots on one browser profile share (see `browser_sync`).
    pub jars: browser_sync::Jars,
    /// How much of the Claude subscription's usage limits is used, as last heard.
    pub plan: plan::Plan,
    /// The work agents left running in the background.
    pub left_running: left_running::LeftRunning,
    /// The goals people set, which their bots go on toward.
    pub goals: person_goal::Goals,
    /// The people's messages the bots have yet to read.
    pub waiting_messages: waiting_messages::WaitingMessages,
    /// The sign-ins of the agent CLIs to the people's subscriptions under way.
    pub sign_ins: subscriptions::SignIns,
    /// The Leaf Bot backup an app sent and the last import of one.
    pub leafbot_imports: leafbot_import::Imports,
    /// The password managers' programs and their lists read lately.
    pub managers: password_managers::Managers,
    /// The person's emoji on bots' messages, waiting to be told to their bots.
    pub reactions: reactions::Reactions,
}

impl App {
    /// Waits, up to ten minutes, until the agent of `engine` is in place when the server installs it: words left
    /// unanswered when the server restarted after an update are answered at once, before the new version of an agent is
    /// downloaded. The downloads come one after the other, so a turn waits for its own agent's alone.
    pub async fn wait_for_install(&self, engine: &str) {
        let mut installing = self.installing.subscribe();
        if !installing.borrow().contains(engine) {
            return;
        }
        tracing::info!(engine, "waiting for the agent being installed before starting a turn");
        let wait = installing.wait_for(|left| !left.contains(engine));
        if tokio::time::timeout(std::time::Duration::from_secs(600), wait).await.is_err() {
            tracing::warn!("the agent is still being installed; starting the turn anyway");
        }
    }

    /// The language a person's app last asked for.
    pub fn locale_of(&self, person: &str) -> i18n::Locale {
        self.known_locale_of(person).unwrap_or_default()
    }

    /// The language a person's app last asked for, or nothing when no app of theirs has asked since the server
    /// started: a bot told English then would answer a Turkish person in English.
    pub fn known_locale_of(&self, person: &str) -> Option<i18n::Locale> {
        self.locales.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(person).copied()
    }
}

/// Opens the data folder and the database, closes turns a previous run left open, and returns the app.
pub async fn open(config: Config) -> anyhow::Result<Arc<App>> {
    std::fs::create_dir_all(&config.data_dir)?;
    files::clear_leftovers(&config.data_dir)?;
    leafbot_import::clear_leftovers(&config.data_dir)?;
    let keys = access_keys::Keys::open(&config.data_dir, config.access_key.as_deref())?;
    let secrets = secrets::Sealer::load(&config.data_dir, config.secret_key.as_deref())?;
    let (writer, read) = db::open(&config.data_dir, secrets.database_key()).await?;
    let hub = hub::Hub::new(writer, read);
    hub.every_bot_has_a_computer.store(!config.local, std::sync::atomic::Ordering::Relaxed);
    let owner = hub.ensure_owner(matches!(config.engine, EngineChoice::Script)).await?;
    hub.load_owners().await?;
    bot_versions::start(&hub).await?;
    let closed = hub.interrupt_leftover_turns().await?;
    if closed > 0 {
        tracing::info!(closed, "marked turns of the previous run as interrupted");
    }
    let runs = routines::close_leftover_runs(&hub).await?;
    if runs > 0 {
        tracing::info!(runs, "closed routine runs of the previous run");
    }
    let trials = routine_trials::close_leftover_trials(&hub).await?;
    if trials > 0 {
        tracing::info!(trials, "marked routine trials of the previous run as failed");
    }
    let cases = behaviour_cases::close_leftover(&hub).await?;
    if cases > 0 {
        tracing::info!(cases, "marked runs of bots' cases of the previous run as failed");
    }
    let meetings = meetings::close_leftover(&hub).await?;
    if meetings > 0 {
        tracing::info!(meetings, "marked meetings left being written as failed");
    }
    let threads = threads::close_leftover(&hub).await?;
    if threads > 0 {
        tracing::info!(threads, "marked threads left working as failed");
    }
    let (locales, device_locales) = locales::load(&hub).await?;
    let prices = prices::Prices::load(&config.data_dir);
    let connections = connections::Connections::new()?;
    let http = system_proxy::through(reqwest::Client::builder()).timeout(std::time::Duration::from_secs(20)).build()?;
    let app = Arc::new_cyclic(|weak| App {
        runners: runner::Runners::new(weak.clone()),
        config,
        hub,
        keys,
        pair_tries: Default::default(),
        owner,
        stopping: tokio::sync::watch::Sender::new(false),
        draining: tokio::sync::watch::Sender::new(false),
        installing: Default::default(),
        install_errors: Default::default(),
        this_mac: Default::default(),
        engine_link: Default::default(),
        mcp_keys: Default::default(),
        long_calls: Default::default(),
        mcp_url: Default::default(),
        secrets,
        routines_changed: Default::default(),
        memory_work: Default::default(),
        github: Default::default(),
        instruction_signals: Default::default(),
        link: Default::default(),
        access_changed: tokio::sync::watch::Sender::new(0),
        access_wake: Default::default(),
        http,
        port: Default::default(),
        models: Default::default(),
        problems: Default::default(),
        prices,
        telegram: Default::default(),
        whatsapp: Default::default(),
        chatapps: Default::default(),
        connections,
        device_locales,
        locales: std::sync::Mutex::new(locales),
        push: Default::default(),
        push_away: Default::default(),
        managers: Default::default(),
        reactions: Default::default(),
        browsers: Default::default(),
        computers: Default::default(),
        exits: Default::default(),
        jars: Default::default(),
        plan: Default::default(),
        left_running: Default::default(),
        goals: Default::default(),
        waiting_messages: Default::default(),
        sign_ins: Default::default(),
        leafbot_imports: Default::default(),
    });
    access::load(&app).await?;
    match apps::tiles::convert_kept(&app).await {
        Ok(0) => {}
        Ok(n) => tracing::info!("{n} dashboards are apps now"),
        // Kept as they are, to come over the next time the server starts.
        Err(e) => tracing::error!("dashboards did not become apps: {e:#}"),
    }
    Ok(app)
}

/// Serves until the process is told to stop, then waits up to `drain` for the turns running to end, then closes
/// every agent process.
pub async fn serve(app: Arc<App>, drain: std::time::Duration) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(app.config.listen).await?;
    tracing::info!(addr = %listener.local_addr()?, "listening");
    let draining = app.clone();
    serve_on(app, listener, async move {
        shutdown_signal().await;
        wait_for_turns(&draining, drain).await;
    })
    .await
}

/// Waits, once the server was told to stop, for the turns running to end, up to `max`: a turn cut by a restart, as
/// an update brings, loses its work and the provider's cache of its conversation. Meanwhile no turn of a person, a
/// routine or a task starts (the next start answers the words left waiting); a bot's question to another bot does,
/// or the turn that asked could not end. The server goes on serving the apps, so people see the turns end. A second
/// signal stops at once.
async fn wait_for_turns(app: &App, max: std::time::Duration) {
    if max.is_zero() {
        return;
    }
    app.draining.send_replace(true);
    let deadline = tokio::time::Instant::now() + max;
    let again = shutdown_signal();
    tokio::pin!(again);
    let mut told = false;
    loop {
        let running: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM turns WHERE status = 'running' AND {}", restart_turns::WAITED_ON))
            .fetch_one(&app.hub.read)
            .await
            .unwrap_or(0);
        if running == 0 {
            return;
        }
        if !told {
            told = true;
            tracing::info!(running, minutes = max.as_secs() / 60, "waiting for the running turns to end before stopping");
        }
        tokio::select! {
            _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {}
            _ = tokio::time::sleep_until(deadline) => {
                tracing::warn!(running, "stopping with turns still running: the wait for them is over");
                return;
            }
            _ = &mut again => {
                tracing::info!("told again to stop; stopping now");
                return;
            }
        }
    }
}

/// Serves on `listener` until `stop` completes, then closes every agent process.
pub async fn serve_on(
    app: Arc<App>,
    listener: tokio::net::TcpListener,
    stop: impl std::future::Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    let port = listener.local_addr()?.port();
    let _ = app.port.set(port);
    let _ = app.mcp_url.set(format!("http://127.0.0.1:{port}{}", mcp::PATH));
    let router = api::router(app.clone());
    if let Err(e) = group_chats::desks::tell_cut_off(&app).await {
        tracing::error!("cannot tell the group chats whose bots a restart cut off: {e:#}");
    }
    account_upkeep::at_start(&app).await;
    // Before any turn starts, as a goal's turn may be the one that goes on.
    person_goal::load(&app).await;
    tokio::spawn(runner_watch::answer_left_unanswered(app.clone()));
    tokio::spawn({
        let app = app.clone();
        async move { person_goal::rearm(app.clone(), restart_turns::resume(app).await).await }
    });
    tokio::spawn(plan_gate::rearm(app.clone()));
    tokio::spawn(outage_retry::rearm(app.clone()));
    tokio::spawn(task_checks::resume(app.clone()));
    tokio::spawn(task_worktrees::resume(app.clone()));
    let limits = limit_watch::spawn(app.clone());
    tokio::spawn(vault_notes::seal_plain(app.clone()));
    let scheduler = routines::spawn_scheduler(app.clone());
    let poller = access::spawn_poller(app.clone());
    let relay = relay_host::spawn(app.clone());
    let telegram = telegram::spawn(app.clone());
    let whatsapp = whatsapp::spawn(app.clone());
    let chatapps = chatapp::spawn(app.clone());
    let notices = push::spawn(app.clone());
    let reaper = browser_upkeep::spawn_reaper(app.clone());
    let computer_reaper = computer::spawn_reaper(app.clone());
    let exit_door = exit_link::spawn_computer_door(app.clone());
    let hand_back = browser_sync::spawn_hand_back(app.clone());
    let instruction_docs = instructions_doc::spawn(app.clone());
    let upkeep = workspace_upkeep::spawn(app.clone());
    let unsent_files = files::spawn_upkeep(app.clone());
    let memory = memory_work::spawn(app.clone());
    let instruction_reviews = instruction_review::spawn(app.clone());
    let github = github_issues::spawn(app.clone());
    let reviews = conversation_reviews::spawn(app.clone());
    let loose_ends = loose_ends::spawn(app.clone());
    let flag = app.clone();
    let stop = async move {
        stop.await;
        flag.stopping.send_replace(true);
    };
    if app.config.data_dir.join(protocol::LOCAL_SERVER_FILE).exists() {
        tracing::warn!("the server ended last time without stopping: it crashed, was killed or the computer went off");
    }
    app.keys.write_here(&app.config.data_dir);
    let mark = LocalMark::write(&app.config.data_dir, port);
    // With where each connection comes from, for the limits kept per place (`pair_tries`).
    let router = router.into_make_service_with_connect_info::<std::net::SocketAddr>();
    axum::serve(listener, router).with_graceful_shutdown(stop).await?;
    locales::flush(&app).await;
    // Only a stop that was asked for takes the file away. A server that fails or is killed leaves it naming a
    // process that is gone, which is how the desktop app tells a crash, to be started again, from a stop.
    if let Some(mark) = mark {
        mark.remove();
    }
    let _ = scheduler.await;
    let _ = poller.await;
    let _ = relay.await;
    let _ = telegram.await;
    let _ = whatsapp.await;
    let _ = chatapps.await;
    let _ = notices.await;
    let _ = reaper.await;
    let _ = computer_reaper.await;
    limits.abort();
    if let Some(door) = exit_door {
        door.abort();
    }
    let _ = hand_back.await;
    let _ = instruction_docs.await;
    let _ = upkeep.await;
    let _ = unsent_files.await;
    let _ = memory.await;
    let _ = instruction_reviews.await;
    let _ = github.await;
    let _ = reviews.await;
    let _ = loose_ends.await;
    app.runners.close_all().await;
    app.connections.dia.close_all().await;
    app.browsers.close_all().await;
    app.computers.stop_all(&app).await;
    Ok(())
}

/// The file in the data folder whose lock says a server (or a command that changes the folder) works on it.
pub const LOCK_FILE: &str = "server.lock";

/// Holds `<data>/server.lock` for as long as the returned file lives, so only one server (or import) works on a
/// data folder at a time: a second would mark the first's turns interrupted and run the same routines.
pub fn lock_data_dir(data_dir: &std::path::Path) -> anyhow::Result<std::fs::File> {
    std::fs::create_dir_all(data_dir)?;
    let path = data_dir.join(LOCK_FILE);
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => {
            anyhow::bail!("another server already works on {}; stop it first", data_dir.display())
        }
        Err(std::fs::TryLockError::Error(e)) => Err(anyhow::Error::from(e).context(format!("cannot lock {}", path.display()))),
    }
}

/// Set by the desktop app on a server it starts, so quitting the app stops it, also after the app reopened.
pub const STARTED_BY_DESKTOP: &str = "OPENRUSTBOT_STARTED_BY_DESKTOP";

/// `server.json` while this server serves, so the desktop app joins it instead of starting another. It is not
/// removed on drop: an error or a panic that ends the server leaves it, as a crash.
struct LocalMark(PathBuf);

impl LocalMark {
    fn write(data_dir: &std::path::Path, port: u16) -> Option<LocalMark> {
        let path = data_dir.join(protocol::LOCAL_SERVER_FILE);
        let desktop = std::env::var_os(STARTED_BY_DESKTOP).is_some();
        let mark = protocol::LocalServer { pid: std::process::id(), port, desktop };
        let temp = data_dir.join(format!(".{}.{}", protocol::LOCAL_SERVER_FILE, mark.pid));
        let written = serde_json::to_vec(&mark).map_err(std::io::Error::other).and_then(|bytes| {
            std::fs::write(&temp, bytes)?;
            std::fs::rename(&temp, &path)
        });
        match written {
            Ok(()) => Some(LocalMark(path)),
            Err(e) => {
                tracing::warn!("cannot write {}: {e}", path.display());
                None
            }
        }
    }
}

impl LocalMark {
    fn remove(self) {
        // Only while it still names this server: another may have started on the folder since.
        let ours = std::fs::read(&self.0)
            .ok()
            .and_then(|b| serde_json::from_slice::<protocol::LocalServer>(&b).ok())
            .is_some_and(|m| m.pid == std::process::id());
        if ours {
            let _ = std::fs::remove_file(&self.0);
        }
    }
}

async fn shutdown_signal() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut term) => tokio::select! {
                _ = ctrl_c => {}
                _ = term.recv() => {}
            },
            Err(e) => {
                // Without the terminate handler the server still stops on Ctrl-C.
                tracing::warn!("no handler for the terminate signal: {e}");
                let _ = ctrl_c.await;
            }
        }
    }
    #[cfg(windows)]
    {
        use tokio::signal::windows::{ctrl_break, ctrl_close, ctrl_shutdown};
        let (Ok(mut close), Ok(mut brk), Ok(mut down)) = (ctrl_close(), ctrl_break(), ctrl_shutdown()) else {
            // Without the console handlers the server still stops on Ctrl-C or the desktop app's request.
            tracing::warn!("no handlers for the console signals");
            tokio::select! {
                _ = ctrl_c => {}
                _ = stop_requested() => {}
            }
            tracing::info!("stopping");
            return;
        };
        tokio::select! {
            _ = ctrl_c => {}
            _ = close.recv() => {}
            _ = brk.recv() => {}
            _ = down.recv() => {}
            _ = stop_requested() => {}
        }
    }
    tracing::info!("stopping");
}

/// Returns once the desktop app asks this server to stop (`protocol::stop_request_file`).
#[cfg(windows)]
async fn stop_requested() {
    let file = protocol::stop_request_file(std::process::id());
    let _ = std::fs::remove_file(&file);
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        if std::fs::remove_file(&file).is_ok() {
            return;
        }
    }
}

/// Returns once the server is stopping, also when it was stopping before the call. `changed()` would miss a stop
/// sent before the receiver was made, and wait for ever.
pub(crate) async fn stopped(stopping: &mut tokio::sync::watch::Receiver<bool>) {
    let _ = stopping.wait_for(|s| *s).await;
}

pub fn now_ms() -> i64 {
    // A clock set before 1970 reads as 0 rather than stopping the server.
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}
