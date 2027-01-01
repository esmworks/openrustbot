//! What the network thread brings to the window, and the window taking it in: starting the thread, draining
//! what it passed, and what is done once a batch is in.

use super::*;

impl Host {
    /// What a batch of events asked to be read or shown again, done once for all of them.
    pub(crate) fn after_events(&mut self, after: AfterEvents) {
        for routine in &after.routines {
            self.routine_moved(routine);
        }
        if !after.routines.is_empty() {
            self.routine_health_moved();
        }
        if after.tray {
            self.refresh_tray();
        }
        if after.models {
            self.read_open_bot_models();
        }
        if after.today && self.screen == panels::Screen::Tool(today::Tool::Today) {
            self.ask_today(false);
        }
        if after.apps {
            self.ask_apps_quietly();
        }
    }

    /// Applies what the network thread delivered, and says how the change should land.
    pub(crate) fn drain(&mut self) -> Drained {
        let items: Vec<Incoming> = self.inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).drain(..).collect();
        if items.is_empty() {
            return Drained::Nothing;
        }
        let stream = items.iter().all(|item| {
            matches!(
                item,
                Incoming::Update(Update::Event(
                    ServerMsg::TurnStarted { .. } | ServerMsg::Delta { .. } | ServerMsg::Thought { .. } | ServerMsg::Tool { .. } | ServerMsg::SummingUp { .. } | ServerMsg::Typing { .. }
                ))
            ) || matches!(item, Incoming::Update(Update::Event(ServerMsg::Message { message, .. })) if matches!(message.author, Author::Bot { .. }))
        });
        // A running turn's text, thoughts and steps, or who is typing, and nothing else: the chat's rows before the turn stay as built.
        let only_live = items.iter().all(|item| {
            matches!(
                item,
                Incoming::Update(Update::Event(ServerMsg::TurnStarted { .. } | ServerMsg::Delta { .. } | ServerMsg::Thought { .. } | ServerMsg::Tool { .. } | ServerMsg::SummingUp { .. } | ServerMsg::Typing { .. }))
            )
        });
        // What the events below ask of the tray, the day page, the apps and the models is done once for the batch,
        // after it: a catch-up or a busy stretch brings hundreds of events, each of which asked again before.
        let mut after = AfterEvents::default();
        for item in items {
            match item {
                Incoming::Catalog(state) => self.catalog_read_again(state),
                Incoming::People(people) => {
                    let guest = self.is_guest();
                    self.people = people;
                    // Made a member, or no longer one: the bots and spaces open to them are others now.
                    if self.is_guest() != guest {
                        self.read_catalog_again();
                    }
                }
                Incoming::State(state) => {
                    // Back on the server: what could not be fetched before is asked for again.
                    self.media.forget_missing();
                    self.store.set_catalog(state.bots, state.groups, state.chats);
                    self.store.set_routines(state.routines);
                    self.load_routines_health();
                    self.ask_work_finder_quietly();
                    self.store.set_places(state.places);
                    self.people = state.people;
                    let known = |id: &String| self.store.chats().iter().any(|c| &c.id == id);
                    if !self.chat_chosen || !self.chat.as_ref().is_some_and(known) {
                        self.chat = latest_chat(&self.store);
                    }
                    if let Some(title) = arg("--chat")
                        && let Some(c) = self.store.chats().iter().find(|c| c.title == title)
                    {
                        self.chat = Some(c.id.clone());
                        self.chat_chosen = true;
                    }
                    self.store.set_me(&state.me.id);
                    let first = self.me.replace(state.me).is_none();
                    if first {
                        self.bring_words_back();
                        self.open_what_a_guest_came_for();
                    }
                    self.send_written_offline();
                    // The chat shown on arriving is not opened through `select`, so its bot's list is read here.
                    self.read_open_bot_models();
                    self.check_setup();
                    self.arrived();
                    self.read_links();
                    // This computer's server goes on the account the app is signed in to, once it answers.
                    self.openrustbot_link_here();
                    self.send_crashes();
                    self.load_push();
                    match arg("--open").as_deref() {
                        Some("settings") => self.open_settings(),
                        Some("memory-advanced") => self.open_memory_advanced(),
                        Some(page @ ("settings:claude" | "settings:codex" | "settings:antigravity" | "settings:opencode")) => {
                            self.open_settings();
                            self.open_tab(panels::Tab::Providers);
                            self.manage_accounts(page["settings:".len()..].to_owned());
                        }
                        Some(tab) if tab.starts_with("settings:") => {
                            self.open_settings();
                            self.open_tab(settings::tab_named(&tab["settings:".len()..]).unwrap_or_default());
                        }
                        Some("chats") => self.chats_menu = true,
                        Some("chats:snooze") => {
                            self.chats_menu = true;
                            self.chat_menu_sub = Some(chat_menu::Sub::Snooze);
                        }
                        Some("log") => self.action_log = self.chat.clone(),
                        Some("plan") => self.plan_menu = true,
                        Some(m) if m.starts_with("file:") => {
                            if let Some((id, name)) = m["file:".len()..].split_once(':') {
                                self.open_file(crate::file_preview::Source::Sent(id.to_owned()), name.to_owned());
                            }
                        }
                        Some(m) if m.starts_with("side:") => {
                            let title = &m["side:".len()..];
                            if let Some(c) = self.store.chats().iter().find(|c| c.title == title) {
                                let id = c.id.clone();
                                self.open_side(id);
                            }
                        }
                        Some(m) if m == "models" || m.starts_with("models:") => {
                            let bot = self.open_bot_id().and_then(|id| self.store.bots().iter().find(|b| b.id == id)).cloned();
                            if let Some(bot) = bot {
                                self.open_model_menu(&bot);
                                match m.strip_prefix("models:") {
                                    Some("effort") => {
                                        if let Some(menu) = &mut self.model_menu {
                                            menu.effort_open = true;
                                        }
                                    }
                                    Some(source) => self.view_connection(source.to_owned()),
                                    None => {}
                                }
                            }
                        }
                        Some("account") => {
                            self.account_menu = true;
                            self.check_here();
                        }
                        Some("new-bot") => self.open_new_bot_box_unfocused(),
                        Some("group-new") => self.open_group_form(None),
                        Some("group-edit") => {
                            let chat = group::open(self).map(|c| c.id.clone());
                            self.open_group_form(chat);
                        }
                        Some("group-members") => self.panel_open = true,
                        Some("computer") => {
                            if let Some(bot) = self.open_bot_id().map(str::to_owned) {
                                self.open_computer(&bot);
                            }
                        }
                        Some("browser") => {
                            if let Some(bot) = self.open_bot_id().map(str::to_owned) {
                                self.open_browser(&bot);
                            }
                        }
                        Some("pair") => {
                            self.open_settings();
                            self.settings.tab = panels::Tab::Connection;
                            self.pair();
                        }
                        Some(bot) if bot.starts_with("bot:") || bot.starts_with("bot-advanced:") || bot.starts_with("bot-servers:") || bot.starts_with("bot-sharing:") => {
                            let (kind, name) = bot.split_once(':').unwrap_or((bot, ""));
                            let id = self.store.bots().iter().find(|b| b.name == name).map(|b| b.id.clone());
                            if let Some(id) = id {
                                self.open_bot(&id);
                                self.bot_part = match kind {
                                    "bot-advanced" => Some((id.clone(), crate::botpage::layout::Part::Advanced)),
                                    "bot-sharing" => Some((id.clone(), crate::botpage::layout::Part::Sharing)),
                                    "bot-servers" => Some((id.clone(), crate::botpage::layout::Part::Servers)),
                                    _ => None,
                                };
                            }
                        }
                        Some(tool) if tool.starts_with("tool:") => {
                            if let Some(t) = today::Tool::ALL.into_iter().find(|t| t.key() == &tool[5..]) {
                                self.open_tool(t);
                            }
                        }
                        Some(what) => {
                            let (kind, name) = what.split_once(':').unwrap_or((what, ""));
                            if !routine::open_for_snapshot(self, kind, name) && !meetings::open_for_snapshot(self, kind, name) {
                                ui::open_for_snapshot(self, what);
                            }
                        }
                        None => {}
                    }
                    if let Some(path) = arg("--attach") {
                        self.attach(&[PathBuf::from(path)]);
                    }
                    if let Some(text) = self.send_once.take() {
                        self.send(text);
                    }
                }
                Incoming::Panel(loaded) => self.apply_loaded(loaded),
                Incoming::Key(event) => self.key_event(event),
                Incoming::ThisMac(event) => self.this_mac_event(event),
                #[cfg(target_os = "macos")]
                Incoming::Engine(event) => self.engine_event(event),
                Incoming::Exit => {}
                Incoming::NewBotSkills(list, said) => self.new_bot_skills_loaded(list, said),
                Incoming::VaultAccess(read) => self.vault_access_read(read),
                Incoming::CodeBegun(id, name, now) => self.code_begun(id, name, now),
                Incoming::CodeSignIn(id, read) => self.code_read(id, read),
                Incoming::BotWebhooks(bot, read) => self.webhooks_read(&bot, read),
                Incoming::TaskChecks(bot, page) => self.checks_read(bot, page),
                Incoming::OwnBranch(read) => self.own_branch_read(read),
                Incoming::Cases(bot, read) => self.cases_read(&bot, *read),
                Incoming::CaseSkills(bot, names) => self.case_skills_read(&bot, names),
                Incoming::CaseSaved(refused) => self.case_saved(refused),
                Incoming::Delegation(bot, sent, page) => self.delegation_read(&bot, sent, page),
                Incoming::DelegationRefused(bot, sent, before, why) => {
                    self.delegation_refused(&bot, sent, before);
                    self.apply_loaded(why);
                }
                Incoming::BotAdmin(bot, sent, now, failed) => {
                    self.bot_admin_read(&bot, sent, now);
                    if let Some(why) = failed {
                        self.apply_loaded(why);
                    }
                }
                Incoming::BotHistory(bot, got) => self.history_got(&bot, *got),
                Incoming::Suggested(got) => self.suggested_got(got),
                Incoming::Lessons(got) => self.lessons_got(got),
                Incoming::Github(got) => self.github_got(got),
                Incoming::Teams(got) => self.teams_got(*got),
                Incoming::Links(got) => self.links_got(got),
                Incoming::Fallbacks(bot, sent, list) => self.fallbacks_read(&bot, sent, list),
                Incoming::FallbacksRefused(bot, sent, before, why) => {
                    self.fallbacks_read(&bot, sent, before);
                    self.apply_loaded(why);
                }
                Incoming::SharedSkills(list, said) => self.shared_skills_loaded(list, said),
                // What came with it in this batch is the last server's and goes with it.
                Incoming::Switch { endpoint, open, local_data, state } => {
                    self.switch_to(endpoint, open, local_data, state);
                    return Drained::Other;
                }
                Incoming::Opened(chat) => {
                    let id = chat.id.clone();
                    self.new_chat = Some(id.clone());
                    self.store.apply(ServerMsg::Chat { rev: 0, chat });
                    self.select(&id);
                }
                Incoming::Made(made, warning) => {
                    self.bot_panel.busy = false;
                    self.notes.extend(warning);
                    let chat = made.chat.id.clone();
                    self.store.apply(ServerMsg::Bot { rev: 0, bot: made.bot });
                    self.store.apply(ServerMsg::Chat { rev: 0, chat: made.chat });
                    // The new bot is met in its chat; its page is a press on its face away. One made from the box
                    // is setting itself up there.
                    let from_box = self.new_bot_box.take().is_some();
                    if self.screen == panels::Screen::NewBot || from_box {
                        self.select(&chat);
                    }
                }
                Incoming::Update(Update::Connected) => {
                    self.connected = true;
                    self.send_written_offline();
                }
                Incoming::Update(Update::Moved(endpoint)) => {
                    self.api.set_endpoint(endpoint.clone());
                    self.endpoint = endpoint;
                }
                Incoming::Update(Update::Disconnected(why)) => {
                    // The foot of the left column and the chat's header say it is connecting; a line among the messages
                    // would only repeat that, so the reason goes to the log.
                    eprintln!("openrustbot-desktop: the connection to the server ended: {why}");
                    self.connected = false;
                }
                Incoming::Update(Update::Event(event)) => {
                    if let ServerMsg::Hello { rev, .. } = &event
                        && !self.chat_chosen
                    {
                        self.first_catch_up = Some(*rev);
                    }
                    if let ServerMsg::Hello { rev, .. } = &event
                        && self.arriving
                        && !self.caught_up
                    {
                        self.catch_up_to = Some(*rev);
                    }
                    // The chat open here deleted elsewhere: the bot's chat that stays opens instead.
                    let gone = match &event {
                        ServerMsg::ChatsDeleted { chats, .. } => self.chat.as_ref().filter(|c| chats.contains(c)).and_then(|c| {
                            self.store.chats().iter().find(|x| &x.id == c).map(|x| x.bot.clone())
                        }),
                        _ => None,
                    };
                    // The day shown changes with what bots ask and finish, and with routines' runs.
                    let day_moved = matches!(event, ServerMsg::Card { .. } | ServerMsg::Message { .. } | ServerMsg::Routine { .. });
                    // A page card says whether its page is kept among the apps: the list is read on connecting and
                    // again when a bot shows a page. The cards the catch-up brings back are covered by the read on
                    // connecting.
                    let pages_moved = match &event {
                        ServerMsg::Hello { .. } => true,
                        ServerMsg::Card { card, .. } => self.first_catch_up.is_none() && matches!(card.spec, protocol::CardSpec::Page { .. }),
                        _ => false,
                    };
                    // A card no longer waiting lets go of what was written in its form, a password above all.
                    if let ServerMsg::Card { card, .. } = &event
                        && card.state != protocol::CardState::Pending
                    {
                        let mine = format!("{}/", card.id);
                        self.form_edits.retain(|at, _| !at.starts_with(&mine));
                    }
                    // A routine's run moved on: the page open on it shows where.
                    if let ServerMsg::Routine { routine, .. } = &event
                        && !after.routines.contains(&routine.id)
                    {
                        after.routines.push(routine.id.clone());
                    }
                    // A routine's trial answers in a chat of its own: its card shows how it ended.
                    if let ServerMsg::Message { message, .. } = &event {
                        self.trial_chat_moved(&message.chat);
                        self.webhook_trial_moved(message);
                    }
                    // A message's emoji, a pin, a deletion, a turn starting or the bot reading a message changes what a
                    // message's buttons show.
                    if matches!(
                        event,
                        ServerMsg::Message { .. } | ServerMsg::MessagesDeleted { .. } | ServerMsg::Chat { .. } | ServerMsg::TurnStarted { .. } | ServerMsg::TurnSnapshot { .. } | ServerMsg::Waiting { .. } | ServerMsg::Hello { .. }
                    ) {
                        self.actions.version += 1;
                    }
                    if let ServerMsg::ChatsRead { reads, .. } = &event {
                        self.heard_reads(reads);
                    }
                    let deleted_in = match &event {
                        ServerMsg::MessagesDeleted { chat, .. } => Some(chat.clone()),
                        _ => None,
                    };
                    // The fresh chat a bot gets for the deleted one the person had open.
                    let fresh = match &event {
                        ServerMsg::Chat { chat, .. } if self.main_coming.as_deref() == Some(chat.bot.as_str()) && shell::own_chat(chat) => Some(chat.id.clone()),
                        _ => None,
                    };
                    let notice = self.notice_for(&event);
                    // A bot's model may be one whose list was not read yet: on connecting, or once it changed.
                    let models_moved = matches!(event, ServerMsg::Hello { .. } | ServerMsg::Bot { .. });
                    // A turn ends with its bot's message while it runs here; after a reconnect the running turns come
                    // last, so the messages caught up on before them end none.
                    let ends_turn = matches!(&event, ServerMsg::Message { message, .. }
                        if matches!(message.author, Author::Bot { .. }) && self.store.live(&message.chat).is_some());
                    // Asked after the store has it, so the message is the chat's last when it is.
                    let arrived = match &event {
                        ServerMsg::Message { message, .. } => Some(message.clone()),
                        _ => None,
                    };
                    if let ServerMsg::ChatsDeleted { chats, .. } = &event {
                        self.forget_chats(chats);
                    }
                    self.store.apply(event);
                    // A headless look at the lines of messages between two bots opened; the messages come after the
                    // lists, where the other `--open`s are read.
                    if let Some(m) = arrived.as_ref().filter(|m| matches!(m.event, Some(protocol::ChatEvent::BotMessage { .. })))
                        && rune::is_headless()
                        && arg("--open").as_deref() == Some("exchanges")
                    {
                        self.exchanges_open.push(m.id.clone());
                    }
                    if let Some(message) = &arrived {
                        self.next_after(message);
                    }
                    if ends_turn {
                        self.restart_if_idle();
                    }
                    after.tray = true;
                    if self.store.take_stale_catalog() {
                        self.read_catalog_again();
                    }
                    after.models |= models_moved;
                    if let Some(notice) = notice {
                        self.show_notice(notice);
                    }
                    // A prompt whose reply was deleted is not waiting for one, though nothing follows it.
                    if let Some(chat) = deleted_in
                        && let Some(last) = self.store.messages(&chat).last().filter(|m| matches!(m.author, Author::Person { .. }))
                    {
                        self.actions.answered.insert(last.id.clone());
                    }
                    after.today |= day_moved;
                    after.apps |= pages_moved;
                    if let Some(bot) = gone {
                        self.open_after_delete(&bot);
                    }
                    if let Some(chat) = fresh {
                        self.main_coming = None;
                        self.select(&chat);
                    }
                    // Everything saved came in, a little at a time: the opening screen lifts on all of it at once.
                    if self.catch_up_to.is_some_and(|rev| self.store.last_rev.unwrap_or(0) >= rev) {
                        self.catch_up_to = None;
                        self.caught_up = true;
                        self.arrived();
                    }
                    if self.first_catch_up.is_some_and(|rev| self.store.last_rev.unwrap_or(0) >= rev) {
                        self.first_catch_up = None;
                        if !self.chat_chosen {
                            self.chat = latest_chat(&self.store).or(self.chat.take());
                            // Chosen once; a later message elsewhere does not move the window.
                            self.chat_chosen = true;
                        }
                        self.open_waiting_link();
                    }
                }
                Incoming::Failed(e) => self.note_here(e),
                Incoming::GoalSet { chat, refused } => self.goal_set(&chat, refused),
                Incoming::TalkChat(made) => self.talk_chat_made(made.map(|c| *c)),
                Incoming::DockChat { bot, made, words } => self.dock_chat_made(bot, made.map(|c| *c), words),
                Incoming::AnswerFailed(e) => {
                    island::answer_failed();
                    bot_dock::answer_failed();
                    self.note_here(e);
                }
                Incoming::SendFailed { nonce, error, unreached } => self.send_failed(&nonce, &error, unreached),
                Incoming::NextMessage { chat, text } => self.next = Some((chat, text)),
                Incoming::Sent(nonce, message) => self.sent(&nonce, *message),
                Incoming::Uploading => self.rebuild(),
                Incoming::Uploaded { key, name, result } => self.uploaded(key, &name, result),
            }
        }
        self.after_events(after);
        self.mark_seen();
        self.ask_panel();
        self.rebuild_with(only_live);
        if stream { Drained::Stream } else { Drained::Other }
    }
}

/// What the network thread passes to the window.
pub(crate) enum Incoming {
    /// The names of the skills the person's new bots are given, and what was said of a change to them.
    NewBotSkills(Vec<protocol::NewBotSkill>, Option<String>),
    /// The skills every bot is given, and what to say of the change that was made.
    SharedSkills(Vec<protocol::SharedSkill>, Option<String>),
    /// What bots may use of the vault, as the server has it now.
    VaultAccess(crate::vault_access::Read),
    /// A connection's sign-in with a code, just begun: its id, its name and the code.
    CodeBegun(String, String, protocol::CodeSignIn),
    /// How that sign-in stands; none when the server did not answer.
    CodeSignIn(String, Option<protocol::CodeSignIn>),
    /// A bot's web addresses, by the bot's id.
    BotWebhooks(String, crate::bot_webhooks::Read),
    /// Whom a bot gives work to, and which change it answers.
    TaskChecks(String, protocol::TaskChecksPage),
    /// Of the tasks worked on in a copy of the project of their own.
    OwnBranch(crate::task_checks::own_branch::Read),
    /// A bot's cases, the skills one of them may check, and whether a change to them was refused.
    Cases(String, Box<protocol::BehaviourCases>),
    CaseSkills(String, Vec<String>),
    CaseSaved(Option<String>),
    Delegation(String, u32, protocol::DelegationPage),
    DelegationRefused(String, u32, protocol::Delegation, crate::panels::Loaded),
    /// What a bot may do on the server, and why the last change was not kept.
    BotAdmin(String, u32, protocol::BotAdmin, Option<crate::panels::Loaded>),
    /// The versions of a bot, one of them whole, or the bot one was brought back to.
    BotHistory(String, Box<crate::bot_history::Got>),
    Suggested(crate::instruction_suggestions::Got),
    /// The notes suggested from finished work, and how often it is gone over.
    Lessons(crate::run_lessons::Got),
    /// The GitHub repositories of the open bot.
    Github(crate::github_repos::Got),
    /// What the team pages of Keşfet asked for.
    Teams(Box<crate::discover_teams::Got>),
    Links(crate::servers::linked::Got),
    Fallbacks(String, u32, protocol::Fallbacks),
    FallbacksRefused(String, u32, protocol::Fallbacks, crate::panels::Loaded),
    State(protocol::ServerState),
    /// The lists read again after the feed caught up, for the changes it passed over meanwhile.
    Catalog(protocol::ServerState),
    /// Who is on the server, read again as someone joined, left or has another role or name.
    People(Vec<protocol::PersonInfo>),
    Update(Update),
    /// A line shown in the chat: why a command failed, or what a link the person asked about leads to.
    Failed(String),
    /// The server answered a goal set for a chat, with why when it refused it.
    GoalSet { chat: String, refused: Option<String> },
    /// The chat made to talk to a bot in from the strip, or why it was not.
    TalkChat(Result<Box<protocol::Chat>, String>),
    /// The chat made for the first words written to a bot on the dock, and those words.
    DockChat { bot: String, made: Result<Box<protocol::Chat>, String>, words: String },
    /// A card's answer sent from the strip did not go.
    AnswerFailed(String),
    /// A send failed; its pending copy goes away and it waits over the composer (`outbox`).
    /// `unreached`: the server never answered, so it may go again once connected.
    SendFailed { nonce: String, error: String, unreached: bool },
    /// The server took the message with this nonce.
    Sent(String, Box<protocol::ChatMessage>),
    /// The message the person is likely to send next in a chat (`next_message`).
    NextMessage { chat: String, text: String },
    /// An attached file went further on its way (`early_upload`).
    Uploading,
    /// An attached file reached the server, or did not.
    Uploaded { key: u64, name: String, result: Result<String, String> },
    /// A chat this app opened; it is shown.
    Opened(protocol::Chat),
    /// A bot this app made, shown in its chat, and what of the making did not go through.
    Made(protocol::Created, Option<String>),
    /// What a panel asked for.
    Panel(panels::Loaded),
    /// A security-key request of a bot's computer, or news of one.
    Key(keys::Event),
    ThisMac(this_mac::Event),
    /// The server asked for a tab in the browser engine, or the engine started.
    #[cfg(target_os = "macos")]
    Engine(engine::Event),
    /// The offer of this computer as the bots' way out was taken up or dropped.
    Exit,
    /// Another server answered; the window moves to it. `local_data` is set for this computer's server, and `state`
    /// is what the server answered when it was reached, if it was.
    Switch { endpoint: Endpoint, open: servers::Open, local_data: Option<PathBuf>, state: Option<Box<protocol::ServerState>> },
}

/// What the events of one drain asked to be done again, once the drain is through.
#[derive(Default)]
pub(crate) struct AfterEvents {
    tray: bool,
    models: bool,
    today: bool,
    apps: bool,
    /// The routines whose run moved on, each once.
    routines: Vec<String>,
}

/// What one drain of the inbox changed, which decides whether its commit animates.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Drained {
    Nothing,
    /// Only a running turn's news: its text, thoughts and tool calls grow on their springs.
    Stream,
    /// Anything else (a snapshot, a catch-up, a chat or bot changed) lands at once.
    Other,
}

pub(crate) type Inbox = Arc<Mutex<VecDeque<Incoming>>>;

/// Starts the network thread: the first screen's state, then the live feed.
pub(crate) fn setup(s: &mut Host, waker: Waker) {
    let headless = rune::is_headless();
    s.view.setup(waker.clone(), headless);
    let runtime = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() {
        Ok(runtime) => runtime,
        Err(e) => {
            tracing_note(&format!("the runtime did not start: {e}"));
            return;
        }
    };
    s.runtime = Some(runtime);
    s.waker = Some(waker.clone());
    opencode_feature_find::setup(s, waker.clone());
    s.start_updates();
    s.load_voice_settings();
    let api = s.api.clone();
    let first = s.first_state.take();
    s.spawn(async move {
        if let Some(state) = first {
            return Some(Incoming::State(*state));
        }
        loop {
            match api.state().await {
                Ok(state) => return Some(Incoming::State(state)),
                Err(e) => {
                    tracing_note(&format!("state: {e:#}"));
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
    });
    let endpoint = s.endpoint.clone();
    let local_data = s.local_data.clone();
    let relayed = s.servers.relayed_id(&s.open);
    let api = s.api.clone();
    let inbox = s.inbox.clone();
    if let Some(rt) = &s.runtime {
        let notes = (inbox.clone(), waker.clone());
        if let Some(data) = local_data.clone()
            && !headless
        {
            rt.spawn(watch_local_server(data, notes.clone()));
        }
        // This computer's server is always on, also while the window shows a saved server: idle it holds little
        // memory, and its bots, routines and links stay within reach of the phone.
        if matches!(s.open, servers::Open::Remote(_)) && !headless {
            rt.spawn(async {
                let _one_at_a_time = RESTARTING.lock().await;
                match client::local::join_or_start(&local_data_dir(), &client::local::server_bin(), &[]).await {
                    Ok(local) => *STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = local.stop_on_quit,
                    Err(e) => tracing_note(&format!("this computer's server did not start: {e:#}")),
                }
            });
        }
        rt.spawn(async move {
            let mut feed = match local_data {
                // A server started again takes another port; its new one is in the data folder.
                Some(data) => client::connect_following(endpoint, None, move || {
                    let (data, notes) = (data.clone(), notes.clone());
                    async move { find_local_server(&data, headless, notes).await }
                }),
                None => match relayed {
                    // A tunnel made again listens on another port and may carry another session.
                    Some(server) => client::connect_following(endpoint, None, move || std::future::ready(crate::tunnel::current(&server))),
                    // The app's key for the server may be replaced while it is open (`second_factor`): what comes next uses it.
                    None => client::connect_following(endpoint, None, move || std::future::ready(Some(api.endpoint()))),
                },
            };
            while let Some(update) = feed.recv().await {
                inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(Incoming::Update(update));
                waker();
            }
        });
    }
    s.rebuild();
    if let Some(to) = s.then_open.take() {
        s.open_server(to);
    }
}
